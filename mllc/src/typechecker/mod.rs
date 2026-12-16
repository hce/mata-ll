use std::collections::{HashMap, HashSet};
use crate::ast::*;
use crate::tir::*;
use crate::types::*;

mod ffi;
mod solve;
mod derive;
mod infer;
mod coverage;
mod records;
mod kind;
mod groups;
mod localspec;
mod prelude;
mod usage;

pub(crate) use ffi::callback_value_vars;
pub use ffi::check_boundary_uses;

/// Fuel for type-alias expansion while resolving one top-level type (reset at
/// each depth-0 `ast_type_to_ty`). Charged by the size of every expanded alias
/// body, so the running total tracks the SIZE of the type being built —
/// mirroring the type-family reducer, which charges `ty_size_up_to` per
/// reduced type (`types.rs`). A self-doubling alias tower
/// (`type Pi a = P{i-1} (P{i-1} a)`) expands to a type whose size is
/// exponential in the number of levels, so it drains this budget and is
/// reported as non-terminating; ordinary alias use (a handful of levels, tens
/// of nodes) charges only a few hundred units and never comes close.
///
/// The value is calibrated empirically. Each charge unit here costs more real
/// work than a type-family reduction step (a full `substitute_type` clone of
/// the body plus the size walk), so the budget is set BELOW `TF_FUEL` (100k):
/// at 30k a doubling tower (P4 and up) trips in well under half a second on a
/// debug build, while a P3 tower (256 expanded nodes) and every realistic
/// signature still resolve. Even a deliberately large — but terminating —
/// hand-written alias would need tens of thousands of expanded nodes to trip,
/// which no hand-written type approaches; that is the safety margin.
const ALIAS_EXPAND_FUEL: u32 = 30_000;

/// One environment binding: the scheme plus its cached free-variable
/// footprint, computed once when the scheme enters the environment. The
/// caches exist so the environment-wide questions the checker asks per
/// statement — "is this variable free somewhere in the environment?"
/// (generalization) and "can this substitution change anything here?"
/// (`apply_subst`) — never have to re-walk every scheme's type. They cannot
/// go stale: the environment owns its entries (lookups hand out `&Scheme`),
/// so a scheme only ever changes by being re-inserted or rewritten by
/// `apply_subst`, both of which recompute the caches.
#[derive(Debug, Clone)]
struct EnvEntry {
    scheme: Scheme,
    /// Type variables free in the scheme (`ty`'s free vars minus the
    /// quantified `vars`).
    free_tvs: Vec<TyVar>,
    /// Rigid multiplicity ids free in the scheme (on `ty` but not
    /// quantified in `mult_vars`) — what `generalize` must not capture.
    free_rigids: Vec<u32>,
    /// EVERY unquantified multiplicity id on `ty`, flexible and rigid: the
    /// full set through which a substitution's multiplicity bindings could
    /// rewrite the scheme (`apply_subst` resolves flexible ids too).
    mult_ids: Vec<u32>,
}

impl EnvEntry {
    fn new(scheme: Scheme) -> EnvEntry {
        let free_tvs = scheme.free_vars();
        let mut all_rigids = Vec::new();
        scheme.ty.collect_rigid_mults(&mut all_rigids);
        let free_rigids: Vec<u32> = all_rigids.into_iter()
            .filter(|id| !scheme.mult_vars.contains(id))
            .collect();
        let mut all_mults = Vec::new();
        scheme.ty.collect_mult_ids(&mut all_mults);
        let mult_ids: Vec<u32> = all_mults.into_iter()
            .filter(|id| !scheme.mult_vars.contains(id))
            .collect();
        EnvEntry { scheme, free_tvs, free_rigids, mult_ids }
    }

    /// Can `subst` change this scheme? False guarantees `apply_subst` is the
    /// identity on it: quantified variables are restricted away by
    /// `Scheme::apply_subst`, so only the cached free footprint matters.
    fn affected_by(&self, subst: &Subst) -> bool {
        self.free_tvs.iter().any(|v| subst.binds_var(v))
            || self.mult_ids.iter().any(|id| subst.binds_mult(*id))
    }
}

/// Type environment: maps names to type schemes.
///
/// Alongside the bindings it maintains three MULTISETS (var → number of
/// entries whose cache mentions it) aggregating the per-entry caches. They
/// make `generalize`'s environment questions O(1) per variable and let a
/// substitution that touches nothing in the environment be recognized
/// without visiting any binding — previously each do-`let` re-walked every
/// scheme in scope (the whole Prelude plus all previous bindings), making
/// long do-blocks quadratic to typecheck. Counts (not sets) because two
/// entries can share a free variable and removing one must not forget the
/// other's claim.
///
/// A scope is a COPY of its enclosing environment with the scope's binders
/// added (`let mut local_env = env.clone()`), and every function, lambda,
/// case alternative and let makes one, so the copy must cost next to
/// nothing per binding: names and entries are shared (`Rc`), and a copy
/// is the table plus a reference count per binding. Owning them made
/// every copy clone every scheme of the Prelude — the checker's largest
/// single cost, paid once per checked definition.
#[derive(Debug, Clone)]
pub struct TypeEnv {
    bindings: HashMap<std::rc::Rc<str>, std::rc::Rc<EnvEntry>>,
    fv_counts: HashMap<TyVar, u32>,
    rigid_counts: HashMap<u32, u32>,
    mult_id_counts: HashMap<u32, u32>,
    /// Reverse indexes: variable → names of bindings whose cached footprint
    /// may mention it. STALE-TOLERANT: a rewritten/removed binding keeps its
    /// old index entries; `apply_subst_mut` re-checks each candidate against
    /// the live entry and a stale one simply drops (its bucket is consumed).
    /// These let a substitution rewrite exactly the bindings it affects
    /// instead of scanning the whole environment — the last Θ(env)-per-
    /// statement walk in the long-do-block shape.
    fv_index: HashMap<TyVar, Vec<String>>,
    mult_id_index: HashMap<u32, Vec<String>>,
}

impl Default for TypeEnv {
    fn default() -> Self {
        Self::new()
    }
}

fn count_add<K: std::hash::Hash + Eq + Clone>(counts: &mut HashMap<K, u32>, key: &K) {
    *counts.entry(key.clone()).or_insert(0) += 1;
}

fn count_sub<K: std::hash::Hash + Eq>(counts: &mut HashMap<K, u32>, key: &K) {
    if let Some(n) = counts.get_mut(key) {
        if *n <= 1 {
            counts.remove(key);
        } else {
            *n -= 1;
        }
    }
}

/// Add/remove one entry's cached footprint to/from the aggregate multisets.
/// Free functions (not methods) so callers can hold a mutable borrow of the
/// bindings map at the same time.
fn count_entry(
    entry: &EnvEntry,
    fv_counts: &mut HashMap<TyVar, u32>,
    rigid_counts: &mut HashMap<u32, u32>,
    mult_id_counts: &mut HashMap<u32, u32>,
) {
    for v in &entry.free_tvs { count_add(fv_counts, v); }
    for id in &entry.free_rigids { count_add(rigid_counts, id); }
    for id in &entry.mult_ids { count_add(mult_id_counts, id); }
}

fn uncount_entry(
    entry: &EnvEntry,
    fv_counts: &mut HashMap<TyVar, u32>,
    rigid_counts: &mut HashMap<u32, u32>,
    mult_id_counts: &mut HashMap<u32, u32>,
) {
    for v in &entry.free_tvs { count_sub(fv_counts, v); }
    for id in &entry.free_rigids { count_sub(rigid_counts, id); }
    for id in &entry.mult_ids { count_sub(mult_id_counts, id); }
}

impl TypeEnv {
    pub fn new() -> Self {
        TypeEnv {
            bindings: HashMap::new(),
            fv_counts: HashMap::new(),
            rigid_counts: HashMap::new(),
            mult_id_counts: HashMap::new(),
            fv_index: HashMap::new(),
            mult_id_index: HashMap::new(),
        }
    }

    /// Register `name` in the reverse indexes under every variable of
    /// `entry`'s footprint. (Old index entries for a replaced binding are
    /// left behind — see the stale-tolerance note on the fields.)
    fn index_entry(
        entry: &EnvEntry,
        name: &str,
        fv_index: &mut HashMap<TyVar, Vec<String>>,
        mult_id_index: &mut HashMap<u32, Vec<String>>,
    ) {
        for v in &entry.free_tvs {
            fv_index.entry(v.clone()).or_default().push(name.to_string());
        }
        for id in &entry.mult_ids {
            mult_id_index.entry(*id).or_default().push(name.to_string());
        }
    }

    pub fn insert(&mut self, name: String, scheme: Scheme) {
        let entry = EnvEntry::new(scheme);
        count_entry(&entry, &mut self.fv_counts, &mut self.rigid_counts, &mut self.mult_id_counts);
        Self::index_entry(&entry, &name, &mut self.fv_index, &mut self.mult_id_index);
        if let Some(old) = self.bindings.insert(name.into(), std::rc::Rc::new(entry)) {
            uncount_entry(&old, &mut self.fv_counts, &mut self.rigid_counts, &mut self.mult_id_counts);
        }
    }

    /// Remove a binding, returning its scheme (used to take a `let` group's
    /// monomorphic pre-registrations back out before generalization).
    pub fn remove(&mut self, name: &str) -> Option<Scheme> {
        let entry = self.bindings.remove(name)?;
        uncount_entry(&entry, &mut self.fv_counts, &mut self.rigid_counts, &mut self.mult_id_counts);
        Some(entry.scheme.clone())
    }

    pub fn lookup(&self, name: &str) -> Option<&Scheme> {
        self.bindings.get(name).map(|e| &e.scheme)
    }

    /// Every binding with its scheme. The escape check of a local
    /// signature (`check_local_sig`) scans the environment outside the
    /// binding's own group for the signature's skolems.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Scheme)> {
        self.bindings.iter().map(|(k, e)| (&**k, &e.scheme))
    }

    /// Is the variable free in (some scheme of) this environment? O(1); the
    /// membership `generalize` needs.
    pub fn is_free_var(&self, v: &TyVar) -> bool {
        self.fv_counts.contains_key(v)
    }

    /// Is the rigid multiplicity id free in this environment? The
    /// multiplicity counterpart of `is_free_var`, consulted by `generalize`
    /// so an inner binding never captures an enclosing signature's `%m`.
    pub fn has_free_rigid_mult(&self, id: u32) -> bool {
        self.rigid_counts.contains_key(&id)
    }

    /// Can `subst` change anything in this environment? Checked against the
    /// aggregate multisets, so a substitution over variables the environment
    /// never mentions (the common case: a step's fresh variables) is
    /// recognized in O(|subst|) without visiting any binding.
    pub fn affected_by(&self, subst: &Subst) -> bool {
        subst.ty_domain().any(|v| self.fv_counts.contains_key(v))
            || subst.mult_domain().any(|id| self.mult_id_counts.contains_key(&id))
    }

    /// `self` after `subst`, borrowing unchanged: when the substitution
    /// cannot touch the environment this is `self` itself — no clone, no
    /// walk. The hot inference paths (one call per application node) go
    /// through here.
    pub fn applied<'a>(&'a self, subst: &Subst) -> std::borrow::Cow<'a, TypeEnv> {
        if self.affected_by(subst) {
            std::borrow::Cow::Owned(self.apply_subst(subst))
        } else {
            std::borrow::Cow::Borrowed(self)
        }
    }

    pub fn apply_subst(&self, subst: &Subst) -> TypeEnv {
        // A copy (shared entries) rewritten where the substitution reaches,
        // found through the reverse indexes: nothing else is visited.
        let mut out = self.clone();
        out.apply_subst_mut(subst);
        out
    }

    /// `self` with the GADT refinement `givens` applied to every scheme
    /// (`Ty::demote_skolems`): the view of the environment one match branch
    /// has, in which a refined rigid index reads as the concrete type the
    /// branch's constructor pattern proved. Only entries mentioning a
    /// skolem are rewritten; the rest are shared.
    pub fn refined(&self, givens: &SkolemMap) -> TypeEnv {
        let mut out = self.clone();
        for (k, entry) in &self.bindings {
            if !entry.scheme.ty.mentions_skolem() {
                continue;
            }
            let new_entry = std::rc::Rc::new(EnvEntry::new(Scheme {
                vars: entry.scheme.vars.clone(),
                mult_vars: entry.scheme.mult_vars.clone(),
                ty: entry.scheme.ty.demote_skolems(givens),
                context: entry.scheme.context.iter()
                    .map(|(c, t)| (c.clone(), t.demote_skolems(givens)))
                    .collect(),
                binder: entry.scheme.binder,
            }));
            uncount_entry(entry, &mut out.fv_counts, &mut out.rigid_counts, &mut out.mult_id_counts);
            count_entry(&new_entry, &mut out.fv_counts, &mut out.rigid_counts, &mut out.mult_id_counts);
            Self::index_entry(&new_entry, k, &mut out.fv_index, &mut out.mult_id_index);
            out.bindings.insert(k.clone(), new_entry);
        }
        out
    }

    /// Apply `subst` in place, rewriting ONLY the entries it can affect —
    /// found through the reverse indexes, so nothing else is even visited.
    /// When the aggregate check says the whole environment is untouched,
    /// this is O(|subst|). Same result as `apply_subst`, without rebuilding
    /// the map.
    pub fn apply_subst_mut(&mut self, subst: &Subst) {
        if !self.affected_by(subst) {
            return;
        }
        // Candidate bindings: consume the index buckets of every variable
        // the substitution binds. A name can sit in several buckets (and
        // stale duplicates exist by design), so dedup before rewriting.
        let mut cand: Vec<String> = Vec::new();
        for v in subst.ty_domain() {
            if let Some(names) = self.fv_index.remove(v) {
                cand.extend(names);
            }
        }
        for id in subst.mult_domain() {
            if let Some(names) = self.mult_id_index.remove(&id) {
                cand.extend(names);
            }
        }
        let mut seen: HashSet<String> = HashSet::with_capacity(cand.len());
        for name in cand {
            if !seen.insert(name.clone()) {
                continue;
            }
            let TypeEnv { bindings, fv_counts, rigid_counts, mult_id_counts, fv_index, mult_id_index } = self;
            let Some(entry) = bindings.get_mut(name.as_str()) else { continue };
            if !entry.affected_by(subst) {
                continue; // stale index entry; dropped with its bucket
            }
            uncount_entry(entry, fv_counts, rigid_counts, mult_id_counts);
            *entry = std::rc::Rc::new(EnvEntry::new(entry.scheme.apply_subst(subst)));
            count_entry(entry, fv_counts, rigid_counts, mult_id_counts);
            Self::index_entry(entry, &name, fv_index, mult_id_index);
        }
    }
}

/// Constructor info
#[derive(Debug, Clone)]
pub struct ConInfo {
    pub type_name: String,
    /// The constructor's position in its type's declaration, from 1: the
    /// order a diagnostic lists a type's constructors in (never the order
    /// of the constructor table, a hash map).
    pub variant_index: usize,
    pub total_variants: usize,
    /// The constructor is written BETWEEN its two fields where the
    /// compiler writes a pattern of it (a missing pattern: `_ :+: _`):
    /// GHC's `dataConIsInfix`. So declared — `a :+: b`, ``Int `Tag`
    /// String`` —, or, for a constructor of a GADT-style declaration,
    /// which has no infix form, an operator of two fields with a fixity
    /// declaration (the rule derived `Show` reads too, `show_form`).
    pub infix: bool,
    pub field_types: Vec<Ty>,
    pub type_vars: Vec<TyVar>,
    pub result_type: Ty,
    /// Existential type variables (quantified per-constructor, not in the data type params)
    pub existential_vars: Vec<TyVar>,
    /// The constructor's context (`forall a. Show a => MkBox a`, `Ev ::
    /// Applicative f => Ev f`, `MkS :: Show (f a) => f a -> S f a`), each
    /// constraint as (class, argument) over the constructor's own type
    /// variables — existential or not, at whatever type it is written.
    /// GHC's meaning in both directions: applying the constructor OWES
    /// each constraint at the types of the use (a wanted, `Expr::Con`),
    /// and a match on it GIVES each at the types of the match
    /// (`check_pattern`), for the alternative the pattern guards. The
    /// value carries the evidence between the two (the monomorphizer's
    /// captured dictionaries).
    pub context: Vec<(String, Ty)>,
}

/// Provenance of a skolem constant minted for an EXISTENTIAL type variable
/// when its constructor was unpacked in a pattern. Skolems without an entry
/// here are rank-2 sealing skolems (their constraints are the caller's to
/// discharge); existential skolems carry exactly the classes the constructor
/// declared (`givens`) and are used to build precise diagnostics.
#[derive(Debug, Clone)]
pub(super) struct ExSkolemInfo {
    /// The source-level variable name (`a` in `forall a. …`).
    pub var: String,
    /// The constructor whose pattern match introduced the skolem (for an
    /// existential), or a phrase naming the function signature (for a
    /// signature skolem — see `origin`).
    pub con: String,
    /// Class names the declared context guarantees for it (a constructor's
    /// existential context, or a function signature's `=>` context).
    pub givens: Vec<String>,
    /// Where this skolem came from, governing the provenance note wording.
    pub origin: SkolemOrigin,
}

/// Why a skolem constant was minted, for diagnostics.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum SkolemOrigin {
    /// An existential type variable erased when a constructor was packed.
    Existential,
    /// A universally-quantified variable of a function's own signature,
    /// rigid while its body is checked. `fn_name` is the function being
    /// checked.
    Signature { fn_name: String },
    /// A variable of a constructor's own type that a match left in the
    /// image of a refinement: `b` of `P :: E b -> E b -> E (b, b)` matched
    /// at `E a` for a rigid `a` — the match proves `a ~ (b, b)` for SOME
    /// `b`, which is as unknown as an existential's hidden type.
    Refinement,
    /// A variable of a type ascription (`e :: a -> a`), rigid while `e` is
    /// checked against it; the ascribed value is then instantiated afresh
    /// for its use, as GHC quantifies it.
    Ascription,
    /// A variable bound by a higher-rank argument type (`f :: (forall a. …) ->
    /// …`), rigid while the *argument* is checked against it. The argument must
    /// work for every `a`, so any class constraint its body demands of `a` is
    /// unsatisfiable — the value is not polymorphic enough.
    Rank2Arg,
}

/// Typeclass info
#[derive(Debug, Clone)]
pub struct ClassInfo {
    pub name: String,
    pub type_var: String,
    /// Superclass names (e.g., Eq for class Eq a => Ord a)
    pub superclasses: Vec<String>,
    /// Method name -> method type (with type_var as placeholder)
    pub methods: Vec<(String, Ty)>,
    /// Default method implementations (AST clauses, keyed by method name)
    pub default_methods: HashMap<String, Vec<Clause>>,
    /// The class's minimal complete definition — GHC's `MINIMAL` formula
    /// in conjunctive normal form: an instance must define at least one
    /// method of EVERY inner group (`[["+"], ["*"], …, ["negate", "-"]]`
    /// for Num). A builtin class states GHC's pragma by hand in
    /// `register_builtin_class`; a source class gets GHC's rule for a
    /// class without the pragma — every method that has no default is a
    /// group of its own — except the Prelude's own source classes, whose
    /// pragmas live beside the builtin ones (`prelude_source_class_minimal`).
    /// `check_instance` warns at the instance declaration for each group
    /// the instance leaves empty, as GHC's `-Wmissing-methods` does.
    pub minimal: Vec<Vec<String>>,
}

/// Instance info
#[derive(Debug, Clone)]
pub struct InstanceInfo {
    pub class_name: String,
    pub target_type: Ty,
    /// Method name -> mangled function name
    pub method_fns: HashMap<String, String>,
    /// The instance's context, over the same type-variable names as
    /// `target_type`: `instance (Show a, Eq a) => C (T a)` stores
    /// [Show a, Eq a]. `Some(ctx)` is exact — a use of the instance at a
    /// concrete type must satisfy exactly these constraints, an empty
    /// context requiring nothing. A user-written instance stores what it
    /// declared; a derived instance stores GHC's derived context — what
    /// the class at every field type simplifies to through the instances
    /// (`infer_derived_contexts`), so a phantom parameter demands nothing
    /// (T2). `None` (builtin
    /// instances registered without one) falls back to the structural rule:
    /// every type argument needs the class itself.
    pub context: Option<Vec<TyConstraint>>,
    /// The rest of the instance's context: the constraints at a type
    /// VARIABLE APPLIED to arguments, over the head's variables —
    /// `instance Show (f a) => Show (T f a)` stores [(Show, f a)], which
    /// is also what GHC infers for `data T f a = T (f a) deriving Show`.
    /// No instance decides such a constraint until the head's variables
    /// are bound, so it is carried like a `Class variable` one: a use of
    /// the instance at `T Maybe Int` demands `Show (Maybe Int)`
    /// (`instance_context_demands`), and the instance's dictionary form
    /// takes one dictionary per entry, after `context`'s. Empty for every
    /// builtin instance.
    pub applied: Vec<(String, Ty)>,
    /// True for an instance a `deriving` clause produced — the phrase a
    /// diagnostic uses to point the user at the clause (the context no
    /// longer tells a derived instance from a written one).
    pub derived: bool,
}

/// The declared class context of one function, across the variable-naming
/// epochs the pipeline speaks. Each list holds `(class, full constraint
/// argument)` pairs in DECLARATION ORDER — the order is significant, because
/// dictionary passing pairs a call's dictionary arguments with the context
/// positionally.
///
/// Why three spellings of one list: the checker renames type variables twice.
/// `freshen_sig_type_mapped` turns the source signature's `a` into a fresh
/// flexible `a519` (the caller-visible scheme's name), and clause checking may
/// then unify `a519` with some other fresh variable — and it is THAT
/// variable's name the final generalized type carries. A consumer must match
/// constraints against whichever type it holds, so each epoch is recorded
/// when it comes into existence rather than re-derived (the rename maps are
/// long gone by the time the monomorphizer runs).
#[derive(Debug, Clone, Default)]
pub(super) struct FnContext {
    /// Source spelling, as written in the signature: `Show a` is
    /// `("Show", Var a)`, `GEncode (Rep a)` keeps its structure as
    /// `("GEncode", App(Rep, Var a))`. For an instance method this is the
    /// instance's declared context over the pre-freshened instance variables.
    pub declared: Vec<(String, Ty)>,
    /// `declared` over the FRESHENED signature variables — set when the
    /// function is checked (`check_function`), empty before. Call sites map
    /// each constraint through these names to the type it was instantiated
    /// at (`emit_use_constraints`).
    pub at_use: Vec<(String, Ty)>,
    /// `declared` over the FINAL generalized type's variable names — the
    /// spelling the `TFunction` handed to the monomorphizer carries; set at
    /// the end of `check_function`, empty before. Dictionary passing matches
    /// these against that type.
    pub at_dict: Vec<(String, Ty)>,
}

impl FnContext {
    /// The constrained VARIABLE of each `declared` constraint, paired with
    /// its class. A compound argument (`GEncode (Rep a)`) constrains no
    /// single variable and is skipped — exactly the constraints that can
    /// provide a "given" for a signature variable are returned.
    pub fn declared_class_vars(&self) -> impl Iterator<Item = (&str, &str)> {
        self.declared.iter().filter_map(|(cls, arg)| match arg {
            Ty::Var(v) => Some((cls.as_str(), v.name.as_str())),
            _ => None,
        })
    }
}

/// The string spelling of a constraint argument for the monomorphizer's
/// name-keyed views (`TyConstraint.type_var`): a bare variable's name, or an
/// inert placeholder for a compound argument. The placeholder can never equal
/// a type-variable name (it contains punctuation), so name-matching consumers
/// simply never match a compound constraint — those are routed by their
/// structured argument instead (`get_fn_constraint_args`).
pub(super) fn constraint_var_spelling(arg: &Ty) -> String {
    match arg {
        Ty::Var(v) => v.name.clone(),
        _ => format!("<compound: {:?}>", arg),
    }
}

/// The type checker — validates types and produces typed IR
/// A derived instance's deferred work: its context, the superclass
/// requirement (`deriving (Ord)` needs `Eq T`) and the stock derives'
/// field requirement (`deriving (Eq)` on `data P = P A` needs `Eq A`).
/// The context is INFERRED from the two requirements as GHC infers it
/// (`infer_derived_contexts`), and both are then entailed under it as a
/// written instance's superclass is under its declared one (H2010
/// §4.3.2, §11). Done by `check_derived_obligations` once every instance
/// of the module is registered.
pub(super) struct DerivedObligation {
    pub(super) class: String,
    pub(super) target: Ty,
    /// The deriving data type, for the message and the error context.
    pub(super) type_name: String,
    /// The data declaration's position, for file attribution.
    pub(super) decl_idx: Option<usize>,
    /// What the derived methods ask of the field types: empty for a
    /// derive with no field requirement (Enum, an enumeration's Bounded,
    /// Generic, the JSON codecs — which check their fields themselves).
    pub(super) demands: Vec<DerivedDemand>,
    /// The instance's method functions (mangled names): each carries the
    /// instance context as its declared function context.
    pub(super) method_fns: Vec<String>,
}

/// One requirement of a derived instance: the derived class at type `at`,
/// arising from a field of type `field_ty` of constructor `con`. For
/// Show, Eq, Ord and Bounded `at` is the field type itself (`Eq [a]` for a
/// field `[a]`); for Functor it is each type constructor the derived
/// `fmap` maps through (`Functor []` for the same field, `Functor f` for
/// a field `f a`).
pub(super) struct DerivedDemand {
    pub(super) con: String,
    pub(super) field_ty: Ty,
    pub(super) at: Ty,
}

pub struct Checker {
    /// Current recursion depth of expression inference (`infer_expr` /
    /// `check_expr_typed`), bounded by `crate::MAX_NESTING_DEPTH`. The
    /// desugared AST can nest far deeper than the source text (a list
    /// literal becomes a cons chain, one level per element), so the parser's
    /// own depth guard does not bound this walk — it needs its own.
    pub(super) expr_depth: usize,
    /// Where the error currently propagating out of inference is: the
    /// position of the INNERMOST expression or pattern whose check failed.
    /// Every expression and every type-refusing pattern can say where it
    /// begins (the position invariant, `ast::Expr::Spanned`); `blame`
    /// records a position only while none is recorded, and an error
    /// passes the node it arose at first, so the deepest one wins:
    /// `infer_expr` / `check_expr_typed` blame the expression they were
    /// given, `check_pattern` the pattern, and a rule that knows better
    /// which of its parts is at fault — an application its argument, an
    /// `if` or a guard its condition, a `case` the alternative's body —
    /// blames that part before it returns the error. Whoever turns the
    /// error into a diagnostic takes the position (`error_at`), with the
    /// enclosing binding or equation as the fallback for an error no
    /// source node was involved in (an arity mismatch of the equation
    /// itself). Reset per clause in `check_clause`.
    pub(super) error_span: Option<crate::ast::Span>,
    /// Where the declaration being processed stands (`Decl::span`, set by
    /// `set_decl_position`): the position of a diagnostic about the
    /// declaration that names no closer one.
    pub(super) decl_at: Option<crate::ast::Span>,
    /// Where the type being converted or kind-checked begins: the
    /// innermost position marker entered (`Type::Spanned`). A diagnostic
    /// raised while a type of a declaration is read points at that type.
    pub(super) type_at: Option<crate::ast::Span>,
    /// How many alias bodies deep the conversion of a type is
    /// (`ast_type_to_ty`): markers inside an alias's body are not
    /// positions of the type that uses the alias.
    alias_expansions: u32,
    /// `Decl::span` of every declaration, parallel to the declaration
    /// list (filled by `check_module`).
    decl_spans: Vec<Option<crate::ast::Span>>,
    /// The declaration that signs each value name (its `TypeSig`), by
    /// index: where a check that runs after the declaration loops — an
    /// export's or an FFI import's boundary types — reports what it finds
    /// about the signature (`at_signature_of`).
    sig_decls: HashMap<String, usize>,
    /// The bindings whose check is under way, outermost first: the
    /// definition (or the equation of it) at the bottom, then each
    /// `where`/`let` binding entered below it, each as the context line
    /// names it. The context of a diagnostic is the innermost one, with
    /// the definition in parentheses (`context_now`). Empty outside the
    /// check of a definition.
    pub(super) ctx_stack: Vec<String>,
    /// The context of the error about to propagate: what `context_now`
    /// was in the innermost binding the error left (`in_binding`), so that
    /// whoever reports it further out still names that binding. Consumed
    /// with `error_span`.
    pub(super) error_ctx: Option<String>,
    /// The head of the equation being checked: the position of an error
    /// in it that nothing closer locates.
    pub(super) clause_span: Option<crate::ast::Span>,

    /// `note:` lines for the error currently propagating out of expression
    /// inference, recorded where the cause is known (deep in a case branch)
    /// and attached when the clause-level handler pushes the diagnostic
    /// (`push_error_span` / `push_error_ctx` drain it). Reset per clause
    /// with `error_span`, so a note never outlives the error it explains.
    pub(super) error_notes: Vec<String>,
    /// Current recursion depth of `ast_type_to_ty`, bounded by
    /// `crate::MAX_NESTING_DEPTH`. Type-alias and type-family expansion can
    /// deepen a type far beyond its written form (and a self-referential
    /// alias would recurse forever), so the guard counts recursion here, not
    /// source syntax.
    type_depth: usize,
    /// Fuel for type-alias expansion within resolving ONE top-level type,
    /// reset each time `ast_type_to_ty` is entered at depth 0. The depth
    /// guard alone cannot bound alias expansion: a self-doubling tower
    /// (`type Pi a = P{i-1} (P{i-1} a)`) expands to a type whose SIZE is
    /// exponential in the number of levels while its DEPTH stays small (P8
    /// has depth ~256 but ~2^256 nodes), so it would grind for ages —
    /// exponential WORK, not deep recursion. Charged by the size of each
    /// expanded alias body (see `charge_alias_expansion`), mirroring the
    /// type-family reducer's size-charged fuel (`types::ty_size_up_to`), so
    /// an exponential tower exhausts it almost immediately while ordinary
    /// (few-level) alias use is unaffected.
    alias_fuel: u32,
    /// True once the alias-expansion-too-large diagnostic has been pushed for
    /// the current module, so the same error is not reported repeatedly.
    alias_reported: bool,
    env: TypeEnv,
    next_var: u32,
    /// Counter for multiplicity unification variables (`Mult::Var`), a
    /// namespace separate from type-variable ids so minting one never
    /// perturbs type-variable numbering (and therefore diagnostics) in
    /// programs that never mention `%1`.
    next_mult: u32,
    /// Named multiplicity variables of the signature currently being
    /// converted by `ast_type_to_ty`: source name → rigid id, so every `%m`
    /// of one signature is the same `Mult::Rigid`. Reset at each top-level
    /// conversion (`type_depth == 0`).
    sig_mult_vars: HashMap<String, u32>,
    constructors: HashMap<String, ConInfo>,
    pub errors: Vec<Diagnostic>,
    /// Non-fatal diagnostics: the compile still succeeds, and `compile`
    /// surfaces them in `CompileResult::warnings`. Nothing is recorded
    /// while `checking_prelude` — a Prelude-internal warning is the
    /// Prelude author's business, never the user's.
    pub warnings: Vec<Diagnostic>,
    current_fn: Option<String>,
    /// Registered typeclasses
    classes: HashMap<String, ClassInfo>,
    /// Registered instances, keyed by the *structured* head constructor of the
    /// instance's target type (see `InstHead`). One instance per (class, head):
    /// this is the canonical instance identity shared with the monomorphizer.
    instances: HashMap<(String, InstHead), InstanceInfo>,
    /// (class, head) keys of the SOURCE `instance` declarations already
    /// checked, to reject a second declaration for the same head. Instance
    /// dispatch keys on the head constructor alone (`InstHead`), so two
    /// declarations that share a head — a genuine duplicate (`instance Greet
    /// Int` twice) or two argument-specialized heads (`Pretty [Int]`
    /// and `Pretty [Bool]`, both `List`) — would silently mis-dispatch. Caught
    /// at declaration instead, like GHC's duplicate/overlapping-instance error.
    checked_instance_heads: HashSet<(String, InstHead)>,
    /// Record fields: field name -> the type that declares it (a field is
    /// one selector, so it belongs to one type, and may be a component of
    /// several of that type's constructors).
    pub record_fields: HashMap<String, String>,
    /// Each record constructor's OWN field names in declaration order:
    /// `data T = A { x :: Int } | B { y :: Int, x :: Int }` gives A -> [x],
    /// B -> [y, x]; a newtype's record constructor has its one field. THE
    /// table of where a field is: a field's position is a fact about a
    /// (constructor, field) pair — `x` is component 0 of `A` and component
    /// 1 of `B` — and record construction, record patterns, record update
    /// and the selectors all read it here (`records.rs`). A table of one
    /// position per field NAME, which this replaced, was right only for
    /// the constructor it happened to be written for last.
    pub(super) con_record_fields: HashMap<String, Vec<String>>,
    /// The strictness flags of each constructor's components, in
    /// declaration order (`ast::Constructor::strict`) — only for the
    /// constructors that have a strict one. Read where a construction may
    /// leave components out (`fieldless_construction`).
    pub(super) con_strict_fields: HashMap<String, Vec<bool>>,
    /// The constructors of each data type and newtype this module set
    /// declares, in declaration order.
    pub(super) type_cons: HashMap<String, Vec<String>>,
    /// Type names that derive `LuaDict` (validated in `derive_luadict`): their
    /// constructor emits a name-keyed Lua table rather than a positional one.
    luadict_types: HashSet<String>,
    /// The Lua keys of each `LuaDict` RECORD type's fields, in declaration
    /// order (the `as "key"` rename or the field's source name), recorded
    /// where the deriving is validated. A `LuaDict` type without an entry
    /// is a string enum. Read by `boundary_types`.
    luadict_record_keys: HashMap<String, Vec<String>>,
    /// The named types as the FFI boundary reads them (boundary.rs), built
    /// by `boundary_types` once every declaration and deriving is
    /// registered: the table every boundary signature is validated against
    /// and, carried on the module, the one codegen converts by.
    pub(super) boundary: std::rc::Rc<crate::boundary::BoundaryTypes>,
    /// Type names declared with `newtype` (registered by `register_newtype`).
    /// A newtype is transparent — codegen represents the value AS its single
    /// underlying field with no wrapper — so it is FFI-marshallable exactly when
    /// that field is, unlike a `data` type of identical shape (which would only
    /// cross as an internal tagged table). The FFI boundary's type table
    /// (`boundary_types`) needs this to tell the two apart precisely, since a
    /// newtype and a single-constructor-single-field `data` are otherwise
    /// indistinguishable in `constructors`.
    newtype_types: HashSet<String>,
    /// Resolved newtype shape per TYPE name: (registered constructor key,
    /// wrapped AST type). Written by `register_newtype` — including the
    /// shorthand-vs-free-constructor resolution — and read by the newtype
    /// list handed to codegen, the selector generation and deriving.
    newtype_shapes: HashMap<String, (String, Type)>,
    /// User-defined type families: name -> equations (AST form). Reduced
    /// eagerly on CONCRETE arguments during `ast_type_to_ty`.
    type_families: HashMap<String, Vec<TypeFamilyEq>>,
    /// The number of parameters each type family's header declares: how
    /// many arguments an application reduces on, and how many patterns
    /// every equation must have (`check_family_equations`).
    type_family_arity: HashMap<String, usize>,
    /// The same families lowered to `Ty` form for reduction DURING
    /// unification (symbolic reduction over type variables). Built once by
    /// `build_ty_families` after pass 2 registers `type_families`, and handed
    /// to the unifier via `Checker::unify`. Empty for programs with no
    /// families, in which case unification takes its plain syntactic path.
    ty_families: TyFamilies,
    /// While true, `try_reduce_type_family` does not reduce — used to lower a
    /// family's own equations to raw `Ty` form (for `ty_families`) without the
    /// eager AST reduction firing on them.
    tf_lowering: bool,
    /// True once a divergent family has been reported, so the same divergence
    /// is not reported repeatedly.
    tf_reported_divergence: bool,
    /// Type aliases: name -> (params, expanded type)
    type_aliases: HashMap<String, (Vec<String>, Type)>,
    /// Kind table: type constructor name -> kind. Builtins are seeded by
    /// `init_kinds`; everything a module declares (data, newtype, alias,
    /// type family) is inferred by `infer_declared_kinds` (typechecker/kind.rs)
    /// before pass 1 registers anything else.
    kinds: HashMap<String, Kind>,
    /// Names of data types that promote to a REAL kind under DataKinds: the
    /// parameterless, non-GADT, non-existential ones (so their promoted kind is
    /// monomorphic — `Nat`, `Color`, plus the builtin `Bool`). A promoted
    /// constructor of such a type gets a `Kind::Promoted` result kind, and its
    /// field types are promoted to kinds through this same set. Every other
    /// data type keeps the historical `Type -> … -> Type` approximation for its
    /// promoted constructors (promoting them would need kind polymorphism).
    /// Computed at the start of `check_module`; seeded with `Bool`.
    promotable_kinds: HashSet<String>,
    /// Class-variable kind table: class name -> the kind its type variable
    /// was inferred at (Show's `a` is Type, Foldable's `t` is Type -> Type).
    /// The class-side counterpart of `kinds`: builtin classes are seeded in
    /// `init_kinds`, user classes inferred order-independently from their
    /// method signatures and superclasses by `infer_class_kinds` (pass 1b,
    /// before pass 2 registers the classes). Instance heads are checked
    /// against this.
    class_kinds: HashMap<String, Kind>,
    /// The parameters whose kind kind inference DEFAULTED to `Type`:
    /// `(type name, parameter index)` for a data type, newtype, alias or
    /// family parameter that no declaration of the module constrains,
    /// and the classes whose variable is in the same position. A kind
    /// error at such a parameter is one GHC does not report — it makes
    /// the parameter kind-polymorphic — and the diagnostic says so.
    defaulted_kind_params: HashSet<(String, usize)>,
    defaulted_class_kinds: HashSet<String>,
    /// What import resolution diagnosed and renamed (see
    /// `ast::Resolution`): the placeholder spellings of references that
    /// denote nothing in their module's scope, each reported where it is
    /// used, and the source spelling of every canonically renamed
    /// declaration.
    resolution: Resolution,
    /// Index where local declarations start
    local_decl_start: usize,
    /// Number of leading declarations that belong to the implicit Prelude
    /// (indices `0..prelude_decl_count` of the merged module; imports follow,
    /// then local code). Set by `set_prelude_decl_count` before checking.
    /// Errors produced while checking these declarations are tagged
    /// `Diagnostic::baseline`: the Prelude alone always compiles, so such an
    /// error means the user's program interfered with it (e.g. redefined a
    /// Prelude name) and the caller reports THAT instead of the Prelude line.
    prelude_decl_count: usize,
    /// True while the declaration currently being processed is one of the
    /// Prelude's own (decl index < `prelude_decl_count`). Maintained alongside
    /// `checking_local` by every decl-processing pass.
    checking_prelude: bool,
    /// Display file name per declaration of the merged module, parallel to
    /// `module.decls` (see `lib.rs`'s construction: `None` for the Prelude
    /// region, the imported module's resolved path for its region, and
    /// `CompileOptions::source_name` for the user's own region). Empty when
    /// the front-end provided none — every lookup then yields `None` and
    /// diagnostics keep the historical bare `at line:col` rendering.
    decl_files: Vec<Option<String>>,
    /// `decl_files` entry of the declaration currently being processed —
    /// maintained by `set_decl_position` in every decl-processing pass, and
    /// attached to each diagnostic by the push helpers so an error inside an
    /// imported module names the file its span's line numbers index.
    cur_file: Option<String>,
    /// Index into `module.decls` of the declaration currently being
    /// processed (`set_decl_position`), so a check deferred past the
    /// declaration's pass (`derived_obligations`) can stand on it again.
    cur_decl_idx: Option<usize>,
    /// Derived instances awaiting their superclass and field checks — see
    /// `check_derived_obligations`. Filled by `register_derived_instance`
    /// in pass 4a, drained in pass 4b once every written instance is
    /// preregistered, because a derived instance may lean on an instance
    /// declared anywhere in the module.
    derived_obligations: Vec<DerivedObligation>,
    /// The definitions the checker checks under a name of its own, and
    /// what each is in the program's words (`DefOrigin`): the context line
    /// of a diagnostic inside one says that (`def_context`), never the
    /// generated name. Handed on to the monomorphizer, whose diagnostics
    /// are reported per enclosing definition too.
    pub def_origins: HashMap<String, DefOrigin>,
    /// Where the instance stands that each default-method copy was made
    /// for (`DefOrigin::DefaultMethod`): position and file. The copy's
    /// equations are the class's — text of another declaration, possibly
    /// of another file or of the Prelude — so what a later pass reports
    /// about the copy is reported at the instance, which is where the
    /// program can act on it.
    pub default_sites: HashMap<String, (Option<Span>, Option<String>)>,
    /// Generated definition name -> the source name it stands for, for
    /// the names whose generated part is a printed type (the method of an
    /// instance: `k·Maybe a` is `k`), which no reading of the name alone
    /// can delimit. `types::DisplayNames` respells by this table; lib.rs
    /// attaches it to every diagnostic.
    pub generated_names: HashMap<String, String>,
    /// File of each successfully checked top-level function, by name — the
    /// monomorphizer's diagnostics (reported per enclosing function, after
    /// the checker is done) are attributed through this in lib.rs.
    pub fn_files: HashMap<String, String>,
    /// Classes defined in the local module (for orphan detection)
    local_classes: HashSet<String>,
    /// Types defined in the local module (for orphan detection)
    local_types: HashSet<String>,
    /// Whether orphan instance checking is active
    orphan_check_enabled: bool,
    /// The declared class context of each constrained function (its `=>`
    /// constraints), tracked across the naming epochs the pipeline speaks.
    /// One entry holds the constraint list ONCE, as structured `Ty` arguments
    /// — a compound constraint like `GEncode (Rep a)` keeps its shape — with
    /// a field per spelling. See [`FnContext`].
    fn_contexts: HashMap<String, FnContext>,
    /// The GIVENS at compound types of the definition being checked: the
    /// constraints of its declared context whose argument is not a bare
    /// variable (`Size (Pair a b)`, `Show [a]`, `Show (F a)`, `Show (f
    /// a)`), in type-family normal form. A signature's context is a set
    /// of givens, and GHC's solver looks a wanted up among the givens
    /// BEFORE it tries any instance: `total :: Size (Pair a b) => …` owes
    /// its body `Size (Pair a b)` and nothing else — not the `Size a` and
    /// `Size b` the instance for `Pair` would reduce it to, which the
    /// signature never promised. `entail_step` is the one place that
    /// reads this, so every consumer of the entailment rules (solved?,
    /// residual variables, stuck leaves, defaulting) sees the same
    /// givens. Spelled as the wanteds are at the time: over the signature
    /// skolems while the clauses are checked, over the demoted flexible
    /// variables when the wanteds are discharged (`check_function` sets
    /// both). The givens at a bare variable travel separately (the
    /// skolem's `ExSkolemInfo::givens`, `declared_cvars`).
    ctx_givens: Vec<(String, Ty)>,
    /// The type variables an enclosing signature brings into scope with a
    /// WRITTEN `forall` (GHC's ScopedTypeVariables), as (source name, the
    /// type the variable is while the definition's body is checked — its
    /// rigid skolem): a local signature that names one means the
    /// enclosing variable (`read_local_sig`). Set for the function being
    /// checked.
    scoped_tyvars: Vec<(String, Ty)>,
    /// For the default method about to be checked at an instance: the
    /// class variable's name and the instance's type, which the variable
    /// stands for in that body. Taken by `check_function`.
    class_scoped: Option<(String, Ty)>,
    /// Set while a function is checked, once one of its local bindings
    /// has been given a scheme with a class context: the function's typed
    /// clauses then go through `specialize_locals`.
    local_schemes: bool,
    /// The uses of local bindings, as far as `settle_local_generality`
    /// asks: (a variable its scheme quantifies without a constraint, the
    /// type the use instantiated it at, whether the use stands in the
    /// binding's own group). For the function being checked.
    local_insts: Vec<(TyVar, Ty, bool)>,
    /// Every variable a local scheme of the function being checked
    /// quantifies, with the number of the group its binding belongs to,
    /// and those among them that carry no class constraint and no
    /// signature.
    local_quantified: HashMap<TyVar, u32>,
    local_unconstrained: HashSet<TyVar>,
    /// The local declaration groups whose bindings are being checked
    /// (`open_local_group` to `end_local_group`), by number, and for each
    /// group of the function the groups that were open where it stands:
    /// the groups it is nested in.
    open_groups: Vec<u32>,
    group_parents: HashMap<u32, Vec<u32>>,
    next_group: u32,
    /// `ctx_givens` as the program wrote them (`Size (Pair a b)`), with
    /// the class of each: what a diagnostic about a constraint those
    /// givens do not provide names as "the context" (`given_context_note`).
    ctx_givens_shown: Vec<(String, String)>,
    /// Class constraints carried by a class method, keyed by method name
    /// (e.g. "show" -> [Show a]). Instantiating the method emits a wanted
    /// constraint on the freshened type so it can be discharged.
    method_constraints: HashMap<String, Vec<TyConstraint>>,
    /// The structured argument of each `method_constraints` entry of a
    /// source class's method, parallel to it by position, over the
    /// variable names of the method's signature (the pairing
    /// `fn_contexts` keeps for a function's context). A method's own
    /// context may constrain any type GHC2021 allows — one of the
    /// method's variables (`Show b`), the class variable (`Eq a`:
    /// ConstrainedClassMethods), a compound type (`Show (f b)`, `Show
    /// [a]`: FlexibleContexts) — and only the first has a variable name
    /// to be keyed by. Read through `method_context_args`, which gives
    /// a builtin method's hand-registered constraints the same form.
    method_constraint_args: HashMap<String, Vec<(String, Ty)>>,
    /// Wanted class constraints collected while checking the current function:
    /// (class name, the instantiated type the constraint applies to, the
    /// statement the constraint arose in). Discharged at the function
    /// boundary once unification has resolved the type; a failure is
    /// reported where the constraint arose (`arising_at`) when that is
    /// known, so a "No instance" names the operator, literal or function
    /// it is about — GHC's "arising from a use of '+'" position — rather
    /// than the clause head (reviews N14, F13).
    wanted: Vec<Wanted>,
    /// The class constraints the enclosing pattern matches GIVE where
    /// inference stands — the contexts of the constructors matched by the
    /// enclosing clause's patterns and case alternatives, at the types of
    /// each match (`ConInfo::context`) — beside the equalities they prove
    /// (`eq_givens`). A constraint raised here is solved under both,
    /// whenever its type is finally known (`Wanted::givens`).
    pub(super) class_givens: Vec<ClassGiven>,
    /// `eq_givens` and `class_givens` as the wanteds raised here carry
    /// them: one shared snapshot per region, `None` where no match gives
    /// anything (`enter_region`).
    pub(super) region: Option<std::rc::Rc<Givens>>,
    /// The class givens of the constructor patterns checked so far that no
    /// region has taken yet: `check_pattern` appends, and the owner of the
    /// alternative the pattern guards takes its own (`enter_region`).
    pub(super) pat_givens: Vec<ClassGiven>,
    /// The givens of the one wanted that is being judged
    /// (`discharge_wanted_constraints`), at their final types: what
    /// `entail_step` solves a constraint by before it looks at an
    /// instance, at a bare variable as at any other type.
    local_givens: Vec<(String, Ty)>,
    /// Has a pattern of the function being checked refined a rigid
    /// variable (`unify_refining` returned an equality)? Only then is
    /// there anything for `TClause::read_through_match_eqs` to read.
    refined_in_fn: bool,
    /// `local_givens` for a diagnostic: (class, the given as text, where
    /// it is from).
    local_givens_shown: Vec<(String, String, String)>,
    /// Wanted type EQUALITIES collected while checking the current
    /// function: the ones unification could not decide where it met them,
    /// because a side is a type-family application that does not reduce
    /// yet (`types::unify_deferring`). The second kind of wanted beside
    /// `wanted`, and kept the same way — raised where it arises, rolled
    /// back with a failed expression (`pending_mark`), judged at the
    /// function boundary (`discharge_wanted_equalities`) — with one
    /// difference: an equality can BIND variables once it is decided, so
    /// it is looked at again after every unification that solves a
    /// variable it mentions (`settle_equalities`), not only at the end.
    /// Behind an `Rc` because every expression takes a snapshot to roll
    /// back to, and the list is empty or unchanged at almost all of them.
    pub(super) wanted_eqs: std::rc::Rc<Vec<WantedEq>>,
    /// The GADT givens in force where inference stands: the refinements
    /// of the enclosing clause's patterns and case alternatives, one map
    /// (`extend_givens`). An equality deferred here holds under them.
    pub(super) eq_givens: SkolemMap,
    /// Where an equality deferred by the unification under way is
    /// reported, when the caller knows better than `arising_at` (an
    /// application names its argument). See `unify_at`.
    pub(super) eq_site: Option<Span>,
    /// Where the innermost expression being inferred or checked begins
    /// (`Expr::start`; unlike `arising_at`, an unmarked compound counts —
    /// it begins where its first part does). An equality deferred while
    /// that expression is unified against its context is reported there
    /// when no caller named a closer place.
    pub(super) expr_at: Option<Span>,
    /// The position of the innermost marked expression or pattern being
    /// checked (`Expr::Spanned`, `Pattern::Spanned`) — what a wanted
    /// pushed now arises from: the variable or operator being
    /// instantiated, the literal, the `-` of a negation, a literal
    /// pattern. None outside any (a signature's constraint).
    arising_at: Option<Span>,
    /// The scrutinee types of the alternative-less cases (`case v of {}`)
    /// read so far in the current top-level binding whose type inference
    /// had not fixed where the case stood, with the statement each arose
    /// in. `check_function` judges them once the binding is solved, like
    /// the `wanted` constraints.
    empty_cases: Vec<(Ty, Option<Span>)>,
    /// The types integer literal patterns were checked at while checking
    /// the current function — the `Eq` wanteds those patterns pushed, so a
    /// missing `Eq` in the signature's context can say it is the pattern's
    /// comparison that wants it. Kept in step with `wanted` (cleared and
    /// rolled back alongside it).
    lit_pat_eq_wanted: Vec<Ty>,
    /// While the methods of one instance are checked: the freshened name
    /// each type variable of the instance head goes by in the method
    /// types (`check_instance` renames them apart from the class's), back
    /// to the name the instance declaration wrote — for a diagnostic that
    /// shows a type over them.
    instance_var_spelling: HashMap<String, String>,
    /// Types assigned to value-level binders (parameters, lambda/case/do binders,
    /// let/where bindings) seen while checking the current function. Their type
    /// variables count as *determined by the program*: a leftover class
    /// constraint over such a variable is not ambiguous even when the variable
    /// does not appear in the function's own type (it is fixed by how the binder
    /// is used). Collected here because the architecture does not otherwise scope
    /// local constraints. Cleared per function alongside `wanted`.
    binder_types: Vec<Ty>,
    /// Types that will have a FromJSON instance by the end of the module —
    /// every `deriving (FromJSON)` and every explicit `instance FromJSON T`,
    /// collected before deriving runs. Lets a derived decoder reference the
    /// decoder of a type declared later in the module (mutual recursion), whose
    /// instance is not registered yet when the earlier derive is generated.
    fromjson_types: HashSet<String>,
    /// Same prescan for ToJSON: types that will have a ToJSON instance by the
    /// end of the module, so a derived encoder can reference the encoder of a
    /// type declared later (mutual recursion).
    tojson_types: HashSet<String>,
    /// True while the declaration currently being processed is local (its decl
    /// index is >= `local_decl_start`). Set by every decl-processing pass;
    /// the orphan-instance check applies to local declarations only.
    checking_local: bool,
    /// Skolems minted for existential type variables while checking the
    /// current function, as (name, id). `check_pattern` appends; the escape
    /// checks in `check_clause` and `Expr::Case` snapshot the length around a
    /// pattern to know which skolems that pattern introduced. Cleared per
    /// function alongside `wanted`.
    pattern_skolems: Vec<(String, u32)>,
    /// Provenance and declared givens for every existential skolem ever
    /// minted, keyed by skolem id (ids come from `next_var`, so they are
    /// unique program-wide). Consulted by `has_instance` (a wanted on an
    /// existential skolem is satisfied only by the constructor's declared
    /// constraints) and by diagnostic enrichment.
    existential_skolems: HashMap<u32, ExSkolemInfo>,
    /// Record fields whose type mentions their constructor's existential
    /// variables, mapped to the constructor name. Such a field has no usable
    /// selector (the selector's result type would BE the hidden type, walking
    /// it straight out of any match scope) and cannot be record-updated (the
    /// new value's type cannot be checked against a type that was erased).
    /// Registered instead of a selector so both uses get a real explanation
    /// rather than "unbound variable". Same restriction as GHC.
    existential_fields: HashMap<String, String>,
    /// See `claimed_names`.
    claimed: HashSet<String>,
    /// The default method bodies of the builtin classes as registered
    /// (class, method, source), until `install_builtin_defaults` parses
    /// them: their binders are respelled like every program's
    /// (`modules::group_baseline`), which needs `claimed`, and that is
    /// complete only once every builtin instance is registered.
    pub(super) pending_builtin_defaults: Vec<(String, String, String)>,
}

/// The constructors of the builtin `Bool`. They have no entry in the
/// constructor table: import resolution turns every reference to them into
/// a Boolean literal (`modules::Rename`), which is how the checker and
/// everything after it see them.
const BOOL_CONSTRUCTORS: [&str; 2] = ["True", "False"];

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}

/// A wanted class constraint (`Checker::wanted`): `class ty`, raised where
/// a class method, a literal or a constrained function or constructor is
/// used, and judged at the function boundary, once unification has
/// resolved the type.
#[derive(Debug, Clone)]
pub(super) struct Wanted {
    pub(super) class: String,
    /// The type the constraint is at, as instantiated where it arose.
    pub(super) ty: Ty,
    /// The expression it arose at, when one is known (`arising_at`).
    pub(super) span: Option<Span>,
    /// What the pattern matches around it give (`Checker::region`): the
    /// wanted stands inside those matches, so it is solved under their
    /// equalities and against their class givens, however late its type
    /// is determined — a variable solved to a rigid index after the
    /// alternative is left still reads as the type the match proved it to
    /// be. Exactly what a `WantedEq` carries, for the same reason.
    pub(super) givens: Option<std::rc::Rc<Givens>>,
}

/// One class constraint a pattern match gives: `class ty`, from the
/// context of constructor `con`.
#[derive(Debug, Clone)]
pub(super) struct ClassGiven {
    pub(super) class: String,
    pub(super) ty: Ty,
    pub(super) con: String,
}

/// What the pattern matches enclosing a point of the program give there:
/// GHC's givens of an implication. `eqs` is the type equalities (each
/// refined rigid variable with its image, `Checker::eq_givens`), `classes`
/// the class constraints of the matched constructors' contexts.
#[derive(Debug, Clone, Default)]
pub(super) struct Givens {
    pub(super) eqs: SkolemMap,
    pub(super) classes: Vec<ClassGiven>,
}

/// A wanted type equality that waits (`Checker::wanted_eqs`): `lhs ~ rhs`,
/// one side a type-family application that did not reduce where the two
/// were unified.
#[derive(Debug, Clone)]
pub(super) struct WantedEq {
    /// The two types as far as they are solved: every substitution a later
    /// unification returned has been applied (`settle_equalities`).
    pub(super) lhs: Ty,
    pub(super) rhs: Ty,
    /// The expression the equality arose at, and the binding it stands in.
    pub(super) span: Option<Span>,
    pub(super) ctx: Option<String>,
    /// The GADT givens in force where it arose (`Checker::eq_givens`): a
    /// variable of the equality that is solved to a rigid index LATER is
    /// still read as the type the enclosing match proved it to be — the
    /// wanted stands inside that match, whenever it is decided.
    pub(super) givens: SkolemMap,
    /// Set once the equality has turned out FALSE (the application reduced
    /// to a different type): the mismatch it failed with. It is reported
    /// at the function boundary, where the equality arose — the
    /// unification that solved the last variable is not what is wrong.
    pub(super) failed: Option<DiagnosticKind>,
}

/// What a definition with a generated name is, as its author wrote it.
#[derive(Debug, Clone)]
pub enum DefOrigin {
    /// A method an instance defines: `k` of `instance K (Maybe a)`.
    InstanceMethod { method: String, instance: String },
    /// A class's default method, checked at an instance that does not
    /// define the method itself.
    DefaultMethod { method: String, class: String, instance: String },
    /// A top-level pattern binding (`(a, b) = e`), which the parser binds
    /// under a name of its own; the position is the binding's.
    PatternBinding(Span),
}

/// The context line of a diagnostic inside the definition `name`: the
/// definition under the name the program gave it, or — for a definition
/// with a generated name — what it is. One function for the checker and
/// the monomorphizer.
pub fn def_context(origins: &HashMap<String, DefOrigin>, name: &str) -> String {
    match origins.get(name) {
        Some(DefOrigin::InstanceMethod { method, instance }) =>
            format!("the instance method '{method}' of '{instance}'"),
        Some(DefOrigin::DefaultMethod { method, class, instance }) =>
            format!("the default method '{method}' of class '{class}', at the instance '{instance}'"),
        Some(DefOrigin::PatternBinding(at)) =>
            format!("the pattern binding at {}:{}", at.line, at.col),
        None => format!("definition of '{}'", name),
    }
}

/// The definition `name` as a message names it: quoted, or described.
pub fn def_named(origins: &HashMap<String, DefOrigin>, name: &str) -> String {
    match origins.get(name) {
        Some(DefOrigin::PatternBinding(at)) =>
            format!("the pattern binding at {}:{}", at.line, at.col),
        _ => format!("'{}'", name),
    }
}

impl Checker {
    pub fn new() -> Self {
        let mut checker = Checker {
            expr_depth: 0,
            error_span: None,
            decl_at: None,
            type_at: None,
            alias_expansions: 0,
            decl_spans: Vec::new(),
            sig_decls: HashMap::new(),
            ctx_stack: Vec::new(),
            error_ctx: None,
            clause_span: None,
            error_notes: Vec::new(),
            type_depth: 0,
            alias_fuel: 0,
            alias_reported: false,
            env: TypeEnv::new(),
            next_var: 0,
            next_mult: 0,
            sig_mult_vars: HashMap::new(),
            constructors: HashMap::new(),
            errors: Vec::new(),
            warnings: Vec::new(),
            current_fn: None,
            classes: HashMap::new(),
            instances: HashMap::new(),
            checked_instance_heads: HashSet::new(),
            record_fields: HashMap::new(),
            con_record_fields: HashMap::new(),
            con_strict_fields: HashMap::new(),
            type_cons: HashMap::new(),
            luadict_types: HashSet::new(),
            luadict_record_keys: HashMap::new(),
            boundary: Default::default(),
            newtype_types: HashSet::new(),
            newtype_shapes: HashMap::new(),
            type_families: HashMap::new(),
            type_family_arity: HashMap::new(),
            ty_families: TyFamilies::new(),
            tf_lowering: false,
            tf_reported_divergence: false,
            type_aliases: HashMap::new(),
            kinds: HashMap::new(),
            promotable_kinds: HashSet::from(["Bool".to_string()]),
            class_kinds: HashMap::new(),
            defaulted_kind_params: HashSet::new(),
            defaulted_class_kinds: HashSet::new(),
            resolution: Resolution::default(),
            local_decl_start: 0,
            prelude_decl_count: 0,
            checking_prelude: false,
            decl_files: Vec::new(),
            cur_file: None,
            cur_decl_idx: None,
            derived_obligations: Vec::new(),
            def_origins: HashMap::new(),
            default_sites: HashMap::new(),
            generated_names: HashMap::new(),
            fn_files: HashMap::new(),
            local_classes: HashSet::new(),
            local_types: HashSet::new(),
            orphan_check_enabled: false,
            fn_contexts: HashMap::new(),
            ctx_givens: Vec::new(),
            scoped_tyvars: Vec::new(),
            class_scoped: None,
            local_schemes: false,
            local_insts: Vec::new(),
            local_quantified: HashMap::new(),
            local_unconstrained: HashSet::new(),
            open_groups: Vec::new(),
            group_parents: HashMap::new(),
            next_group: 0,
            ctx_givens_shown: Vec::new(),
            method_constraints: HashMap::new(),
            method_constraint_args: HashMap::new(),
            wanted: Vec::new(),
            class_givens: Vec::new(),
            region: None,
            pat_givens: Vec::new(),
            local_givens: Vec::new(),
            refined_in_fn: false,
            local_givens_shown: Vec::new(),
            wanted_eqs: std::rc::Rc::new(Vec::new()),
            eq_givens: SkolemMap::new(),
            eq_site: None,
            expr_at: None,
            arising_at: None,
            lit_pat_eq_wanted: Vec::new(),
            instance_var_spelling: HashMap::new(),
            empty_cases: Vec::new(),
            binder_types: Vec::new(),
            fromjson_types: HashSet::new(),
            tojson_types: HashSet::new(),
            checking_local: false,
            pattern_skolems: Vec::new(),
            existential_skolems: HashMap::new(),
            existential_fields: HashMap::new(),
            claimed: HashSet::new(),
            pending_builtin_defaults: Vec::new(),
        };
        checker.init_prelude();
        let builtin_impls: Vec<String> = checker.instances.values()
            .flat_map(|inst| inst.method_fns.values().cloned())
            .collect();
        checker.claimed = crate::codegen::runtime_spellings()
            .map(str::to_string)
            .chain(builtin_impls)
            .collect();
        checker.install_builtin_defaults();
        checker.init_kinds();
        checker
    }

    /// The spellings the compiler has claimed for entities of its own, as
    /// far as they are known before a program is read: the names of the
    /// runtime library (`codegen::runtime_spellings`: `map`, `not`,
    /// `hmInsert`, `show_Int`, …) and the implementation of every method
    /// of every builtin instance (`eq_Int`, `fmap_Maybe`, `+`) — the names
    /// instance resolution and monomorphization write into a function
    /// body in place of a method. Later stages recognize these entities
    /// by spelling, so import resolution lets no declaration and no
    /// binder of a program keep one (`modules::PreludeScope::claimed`).
    /// Only meaningful on a fresh checker.
    pub fn claimed_names(&self) -> &HashSet<String> {
        &self.claimed
    }

    fn fresh_var(&mut self, prefix: &str) -> Ty {
        let id = self.next_var;
        self.next_var += 1;
        Ty::Var(TyVar::numbered(prefix, id))
    }

    fn fresh_tyvar(&mut self, prefix: &str) -> TyVar {
        let id = self.next_var;
        self.next_var += 1;
        TyVar::numbered(prefix, id)
    }

    /// A fresh multiplicity variable, for arrows the inference engine invents
    /// (the expected arrow at an application, a lambda's own arrows). It
    /// unifies with whichever multiplicity the program provides; left
    /// unconstrained it behaves as `Many` everywhere.
    fn fresh_mult(&mut self) -> Mult {
        let id = self.next_mult;
        self.next_mult += 1;
        Mult::Var(id)
    }

    /// Instantiate a scheme, also returning the var→fresh-type map so callers
    /// can relate a class constraint's bound variable to its fresh type.
    /// Quantified multiplicity variables (`Scheme::mult_vars`) are freshened
    /// too: each use of a multiplicity-polymorphic function gets its own
    /// flexible `Mult::Var` per quantified `%m`, which then unifies with
    /// whatever the call site provides — `One` from a `%1` context, `Many`
    /// from an unrestricted one.
    fn instantiate_with_map(&mut self, scheme: &Scheme) -> (Ty, HashMap<TyVar, Ty>) {
        let mut map = HashMap::new();
        for v in &scheme.vars {
            if let Ty::Var(fresh) = self.fresh_var("_i") {
                map.insert(v.clone(), Ty::Var(fresh));
            }
        }
        let mut mults = HashMap::new();
        for id in &scheme.mult_vars {
            mults.insert(*id, self.fresh_mult());
        }
        let mut ty = scheme.ty.apply_subst(&Subst::from_parts(map.clone(), mults));
        // A scheme whose type is itself quantified (`k :: forall s. Int ->
        // LuaIO s Int` read without freshening, a foreign declaration's
        // `forall s.`) is a sigma type, and an occurrence instantiates it:
        // each leading binder becomes a fresh flexible variable, exactly
        // like the scheme's own. The unifier never strips a quantifier
        // (types.rs), so this is the only way a leading `forall` on a
        // variable's type is ever used.
        while let Ty::Forall(v, inner) = ty {
            let fresh = self.fresh_var("_i");
            ty = inner.apply_subst(&Subst::singleton(v, fresh));
        }
        (ty, map)
    }


    fn generalize(&self, env: &TypeEnv, ty: &Ty) -> Scheme {
        // Environment membership is answered by the environment's aggregate
        // free-variable multisets (O(1) per variable) rather than by
        // re-walking every scheme in scope, which made long do-blocks
        // quadratic to typecheck.
        let vars: Vec<TyVar> = ty.free_vars().into_iter()
            .filter(|v| !env.is_free_var(v))
            .collect();
        // Multiplicity polymorphism: quantify the RIGID multiplicity
        // variables (a signature's `%m`), except those an enclosing binder's
        // type still mentions — a local alias of a `%m`-typed value must keep
        // sharing the enclosing signature's variable, or a use of the alias
        // could re-instantiate it and claim a multiplicity the value does not
        // have. Flexible `Mult::Var`s are deliberately NOT quantified (see
        // `Scheme::mult_vars`).
        let mut ty_mults = Vec::new();
        ty.collect_rigid_mults(&mut ty_mults);
        let mult_vars: Vec<u32> = ty_mults.into_iter()
            .filter(|id| !env.has_free_rigid_mult(*id))
            .collect();
        Scheme::poly(vars, mult_vars, ty.clone())
    }

    /// Depth-guard wrapper around `ast_type_to_ty_inner`: past the limit it
    /// reports a clean "type nested too deeply" diagnostic (once) and returns
    /// a placeholder instead of recursing further — the errors list is
    /// non-empty, so compilation stops after this pass. Checked BEFORE
    /// descending, so the walk itself can never overflow the native stack.
    fn ast_type_to_ty(&mut self, ast_ty: &Type) -> Ty {
        // Position markers come off here, at no cost in nesting depth, as
        // an expression's do in `infer_expr`: what is reported while the
        // marked type is converted is reported at the marker (`type_at`).
        // A marker inside the body of an alias being expanded points into
        // the alias's declaration, which is not where the mistake is —
        // and may be another file: such a marker is not followed.
        if let Type::Spanned(span, inner) = ast_ty {
            if self.alias_expansions > 0 {
                return self.ast_type_to_ty(inner);
            }
            let outer = self.type_at.replace(*span);
            let ty = self.ast_type_to_ty(inner);
            self.type_at = outer;
            return ty;
        }
        // Fresh alias-expansion fuel per top-level type resolution, so a big
        // program with many small types never accumulates a false trip, while
        // any single type that expands exponentially exhausts it (see
        // `charge_alias_expansion` / `ALIAS_EXPAND_FUEL`).
        if self.type_depth == 0 {
            self.alias_fuel = ALIAS_EXPAND_FUEL;
            // Named multiplicity variables are scoped to one signature: each
            // top-level type conversion starts a fresh name→id map, so `%m`
            // in two different signatures is two different variables.
            self.sig_mult_vars.clear();
        }
        if self.type_depth >= crate::MAX_NESTING_DEPTH {
            let already_reported = self.errors.iter().any(|e| {
                matches!(&e.kind, DiagnosticKind::Other(m) if m.starts_with("type nested too deeply"))
            });
            if !already_reported {
                let mut diag = Diagnostic::new(DiagnosticKind::Other(format!(
                    "type nested too deeply (limit {})",
                    crate::MAX_NESTING_DEPTH
                )));
                diag.notes.push(
                    "the compiler resolves types (including type-alias and \
                     type-family expansion) with bounded recursion so it can \
                     report this error instead of crashing; a self-referential \
                     alias like `type A = [A]` also ends up here, because its \
                     expansion never terminates"
                        .to_string(),
                );
                diag.span = self.type_at.or(self.decl_at);
                diag.file = self.cur_file.clone();
                diag.baseline = self.checking_prelude;
                self.errors.push(diag);
            }
            return Ty::Unit;
        }
        self.type_depth += 1;
        let ty = self.ast_type_to_ty_inner(ast_ty);
        self.type_depth -= 1;
        ty
    }

    /// Charge alias-expansion fuel by the size of a freshly expanded alias
    /// body, BEFORE recursing into it. Returns `true` while fuel remains and
    /// `false` once it is exhausted — in which case a clean "type alias
    /// expansion did not terminate" diagnostic is pushed (once) and the caller
    /// must stop expanding (return a placeholder) rather than build the rest of
    /// the exponentially large type. Charging by size (mirroring the
    /// type-family reducer, which charges `ty_size_up_to` per reduced type)
    /// means a self-doubling tower — which produces exponentially many, and
    /// exponentially larger, expansions — drains the budget almost at once.
    fn charge_alias_expansion(&mut self, expanded: &Type) -> bool {
        let cost = ast_type_size_up_to(expanded, self.alias_fuel);
        if cost >= self.alias_fuel {
            self.alias_fuel = 0;
            if !self.alias_reported {
                self.alias_reported = true;
                let ctx = match &self.current_fn {
                    Some(name) => format!("the type signature of '{}'", name),
                    None => "a type signature".to_string(),
                };
                let mut diag = Diagnostic::new(DiagnosticKind::Other(
                    "type alias expansion did not terminate: expanding the type \
                     aliases in this signature produced a type too large to \
                     represent (it exceeded the alias-expansion size limit), so \
                     the aliases appear to grow without bound"
                        .to_string(),
                ));
                diag.context = Some(ctx);
                diag.notes.push(
                    "a self-referential alias (`type A = [A]`) or a doubling \
                     tower (`type Pi a = P(i-1) (P(i-1) a)`, where each level \
                     doubles the expanded size) has no finite normal form; \
                     mata-ll bounds alias expansion by the size of the result \
                     so it reports this instead of looping"
                        .to_string(),
                );
                diag.span = self.type_at.or(self.decl_at);
                diag.file = self.cur_file.clone();
                diag.baseline = self.checking_prelude;
                self.errors.push(diag);
            }
            return false;
        }
        self.alias_fuel -= cost;
        true
    }

    fn ast_type_to_ty_inner(&mut self, ast_ty: &Type) -> Ty {
        match ast_ty {
            Type::Spanned(..) => unreachable!("`ast_type_to_ty` takes the position markers off"),
            Type::Con(name) => {
                // Check for type alias expansion
                if let Some((params, alias_ty)) = self.type_aliases.get(name).cloned()
                    && params.is_empty() {
                        // Charge by the size of the alias body before expanding
                        // — a nullary self-referential alias (`type A = [A]`)
                        // grows without bound and must be reported, not looped.
                        if !self.charge_alias_expansion(&alias_ty) {
                            return Ty::Unit;
                        }
                        self.alias_expansions += 1;
                        let expanded = self.ast_type_to_ty(&alias_ty);
                        self.alias_expansions -= 1;
                        return expanded;
                    }
                    // Parameterized alias used without args — treat as constructor
                Ty::Con(name.clone())
            }
            Type::Var(name) => Ty::Var(TyVar { name: name.clone(), id: u32::MAX }),
            Type::Arrow(a, b, m) => {
                // Multiplicity annotations: `%1`/`%Many` are the constants; a
                // named variable (`a %m -> b`) resolves to ONE rigid
                // multiplicity variable per distinct name within the type
                // currently being converted (`sig_mult_vars`, reset at each
                // top-level entry) — the multiplicity counterpart of a
                // signature type variable.
                let mult = match m {
                    MultAnn::One => Mult::One,
                    MultAnn::Many => Mult::Many,
                    MultAnn::Var(name) => {
                        if let Some(id) = self.sig_mult_vars.get(name) {
                            Mult::Rigid(*id)
                        } else {
                            let Mult::Var(id) = self.fresh_mult() else { unreachable!() };
                            self.sig_mult_vars.insert(name.clone(), id);
                            Mult::Rigid(id)
                        }
                    }
                };
                Ty::arrow_m(self.ast_type_to_ty(a), self.ast_type_to_ty(b), mult)
            }
            Type::App(f, a) => {
                // Check for type family reduction: FamilyName arg1 arg2 ...
                if let Some(result) = self.try_reduce_type_family(ast_ty) {
                    return result;
                }
                // Check for type alias expansion: AliasName arg1 arg2 ...
                if let Some(result) = self.try_expand_type_alias(ast_ty) {
                    return result;
                }
                Ty::app(self.ast_type_to_ty(f), self.ast_type_to_ty(a))
            }
            Type::List(a) => Ty::list(self.ast_type_to_ty(a)),
            Type::IO(a) => Ty::io(self.ast_type_to_ty(a)),
            Type::ScopedLuaIO { scope_var, inner } => {
                let sv = TyVar { name: scope_var.clone(), id: u32::MAX };
                Ty::lua_io(sv, self.ast_type_to_ty(inner))
            }
            Type::Forall { var, inner } => {
                let tv = TyVar { name: var.clone(), id: u32::MAX };
                Ty::Forall(tv, Box::new(self.ast_type_to_ty(inner)))
            }
            Type::Unit => Ty::Unit,
            Type::Paren(inner) => self.ast_type_to_ty(inner),
            Type::Constrained { ty, .. } => self.ast_type_to_ty(ty),
            // LuaPure "name" T  reduces to  T
            Type::LuaPure { result, .. } => self.ast_type_to_ty(result),
            // LuaIO "name" T  reduces to  IO T
            Type::LuaIO { result, .. } => Ty::io(self.ast_type_to_ty(result)),
            // LuaIterator "name" [E]  reduces to  [E]: the type argument names
            // the RESULT of collecting the iterator, always an explicit list,
            // and each step yields one `E` (decoded at the call site, see
            // codegen `__mll_iter:`). The parser has already checked the list
            // shape, so reduce it as-is.
            Type::LuaIterator { result, .. } => self.ast_type_to_ty(result),
            Type::Tuple(elems) => Ty::Tuple(elems.iter().map(|t| self.ast_type_to_ty(t)).collect()),
            // LuaTry "name" (Either String T)  reduces to  IO (Either String T)
            // (the parser has already checked the `Either String a` shape).
            Type::LuaTry { result, .. } => Ty::io(self.ast_type_to_ty(result)),
            // LuaCatch "name" (Either String T)  reduces to  Either String T
            // (the parser has already checked the `Either String a` shape).
            Type::LuaCatch { result, .. } => self.ast_type_to_ty(result),
            // LuaIOCatch "name" (Either String T)  reduces to  IO (Either String T)
            Type::LuaIOCatch { result, .. } => Ty::io(self.ast_type_to_ty(result)),
            Type::Promoted(name) => Ty::Promoted(name.clone()),
            Type::OpChain { .. } => unreachable!("{}", crate::fixity::UNGROUPED),
        }
    }

    /// Record a type family's equations and its arity: the header's
    /// parameter count, or — for a header without parameters — the pattern
    /// count of its first equation.
    fn register_type_family(&mut self, name: &str, params: &[String], equations: &[TypeFamilyEq]) {
        let arity = if params.is_empty() {
            equations.first().map(|eq| eq.args.len()).unwrap_or(0)
        } else {
            params.len()
        };
        self.type_family_arity.insert(name.to_string(), arity);
        self.type_families.insert(name.to_string(), equations.to_vec());
    }

    /// Is `name` a registered type family? (`&self`, for constraint solving,
    /// which must treat a family application as instance-less on its own head.)
    pub(super) fn is_type_family(&self, name: &str) -> bool {
        self.type_families.contains_key(name)
    }

    /// Reduce a `Ty`-form family application to normal form, returning the
    /// reduct only when it actually changed (i.e. the family was NOT stuck on
    /// a variable). `&self`, so instance solving can peek through `Rep Int`
    /// without needing `&mut`. Uses the already-built `ty_families`; a stuck
    /// or divergent application yields `None` (defer to the caller).
    pub(super) fn reduce_family_ty(&self, ty: &Ty) -> Option<Ty> {
        match crate::types::reduce_type_families(ty, &self.ty_families) {
            Ok(reduced) if &reduced != ty => Some(reduced),
            _ => None,
        }
    }

    /// Try to reduce a type family application.
    /// Collects the head and arguments from nested App nodes,
    /// then tries to match against type family equations.
    fn try_reduce_type_family(&mut self, ty: &Type) -> Option<Ty> {
        // While lowering a family's own equations to raw `Ty` form for
        // `ty_families`, do not reduce — the equations must stay unreduced so
        // the unifier's normalizer can reduce them (with fuel) later.
        if self.tf_lowering {
            return None;
        }
        // Collect the head and args from nested App: F a b -> (F, [a, b])
        let mut args = Vec::new();
        let mut head = ty.unspanned();
        while let Type::App(f, a) = head {
            args.push(a.as_ref());
            head = f.unspanned();
        }
        args.reverse();

        let family_name = match head {
            Type::Con(name) => name.clone(),
            _ => return None,
        };

        if !self.type_families.contains_key(&family_name) {
            return None;
        }

        // Delegate to the ONE Ty-level reduction engine (tf_reduce_head via
        // reduce_type_families) instead of a second, AST-level matcher. The
        // AST matcher was a duplicated engine with its own gaps — it had no
        // promoted-constructor case, so `F 'Z` failed its specific clause
        // and fell through to a catch-all — and no apartness rule. Lower the
        // whole application to raw `Ty` form (no eager reduction) and let
        // the shared iterative, fuel-bounded, apartness-checking normalizer
        // do the reduction.
        //
        // Families are registered across several passes, so the lowered
        // `ty_families` may lag `type_families`; rebuild when they disagree
        // so this eager path never reduces against a stale set.
        if self.ty_families.len() != self.type_families.len() {
            self.build_ty_families();
        }
        let saved = self.tf_lowering;
        self.tf_lowering = true;
        let raw = self.ast_type_to_ty(ty);
        self.tf_lowering = saved;
        Some(match reduce_type_families(&raw, &self.ty_families) {
            Ok(reduced) => reduced,
            Err(_diverged) => {
                if !self.tf_reported_divergence {
                    self.tf_reported_divergence = true;
                    self.push_error_ctx(
                        DiagnosticKind::TypeFamilyDivergence(family_name.clone()),
                        format!("the type family '{}'", family_name),
                    );
                }
                raw
            }
        })
    }

    /// Lower every registered type family's equations to raw `Ty` form (no
    /// reduction, so a family application in a result stays a `Con`-headed
    /// application the unifier's normalizer can reduce later) and store them
    /// in `ty_families`. Run once after pass 2 registers the families, before
    /// any unification can see a family-typed signature.
    fn build_ty_families(&mut self) {
        if self.type_families.is_empty() {
            return;
        }
        let families = self.type_families.clone();
        self.tf_lowering = true;
        for (name, eqs) in &families {
            let lowered: Vec<(Vec<Ty>, Ty)> = eqs
                .iter()
                .map(|eq| {
                    // One equation is one scope: a multiplicity variable
                    // of a pattern (`a %m -> b`) is the same variable in
                    // the other patterns and in the result, and the
                    // lowering numbers such a variable per type it is
                    // handed. So the equation is lowered as one type — the
                    // tuple of its patterns and its result — and taken
                    // apart again.
                    let mut parts: Vec<Type> = eq.args.clone();
                    parts.push(eq.result.clone());
                    // A third component keeps a one-pattern equation from
                    // lowering as a pair nothing distinguishes from a
                    // source tuple of two; the shape is only taken apart.
                    parts.push(Type::Unit);
                    match self.ast_type_to_ty(&Type::Tuple(parts)) {
                        Ty::Tuple(mut lowered) if lowered.len() == eq.args.len() + 2 => {
                            lowered.pop();
                            let result = lowered.pop().unwrap_or(Ty::Unit);
                            (lowered, result)
                        }
                        _ => {
                            let pats = eq.args.iter().map(|p| self.ast_type_to_ty(p)).collect();
                            let result = self.ast_type_to_ty(&eq.result);
                            (pats, result)
                        }
                    }
                })
                .collect();
            let arity = self.type_family_arity.get(name).copied().unwrap_or(0);
            self.ty_families.insert(name.clone(), arity, lowered);
        }
        self.tf_lowering = false;
    }

    /// Unification that reduces closed type families (from `ty_families`)
    /// while matching — the checker's standard entry point, replacing the bare
    /// `unify` free function at call sites that may see family-typed values.
    ///
    /// An equality that cannot be decided yet — a family application that
    /// does not reduce against another type — becomes a wanted
    /// (`wanted_eqs`) and the unification succeeds without it; the
    /// substitution returned also carries whatever the equalities already
    /// waiting gave once this unification solved a variable of theirs
    /// (`settle_equalities`).
    pub(super) fn unify(&mut self, t1: &Ty, t2: &Ty) -> Result<Subst, DiagnosticKind> {
        if self.ty_families.is_empty() {
            return unify_tf(t1, t2, &self.ty_families);
        }
        let mut deferred = Vec::new();
        let s = unify_deferring(t1, t2, &self.ty_families, &mut deferred)?;
        self.settle_equalities(s, deferred, None)
    }

    /// `unify`, with `at` as the place the unification is about: a failure
    /// is blamed on it, and an equality that has to wait is reported there
    /// should it never be solved.
    pub(super) fn unify_at(&mut self, t1: &Ty, t2: &Ty, at: Option<Span>) -> Result<Subst, DiagnosticKind> {
        let r = self.unify_sited(t1, t2, at);
        if r.is_err() {
            self.blame(at);
        }
        r
    }

    /// `unify`, with `site` as the place an equality that has to wait is
    /// reported at. A failure is the caller's to blame.
    pub(super) fn unify_sited(&mut self, t1: &Ty, t2: &Ty, site: Option<Span>) -> Result<Subst, DiagnosticKind> {
        let outer = std::mem::replace(&mut self.eq_site, site);
        let r = self.unify(t1, t2);
        self.eq_site = outer;
        r
    }

    /// Could the two types be equal? A question, not a step of inference:
    /// nothing is bound and nothing is kept. An equality that cannot be
    /// decided counts as possible.
    pub(super) fn unifiable(&self, t1: &Ty, t2: &Ty) -> bool {
        unify_deferring(t1, t2, &self.ty_families, &mut Vec::new()).is_ok()
    }

    /// `types::unify_refining` with the checker's type families: the
    /// unifier a constructor PATTERN uses against its scrutinee type, which
    /// may refine a rigid GADT index for the branch (see `check_pattern`).
    /// An equality the match leaves undecided waits like any other, under
    /// the givens of this very match as well as the enclosing ones.
    pub(super) fn unify_refining(&mut self, t1: &Ty, t2: &Ty) -> Result<(Subst, SkolemMap), DiagnosticKind> {
        let mut deferred = Vec::new();
        let (s, mut givens) = unify_refining(t1, t2, &self.ty_families, &mut deferred)?;
        if deferred.is_empty() && self.wanted_eqs.is_empty() {
            return Ok((s, givens));
        }
        let s = self.settle_equalities(s, deferred, Some(&givens))?;
        // A given's image is resolved through the flexible bindings
        // (`types::unify_refining`); the equalities may have added some.
        for img in givens.values_mut() {
            *img = img.apply_subst(&s);
        }
        Ok((s, givens))
    }

    /// Expand a type alias application: `AliasName arg1 arg2` → substituted body.
    fn try_expand_type_alias(&mut self, ty: &Type) -> Option<Ty> {
        let mut args = Vec::new();
        let mut head = ty.unspanned();
        while let Type::App(f, a) = head {
            args.push(a.as_ref());
            head = f.unspanned();
        }
        args.reverse();
        let alias_name = match head {
            Type::Con(name) => name.clone(),
            _ => return None,
        };
        let (params, alias_body) = self.type_aliases.get(&alias_name)?.clone();
        if params.len() != args.len() { return None; }
        let mut bindings: HashMap<String, &Type> = HashMap::new();
        for (param, arg) in params.iter().zip(args.iter()) {
            bindings.insert(param.clone(), arg);
        }
        let expanded = self.substitute_type(&alias_body, &bindings);
        // Charge by the size of the expanded body before recursing into it. A
        // doubling tower expands to an exponentially large type; charging per
        // expansion drains the fuel and trips the diagnostic long before the
        // full type is built (which would otherwise take exponential time).
        if !self.charge_alias_expansion(&expanded) {
            return Some(Ty::Unit);
        }
        // (The arguments substituted into the body are the using type's
        // own and keep their markers; the body's are not followed.)
        self.alias_expansions += 1;
        let expanded = self.ast_type_to_ty(&expanded);
        self.alias_expansions -= 1;
        Some(expanded)
    }

    /// Match a type pattern against an actual type, collecting variable bindings.
    /// Substitute type variables in a type with bound values.
    fn substitute_type(&self, ty: &Type, bindings: &HashMap<String, &Type>) -> Type {
        // Every node that can contain a nested type is handled explicitly. A
        // catch-all `_ => ty.clone()` here is a trap: it silently drops the
        // substitution for any unlisted variant, so an alias parameter buried
        // inside e.g. a tuple leaks through unsubstituted and later collides
        // with same-named variables from other expansions.
        match ty {
            Type::Var(name) => {
                if let Some(bound) = bindings.get(name) {
                    (*bound).clone()
                } else {
                    ty.clone()
                }
            }
            Type::Con(_) | Type::Unit | Type::Promoted(_) => ty.clone(),
            Type::OpChain { .. } => unreachable!("{}", crate::fixity::UNGROUPED),
            Type::App(f, a) => Type::App(
                Box::new(self.substitute_type(f, bindings)),
                Box::new(self.substitute_type(a, bindings)),
            ),
            Type::Arrow(a, b, m) => Type::Arrow(
                Box::new(self.substitute_type(a, bindings)),
                Box::new(self.substitute_type(b, bindings)),
                m.clone(),
            ),
            Type::List(a) => Type::List(Box::new(self.substitute_type(a, bindings))),
            Type::IO(a) => Type::IO(Box::new(self.substitute_type(a, bindings))),
            Type::Paren(inner) => self.substitute_type(inner, bindings),
            // The body's markers go with its parentheses: they point into
            // the alias's declaration (see `ast_type_to_ty`).
            Type::Spanned(_, inner) => self.substitute_type(inner, bindings),
            Type::Tuple(elems) => Type::Tuple(
                elems.iter().map(|e| self.substitute_type(e, bindings)).collect(),
            ),
            Type::ScopedLuaIO { scope_var, inner } => {
                // Rename the scope variable too if the alias maps it to one.
                let new_scope = match bindings.get(scope_var).map(|t| t.bare()) {
                    Some(Type::Var(n)) => n.clone(),
                    _ => scope_var.clone(),
                };
                Type::ScopedLuaIO {
                    scope_var: new_scope,
                    inner: Box::new(self.substitute_type(inner, bindings)),
                }
            }
            Type::Forall { var, inner } => {
                // The bound variable shadows any alias parameter of the same
                // name, so drop it from the bindings while descending.
                if bindings.contains_key(var) {
                    let mut inner_bindings = bindings.clone();
                    inner_bindings.remove(var);
                    Type::Forall {
                        var: var.clone(),
                        inner: Box::new(self.substitute_type(inner, &inner_bindings)),
                    }
                } else {
                    Type::Forall {
                        var: var.clone(),
                        inner: Box::new(self.substitute_type(inner, bindings)),
                    }
                }
            }
            Type::LuaPure { lua_name, result } => Type::LuaPure {
                lua_name: lua_name.clone(),
                result: Box::new(self.substitute_type(result, bindings)),
            },
            Type::LuaIO { lua_name, result } => Type::LuaIO {
                lua_name: lua_name.clone(),
                result: Box::new(self.substitute_type(result, bindings)),
            },
            Type::LuaIterator { lua_name, result } => Type::LuaIterator {
                lua_name: lua_name.clone(),
                result: Box::new(self.substitute_type(result, bindings)),
            },
            Type::LuaTry { lua_name, result } => Type::LuaTry {
                lua_name: lua_name.clone(),
                result: Box::new(self.substitute_type(result, bindings)),
            },
            Type::LuaCatch { lua_name, result } => Type::LuaCatch {
                lua_name: lua_name.clone(),
                result: Box::new(self.substitute_type(result, bindings)),
            },
            Type::LuaIOCatch { lua_name, result } => Type::LuaIOCatch {
                lua_name: lua_name.clone(),
                result: Box::new(self.substitute_type(result, bindings)),
            },
            Type::Constrained { constraints, ty } => Type::Constrained {
                constraints: constraints.iter().map(|c| Constraint {
                    class_name: c.class_name.clone(),
                    type_arg: self.substitute_type(&c.type_arg, bindings),
                    span: None,
                }).collect(),
                ty: Box::new(self.substitute_type(ty, bindings)),
            },
        }
    }

    /// Convert a forall type to a polymorphic scheme for rank-2 parameter binding.
    /// `forall a b. T` becomes `Scheme { vars: [a, b], ty: T }`.
    /// Non-forall types become monomorphic schemes.
    fn forall_to_scheme(ty: &Ty) -> Scheme {
        let mut vars = vec![];
        let mut current = ty;
        while let Ty::Forall(v, inner) = current {
            vars.push(v.clone());
            current = inner;
        }
        // (The binder of a parameter or a pattern variable: `Binder::Lambda`.)
        let mut scheme = if vars.is_empty() {
            Scheme::mono(ty.clone())
        } else {
            Scheme::poly(vars, vec![], current.clone())
        };
        scheme.binder = Binder::Lambda;
        scheme
    }

    fn freshen_sig_type(&mut self, ty: &Ty) -> Ty {
        self.freshen_sig_type_mapped(ty).0
    }

    /// Like `freshen_sig_type` but also returns the renaming of signature
    /// variables (original name → fresh name), so a function's class
    /// constraints can be re-expressed over the freshened variables its
    /// caller-visible scheme actually uses.
    fn freshen_sig_type_mapped(&mut self, ty: &Ty) -> (Ty, HashMap<String, String>) {
        // Strip forall and bind scope variables as rigid. A variable the
        // signature binds with a written quantifier is renamed like one it
        // binds implicitly, and the renaming says so: the signature's
        // context is written over the same names (`forall a. Show a => …`)
        // and is re-expressed through it. (The innermost binder of a name
        // is the one the context and the body see.)
        let inner = match ty {
            Ty::Forall(v, inner) => {
                let fresh = self.fresh_tyvar(&v.name);
                let fresh_name = fresh.name.clone();
                let subst = Subst::singleton(v.clone(), Ty::Var(fresh));
                let (ty, mut renames) = self.freshen_sig_type_mapped(&inner.apply_subst(&subst));
                renames.entry(v.name.clone()).or_insert(fresh_name);
                return (ty, renames);
            }
            other => other,
        };
        let vars = inner.free_vars();
        let mut map = HashMap::new();
        let mut renames = HashMap::new();
        for v in &vars {
            if v.id == u32::MAX {
                let fresh = self.fresh_tyvar(&v.name);
                renames.insert(v.name.clone(), fresh.name.clone());
                map.insert(v.clone(), Ty::Var(fresh));
            }
        }
        (inner.apply_subst(&Subst::from_map(map)), renames)
    }

    /// Mint the rigid skolems used to check a function's clause BODIES against
    /// its signature, so a body more general than the declared type is rejected
    /// (`f :: a -> Int` / `f x = x` may not narrow `a` to `Int`).
    ///
    /// `fresh_ty` is the already-freshened signature (its universally-quantified
    /// variables are fresh FLEXIBLE `Ty::Var`s). This mints one fresh rigid
    /// skolem per such variable and returns:
    ///   - `sig_skolems`: flexible signature variable → its skolem. `check_clause`
    ///     substitutes these into the body's EXPECTED types AFTER pattern
    ///     checking — but only for a variable a pattern did not already pin, so
    ///     a GADT match that refines a signature variable to a concrete index
    ///     (`s := 'Empty`) is untouched and the skolem never appears.
    ///   - `demote`: skolem id → the flexible variable, applied once the body
    ///     checks (`Ty::demote_skolems`) so every downstream pass and the caller-
    ///     visible type see ordinary `Ty::Var`s. Kept as a plain map (not a
    ///     `Subst` field) so the substitution carried on every hot inference
    ///     frame stays small.
    ///
    /// Each skolem is registered in `existential_skolems` with the classes the
    /// declared context guarantees for its variable, so `has_instance` and the
    /// wanted-constraint discharge treat a `Monad m =>`-provided skolem as
    /// satisfied while a bare, unconstrained signature skolem has no instance.
    fn skolemize_sig_body_vars(
        &mut self,
        fresh_ty: &Ty,
        declared_context: &FnContext,
        renames: &HashMap<String, String>,
    ) -> (HashMap<TyVar, Ty>, HashMap<u32, Ty>) {
        // The declared context re-expressed over the FRESHENED variable
        // names, keyed exactly: `renames` (source name → fresh name, from
        // freshen_sig_type_mapped) maps a signature variable's constraint to
        // the fresh variable that carries it; a constraint whose variable is
        // not in `renames` was already fresh in the signature (an instance-
        // method signature, alpha-renamed by check_instance, declares its
        // context over those same names) and matches by its own name. A
        // compound constraint (`GEncode (Rep a)`) constrains no single
        // variable and provides no given (`declared_class_vars` skips it).
        //
        // An earlier version recovered the source name by trimming the id
        // digits off the fresh name and keyed the givens by that: it
        // misattributed every digit-suffixed source variable (`Show t1 =>`
        // looked up "t") and every instance-method context (`_inst123` never
        // trimmed to a declared name), leaving those skolems with no givens.
        let free: Vec<TyVar> = fresh_ty.free_vars();
        let mut givens_for: HashMap<&str, Vec<String>> = HashMap::new();
        for (cls, var) in declared_context.declared_class_vars() {
            let fresh_name = renames.get(var).map(String::as_str).unwrap_or(var);
            givens_for.entry(fresh_name).or_default().push(cls.to_string());
        }
        // The SOURCE name of a fresh variable, for display: the inverse
        // rename when there is one; otherwise (an already-fresh instance
        // variable) the name without its id digits — display only, never a
        // lookup key.
        let source_of: HashMap<&str, &str> = renames.iter()
            .map(|(src, fresh)| (fresh.as_str(), src.as_str()))
            .collect();
        let source_name = |fresh: &TyVar| -> String {
            match source_of.get(fresh.name.as_str()) {
                Some(src) => (*src).to_string(),
                None => fresh.stem().to_string(),
            }
        };

        let fn_name = self.current_fn.clone().unwrap_or_else(|| "this binding".to_string());
        let mut sig_skolems: HashMap<TyVar, Ty> = HashMap::new();
        let mut demote: HashMap<u32, Ty> = HashMap::new();
        for v in &free {
            let sk_id = self.next_var;
            self.next_var += 1;
            // Name the skolem by the SOURCE variable (`a`, not the freshened
            // `a1050`) so a rigidity diagnostic prints the name the user wrote.
            let sname = source_name(v);
            sig_skolems.insert(v.clone(), Ty::Skolem(sname.clone(), sk_id));
            demote.insert(sk_id, Ty::Var(v.clone()));
            let givens = givens_for.get(v.name.as_str()).cloned().unwrap_or_default();
            self.existential_skolems.insert(sk_id, ExSkolemInfo {
                var: sname.clone(),
                con: format!("the signature of '{}'", fn_name),
                givens,
                origin: SkolemOrigin::Signature { fn_name: fn_name.clone() },
            });
        }
        (sig_skolems, demote)
    }

    /// Record which declaration a decl-processing pass is standing on:
    /// `checking_local` / `checking_prelude` (orphan check and baseline
    /// attribution) and `cur_file` (diagnostic file attribution). Every pass
    /// that iterates `module.decls` calls this at the top of its loop, so
    /// the three cannot drift apart.
    fn set_decl_position(&mut self, decl_idx: usize) {
        self.checking_local = decl_idx >= self.local_decl_start;
        self.checking_prelude = decl_idx < self.prelude_decl_count;
        self.cur_file = self.decl_files.get(decl_idx).cloned().flatten();
        self.cur_decl_idx = Some(decl_idx);
        self.decl_at = self.decl_spans.get(decl_idx).copied().flatten();
        self.type_at = None;
    }

    /// Run `check` positioned at the signature of `name` (see
    /// `sig_decls`); unpositioned for a name without one.
    pub(super) fn at_signature_of<T>(&mut self, name: &str, check: impl FnOnce(&mut Self) -> T) -> T {
        match self.sig_decls.get(name).copied() {
            Some(idx) => {
                self.set_decl_position(idx);
                let r = check(self);
                self.clear_decl_position();
                r
            }
            None => check(self),
        }
    }

    /// Leave decl-processing: clears the position `set_decl_position` set.
    fn clear_decl_position(&mut self) {
        self.checking_local = false;
        self.checking_prelude = false;
        self.cur_file = None;
        self.cur_decl_idx = None;
        self.decl_at = None;
        self.type_at = None;
    }

    /// Install the per-declaration file map (see `decl_files`). Called by
    /// lib.rs before checking; front-ends that skip it lose nothing but file
    /// names on diagnostics.
    pub fn set_decl_files(&mut self, files: Vec<Option<String>>) {
        self.decl_files = files;
    }

    /// `def_context` of a definition this checker checks.
    pub(super) fn def_context(&self, name: &str) -> String {
        def_context(&self.def_origins, name)
    }

    /// `def_named` of a definition this checker checks.
    pub(super) fn def_named(&self, name: &str) -> String {
        def_named(&self.def_origins, name)
    }

    /// Record an error about the declaration being processed that names
    /// no position of its own: it is at the type being read (`type_at`),
    /// or at the declaration's head (`decl_at`).
    fn push_error_ctx(&mut self, kind: DiagnosticKind, ctx: String) {
        let baseline = self.checking_prelude;
        let mut notes = self.existential_provenance_notes(&kind);
        notes.append(&mut self.error_notes);
        let file = self.cur_file.clone();
        let span = self.type_at.or(self.decl_at);
        self.errors.push(Diagnostic { kind, context: Some(ctx), span, file, notes, baseline, excerpt: None, names: None });
    }

    /// `push_error_ctx` for an error about one part of the declaration
    /// (a constructor, a method signature, an equation of a family) that
    /// knows where it stands; the declaration's head when it does not.
    pub(super) fn push_error_part(&mut self, kind: DiagnosticKind, ctx: String, at: Option<Span>) {
        let outer = self.type_at;
        if at.is_some() {
            self.type_at = at;
        }
        self.push_error_ctx(kind, ctx);
        self.type_at = outer;
    }

    /// `push_error_ctx` plus one explanatory `note:` line, carried as a
    /// structured note (rendered after the location line, indented like every
    /// other note) — not spliced into the message text with "\nnote:", which
    /// printed the note BEFORE the `at file:line, in ctx` line and without the
    /// indent the structured notes get.
    pub(super) fn push_error_ctx_note(&mut self, kind: DiagnosticKind, ctx: String, note: impl Into<String>) {
        self.push_error_ctx(kind, ctx);
        if let Some(diag) = self.errors.last_mut() {
            diag.notes.push(note.into());
        }
    }

    /// Record `at` as the position of the error about to propagate, unless
    /// a deeper node has already claimed it (see `error_span`).
    pub(super) fn blame(&mut self, at: Option<Span>) {
        if self.error_span.is_none() {
            self.error_span = at;
        }
    }

    /// The position of the error being reported: the one inference
    /// recorded for it (`error_span`, consumed here), or `fallback`.
    pub(super) fn error_at(&mut self, fallback: Span) -> Span {
        self.error_span.take().unwrap_or(fallback)
    }

    fn push_error_span(&mut self, kind: DiagnosticKind, ctx: String, span: Span) {
        let baseline = self.checking_prelude;
        let mut notes = self.existential_provenance_notes(&kind);
        notes.append(&mut self.error_notes);
        let file = self.cur_file.clone();
        self.errors.push(Diagnostic { kind, context: Some(ctx), span: Some(span), file, notes, baseline, excerpt: None, names: None });
    }

    /// Record a WARNING (see the `warnings` field). Skipped entirely inside
    /// the Prelude region: user programs must never see Prelude-internal
    /// warnings, and unlike errors there is no cause to trace back — the
    /// compile succeeds either way.
    pub(super) fn push_warning_span(
        &mut self,
        kind: DiagnosticKind,
        ctx: String,
        span: Option<Span>,
        notes: Vec<String>,
    ) {
        if self.checking_prelude {
            return;
        }
        let file = self.cur_file.clone();
        let span = span.or(self.decl_at);
        self.warnings.push(Diagnostic {
            kind, context: Some(ctx), span, file, notes,
            baseline: false, excerpt: None, names: None,
        });
    }

    /// Provenance notes for every existential skolem a diagnostic's types
    /// mention. A skolem prints as a plain type-variable name ('a'), which is
    /// baffling in a message like "Cannot match 'a' with 'Int'" or
    /// "No instance for 'Num a'" unless the reader is told that 'a' is the
    /// type a constructor hid — so every error path (push_error_ctx/_span)
    /// attaches where the skolem came from and what the constructor
    /// guarantees for it. Rank-2 sealing skolems have no entry in
    /// `existential_skolems` and get no note.
    fn existential_provenance_notes(&self, kind: &DiagnosticKind) -> Vec<String> {
        let mut sks: Vec<(String, u32)> = Vec::new();
        match kind {
            DiagnosticKind::Mismatch(a, b) | DiagnosticKind::RigidMismatch(a, b) => {
                a.collect_skolems(&mut sks);
                b.collect_skolems(&mut sks);
            }
            DiagnosticKind::OccursCheck(_, t)
            | DiagnosticKind::NoInstance { ty: t, .. }
            | DiagnosticKind::AmbiguousType { ty: t, .. }
            | DiagnosticKind::MissingContextConstraint { ty: t, .. } => t.collect_skolems(&mut sks),
            DiagnosticKind::TypeSigMismatch { declared, inferred, .. }
            | DiagnosticKind::LocalSigMismatch { declared, inferred, .. } => {
                declared.collect_skolems(&mut sks);
                inferred.collect_skolems(&mut sks);
            }
            // ExistentialEscape already names the constructor in its message.
            _ => {}
        }
        let mut notes = Vec::new();
        for (_, id) in sks {
            if let Some(info) = self.existential_skolems.get(&id) {
                // A signature skolem: a universally-quantified variable of the
                // function's OWN declared type, rigid while its body is checked.
                // The caller picks its concrete type, so the body may not assume
                // any particular one.
                if let SkolemOrigin::Signature { fn_name } = &info.origin {
                    let guaranteed = if info.givens.is_empty() {
                        "the signature places no constraints on it, so the body cannot assume it supports any operation".to_string()
                    } else {
                        format!("the only thing the body may assume about it is the declared context ({})",
                            info.givens.join(", "))
                    };
                    let note = format!(
                        "'{}' is a rigid type variable from the signature of '{}': the caller chooses what concrete type it is, so inside '{}' it stands for some unknown type and cannot be matched with a specific one — {}",
                        info.var, fn_name, fn_name, guaranteed);
                    if !notes.contains(&note) { notes.push(note); }
                    continue;
                }
                if info.origin == SkolemOrigin::Ascription {
                    let note = format!(
                        "'{}' is a rigid type variable of a type ascription (`e :: … {} …`): the ascription claims the expression has that type for EVERY '{}', so the expression must be polymorphic enough — a value of one specific type, or one needing a class instance for '{}', does not qualify",
                        info.var, info.var, info.var, info.var);
                    if !notes.contains(&note) { notes.push(note); }
                    continue;
                }
                if info.origin == SkolemOrigin::Rank2Arg {
                    let note = format!(
                        "'{}' is bound by a higher-rank argument type (forall {}. …): the value must work for EVERY type, so it cannot demand any class instance for '{}' — a lambda like `\\x -> x + 1` (needing `Num`) or one calling `show x` (needing `Show`) is not polymorphic enough. Pass a value that uses '{}' only as an opaque token.",
                        info.var, info.var, info.var, info.var);
                    if !notes.contains(&note) { notes.push(note); }
                    continue;
                }
                if info.origin == SkolemOrigin::Refinement {
                    let guaranteed = if info.givens.is_empty() {
                        "the constructor declares no constraints for it, so nothing at all is known about it".to_string()
                    } else {
                        format!("the only thing known about it is the constructor's declared context ({})",
                            info.givens.join(", "))
                    };
                    let note = format!(
                        "'{}' is a rigid type variable bound by the pattern match on constructor '{}': the match proves what the matched value's type is in terms of '{}', which stands for some unknown type inside the match — {}. GHC reports this as \"'{}' is a rigid type variable bound by a pattern with constructor: {}\"",
                        info.var, info.con, info.var, guaranteed, info.var, info.con);
                    if !notes.contains(&note) { notes.push(note); }
                    continue;
                }
                let guaranteed = if info.givens.is_empty() {
                    "the constructor declares no constraints for it, so nothing at all is known about it".to_string()
                } else {
                    format!("the only thing known about it is the constructor's declared context ({})",
                        info.givens.join(", "))
                };
                let note = format!(
                    "'{}' is the existential type hidden by constructor '{}': the concrete type was erased when the value was packed, so inside the match '{}' stands for some unknown, rigid type — {}",
                    info.var, info.con, info.var, guaranteed);
                if notes.contains(&note) {
                    // Two DISTINCT skolems that print identically: the same
                    // constructor unpacked twice. Saying "cannot match 'a'
                    // with 'a'" is baffling without this.
                    notes.push(format!(
                        "the two '{}'s are different types: every unpacking of '{}' hides its own concrete type, so values from two separate matches cannot be assumed to share one",
                        info.var, info.con));
                } else {
                    notes.push(note);
                }
            }
        }
        // A mismatch that involves a type-family application which can
        // never reduce here — every type in it is rigid: the application
        // is named as written in the message, and the note says why it is
        // not the type the reader expected it to be
        // (`types::family_stuck_note`). An application over a type
        // inference has not determined is no cause of a mismatch: an
        // equality with one waits (`settle_equalities`) and, should
        // nothing ever decide it, is reported with its own note
        // (`discharge_wanted_equalities`).
        if let DiagnosticKind::Mismatch(a, b) | DiagnosticKind::RigidMismatch(a, b) = kind
            && !self.ty_families.is_empty()
        {
            for t in [a, b] {
                let normal = self.reduce_family_ty(t).unwrap_or_else(|| t.clone());
                let Some(app) = crate::types::stuck_family_application(&normal, &self.ty_families) else {
                    continue;
                };
                if !app.free_vars().is_empty() {
                    continue;
                }
                let Some(why) = crate::types::family_stuck_note(&normal, &self.ty_families) else {
                    continue;
                };
                let note = format!("{}; until it reduces it is equal to no type but itself", why);
                if !notes.contains(&note) { notes.push(note); }
            }
        }
        // A constructor variable applied to an argument (`f a`) against a
        // function type: GHC reads `r -> a` as `((->) r) a` and finds its
        // Functor, Applicative and Monad instances of `(->) r` there. A
        // function type is no application here, so the use fails in the
        // unifier before any instance is asked for; the note gives the
        // reason the instance table gives for those instances.
        if let DiagnosticKind::Mismatch(a, b) = kind {
            let applied_var = |t: &Ty| matches!(t, Ty::App(f, _) if matches!(f.as_ref(), Ty::Var(_)));
            if (applied_var(a) && matches!(b, Ty::Arrow(..))) || (applied_var(b) && matches!(a, Ty::Arrow(..))) {
                let note = format!(
                    "GHC reads a function type 'r -> a' as the application '((->) r) a' and has the \
                     instances 'Functor ((->) r)', 'Applicative ((->) r)' and 'Monad ((->) r)' for \
                     it; mata-ll leaves them out: {}. HASKDIFF.md (\"Classes and instances\") lists \
                     the instances mata-ll omits and why.",
                    crate::ghc_exports::reason_text("function"));
                if !notes.contains(&note) { notes.push(note); }
            }
        }
        // An instance GHC has and mata-ll leaves out says why: the reason
        // of its row in the instance table (`ghc_exports::instance_rows`).
        if let DiagnosticKind::NoInstance { class, ty } = kind {
            let head = match ty {
                Ty::Arrow(..) => Some("->".to_string()),
                Ty::List(_) => Some("[a]".to_string()),
                Ty::Tuple(es) => Some(format!("({})",
                    (0..es.len()).map(|i| ((b'a' + i as u8) as char).to_string())
                        .collect::<Vec<_>>().join(", "))),
                Ty::Unit => Some("()".to_string()),
                Ty::IO(_) => Some("IO".to_string()),
                other => {
                    let mut h = other;
                    while let Ty::App(f, _) = h { h = f; }
                    match h {
                        Ty::Con(name) => Some(self.source_type_name(name)),
                        _ => None,
                    }
                }
            };
            if let Some(note) = head.and_then(|h| crate::ghc_exports::instance_omission_note(class, &h)) {
                if !notes.contains(&note) { notes.push(note); }
            }
        }
        notes
    }

    /// A type constructor's name as the tables spell it: the source name
    /// of a library type (`Data.Map`'s `Map` is the `HashMap` primitive;
    /// `Data.Set.Set` is `Set`).
    fn source_type_name(&self, canon: &str) -> String {
        match canon {
            "HashMap" => "Map".to_string(),
            other => other.rsplit('.').next().unwrap_or(other).to_string(),
        }
    }

    fn literal_type(&self, lit: &Literal) -> Ty {
        match lit {
            Literal::Integer(_) => Ty::Con("Int".into()),
            Literal::BigInteger(_) => Ty::Con("Integer".into()),
            Literal::Number(_) => Ty::Con("Number".into()),
            Literal::Str(_) => Ty::Con("String".into()),
            Literal::Bool(_) => Ty::Con("Bool".into()),
            Literal::Unit => Ty::Unit,
        }
    }

    fn convert_literal(lit: &Literal) -> TLiteral {
        match lit {
            Literal::Integer(n) => TLiteral::Integer(*n),
            Literal::BigInteger(s) => TLiteral::BigInteger(s.clone()),
            Literal::Number(n) => TLiteral::Number(*n),
            Literal::Str(s) => TLiteral::Str(s.clone()),
            Literal::Bool(b) => TLiteral::Bool(*b),
            Literal::Unit => TLiteral::Unit,
        }
    }

    fn init_kinds(&mut self) {
        // Base types: kind Type
        // LuaUserData is the opaque builtin for Lua userdata values crossing
        // the FFI boundary (e.g. lib/LIO.mll's FileHandle wraps one); it must
        // be registered here like every other builtin so that references to
        // it pass the unknown-type check.
        for name in &["Int", "Integer", "Number", "String", "Bool", "()", "ByteString", "LuaUserData"] {
            self.kinds.insert(name.to_string(), Kind::Type);
        }
        // Type constructors: kind Type -> Type
        let type_to_type = Kind::Arrow(Box::new(Kind::Type), Box::new(Kind::Type));
        for name in &["Maybe", "IO", "[]"] {
            self.kinds.insert(name.to_string(), type_to_type.clone());
        }
        // The tuple constructors `(,)`, `(,,)`, …: one Type per component
        // (`Ty::tuple_con`; the largest tuple the Prelude gives instances
        // is the 15-tuple).
        for n in 2..=15usize {
            let kind = (0..n).fold(Kind::Type, |k, _| Kind::Arrow(Box::new(Kind::Type), Box::new(k)));
            let Ty::Con(name) = Ty::tuple_con(n) else { unreachable!() };
            self.kinds.insert(name, kind);
        }
        // LuaFunction: kind Type -> Type
        self.kinds.insert("LuaFunction".to_string(), type_to_type.clone());
        // ST: kind Type -> Type -> Type (ST s a)
        self.kinds.insert("ST".to_string(),
            Kind::Arrow(Box::new(Kind::Type),
                Box::new(Kind::Arrow(Box::new(Kind::Type), Box::new(Kind::Type)))));
        // STArray: kind Type -> Type (parameterized by scope s)
        self.kinds.insert("STArray".to_string(), type_to_type.clone());
        // IORef: kind Type -> Type (Data.IORef — plain mutable IO state)
        self.kinds.insert("IORef".to_string(), type_to_type.clone());
        // HashMap: kind Type -> Type -> Type
        self.kinds.insert("HashMap".to_string(),
            Kind::Arrow(Box::new(Kind::Type),
                Box::new(Kind::Arrow(Box::new(Kind::Type), Box::new(Kind::Type)))));

        // Builtin CLASS-variable kinds (see `class_kinds`). The container
        // classes apply their variable to an element type in every method
        // (`fmap :: (a -> b) -> f a -> f b`), so their variable is
        // Type -> Type; every other builtin class (Show, Eq, Ord, Enum,
        // Bounded, Read, Semigroup, Monoid) constrains complete types and
        // defaults to Type via `class_kind_of`, so only the higher-kinded
        // ones need an entry. User-declared classes get their kind inferred
        // from their method signatures and superclasses by `infer_class_kinds`.
        for name in &["Functor", "Applicative", "Monad", "Foldable", "Traversable"] {
            self.class_kinds.insert(name.to_string(), type_to_type.clone());
        }
        // (Show for HashMap is containers' instance for `Map`, an ordinary
        // declaration in lib/Prelude.mll beside its Eq and Ord.)

        // The two builtin integer types (both registered with kind Type
        // above) mirror GHC: `Int` is 64-bit and wrapping, `Integer` is
        // arbitrary-precision and the numeric default. They are distinct
        // types, not aliases — an alias would let a wrapping value flow
        // where exact arithmetic was promised.

        // The builtin `Bool` promotes (DataKinds) like any parameterless data
        // type: `'True`/`'False` have kind `Bool`. `Bool` is already in
        // `promotable_kinds` (seeded in `new`); register the promoted
        // constructor kinds so a `Bool`-kinded index is recognized (and a
        // `Bool` tag used where a `Nat` is expected is a clear kind error).
        self.kinds.insert("'True".to_string(), Kind::Promoted("Bool".to_string()));
        self.kinds.insert("'False".to_string(), Kind::Promoted("Bool".to_string()));
    }

    /// The kind a data type's promoted constructor `con` receives: its result
    /// is the promoted kind `Promoted(data_type)`, preceded by one arrow per
    /// field, each field type promoted to a kind via `promote_field_kind`. So
    /// `Z` (of `Nat`) gives `Nat`, and `S Nat` gives `Nat -> Nat`. Only called
    /// for promotable (parameterless, non-GADT) data types.
    fn promoted_constructor_kind(&self, con: &Constructor, data_type: &str) -> Kind {
        let field_types: Vec<&Type> = match &con.fields {
            ConstructorFields::Positional(tys) => tys.iter().collect(),
            ConstructorFields::Named(fields) => fields.iter().map(|f| &f.ty).collect(),
        };
        let mut kind = Kind::Promoted(data_type.to_string());
        for ft in field_types.iter().rev() {
            kind = Kind::arrow(self.promote_field_kind(ft), kind);
        }
        kind
    }

    /// Promote a constructor field TYPE to the KIND it contributes to the
    /// promoted constructor. A field whose type is itself a promotable data
    /// type (`Nat` in `S Nat`) promotes to that type's kind (`Nat`); anything
    /// else (a builtin like `Int`, a compound type) is approximated as
    /// `Type` — such a field is not a usable type-level index anyway, and the
    /// constructor's RESULT kind (what indexing checks against) is still exact.
    fn promote_field_kind(&self, ty: &Type) -> Kind {
        match ty.bare() {
            Type::Con(name) if self.promotable_kinds.contains(name) =>
                Kind::Promoted(name.clone()),
            _ => Kind::Type,
        }
    }

    /// Check that a type-constructor reference names a type that exists.
    ///
    /// Everything a type reference can legitimately name is registered by the
    /// time declaration types are validated: builtins (init_kinds), data types
    /// and newtypes (pass 1), type aliases and type families (pass 2). A name
    /// found in none of those tables cannot be given any meaning — if it were
    /// let through it would flow downstream as an opaque type and surface as a
    /// misleading error later (e.g. "no Show instance for 'Boolean'" when the
    /// real problem is that 'Boolean' does not exist).
    /// Does `name` denote something a type constructor position may hold: a
    /// registered type (data/newtype/builtin kind), an alias, a type family, or a
    /// type-level string literal (LuaImport names etc. parse as
    /// `Con "\"…\""`; they are names, not type constructors)?
    fn type_name_defined(&self, name: &str) -> bool {
        self.kinds.contains_key(name)
            || self.type_aliases.contains_key(name)
            || self.type_families.contains_key(name)
            || name.starts_with('"')
    }

    fn check_con_defined(&mut self, name: &str, ctx: &str) {
        if self.type_name_defined(name) {
            return;
        }
        if let Some(kind) = self.scope_error(name) {
            self.push_error_ctx(kind, ctx.to_string());
            return;
        }
        if self.classes.contains_key(name) {
            self.push_error_ctx(
                DiagnosticKind::Other(format!(
                    "'{}' is a typeclass, not a type: a class describes operations a type supports and cannot itself stand where a type is expected",
                    name
                )),
                ctx.to_string(),
            );
        } else if let Some(ci) = self.constructors.get(name) {
            // An UN-TICKED promoted pun: no TYPE with this name exists, but a
            // data CONSTRUCTOR does (`Vec (S Z)` written for `Vec ('S 'Z)`).
            // Point at the tick instead of a bare unknown-type error.
            let type_name = ci.type_name.clone();
            let baseline = self.checking_prelude;
            self.errors.push(Diagnostic {
                kind: DiagnosticKind::Other(format!(
                    "Unknown type '{}' — but a data constructor of that name exists (declared by 'data {}'). To use a constructor at the type level it must be PROMOTED, written with a leading tick: '{}",
                    name, type_name, name
                )),
                context: Some(ctx.to_string()),
                span: self.type_at.or(self.decl_at),
                file: self.cur_file.clone(),
                notes: vec![format!(
                    "GHC (with DataKinds) accepts the un-ticked pun when the name is unambiguous; mata-ll always requires the tick."
                )],
                baseline, excerpt: None, names: None,
            });
        } else {
            self.push_error_ctx(DiagnosticKind::UnknownType(name.to_string()), ctx.to_string());
        }
    }

    // (Kind inference and the kind-checking walks live in typechecker/kind.rs:
    // `check_type_kind` and its siblings replace the old per-declaration
    // arity-based checks that lived here.)

    /// Fallback kind registration for a data type: `Type -> … -> Type` from
    /// its parameter count. `infer_declared_kinds` (pass 1a) has already
    /// registered the real, inferred kind for every declaration in the
    /// module — which may be higher-kinded (`data Wrap f = Wrap (f Int)`
    /// gives `(Type -> Type) -> Type`) — so this only fills the gap if a
    /// registration path was somehow not covered by that pass, and never
    /// overwrites an inferred kind.
    fn register_kind(&mut self, name: &str, num_params: usize) {
        if self.kinds.contains_key(name) {
            return;
        }
        let mut kind = Kind::Type;
        for _ in 0..num_params {
            kind = Kind::Arrow(Box::new(Kind::Type), Box::new(kind));
        }
        self.kinds.insert(name.to_string(), kind);
    }

    // --- Data types ---

    /// Claim `con_name` (constructor `variant_index` of `total_variants` of
    /// `type_name`) in the constructor table. Returns the key to register
    /// it under, or `None` (with a diagnostic pushed) when the name is
    /// already taken.
    ///
    /// Import resolution gives every module's constructors canonical names
    /// of their own (`A.Node`, and the entry module's `Main.Just` where it
    /// would meet a Prelude constructor), so two declarations can meet
    /// here only within one module — GHC's "Multiple declarations" — or as
    /// the identical constructor registered twice, which is benign.
    /// Silently keeping both under one name is never an option: the
    /// typechecker's map is last-writer-wins but codegen's tag table scans
    /// first-match, so the two phases would disagree on the constructor's
    /// tag and the program would misbehave at runtime with no diagnostic.
    fn claim_constructor_name(
        &mut self,
        con_name: &str,
        type_name: &str,
        variant_index: usize,
        total_variants: usize,
    ) -> Option<String> {
        let Some(existing) = self.constructors.get(con_name) else {
            return Some(con_name.to_string());
        };
        if existing.type_name == type_name
            && existing.variant_index == variant_index
            && existing.total_variants == total_variants
        {
            return Some(con_name.to_string());
        }
        let other = existing.type_name.clone();
        self.push_error_ctx_note(
            DiagnosticKind::Other(format!(
                "Multiple declarations of data constructor '{}': it is already declared by '{}'",
                con_name, other,
            )),
            format!("data {}", type_name),
            "all constructors declared in one module share a single namespace, so a use of the name would be ambiguous (GHC rejects this too). Rename one of the constructors.",
        );
        None
    }

    /// Validate one constructor's context (pass 2b) — `forall a. Show a =>
    /// …` and a GADT signature's context alike. Each constraint must name
    /// a known class, and every type variable it mentions must occur in
    /// the constructor's fields or its result type (`con_vars`): a use of
    /// the constructor owes the constraint at the types of the use, and a
    /// variable no field and no result mentions is one no use could ever
    /// fix — GHC's ambiguity check for the constructor's type. The
    /// constraint may otherwise be at any type, on an existential variable
    /// or on one that reaches the result type (`Ev :: Applicative f => Ev
    /// f`), bare or compound (`Show (f a)`), as in GHC.
    fn validate_constructor_context(
        &mut self,
        con_name: &str,
        constraints: &[Constraint],
        con_vars: &HashSet<String>,
        ctx: &str,
    ) {
        for c in constraints {
            if !self.classes.contains_key(&c.class_name) {
                let kind = self.scope_error(&c.class_name).unwrap_or_else(|| DiagnosticKind::Other(format!(
                    "Unknown typeclass '{}' in the context of constructor '{}': the constraint names the class the packed value must have an instance of, so it must be a class that is in scope",
                    c.class_name, con_name)));
                self.push_error_ctx(kind, ctx.to_string());
                continue;
            }
            let arg = self.ast_type_to_ty(c.type_arg.unspanned());
            if let Some(stray) = arg.free_vars().into_iter().find(|v| !con_vars.contains(&v.name)) {
                self.push_error_ctx_note(
                    DiagnosticKind::Other(format!(
                        "Constraint '{} {}' on constructor '{}' mentions the type variable '{}', which occurs in none of the constructor's fields and not in its result type: no use of '{}' could ever say which type '{}' is, so no instance could be chosen for it",
                        c.class_name, crate::types::paren_ty(&arg), con_name, stray.name, con_name, stray.name)),
                    ctx.to_string(),
                    "GHC rejects this too, in the ambiguity check for the constructor (\"The type variable … is ambiguous\").",
                );
            }
        }
    }

    /// Decompose a GADT constructor signature into (context constraints,
    /// field types, result type, existential vars): peels explicit `forall`s
    /// and an outer context (`MkBox :: forall a. Show a => a -> Box`), splits
    /// the arrow spine, and computes which signature variables are
    /// EXISTENTIAL — the ones that occur in the fields but not in the result
    /// type. GADT syntax declares existentials implicitly this way; the data
    /// header's parameter names are only arity markers, so a field variable
    /// that happens to share a header name but does not reach the result is
    /// existential all the same.
    fn analyze_gadt_signature(&mut self, gadt_ty: &Type) -> (Vec<Constraint>, Vec<Ty>, Ty, Vec<TyVar>) {
        let (constraints, core) = gadt_ty.signature_context();
        let constraints: Vec<Constraint> = constraints.into_iter().cloned().collect();
        let full_ty = self.ast_type_to_ty(core);
        let mut args = Vec::new();
        let mut cur = full_ty;
        while let Ty::Arrow(a, b, _) = cur {
            args.push(*a);
            cur = *b;
        }
        let result_vars = cur.free_vars();
        let mut ex_vars: Vec<TyVar> = Vec::new();
        for ft in &args {
            for v in ft.free_vars() {
                if !result_vars.contains(&v) && !ex_vars.contains(&v) {
                    ex_vars.push(v);
                }
            }
        }
        (constraints, args, cur, ex_vars)
    }

    /// A data type's declared parameters as rigid (`id == u32::MAX`) type
    /// variables, and its result type `T a b …` over them — the head every
    /// constructor scheme, derived instance and newtype registration is
    /// built on (once spelled as the same fold at eight sites).
    pub(super) fn data_result_type(name: &str, type_vars: &[String]) -> (Vec<TyVar>, Ty) {
        let tvars: Vec<TyVar> = type_vars.iter()
            .map(|n| TyVar { name: n.clone(), id: u32::MAX })
            .collect();
        let result_type = tvars.iter().fold(
            Ty::Con(name.to_string()),
            |acc, tv| Ty::app(acc, Ty::Var(tv.clone())),
        );
        (tvars, result_type)
    }

    fn register_data_type(&mut self, name: &str, type_vars: &[String], constructors: &[Constructor]) {
        self.register_kind(name, type_vars.len());
        let (tvars, result_type) = Self::data_result_type(name, type_vars);

        // DataKinds: the promoted-constructor kinds. A promotable data type
        // (parameterless, non-GADT, non-existential — see `promotable_kinds`)
        // promotes to a REAL kind named after it, and its constructors'
        // promoted kinds (`'Z :: Nat`, `'S :: Nat -> Nat`) were registered by
        // scan_promotable_kinds, the pre-pass that also decided
        // promotability (they were once recomputed and re-inserted here,
        // identically). Every other data type keeps the historical
        // approximation: each promoted constructor with N fields gets
        // `Type -> … -> Type` (promoting it precisely would need kind
        // polymorphism, which mata-ll does not have).
        if !self.promotable_kinds.contains(name) {
            for con in constructors {
                let mut kind = Kind::Type;
                for _ in 0..con.field_count() {
                    kind = Kind::Arrow(Box::new(Kind::Type), Box::new(kind));
                }
                self.kinds.insert(format!("'{}", con.name), kind);
            }
        }

        self.type_cons.insert(name.to_string(), Vec::new());
        for (i, con) in constructors.iter().enumerate() {
            // Claim the constructor's canonical name. A duplicate within
            // one module was reported by the claim; skip it so it cannot
            // clobber the existing registration with conflicting tags.
            let Some(con_key) = self.claim_constructor_name(&con.name, name, i + 1, constructors.len()) else { continue };
            self.type_cons.entry(name.to_string()).or_default().push(con_key.clone());

            // Collect existential type variables for this constructor
            let mut ex_tvars: Vec<TyVar> = con.existential_vars.iter()
                .map(|n| TyVar { name: n.clone(), id: u32::MAX })
                .collect();

            // The constructor's context, as written (`forall a. Show a =>
            // …`, or a GADT signature's): every constraint, at whatever
            // type. Pass 2b reports a malformed one
            // (`validate_constructor_context`).
            let mut context: Vec<(String, Ty)> = con.existential_constraints.iter()
                .map(|c| (c.class_name.clone(), self.ast_type_to_ty(c.type_arg.unspanned())))
                .collect();

            let (field_types, con_result_type) = if let Some(gadt_ty) = &con.gadt_type {
                // GADT constructor: decompose type sig into args + return
                // type, collecting the implicitly-declared existentials
                // (field variables that do not reach the result type) and
                // the signature's context.
                let (gadt_constraints, args, result, gadt_ex) =
                    self.analyze_gadt_signature(gadt_ty);
                for v in gadt_ex {
                    if !ex_tvars.contains(&v) {
                        ex_tvars.push(v);
                    }
                }
                for c in &gadt_constraints {
                    context.push((c.class_name.clone(), self.ast_type_to_ty(c.type_arg.unspanned())));
                }
                (args, result)
            } else {
                // Standard ADT constructor
                let fts: Vec<Ty> = match &con.fields {
                    ConstructorFields::Positional(types) => types.iter().map(|t| self.ast_type_to_ty(t)).collect(),
                    ConstructorFields::Named(fields) => fields.iter().map(|f| self.ast_type_to_ty(&f.ty)).collect(),
                };
                (fts, result_type.clone())
            };

            let con_type = if field_types.is_empty() { con_result_type.clone() } else { Ty::fun(&field_types, con_result_type.clone()) };

            // Constructor scheme includes both universal (data type) and existential vars
            let mut all_scheme_vars = tvars.clone();
            all_scheme_vars.extend(ex_tvars.clone());

            // A GADT signature may bind universal variables under names the
            // header doesn't use (`MkAny :: b -> G b` under `data G a
            // where`): they reach the result type, so they are universals
            // exactly like the header's — every use site must instantiate
            // them FRESH. Left unquantified, the scheme's type carried one
            // literal `b` (id u32::MAX) shared by every use, so two `MkAny`
            // uses in one clause spuriously demanded equal payload types.
            // They join both the scheme (expression uses) and the
            // constructor's type_vars (pattern instantiation freshens that
            // list), appended AFTER the header vars — ffi.rs pairs
            // type_vars with a type application's arguments positionally,
            // and the header arity prefix must stay aligned.
            let mut con_type_vars = tvars.clone();
            for v in con_type.free_vars() {
                if !all_scheme_vars.contains(&v) {
                    all_scheme_vars.push(v.clone());
                    con_type_vars.push(v);
                }
            }

            self.constructors.insert(con_key.clone(), ConInfo {
                type_name: name.to_string(), variant_index: i + 1, total_variants: constructors.len(),
                infix: con.declared_infix
                    || (con.gadt_type.is_some()
                        && self.source_name(&con.name).starts_with(':')
                        && con.fixity.is_some()
                        && field_types.len() == 2),
                field_types: field_types.clone(), type_vars: con_type_vars, result_type: con_result_type.clone(),
                existential_vars: ex_tvars,
                // A constraint on a variable the constructor's type does
                // not mention is reported (pass 2b) and binds nothing.
                context: context.into_iter()
                    .filter(|(_, arg)| arg.free_vars().iter().all(|v| all_scheme_vars.contains(v)))
                    .collect(),
            });
            self.env.insert(con_key, Scheme::poly(all_scheme_vars, vec![], con_type));
            if con.strict.iter().any(|s| *s) {
                self.con_strict_fields.insert(con.name.clone(), con.strict.clone());
            }

            // Register record field accessors
            if let ConstructorFields::Named(fields) = &con.fields {
                self.con_record_fields.insert(
                    con.name.clone(),
                    fields.iter().map(|f| f.name.clone()).collect(),
                );
                for field in fields.iter() {
                    // A field name already registered by ANOTHER type (of
                    // the same module: every module's fields have canonical
                    // names of their own) would silently overwrite that
                    // type's accessor and
                    // record_fields entry (last-writer-wins): the earlier
                    // type's record construction then failed with
                    // "Unknown field" and its accessor returned the wrong
                    // component. GHC rejects the redeclaration; so do we.
                    // A repeated field WITHIN one type (shared by two of
                    // its constructors) stays legal, as in Haskell.
                    if let Some(other_ty) = self.record_fields.get(&field.name)
                        && other_ty != name {
                            let other_ty = other_ty.clone();
                            self.push_error_ctx_note(
                                DiagnosticKind::Other(format!(
                                    "Duplicate record field '{}': already declared by \
                                     '{}'",
                                    field.name, other_ty,
                                )),
                                format!("data {}", name),
                                "a record field defines an accessor function of \
                                 the same name, so two types of one module cannot \
                                 share a field name; rename one field (GHC rejects \
                                 this as 'Multiple declarations' too)",
                            );
                            continue;
                        }
                    let field_ty = self.ast_type_to_ty(&field.ty);
                    // A field shared by several constructors of this type
                    // is ONE selector, registered once under the field's
                    // name — so every constructor must give it the same
                    // type (Haskell 2010 §4.2.1). Registration is
                    // last-writer-wins: without this check the selector
                    // took the LAST constructor's type and read the other
                    // constructors' values at that type.
                    let earlier = constructors[..i].iter().find_map(|c| match &c.fields {
                        ConstructorFields::Named(fs) => fs.iter()
                            .find(|f| f.name == field.name)
                            .map(|f| (c.name.clone(), f.ty.clone())),
                        ConstructorFields::Positional(_) => None,
                    });
                    if let Some((earlier_con, earlier_ast)) = earlier {
                        let earlier_ty = self.ast_type_to_ty(&earlier_ast);
                        if earlier_ty != field_ty {
                            self.push_error_ctx_note(
                                DiagnosticKind::Other(format!(
                                    "Constructors '{}' and '{}' give different types for \
                                     field '{}': '{}' and '{}'",
                                    earlier_con, con.name, field.name, earlier_ty, field_ty,
                                )),
                                format!("data {}", name),
                                "a field shared by several constructors of one type is a \
                                 single selector function, so it has one type in all of \
                                 them; give the field the same type in both constructors, \
                                 or rename one of the two fields",
                            );
                            continue;
                        }
                    }
                    // A field whose type mentions an existential variable
                    // gets NO selector: `getIt :: Foo -> a` would hand the
                    // hidden type to any caller, outside any match scope —
                    // the selector is the escape hole in function form.
                    // Record it so uses of the name (and record updates of
                    // the field) can explain this instead of claiming the
                    // name is unbound. Construction and pattern matching
                    // still work (both go through the constructor itself).
                    if field_ty.free_vars().iter()
                        .any(|v| con.existential_vars.contains(&v.name)) {
                        self.existential_fields.insert(field.name.clone(), con.name.clone());
                        self.record_fields.insert(field.name.clone(), name.to_string());
                        continue;
                    }
                    // accessor :: DataType -> FieldType
                    // Note: the accessor is always named after the Haskell field
                    // name; an `as "key"` rename affects only the LuaDict table key.
                    let accessor_ty = Ty::arrow(result_type.clone(), field_ty);
                    self.env.insert(field.name.clone(), Scheme::poly(tvars.clone(), vec![], accessor_ty));
                    self.record_fields.insert(field.name.clone(), name.to_string());
                }
            }
        }
    }

    /// Split a `newtype N = <type>` right-hand side the parser could not
    /// settle: `Age = Int` is the mata-ll shorthand (a known wrapped type,
    /// constructor = type name), while `Rad = MkRad Double` is Haskell's
    /// freely named constructor — `MkRad` is no known type, so it is the
    /// constructor and `Double` the wrapped type. Declared kinds are all
    /// registered before pass 1 (`infer_declared_kinds`), so "known type"
    /// is answerable here: the kind table, an alias, or a type family.
    fn resolve_newtype_shorthand<'t>(
        &mut self,
        name: &str,
        inner: &'t Type,
    ) -> (String, &'t Type) {
        // Peel the application spine: `MkRad Double` is App(Con MkRad, Double).
        let mut head = inner.unspanned();
        let mut args: Vec<&Type> = Vec::new();
        while let Type::App(f, a) = head {
            args.push(a);
            head = f.unspanned();
        }
        if let Type::Con(h) = head
            && !self.kinds.contains_key(h)
            && !self.type_aliases.contains_key(h)
            && !self.type_families.contains_key(h)
        {
            // Unknown head: the Haskell reading, a constructor named `h`.
            match args.len() {
                1 => return (h.clone(), args[0]),
                0 => self.push_error_ctx_note(
                    DiagnosticKind::Other(format!(
                        "'{h}' is not a type, and as a constructor it would have no field: a newtype wraps exactly one type",
 )),
 format!("the definition of newtype '{name}'"),
 format!("write 'newtype {name} = {h} <type>' (the constructor may be named freely), or wrap an existing type"),
 ),
 _ => self.push_error_ctx_note(
 DiagnosticKind::Other(format!(
 "'{h}' is not a type, and as a constructor it would have {} fields: a newtype wraps exactly one type",
                        args.len(),
                    )),
                    format!("the definition of newtype '{name}'"),
                    "a newtype constructor takes exactly one field; parenthesize an applied wrapped type, or use 'data'",
                ),
            }
        }
        // A KNOWN type applied to exactly one argument is AMBIGUOUS: GHC's
        // namespaces make `newtype W = Pair Int` a constructor named
        // `Pair` with an Int field, while the mata-ll shorthand reading
        // wraps the TYPE `Pair Int`. Silently taking the shorthand
        // miscompiled the GHC reading (the "constructor" the user named
        // never existed, and pattern matches on it failed downstream).
        // Never reinterpret silently: reject with both spellings.
        if let Type::Con(h) = head
            && args.len() == 1
        {
            let h = h.clone();
            self.push_error_ctx_note(
                DiagnosticKind::Other(format!(
                    "'{h}' names a type, so 'newtype {name} = {h} …' is ambiguous: \
                     in Haskell it declares a CONSTRUCTOR named '{h}' (types and \
                     constructors live in separate namespaces), while the mata-ll \
                     shorthand would wrap the TYPE '{h} …'",
                )),
                format!("the definition of newtype '{name}'"),
                format!(
                    "for the constructor reading, pick a name that is not a type \
                     (e.g. 'newtype {name} = Mk{name} <type>'); for the shorthand \
                     that wraps the applied type, parenthesize it: \
                     'newtype {name} = ({h} <arg>)'",
                ),
            );
        }
        // Known head (or a variable/arrow/...): the shorthand — the whole
        // right-hand side is the wrapped type, constructor = type name.
        (name.to_string(), inner)
    }

    /// Register a newtype as a zero-cost wrapper: the constructor —
    /// `newtype Age = Int` gives `Age :: Int -> Age`, `newtype Rad =
    /// MkRad Double` gives `MkRad :: Double -> Rad` — is the identity
    /// function at runtime, and the record form's selector is an identity
    /// accessor (generated in `process_deriving`, where TFunctions exist).
    fn register_newtype(
        &mut self,
        name: &str,
        type_vars: &[String],
        con_name: Option<&str>,
        field: Option<&str>,
        inner: &Type,
    ) {
        self.register_kind(name, type_vars.len());
        // Record that this name is a newtype (a transparent, zero-cost wrapper)
        // so the FFI boundary check can distinguish it from a same-shaped `data`
        // type: a newtype crosses AS its single field, a `data` type would only
        // cross as an internal tagged table.
        self.newtype_types.insert(name.to_string());
        let (con_name, inner) = match con_name {
            Some(c) => (c.to_string(), inner),
            None => self.resolve_newtype_shorthand(name, inner),
        };
        let (tvars, result_type) = Self::data_result_type(name, type_vars);
        let inner_ty = self.ast_type_to_ty(inner);

        // Register the constructor: Con :: InnerType -> Name.
        // It shares the constructor namespace with data constructors, so
        // it goes through the same duplicate claim.
        let Some(con_key) = self.claim_constructor_name(&con_name, name, 1, 1) else { return };
        // The resolved shape, keyed by type name: the TModule newtype list
        // (codegen's transparency test is by CONSTRUCTOR key), the selector
        // generation and the deriving pass all read it instead of
        // re-deriving the split from the declaration.
        self.newtype_shapes.insert(
            name.to_string(),
            (con_key.clone(), inner.clone()),
        );
        // The record form's field is a field like a data type's: the one
        // component of the one constructor, for record construction,
        // patterns and update alike.
        self.type_cons.insert(name.to_string(), vec![con_key.clone()]);
        if let Some(field) = field {
            self.con_record_fields.insert(con_key.clone(), vec![field.to_string()]);
            self.record_fields.insert(field.to_string(), name.to_string());
        }
        self.constructors.insert(con_key.clone(), ConInfo {
            type_name: name.to_string(),
            variant_index: 1,
            total_variants: 1,
            infix: false,
            field_types: vec![inner_ty.clone()],
            type_vars: tvars.clone(),
            result_type: result_type.clone(),
            existential_vars: vec![],
            context: vec![],
        });
        self.env.insert(con_key, Scheme::poly(tvars, vec![], Ty::arrow(inner_ty, result_type)));
    }

    fn convert_data_def(&mut self, name: &str, type_vars: &[String], constructors: &[Constructor]) -> TDataDef {
        TDataDef {
            name: name.to_string(),
            type_vars: type_vars.to_vec(),
            is_luadict: self.luadict_types.contains(name),
            constructors: constructors.iter().map(|c| {
                TConstructor {
                    name: c.name.clone(),
                    tag: self.con_tag(c),
                    strict: c.strict.clone(),
                    fields: if c.gadt_type.is_some() {
                        // GADT: field types come from the registered ConInfo
                        let con_info = self.constructors.get(&c.name).unwrap();
                        TConFields::Positional(con_info.field_types.clone())
                    } else {
                        match &c.fields {
                            ConstructorFields::Positional(types) =>
                                TConFields::Positional(types.iter().map(|t| self.ast_type_to_ty(t)).collect()),
                            ConstructorFields::Named(fields) =>
                                TConFields::Named(fields.iter().map(|f| TRecordField {
                                    name: f.name.clone(),
                                    key: self.field_key(f),
                                    ty: self.ast_type_to_ty(&f.ty),
                                }).collect()),
                        }
                    },
                }
            }).collect(),
        }
    }

    /// The error to report for `name` when it is one of import
    /// resolution's placeholders for a reference that denotes nothing in
    /// its module's scope (see `ast::Resolution::scope_errors`).
    pub(super) fn scope_error(&self, name: &str) -> Option<DiagnosticKind> {
        Some(match self.resolution.scope_errors.get(name)? {
            ScopeError::Unbound(n) => DiagnosticKind::UnboundVariable(n.clone()),
            ScopeError::UnknownType(n) => DiagnosticKind::UnknownType(n.clone()),
            ScopeError::UnknownClass(n) => DiagnosticKind::Other(format!("Unknown typeclass '{n}'")),
            ScopeError::UnboundConstructor(n) => DiagnosticKind::UnboundConstructor(n.clone()),
            ScopeError::Explained { message, notes, .. } => DiagnosticKind::Scope {
                message: message.clone(),
                notes: notes.clone(),
            },
        })
    }

    /// The error for a constructor reference `name` with no registered
    /// constructor: import resolution's explanation when `name` is one of
    /// its placeholders, plain "unknown constructor" otherwise.
    pub(super) fn unbound_constructor(&self, name: &str) -> DiagnosticKind {
        self.scope_error(name).unwrap_or_else(|| DiagnosticKind::UnboundConstructor(name.to_string()))
    }

    /// The error for a class reference `name` naming no class: import
    /// resolution's explanation when `name` is one of its placeholders,
    /// plain "unknown typeclass" otherwise.
    pub(super) fn unknown_class(&self, name: &str) -> DiagnosticKind {
        self.scope_error(name)
            .unwrap_or_else(|| DiagnosticKind::Other(format!("Unknown typeclass '{name}'")))
    }

    /// The name `canonical` has in its own module's source (see
    /// `ast::Resolution::source_names`): what a Lua host, a runtime string
    /// or a reader of the program knows the declaration as.
    pub(super) fn source_name<'a>(&'a self, canonical: &'a str) -> &'a str {
        self.resolution.source_names.get(canonical).map(String::as_str).unwrap_or(canonical)
    }

    // --- Module checking (produces TIR) ---

    /// True when `name` is bound in the initial global environment — a
    /// compiler builtin (`error`, `seq`, `map`, `hmInsert`, …) or a builtin
    /// class method (`show`, `fmap`, `>>=`, …). Only meaningful on a fresh
    /// checker, before `check_module` has inserted source-level bindings.
    pub fn is_builtin(&self, name: &str) -> bool {
        self.env.lookup(name).is_some()
    }

    /// Every name the builtin environment provides, as `(values, types,
    /// constructors)` — the compiler-defined part of the implicit Prelude's
    /// scope (import resolution needs the whole Prelude scope by name).
    /// Only meaningful on a fresh checker, like `is_builtin`.
    pub fn builtin_names(&self) -> (Vec<String>, Vec<String>, Vec<String>) {
        let constructors: Vec<String> = self.constructors.keys().cloned()
            .chain(BOOL_CONSTRUCTORS.iter().map(|c| c.to_string()))
            .collect();
        let values: Vec<String> = self.env.iter()
            .map(|(name, _)| name.to_string())
            .filter(|name| !self.constructors.contains_key(name)
                && !BOOL_CONSTRUCTORS.contains(&name.as_str()))
            .collect();
        let types: Vec<String> = self.kinds.keys()
            .chain(self.type_aliases.keys())
            .chain(self.type_families.keys())
            .filter(|name| !name.starts_with('\''))
            .cloned()
            .collect();
        (values, types, constructors)
    }

    /// The builtin classes with their methods, and the type of each
    /// builtin constructor: what import resolution needs to know of the
    /// builtin environment to select a class's methods or a type's
    /// constructors by `C(..)` / `T(..)` in an `import Prelude` form. Only
    /// meaningful on a fresh checker, like `is_builtin`.
    /// The registered class `name` (on a fresh checker: a builtin class).
    pub fn class_info(&self, name: &str) -> Option<&ClassInfo> {
        self.classes.get(name)
    }

    pub fn builtin_members(&self) -> (Vec<(String, Vec<String>)>, Vec<(String, String)>) {
        let classes = self.classes.iter()
            .map(|(name, ci)| (name.clone(), ci.methods.iter().map(|(m, _)| m.clone()).collect()))
            .collect();
        let constructors = self.constructors.iter()
            .map(|(name, ci)| (name.clone(), ci.type_name.clone()))
            .chain(BOOL_CONSTRUCTORS.iter().map(|c| (c.to_string(), "Bool".to_string())))
            .collect();
        (classes, constructors)
    }

    /// Declare how many leading declarations of the module about to be checked
    /// belong to the implicit Prelude (see `prelude_decl_count`). Errors
    /// raised inside that region are tagged [`Diagnostic::baseline`].
    pub fn set_prelude_decl_count(&mut self, count: usize) {
        self.prelude_decl_count = count;
    }

    /// Check a module, with orphan instance detection.
    /// `local_start` is the index into `module.decls` where locally-defined
    /// declarations begin (everything before is prelude or imported).
    pub fn check_module_with_local_start(&mut self, module: &mut Module, local_start: usize) -> TModule {
        // Collect names defined locally (classes and types)
        let mut local_classes: HashSet<String> = HashSet::new();
        let mut local_types: HashSet<String> = HashSet::new();
        for decl in &module.decls[local_start..] {
            match decl {
                Decl::ClassDecl { name, .. } => { local_classes.insert(name.clone()); }
                Decl::DataDef { name, .. } => { local_types.insert(name.clone()); }
                Decl::NewtypeDef { name, .. } => { local_types.insert(name.clone()); }
                _ => {}
            }
        }
        self.local_classes = local_classes;
        self.local_types = local_types;
        self.orphan_check_enabled = true;
        self.local_decl_start = local_start;
        self.check_module(module)
    }

    /// Check a whole module, producing its TIR. The passes below run in a
    /// FIXED order; each is a named method whose doc comment states what it
    /// needs from the passes before it and what it provides to the ones
    /// after. Do not reorder the calls without re-reading those contracts.
    pub fn check_module(&mut self, module: &mut Module) -> TModule {
        self.resolution = module.resolution.clone();
        self.decl_spans = module.decls.iter().map(Decl::span).collect();

        self.preregister_families_and_aliases(module);
        self.scan_promotable_kinds(module);

        // Pass 1a: infer the kind of everything the module declares at the
        // type level (data, newtype, alias, type family), solving all their
        // constraints together so mutual recursion and cross-references
        // work, in dependency order so that a disagreement is reported at
        // the declaration that uses a type, not at the type.
        // Must run before pass 1: registration converts field types with
        // these kinds in place, and every later kind check reads this table.
        // Silent — ill-kinded declarations are reported by pass 2b.
        self.infer_declared_kinds(&module.decls);

        self.register_type_declarations(module);

        // Every constructor's fields are known from here on, and nothing
        // has looked at a pattern yet: record patterns become the
        // positional patterns they stand for (see `records.rs`), so every
        // pass below — exhaustiveness, inference, and all that follows the
        // checker — works on constructor patterns only.
        self.lower_record_patterns(module);
        let module = &*module;

        // Pass 1b: infer the type-variable kind of every class the module
        // declares, superclasses before the classes that build on them
        // wherever they are declared (see `infer_class_kinds`). Runs after
        // pass 1 so method signatures can look up data-type kinds, and
        // before pass 2 so `register_class` and every instance-head kind
        // check read the finalized `class_kinds` table. Silent — an
        // inconsistent class is reported by pass 2b.
        self.infer_class_kinds(&module.decls);

        self.register_classes_and_families(module);
        self.validate_declaration_types(module);

        let (sigs, ffi_info) = self.collect_signatures(module);

        // Collect names that have function bodies
        let mut defined_fns: HashSet<String> = HashSet::new();
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            if let Decl::FunDef { name, .. } = decl {
                defined_fns.insert(name.clone());
            }
        }
        self.clear_decl_position();

        self.preregister_signatures(&sigs);
        self.prescan_json_instances(module);

        let mut instance_fns = self.process_deriving(module);
        self.check_instance_decls(module, &mut instance_fns);

        let mut data_defs = Vec::new();
        let mut functions = Vec::new();
        // Every data type, newtype and deriving is registered by now: fix
        // the boundary's view of the named types before the first boundary
        // signature is read.
        self.boundary = std::rc::Rc::new(self.boundary_types());
        self.generate_ffi_functions(&sigs, &ffi_info, &defined_fns, &mut functions);
        self.reject_bodyless_signatures(&sigs, &ffi_info, &defined_fns);

        let (has_main, exports, constrained_exports) =
            self.check_functions_and_exports(module, &sigs, &mut data_defs, &mut functions);

        let record_accessors = self.define_selectors(&mut functions);

        // Reject exports whose signature uses a type that cannot cross the FFI
        // boundary (a polymorphic value, a constrained/dictionary type, a
        // region-scoped ST handle, an inbound IO action, …). Runs on the FINAL
        // resolved function types — exactly the `export_types` codegen marshals
        // from — so the error is raised before codegen ever emits a broken
        // (undefined-at-the-boundary) conversion.
        self.validate_export_types(&exports, &functions, &constrained_exports);

        let newtypes = self.collect_newtype_keys(module);
        let mut newtype_types: Vec<String> = self.newtype_types.iter().cloned().collect();
        newtype_types.sort();

        let source_names = self.resolution.source_names.clone();

        // Constructor strictness becomes explicit evaluation here, on the
        // complete checked module — user code and every derived instance
        // alike — so no later stage has to know that a constructor can be
        // strict (see strict_fields.rs).
        crate::strict_fields::lower(TModule { data_defs, dropped_data_defs: vec![], functions, instance_fns, has_main, exports, source_names, record_accessors, newtypes, dropped_newtypes: vec![], newtype_types, boundary: self.boundary.clone(), passes_run: vec![] })
    }

    /// Register type families and aliases and lower the families to `Ty`
    /// form BEFORE anything converts a type: the eager (concrete) family
    /// reduction in `ast_type_to_ty` now goes through the shared iterative
    /// normalizer, which needs `ty_families` populated. (Both are also
    /// re-registered in passes 1/2 — idempotent — where they logically
    /// belong; this early pass only makes reduction available from the very
    /// first `ast_type_to_ty`, e.g. a data field of family type in pass 1.)
    fn preregister_families_and_aliases(&mut self, module: &Module) {
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            match decl {
                Decl::TypeFamily { name, params, equations, .. } => {
                    self.register_type_family(name, params, equations);
                }
                Decl::TypeAlias { name, params, ty, .. } => {
                    self.type_aliases.insert(name.clone(), (params.clone(), ty.clone()));
                }
                _ => {}
            }
        }
        self.clear_decl_position();
        self.build_ty_families();
    }

    /// Determine which data types promote to a REAL kind (DataKinds): the
    /// parameterless, non-GADT, non-existential ones — so the promoted kind
    /// is monomorphic (`Nat`, `Color`, …). Must run BEFORE
    /// `infer_declared_kinds` (pass 1a) and pass 1, and registers the
    /// promoted constructor kinds immediately, so the kind-inference prepass
    /// can infer an index variable's kind from a promoted constructor in a
    /// GADT return type (`n : Nat` from `Vec 'Z a`).
    fn scan_promotable_kinds(&mut self, module: &Module) {
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            if let Decl::DataDef { name, type_vars, constructors, .. } = decl {
                let promotable = type_vars.is_empty()
                    && constructors.iter().all(|c|
                        c.gadt_type.is_none() && c.existential_vars.is_empty()
                            && c.existential_constraints.is_empty());
                if promotable {
                    self.promotable_kinds.insert(name.clone());
                }
            }
        }
        self.clear_decl_position();
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            if let Decl::DataDef { name, constructors, .. } = decl {
                if self.promotable_kinds.contains(name) {
                    for con in constructors {
                        let kind = self.promoted_constructor_kind(con, name);
                        self.kinds.insert(format!("'{}", con.name), kind);
                    }
                }
            }
        }
        self.clear_decl_position();
    }

    /// Pass 1: register type aliases, data types, and newtypes.
    /// Type aliases must be registered first so that data constructors
    /// referencing aliases (e.g. `data Foo = Foo MyAlias`) expand correctly.
    fn register_type_declarations(&mut self, module: &Module) {
        // Duplicate TYPE-constructor declarations (data/newtype/alias
        // sharing one name): registration is last-writer-wins, so two
        // declarations silently merged into one constructor universe and
        // one instance slot — a match covering the first `data T`'s
        // constructors was reported non-exhaustive, demanding the SECOND
        // declaration's (F12; GHC rejects with "Multiple declarations").
        // Import resolution gives every module's types their own canonical
        // names (and the entry module's a name of its own where it would
        // meet a Prelude type's), so only two declarations of ONE module
        // can meet here. The Prelude's own declarations are not checked.
        {
            let mut seen: HashMap<String, &'static str> = HashMap::new();
            for (i, decl) in module.decls.iter().enumerate() {
                if i < self.prelude_decl_count {
                    continue;
                }
                let (name, what) = match decl {
                    Decl::DataDef { name, .. } => (name, "data type"),
                    Decl::NewtypeDef { name, .. } => (name, "newtype"),
                    Decl::TypeAlias { name, .. } => (name, "type alias"),
                    _ => continue,
                };
                self.set_decl_position(i);
                if let Some(prev) = seen.insert(name.clone(), what) {
                    self.push_error_ctx_note(
                        DiagnosticKind::Other(format!(
                            "Multiple declarations of type '{}'", name)),
                        format!("declaration of '{}'", name),
                        format!(
                            "'{}' is declared here as a {} and earlier as a {}. \
                             Two type declarations under one name in one module \
                             would silently share one constructor universe and \
                             one instance slot — a match over either type would \
                             demand the other's constructors. Rename one of them.",
                            name, what, prev),
                    );
                }
            }
        }
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            if let Decl::TypeAlias { name, params, ty, .. } = decl {
                self.type_aliases.insert(name.clone(), (params.clone(), ty.clone()));
            }
        }
        self.clear_decl_position();
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            match decl {
                Decl::DataDef { name, type_vars, constructors, .. } => {
                    self.register_data_type(name, type_vars, constructors);
                }
                Decl::NewtypeDef { name, type_vars, con_name, field, inner, .. } => {
                    self.register_newtype(name, type_vars, con_name.as_deref(), field.as_deref(), inner);
                }
                _ => {}
            }
        }
        self.clear_decl_position();
    }

    /// Pass 2: register typeclass declarations and type families (and the
    /// aliases once more — idempotent re-registration, see
    /// `preregister_families_and_aliases`).
    fn register_classes_and_families(&mut self, module: &Module) {
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            match decl {
                Decl::ClassDecl { name, type_var, superclasses, methods, .. } => {
                    let in_prelude = decl_idx < self.prelude_decl_count;
                    self.register_class(name, type_var, superclasses, methods, in_prelude);
                }
                Decl::TypeFamily { name, params, equations, .. } => {
                    self.register_type_family(name, params, equations);
                }
                Decl::TypeAlias { name, params, ty, .. } => {
                    self.type_aliases.insert(name.clone(), (params.clone(), ty.clone()));
                }
                _ => {}
            }
        }
        self.clear_decl_position();
    }

    /// Pass 2b: validate every type reference in declarations. All names a
    /// type reference can legitimately use are registered by now (builtins,
    /// data/newtypes from pass 1, aliases and families from pass 2), so a
    /// name in none of those tables is undefined and is rejected here.
    /// This must run before deriving (pass 4a) and instance checking so an
    /// undefined type is reported as "unknown type" instead of surfacing
    /// later as a misleading missing-instance error.
    fn validate_declaration_types(&mut self, module: &Module) {
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            match decl {
                Decl::DataDef { name, type_vars, constructors, .. } => {
                    let ctx = format!("the definition of data type '{}'", name);
                    for con in constructors {
                        // The constructor's context: `forall a. Show a
                        // => …`, or a GADT signature's. (register_data_type
                        // ran in pass 1, before the classes existed.)
                        if let Some(gadt_ty) = &con.gadt_type {
                            let (gadt_constraints, args, result, _) =
                                self.analyze_gadt_signature(gadt_ty);
                            let con_vars: HashSet<String> = args.iter().chain(std::iter::once(&result))
                                .flat_map(|t| t.free_vars()).map(|v| v.name).collect();
                            self.validate_constructor_context(&con.name, &gadt_constraints, &con_vars, &ctx);
                            // A GADT signature scopes its own type variables
                            // (the header parameters are arity markers), so
                            // it is checked as a standalone complete type.
                            self.check_type_kind(gadt_ty, &ctx);
                            continue;
                        }
                        // All of one constructor's fields share a scope: the
                        // data parameters come in at their inferred kinds
                        // (higher-kinded parameters included), and the
                        // constructor's existential variables must be used
                        // at one consistent kind across its fields.
                        let field_types: Vec<&Type> = match &con.fields {
                            ConstructorFields::Positional(tys) => tys.iter().collect(),
                            ConstructorFields::Named(fields) =>
                                fields.iter().map(|f| &f.ty).collect(),
                        };
                        if !con.existential_constraints.is_empty() {
                            let mut con_vars: HashSet<String> = type_vars.iter().cloned().collect();
                            for ft in &field_types {
                                con_vars.extend(self.ast_type_to_ty(ft).free_vars().into_iter().map(|v| v.name));
                            }
                            self.validate_constructor_context(
                                &con.name, &con.existential_constraints, &con_vars, &ctx);
                        }
                        let params = self.param_kind_seed(name, type_vars);
                        self.check_constructor_kinds(&field_types, params, &ctx);
                    }
                }
                Decl::NewtypeDef { name, type_vars, .. } => {
                    let ctx = format!("the definition of newtype '{}'", name);
                    // Validate the RESOLVED wrapped type: `newtype Rad =
                    // MkRad Double` settled to constructor MkRad wrapping
                    // Double in registration (resolve_newtype_shorthand), so
                    // the head that is no type is never validated as one.
                    // A registration that failed already reported.
                    let Some((_, inner)) = self.newtype_shapes.get(name).cloned() else {
                        continue;
                    };
                    let params = self.param_kind_seed(name, type_vars);
                    self.check_constructor_kinds(&[&inner], params, &ctx);
                }
                Decl::TypeAlias { name, params, ty, .. } => {
                    self.check_alias_kinds(
                        name,
                        params,
                        ty,
                        &format!("the definition of type alias '{}'", name),
                    );
                }
                Decl::ClassDecl { name, type_var, methods, .. } => {
                    // Each method is checked with the class variable at the
                    // class's inferred kind, so a method that disagrees with
                    // its siblings is the one that gets the error.
                    for method in methods {
                        self.check_class_method_kind(
                            name,
                            type_var,
                            &method.ty,
                            &format!("the signature of method '{}' in class '{}'", method.name, name),
                        );
                    }
                }
                Decl::InstanceDecl { class_name, target_type, context, .. } => {
                    // The head must have the class variable's kind, and the
                    // context must use the head's variables consistently.
                    self.check_instance_kind(class_name, target_type, context);
                }
                Decl::TypeFamily { name, equations, .. } => {
                    let ctx = format!("the definition of type family '{}'", name);
                    self.check_family_equations(name, equations, &ctx);
                    self.check_family_kinds(name, equations, &ctx);
                }
                _ => {}
            }
        }
        self.clear_decl_position();
    }

    /// Pass 3: collect type signatures and FFI info. Also kind-checks every
    /// signature (and export signature) and extracts each constrained
    /// function's declared class context into `fn_contexts` before
    /// `ast_type_to_ty` discards the constraints.
    fn collect_signatures(
        &mut self,
        module: &Module,
    ) -> (HashMap<String, Ty>, HashMap<String, (String, FfiKind)>) {
        let mut sigs: HashMap<String, Ty> = HashMap::new();
        let mut ffi_info: HashMap<String, (String, FfiKind)> = HashMap::new();
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            // An export signature is a type the user wrote too; it must be a
            // well-kinded complete type just like an ordinary signature.
            if let Decl::ExportSig { name, ty, .. } = decl {
                self.check_type_kind(ty, &format!("the export signature for '{}'", name));
            }
            if let Decl::TypeSig { name, ty, .. } = decl {
                self.sig_decls.insert(name.clone(), decl_idx);
                // Kind-check the type signature (also rejects unknown type names)
                self.check_type_kind(ty, &format!("the type signature for '{}'", name));
                // Extract FFI info before reducing the type
                if let Some(info) = extract_ffi_info(ty) {
                    ffi_info.insert(name.clone(), info);
                }
                // Extract typeclass constraints before ast_type_to_ty discards them
                {
                    let (constraints, _) = ty.signature_context();
                    let declared: Vec<(String, Ty)> = constraints.iter()
                        .map(|c| (c.class_name.clone(), self.ast_type_to_ty(&c.type_arg)))
                        .collect();
                    if !declared.is_empty() {
                        self.fn_contexts.insert(name.clone(),
                            FnContext { declared, ..FnContext::default() });
                    }
                }
                let mut resolved = self.ast_type_to_ty(ty);
                // A quantifier written on an FFI import binds what an
                // unwritten one binds (`forall s. Number -> LuaPure "math.sin"
                // Number` is `Number -> LuaPure "math.sin" Number`): an
                // import's variables are generalized where its scheme is
                // registered, as an ordinary signature's are. Left on the
                // type, the quantifier hid the arrows from everything that
                // reads the import's arity — the generated wrapper took no
                // arguments and was emitted as a constant read (Q25).
                if ffi_info.contains_key(name) {
                    while let Ty::Forall(_, inner) = resolved {
                        resolved = *inner;
                    }
                }
                sigs.insert(name.clone(), resolved);
            }
        }
        self.clear_decl_position();
        (sigs, ffi_info)
    }

    /// Pre-register all function signatures BEFORE deriving and instance
    /// checking. Mutually recursive functions need to see each other, and
    /// instance method bodies (pass 4b) are type-checked before function
    /// definitions (pass 6), so without this an instance method could not
    /// call any top-level function — e.g. a FromJSON instance written in
    /// terms of the JSON module's decoder combinators.
    fn preregister_signatures(&mut self, sigs: &HashMap<String, Ty>) {
        for (name, ty) in sigs {
            // A signature with a class context is registered the way
            // `check_function` will register it again: over freshened
            // variables, with the context in that same spelling
            // (`FnContext::at_use`). A use is checked against whichever
            // scheme is in the environment when it is reached, and owes
            // the context in either case — also the use that comes before
            // the function's own definition in the module, or from the
            // other half of a mutual recursion. With the context recorded
            // only once the function had been checked, such a use emitted
            // no wanted at all, and a constraint nobody had asked for was
            // nobody's to refuse (`main = putStrLn (h id)` above `h :: Show
            // a => a -> String`).
            let declared = self.fn_contexts.get(name)
                .map(|cx| cx.declared.clone())
                .unwrap_or_default();
            if declared.is_empty() {
                let scheme = self.generalize(&self.env, ty);
                self.env.insert(name.clone(), scheme);
                continue;
            }
            let (fresh_ty, renames) = self.freshen_sig_type_mapped(ty);
            let at_use = Self::context_at_use(&declared, &fresh_ty, &renames);
            if let Some(cx) = self.fn_contexts.get_mut(name) {
                cx.at_use = at_use;
            }
            let scheme = self.generalize(&self.env, &fresh_ty);
            self.env.insert(name.clone(), scheme);
        }
    }

    /// A declared context (`FnContext::declared`) re-expressed over the
    /// freshened variables of the signature's scheme (`FnContext::at_use`):
    /// each source variable of a constraint argument becomes the ACTUAL
    /// freshened `TyVar` of `fresh_ty` — not just a renamed string — so a
    /// caller can match the constraint to the type it instantiates the
    /// function at. A variable not in `renames` was already fresh in the
    /// signature (an instance method's: `check_instance` alpha-renames the
    /// instance's variables before specializing the method type, and
    /// declares the instance context over those same names); one that does
    /// not occur in the type is left as written.
    pub(super) fn context_at_use(
        declared: &[(String, Ty)],
        fresh_ty: &Ty,
        renames: &HashMap<String, String>,
    ) -> Vec<(String, Ty)> {
        let name_to_var: HashMap<String, TyVar> = fresh_ty.free_vars()
            .into_iter().map(|v| (v.name.clone(), v)).collect();
        declared.iter()
            .map(|(cls, arg)| {
                let mut t = arg.clone();
                for sv in t.free_vars() {
                    let fresh_name = renames.get(&sv.name).unwrap_or(&sv.name);
                    if let Some(tv) = name_to_var.get(fresh_name) {
                        t = t.apply_subst(&Subst::singleton(sv, Ty::Var(tv.clone())));
                    }
                }
                (cls.clone(), t)
            })
            .collect()
    }

    /// Collect the sets of types that will carry a ToJSON / FromJSON
    /// instance once the whole module is processed (see `fromjson_types`
    /// and `tojson_types`). Runs before deriving (pass 4a) so a derived
    /// codec can reference the codec of a type declared later in the module
    /// (mutual recursion), whose instance is not registered yet when the
    /// earlier derive is generated.
    fn prescan_json_instances(&mut self, module: &Module) {
        self.fromjson_types.clear();
        self.tojson_types.clear();
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            match decl {
                Decl::DataDef { name, deriving, .. } => {
                    if deriving.iter().any(|c| self.derivable(c) == Some("FromJSON")) {
                        self.fromjson_types.insert(name.clone());
                    }
                    if deriving.iter().any(|c| self.derivable(c) == Some("ToJSON")) {
                        self.tojson_types.insert(name.clone());
                    }
                }
                Decl::InstanceDecl { class_name, target_type, .. }
                    if matches!(self.derivable(class_name), Some("FromJSON" | "ToJSON")) => {
                    if let Some(head) = Self::type_head_name(target_type) {
                        if self.derivable(class_name) == Some("FromJSON") {
                            self.fromjson_types.insert(head);
                        } else {
                            self.tojson_types.insert(head);
                        }
                    }
                }
                _ => {}
            }
        }
        self.clear_decl_position();
    }

    /// Pass 4a: process deriving clauses first (so derived instances are
    /// available when checking explicit instances with superclass
    /// constraints). Also rejects `as` field/constructor renames on types
    /// that derive none of the classes that could give the rename a meaning.
    /// Returns the derived instance method implementations.
    fn process_deriving(&mut self, module: &Module) -> Vec<TFunction> {
        let mut instance_fns = Vec::new();
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            if let Decl::DataDef { name, type_vars, constructors, deriving, .. } = decl {
                // A field-key rename (`field as "key" :: T`) gives the field
                // one shared EXTERNAL name: the key in the runtime Lua table
                // that `deriving (LuaDict)` lays the record out as, the
                // JSON object key of a derived ToJSON/FromJSON codec, and the
                // `selName` a derived Generic representation reflects (which
                // user-written generic codecs key on). Without any of those
                // derivings the record never crosses a boundary that keys by
                // name, so the rename would be silently meaningless. Reject
                // it instead.
                let derives = |checker: &Self, classes: &[&str]| deriving.iter()
                    .any(|c| checker.derivable(c).is_some_and(|d| classes.contains(&d)));
                if !derives(self, &["LuaDict", "ToJSON", "FromJSON", "Generic"]) {
                    for con in constructors {
                        if let ConstructorFields::Named(fields) = &con.fields {
                            for field in fields {
                                if let Some(key) = &field.external_key {
                                    self.push_error_ctx_note(
                                        DiagnosticKind::Other(format!(
                                            "Field '{}' of '{}' is renamed with `as \"{}\"`, but '{}' derives none of LuaDict, ToJSON, FromJSON or Generic: the rename only changes the field's external name — the key in the runtime Lua table of a LuaDict record, the JSON object key of a derived ToJSON/FromJSON codec, and the selName of a derived Generic representation — and without one of those derivings there is nothing the rename could apply to",
                                            field.name, name, key, name,
                                        )),
                                        format!("data {}", name),
                                        "`as` field renaming is a mata-ll extension with no GHC equivalent; add `deriving (LuaDict)`, `deriving (ToJSON)`, `deriving (FromJSON)` or `deriving (Generic)`, or drop the rename.",
                                    );
                                }
                            }
                        }
                    }
                }
                // A constructor rename (`Con field-types as "name"`) gives
                // the constructor an external TAG. Three derivings give that
                // tag a meaning: a ToJSON/FromJSON codec writes and reads it
                // to tell the constructors of a sum type apart at the JSON
                // boundary; a derived Generic representation reflects it as
                // `conName`; and `deriving (LuaDict)` on an all-nullary sum
                // type makes the tag the constructor's runtime string at the
                // Lua boundary. Absent all of them, nothing names the
                // constructor externally (an ADT with fields is a positional
                // integer tag, not a name), so the rename would be silently
                // meaningless — reject it instead.
                let is_luadict_enum = derives(self, &["LuaDict"])
                    && constructors.iter().all(|c| c.is_nullary());
                if !derives(self, &["ToJSON", "FromJSON", "Generic"]) && !is_luadict_enum {
                    for con in constructors {
                        if let Some(ext) = &con.external_name {
                            self.push_error_ctx_note(
                                DiagnosticKind::Other(format!(
                                    "Constructor '{}' of '{}' is renamed with `as \"{}\"`, but '{}' derives none of ToJSON, FromJSON or Generic, nor is it an all-nullary type deriving LuaDict: the rename only changes the constructor's external tag — the string a derived JSON codec or a LuaDict string-enum uses to tell the constructors apart, and the conName of a derived Generic representation — and without one of those there is nothing the rename could apply to",
                                    con.name, name, ext, name,
                                )),
                                format!("data {}", name),
                                "`as` constructor renaming is a mata-ll extension with no GHC equivalent; on a type with fields it never affects the Lua side (at the Lua boundary such a constructor is a positional integer tag, not a name). Add `deriving (ToJSON)`, `deriving (FromJSON)` or `deriving (Generic)`, or make an all-nullary sum type `deriving (LuaDict)` so its constructors become Lua strings, or drop the rename.",
                            );
                        }
                    }
                }
                for class in deriving {
                    let derived = self.derive_instance(class, name, type_vars, constructors);
                    instance_fns.extend(derived);
                }
            }
            if let Decl::NewtypeDef { name, type_vars, field, inner, deriving, .. } = decl {
                let Some((con_key, _)) = self.newtype_shapes.get(name).cloned() else {
                    continue; // registration failed and reported
                };
                // Record-form selector: an identity accessor, emitted as
                // `sel (C x) = x` — well-typed TIR whose constructor match
                // codegen's newtype transparency erases, so the compiled
                // function IS the identity (and DCE drops it when unused).
                if let Some(sel) = field {
                    let inner_ty = self.ast_type_to_ty(inner);
                    let (tvars, result_type) = Self::data_result_type(name, type_vars);
                    let sel_ty = Ty::arrow(result_type, inner_ty.clone());
                    self.env.insert(sel.clone(), Scheme::poly(tvars, vec![], sel_ty.clone()));
                    instance_fns.push(TFunction {
                        name: sel.clone(),
                        ty: sel_ty,
                        clauses: vec![TClause {
                            span: None,
                            patterns: vec![TPattern::ctor(
                                con_key.clone(),
                                vec![TPattern::Var("_nw".to_string(), inner_ty.clone())],
                            )],
                            guards: vec![],
                            body: Some(TExpr::new(
                                TExprKind::Var("_nw".to_string()),
                                inner_ty,
                            )),
                            where_binds: vec![],
                        }],
                        specialized: false,
                        spec_origin: None,
                        dict_params: vec![],
                        derived_strict: false,
                    });
                }
                // Deriving on a newtype: GHC derives by its stock rules
                // for a newtype exactly as for a `data` type with that one
                // constructor, so every derive runs over the synthetic
                // single-constructor shape — Show prints the constructor
                // (`MkRad 1.5`, the record form `Age {unAge = 7}`),
                // Eq/Ord/Bounded/Functor go through the field, Enum is
                // refused as for any constructor with a field, Generic
                // and the JSON codecs see one constructor of one field.
                // The generated code only ever matches and applies the
                // constructor, which codegen erases.
                //
                // One class has no meaning here: LuaDict is a statement
                // about the runtime layout (a table keyed by field name),
                // and a newtype has no layout of its own.
                let fields = match field {
                    Some(sel) => ConstructorFields::Named(vec![RecordField {
                        name: sel.clone(),
                        external_key: None,
                        ty: inner.clone(),
                    }]),
                    None => ConstructorFields::Positional(vec![inner.clone()]),
                };
                // The synthetic Constructor carries the registered key,
                // like a data declaration's after resolution; the
                // derivings display its source name.
                let con = Constructor {
                    span: None,
                    name: con_key.clone(),
                    external_name: None,
                    fields,
                    gadt_type: None,
                    existential_vars: vec![],
                    existential_constraints: vec![],
                    strict: vec![],
                    declared_infix: false,
                    fixity: None,
                };
                for class in deriving {
                    if self.derivable(class) == Some("LuaDict") {
                        self.push_error_ctx_note(
                            DiagnosticKind::Other(format!(
                                "Cannot derive 'LuaDict' for newtype '{}': a newtype is its \
                                 wrapped type at runtime, so there is no record of its own \
                                 to lay out as a Lua table",
                                self.source_name(name),
                            )),
                            format!("newtype {name}"),
                            "LuaDict is a mata-ll deriving with no GHC counterpart: it makes \
                             a `data` record a table keyed by field name at the Lua boundary. \
                             Declare the type with `data` to give it that layout.",
                        );
                        continue;
                    }
                    // GHC2021 turns on GeneralizedNewtypeDeriving, and
                    // with it GHC gives a newtype ANY class its wrapped
                    // type has, by reusing that instance. Here Eq and Ord
                    // are the wrapped type's instance (GHC coerces those
                    // two in every language mode, see `newtype_method`)
                    // and the other derivable classes follow the
                    // one-constructor rules, which give GHC's results;
                    // a class outside that set is refused with that
                    // reason, not with the `data` one.
                    let derivable = self.derivable(class);
                    if matches!(derivable, Some("Enum") | None) && self.scope_error(class).is_none() {
                        let shown = self.source_name(name).to_string();
                        self.push_error_ctx_note(
                            DiagnosticKind::Other(format!(
                                "Cannot derive '{}' for newtype '{}': {}",
                                self.source_name(class), shown,
                                if derivable.is_some() {
                                    "mata-ll derives a newtype's Enum by the rules for a data \
                                     type with one constructor, and those rules give Enum to \
                                     enumerations only (constructors without fields)"
                                } else {
                                    "mata-ll's deriving rules for a newtype cover Show, Eq, Ord, \
                                     Bounded, Functor, Generic, ToJSON and FromJSON, and no \
                                     other class"
                                },
                            )),
                            format!("newtype {name}"),
                            format!(
                                "GHC accepts this deriving: GHC2021 turns on \
                                 GeneralizedNewtypeDeriving, under which a newtype reuses \
                                 the instance of the type it wraps. mata-ll has no newtype \
                                 deriving; write `instance {} {}` by unwrapping the \
                                 constructor and calling the wrapped type's methods.",
                                self.source_name(class),
                                if type_vars.is_empty() { shown.clone() } else { format!("({} …)", shown) },
                            ),
                        );
                        continue;
                    }
                    // A codec of a newtype is the wrapped type's codec
                    // (what newtype deriving gives aeson's classes under
                    // GHC2021): the positional form, whose one field is
                    // written bare — never the record form's object, even
                    // for `newtype N = N { unN :: T }`.
                    let positional;
                    let con = if matches!(derivable, Some("ToJSON" | "FromJSON")) {
                        positional = Constructor {
                            fields: ConstructorFields::Positional(vec![inner.clone()]),
                            ..con.clone()
                        };
                        &positional
                    } else {
                        &con
                    };
                    let mut derived = self.derive_instance(
                        class, name, type_vars, std::slice::from_ref(con));
                    // Matching a newtype constructor evaluates nothing
                    // (`case undefined of N _ -> 1` is 1), so no derived
                    // method of a newtype forces an operand by its own
                    // construction: `N x == N y` is `x == y`, exactly as
                    // strict as the field's `==`. The generators' claims
                    // (`derived_strict`) are about `data` constructors;
                    // here the analysis reads each row off the body.
                    for f in &mut derived {
                        f.derived_strict = false;
                    }
                    instance_fns.extend(derived);
                }
            }
        }
        self.clear_decl_position();
        instance_fns
    }

    /// Pass 4b: register and check explicit instance declarations.
    /// Registration runs over ALL instance decls before any method body is
    /// checked: instances are globally visible, so a body may use its own
    /// instance (`show l` on the sub-`Tree a` inside `instance Show a =>
    /// Show (Tree a)`) or one declared later in the module. Appends the
    /// checked method implementations to `instance_fns`, after the derived
    /// ones from pass 4a.
    fn check_instance_decls(&mut self, module: &Module, instance_fns: &mut Vec<TFunction>) {
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            if let Decl::InstanceDecl { class_name, target_type, context, methods, .. } = decl {
                self.preregister_instance(class_name, target_type, context, methods);
            }
        }
        self.clear_decl_position();
        // Every instance of the module is registered now — pass 4a's
        // derived ones and the written heads above — so the derived
        // instances' superclass and field requirements can be decided.
        self.check_derived_obligations();
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            self.set_decl_position(decl_idx);
            if let Decl::InstanceDecl { class_name, target_type, context, methods, .. } = decl {
                let ifns = self.check_instance(class_name, target_type, context, methods);
                instance_fns.extend(ifns);
            }
        }
        self.clear_decl_position();
    }

    /// Pass 5: generate FFI functions (type sigs with LuaPure/LuaIO and no
    /// body), validating their callback and marshalled types, and register
    /// their schemes in the environment. Appends to `functions` in sorted
    /// name order: ffi_info is a HashMap, and this order determines the
    /// order FFI functions are emitted (and their __mll_fn slots assigned).
    fn generate_ffi_functions(
        &mut self,
        sigs: &HashMap<String, Ty>,
        ffi_info: &HashMap<String, (String, FfiKind)>,
        defined_fns: &HashSet<String>,
        functions: &mut Vec<TFunction>,
    ) {
        let mut ffi_names: Vec<&String> = ffi_info.keys().collect();
        ffi_names.sort();
        for name in ffi_names {
            let (lua_name, ffi_kind) = &ffi_info[name];
            if !defined_fns.contains(name)
                && let Some(ty) = sigs.get(name) {
                    self.at_signature_of(name, |ck| ck.validate_ffi_callbacks(name, ty));
                    // The import's declared signature as the boundary reads
                    // it: validated here (an argument or result whose type
                    // has no boundary form is rejected), and carried on the
                    // generated host call, where codegen converts by it.
                    let (arg_tys, res) = ty.peel_arrows();
                    let arg_tys: Vec<Ty> = arg_tys.into_iter().cloned().collect();
                    let sig = std::rc::Rc::new(crate::boundary::ImportSig::declare(
                        name,
                        lua_name,
                        &self.boundary,
                        &arg_tys,
                        crate::boundary::call_payload(crate::boundary::CallForm::Plain, res),
                        ffi::ffi_call_payload(*ffi_kind, res),
                    ));
                    self.at_signature_of(name, |ck| ck.validate_ffi_import_types(name, *ffi_kind, &sig, res));
                    let ffi_fn = self.generate_ffi_function(name, lua_name, *ffi_kind, ty, sig);
                    functions.push(ffi_fn);
                    // Register in env
                    let scheme = self.generalize(&self.env, ty);
                    self.env.insert(name.clone(), scheme);
                }
        }
    }

    /// Reject type signatures that have no accompanying definition and are
    /// not FFI bindings. Without this, `foo :: Int` with no body silently
    /// compiles to a nil value that errors only when forced at runtime — a
    /// soundness hole (the type promises a value the program never provides).
    /// Body-less signatures are legitimate only for FFI declarations
    /// (LuaPure/LuaIO/LuaIterator/LuaTry), which `ffi_info` tracks.
    fn reject_bodyless_signatures(
        &mut self,
        sigs: &HashMap<String, Ty>,
        ffi_info: &HashMap<String, (String, FfiKind)>,
        defined_fns: &HashSet<String>,
    ) {
        let mut undefined_sigs: Vec<&String> = sigs.keys()
            .filter(|name| !defined_fns.contains(*name) && !ffi_info.contains_key(*name))
            .collect();
        undefined_sigs.sort();
        for name in undefined_sigs {
            // At the signature.
            self.at_signature_of(name, |ck| ck.push_error_ctx(
                DiagnosticKind::Other(format!(
                    "Type signature for '{}' has no accompanying definition", name)),
                format!("signature '{}'", name),
            ));
        }
    }

    /// Pass 6: collect exports and check function definitions, converting
    /// data definitions to TIR along the way. Returns
    /// `(has_main, exports, constrained_exports)`; `constrained_exports`
    /// are exports already rejected here for carrying a class constraint —
    /// the structural boundary check (`validate_export_types`) skips them
    /// so their type variable is not reported a second time.
    fn check_functions_and_exports(
        &mut self,
        module: &Module,
        sigs: &HashMap<String, Ty>,
        data_defs: &mut Vec<TDataDef>,
        functions: &mut Vec<TFunction>,
    ) -> (bool, Vec<String>, Vec<String>) {
        let mut has_main = false;
        let mut exports = Vec::new();
        let mut constrained_exports: Vec<String> = Vec::new();
        for (decl_idx, decl) in module.decls.iter().enumerate() {
            // Constructor references in local bodies resolve to local
            // (possibly shadowing) constructors; non-local bodies keep seeing
            // the constructors of their own scope.
            self.set_decl_position(decl_idx);
            match decl {
                Decl::DataDef { name, type_vars, constructors, .. } => {
                    data_defs.push(self.convert_data_def(name, type_vars, constructors));
                }
                Decl::FunDef { name, clauses } => {
                    if name == "main" { has_main = true; }
                    if let Some(f) = &self.cur_file {
                        // Post-checker passes (mono) report per enclosing
                        // function; this is how their diagnostics find the
                        // function's file (see `fn_files`).
                        self.fn_files.insert(name.clone(), f.clone());
                    }
                    if name.starts_with(crate::ast::PATTERN_BINDING_PREFIX)
                        && let Some(first) = clauses.first()
                    {
                        self.def_origins.insert(name.clone(), DefOrigin::PatternBinding(first.span));
                    }
                    if let Some(declared_ty) = sigs.get(name) {
                        if let Some(tfun) = self.check_function(name, clauses, declared_ty) {
                            functions.push(tfun);
                        }
                    } else {
                        self.push_error_ctx(
                            DiagnosticKind::Other(format!("Missing type signature for '{}'", name)),
                            self.def_context(name),
                        );
                    }
                }
                Decl::ExportSig { name, ty, .. } => {
                    exports.push(name.clone());
                    // Validate: callback parameters in exports must return LuaIO s
                    self.check_export_callbacks(name, ty);
                    // A class constraint on the export (`export f :: Num a => …`)
                    // would require passing a dictionary across the boundary,
                    // which has no Lua representation. Reject it here where the
                    // declared context is visible (the resolved type has the
                    // context stripped). Peel a leading forall/parens first.
                    let (constraints, _) = ty.signature_context();
                    if !constraints.is_empty() {
                        constrained_exports.push(name.clone());
                        self.push_error_ctx(
                            DiagnosticKind::Other(format!(
                                "Export '{}' has a class constraint in its type, but a \
                                 typeclass dictionary cannot cross the FFI boundary.",
                                name
                            )),
                            format!("export declaration of '{}'", name),
                        );
                        if let Some(diag) = self.errors.last_mut() {
                            diag.notes.push(
                                "give the export a concrete, unconstrained type — Lua \
                                 has no representation for a class dictionary.".to_string());
                        }
                    }
                }
                _ => {}
            }
        }
        self.clear_decl_position();
        (has_main, exports, constrained_exports)
    }

    /// The newtype list carries the *registered* constructor keys (from
    /// `newtype_shapes`, so a freely named or shadow-mangled constructor is
    /// known to codegen — which elides it as an identity function — under
    /// exactly the key pattern matches and construction sites resolve to).
    fn collect_newtype_keys(&self, module: &Module) -> Vec<String> {
        module.decls.iter().filter_map(|d| {
            if let Decl::NewtypeDef { name, .. } = d {
                self.newtype_shapes.get(name).map(|(key, _)| key.clone())
            } else { None }
        }).collect()
    }
}

/// Every method name the BUILTIN classes define (`show`, `==`, `/=`, `abs`,
/// `foldr`, …): the names an unqualified import must not redefine. The Prelude source's signature shapes form the
/// rest of the import-collision baseline; these live in Rust and were
/// missing from it, so a library declaring `abs :: Number -> …` (LMath did)
/// silently shadowed the Num method for every importer.
pub fn builtin_method_names() -> Vec<String> {
    let checker = Checker::new();
    let mut names: Vec<String> = checker
        .classes
        .values()
        .flat_map(|ci| ci.methods.iter().map(|(m, _)| m.clone()))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Every BUILTIN value the compiler registers in Rust, with its declared
/// type: the environment schemes (`map`, `modifyIORef`, `bsFoldl`, the
/// builtin class methods) and each builtin instance's implementation name
/// at its class method's type (`map` for `fmap` at lists, with the class
/// variable left abstract). Prelude.mll definitions are not among them —
/// they are ordinary source. Read by codegen's runtime-callback coverage
/// test: a builtin the Lua runtime implements under these names calls its
/// function-typed parameters with the arity intrinsics.rs states.
pub fn builtin_signatures() -> Vec<(String, Ty)> {
    let checker = Checker::new();
    let mut out: Vec<(String, Ty)> = checker
        .env
        .iter()
        .map(|(name, scheme)| (name.to_string(), scheme.ty.clone()))
        .collect();
    for inst in checker.instances.values() {
        let Some(class) = checker.classes.get(&inst.class_name) else { continue };
        for (method, impl_name) in &inst.method_fns {
            if let Some((_, ty)) = class.methods.iter().find(|(m, _)| m == method) {
                out.push((impl_name.clone(), ty.clone()));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Classes whose list/tuple/Maybe instances mata-ll synthesizes structurally
/// (mono generates them from the element instances): GHC's Show, Eq and Ord
/// instances of those shapes — Ord is the lexicographic order, Nothing below
/// Just — and mata-ll's own key class. Read and user classes are not among
/// them.
fn structural_container_class(class: &str) -> bool {
    matches!(class, "Show" | "Eq" | "Ord" | "Hashable")
}

/// Convert an operator symbol to a name safe for mangling.
fn op_to_name(op: &str) -> &str {
    match op {
        "<" => "lt",
        ">" => "gt",
        "<=" => "le",
        ">=" => "ge",
        "==" => "eq",
        "/=" => "ne",
        _ => op,
    }
}

#[derive(Debug, Clone, Copy)]
enum FfiKind {
    Pure,
    IO,
    Iterator,
    Try,
    /// `LuaCatch`: pure call under `pcall`, result `Either String a`.
    Catch,
    /// `LuaIOCatch`: IO action under `pcall`, result `IO (Either String a)`.
    IOCatch,
}

/// Extract FFI info from an AST type: walks through Arrow types to the
/// LuaPure/LuaIO/… form at the return position and returns
/// (lua_function_name, kind).
fn extract_ffi_info(ty: &Type) -> Option<(String, FfiKind)> {
    match ty {
        Type::Arrow(_, b, _) => extract_ffi_info(b),
        Type::LuaPure { lua_name, .. } => Some((lua_name.clone(), FfiKind::Pure)),
        Type::LuaIO { lua_name, .. } => Some((lua_name.clone(), FfiKind::IO)),
        Type::LuaIterator { lua_name, .. } => Some((lua_name.clone(), FfiKind::Iterator)),
        Type::LuaTry { lua_name, .. } => Some((lua_name.clone(), FfiKind::Try)),
        Type::LuaCatch { lua_name, .. } => Some((lua_name.clone(), FfiKind::Catch)),
        Type::LuaIOCatch { lua_name, .. } => Some((lua_name.clone(), FfiKind::IOCatch)),
        Type::Paren(inner) | Type::Spanned(_, inner) => extract_ffi_info(inner),
        // Peel a class-constraint context (`LuaDict b => … -> LuaIO …`) and a
        // rank-N `forall`, exactly as `ast_type_to_ty` does: the FFI form that
        // makes this a body-less import sits at the tail of the arrow chain,
        // under any qualifier. Without this a constrained FFI import (its
        // constraint bounds a marshalled argument, e.g. `LuaDict b => … [b] …`)
        // is not recognised and is rejected as a signature with no definition.
        Type::Constrained { ty, .. } => extract_ffi_info(ty),
        Type::Forall { inner, .. } => extract_ffi_info(inner),
        _ => None,
    }
}

/// Node count of an AST `Type`, but stops counting at `cap` (returns `cap`
/// then) so a runaway (exponentially expanding) type is never walked in full.
/// The AST analogue of `types::ty_size_up_to`; used to charge type-alias
/// expansion fuel by the size of each expanded body (see
/// `Checker::charge_alias_expansion`). A cost of at least 1 per expansion is
/// guaranteed (`Con`/`Var`/`Unit` count 1), so exponentially many expansions
/// exhaust the budget even when each individual body is small.
fn ast_type_size_up_to(ty: &Type, cap: u32) -> u32 {
    fn go(ty: &Type, cap: u32, acc: &mut u32) {
        if *acc >= cap { return; }
        // (A position marker is no node of the type.)
        let ty = ty.unspanned();
        *acc += 1;
        match ty {
            Type::Spanned(..) => unreachable!("`unspanned` peels every marker"),
            Type::App(a, b) | Type::Arrow(a, b, _) => { go(a, cap, acc); go(b, cap, acc); }
            Type::List(a) | Type::IO(a) => go(a, cap, acc),
            Type::Paren(inner) => go(inner, cap, acc),
            Type::ScopedLuaIO { inner, .. } => go(inner, cap, acc),
            Type::Forall { inner, .. } => go(inner, cap, acc),
            Type::LuaPure { result, .. }
            | Type::LuaIO { result, .. }
            | Type::LuaIterator { result, .. }
            | Type::LuaTry { result, .. }
            | Type::LuaCatch { result, .. }
            | Type::LuaIOCatch { result, .. } => go(result, cap, acc),
            Type::Constrained { constraints, ty } => {
                for c in constraints { go(&c.type_arg, cap, acc); if *acc >= cap { return; } }
                go(ty, cap, acc);
            }
            Type::Tuple(elems) => {
                for e in elems { go(e, cap, acc); if *acc >= cap { break; } }
            }
            Type::Con(_) | Type::Var(_) | Type::Unit | Type::Promoted(_) => {}
            Type::OpChain { .. } => unreachable!("{}", crate::fixity::UNGROUPED),
        }
    }
    let mut acc = 0;
    go(ty, cap, &mut acc);
    acc
}
