//! Constraint solving: typeclass instance registration and lookup,
//! superclass entailment, wanted-constraint emission, and class/instance
//! declaration checking. Moved verbatim out of the monolithic
//! typechecker.rs; `use super::*` keeps every name resolution identical.

use super::*;

/// The result of one entailment step (see `Checker::entail_step`).
enum Entailment<'a> {
    /// Satisfied outright at this node — no further demands.
    Satisfied,
    /// Not decidable at this definition — a type variable, a deferrable
    /// skolem. Conservatively treated as satisfiable; the enclosing context
    /// decides.
    Deferred,
    /// No instance decides the constraint and none ever will AT THIS TYPE:
    /// its argument is a type-family application that does not reduce
    /// (`Show (F a)`) or a type variable applied to arguments (`Show (f
    /// a)`). Instance resolution goes by the head type constructor, and
    /// neither has one. GHC leaves such a constraint as an unsolved wanted:
    /// it is neither satisfied nor refuted, and only a GIVEN at exactly
    /// that type provides it — a constraint the enclosing signature or
    /// instance context declares (`f :: Show (F a) => …`), which the
    /// caller then owes at the type it picks, where the application
    /// reduces. Without one it is "No instance for (Show (F a))". Every
    /// consumer of `entail_step` decides what "unsolved" means for it; the
    /// one thing none may do is drop the constraint as satisfied.
    Stuck,
    /// No instance can ever exist at this node.
    Failed,
    /// Satisfying the constraint here reduces to satisfying `subs`. `via` is
    /// the registered instance whose declared context produced the demands
    /// (`None` for the structural container rules).
    Demands { via: Option<&'a InstanceInfo>, subs: Vec<(String, Ty)> },
}

impl Entailment<'_> {
    fn demands_one(class: &str, ty: &Ty) -> Self {
        Entailment::Demands {
            via: None,
            subs: vec![(class.to_string(), ty.clone())],
        }
    }
}

/// Whose superclass requirement `check_superclasses` is checking: a written
/// `instance` declaration, or the instance a `deriving` clause produced.
/// Same rule, different message — a derived instance has no instance text
/// to point at, so its report names the deriving clause.
pub(super) enum InstanceOrigin<'a> {
    Written,
    Derived { type_name: &'a str },
}

impl Checker {
    /// Register an instance under its structured head key, derived from the
    /// instance's target type — never from a Display string. Types with no
    /// instance head (functions, bare type variables) cannot carry instances;
    /// `check_instance` rejects those before reaching here, and the built-in /
    /// derived registrations always have a head by construction.
    pub(super) fn register_instance(&mut self, info: InstanceInfo) {
        if let Some(head) = InstHead::of(&info.target_type) {
            self.instances.insert((info.class_name.clone(), head), info);
        }
    }

    /// One entailment step for the constraint `class @ ty`: what does
    /// satisfying it at THIS node reduce to? This is the single encoding of
    /// the instance-resolution rules — `has_instance` (can it be satisfied?),
    /// `collect_required_var_constraints` (which variable leaves does it
    /// need?), and `context_failure_note` (why did it fail?) are all thin
    /// recursions over it. They used to hand-mirror each other and drifted:
    /// the collector never learned the family-reduction and
    /// context-carrying-List rules that were added to `has_instance`.
    fn entail_step<'a>(&'a self, class: &str, ty: &Ty) -> Entailment<'a> {
        // A given first, as in GHC's solver: a constraint the enclosing
        // declaration's context states at this very type is solved by
        // it, whatever instance would also apply (`Size (Pair a b)`
        // given while `instance (Size a, Size b) => Size (Pair a b)`
        // exists: the instance would ask for `Size a`, which nobody
        // promised).
        if !self.ctx_givens.is_empty() && self.given_provides(&self.ctx_givens, class, ty) {
            return Entailment::Satisfied;
        }
        // And what the pattern matches around the constraint give
        // (`judge_under`): the context of a matched constructor, at the
        // type of the match — a bare variable like any other type.
        if !self.local_givens.is_empty() && self.local_given_provides(class, ty) {
            return Entailment::Satisfied;
        }
        match ty {
            // Polymorphic — not this definition's job to discharge.
            Ty::Var(_) => Entailment::Deferred,
            // A rank-2 sealing skolem defers to the enclosing context (the
            // caller's constraints discharge it). An EXISTENTIAL skolem
            // cannot defer: the concrete type was erased when the value was
            // packed into its constructor, so the only evidence that can
            // ever exist is what the constructor's declared context
            // (`forall a. Show a => …`) guarantees — exactly those classes
            // (and their superclasses), nothing more.
            Ty::Skolem(_, id) => match self.existential_skolems.get(id) {
                Some(info) => {
                    if info.givens.iter().any(|g| self.class_satisfies(g, class)) {
                        Entailment::Satisfied
                    } else {
                        Entailment::Failed
                    }
                }
                None => Entailment::Deferred,
            },
            // No instance for functions, ever, nor for the scoped Lua
            // action.
            Ty::Arrow(..) | Ty::Forall(_, _) | Ty::LuaIO(_, _) => Entailment::Failed,
            // An IO action has the instances registered for it at this
            // kind — base's `Semigroup a => Semigroup (IO a)` and its
            // Monoid, declared in the Prelude; their contexts say what the
            // result type must provide. (The classes over the constructor
            // `IO` itself are found at `Ty::Con`.)
            Ty::IO(_) => {
                let Some(inst) = self.instances.get(&(class.to_string(), InstHead::Con("IO".into()))) else {
                    return Entailment::Failed;
                };
                match &inst.context {
                    Some(_) if !matches!(inst.target_type, Ty::Con(_)) => self.instance_context_demands(inst, ty),
                    _ => Entailment::Failed,
                }
            }
            Ty::Promoted(_) => Entailment::Failed,
            // Unit is a concrete type like any Con: what it satisfies is
            // what is REGISTERED for it (built-in Show/Eq/Ord, plus user
            // `instance C ()` declarations). It used to be Satisfied for
            // every class, so `Num ()` typechecked and crashed in the
            // emitted Lua arithmetic.
            Ty::Unit => {
                let registered = self
                    .instances
                    .contains_key(&(class.to_string(), InstHead::Unit));
                if registered { Entailment::Satisfied } else { Entailment::Failed }
            }
            // Lists/tuples are structural for Show, Eq, Ord and Hashable
            // (`structural_container_class`): the instance exists exactly
            // when every element type has one, and mono generates it.
            // A non-structural class can still have a registered list instance
            // (e.g. Monoid [a]); its declared context governs what the element
            // must provide, exactly like the Con-headed path below.
            Ty::List(elem) => {
                if structural_container_class(class) {
                    return Entailment::demands_one(class, elem);
                }
                let Some(inst) = self.instances.get(&(class.to_string(), InstHead::List)) else {
                    return Entailment::Failed;
                };
                match &inst.context {
                    Some(_) => self.instance_context_demands(inst, ty),
                    None => Entailment::demands_one(class, elem),
                }
            }
            Ty::Tuple(elems) => {
                if structural_container_class(class) {
                    return Entailment::Demands {
                        via: None,
                        subs: elems.iter().map(|e| (class.to_string(), e.clone())).collect(),
                    };
                }
                // A non-structural class can still have a registered tuple
                // instance (`instance (Pretty a, Pretty b) => Pretty (a, b)`),
                // keyed by arity; its declared context governs what each
                // element must provide — the same two-arm shape as the List
                // case above. It used to be Failed unconditionally, which
                // made every legal user tuple instance unusable.
                let Some(inst) = self
                    .instances
                    .get(&(class.to_string(), InstHead::Tuple(elems.len())))
                else {
                    return Entailment::Failed;
                };
                match &inst.context {
                    Some(_) => self.instance_context_demands(inst, ty),
                    None => Entailment::Demands {
                        via: None,
                        subs: elems.iter().map(|e| (class.to_string(), e.clone())).collect(),
                    },
                }
            }
            Ty::Con(_) => {
                let registered = InstHead::of(ty)
                    .is_some_and(|h| self.instances.contains_key(&(class.to_string(), h)));
                if registered { Entailment::Satisfied } else { Entailment::Failed }
            }
            Ty::App(_, _) => {
                // Peel `T a b …` to its head constructor and argument types.
                let mut head = ty;
                let mut args: Vec<&Ty> = Vec::new();
                while let Ty::App(f, a) = head {
                    args.push(a.as_ref());
                    head = f.as_ref();
                }
                // A type-family application (`Rep a`, `Element [a]`) has no
                // instance of its OWN — the instance belongs to whatever the
                // family reduces to. If it reduces here (its arguments are
                // concrete enough), resolve on the reduct; if it does not,
                // the constraint is `Stuck`: only a given at this very type
                // provides it (`GToJSON (Rep a)` in the enclosing signature's
                // context, which the Generics substrate declares). Resolution
                // must not peel to the family's head `Con` — no instance is
                // registered under a family's name.
                if let Ty::Con(name) = head {
                    if self.is_type_family(name) {
                        return match self.reduce_family_ty(ty) {
                            Some(reduced) => Entailment::demands_one(class, &reduced),
                            None => Entailment::Stuck,
                        };
                    }
                }
                match head {
                    // Maybe is structural for Show/Eq like lists are: its
                    // built-in Eq is NOT a registered instance, so a structural
                    // class checks the element directly. But this shortcut only
                    // applies when nothing is registered for `(class, Maybe)` —
                    // a user `instance C (Maybe a)` (or the builtin Show Maybe)
                    // must be honoured via the registry, like any other Con
                    // head, so fall through to the `Con(_)` arm below when one
                    // exists. (Before source-class methods emitted wanteds this
                    // path was never taken for a user class, so the omission
                    // stayed latent.)
                    Ty::Con(base) if base == "Maybe"
                        && !self.instances.contains_key(&(class.to_string(), InstHead::Con("Maybe".into()))) => {
                        if structural_container_class(class) {
                            Entailment::Demands {
                                via: None,
                                subs: args.iter().map(|a| (class.to_string(), (*a).clone())).collect(),
                            }
                        } else {
                            Entailment::Failed
                        }
                    }
                    // Other type constructors need a registered instance. What
                    // the instance then demands of the type ARGUMENTS depends
                    // on its context: a user-written instance carries its
                    // exact context (`instance Show a => Show (Tree a)` at
                    // `Tree X` demands precisely `Show X`, and a context-free
                    // one demands nothing), a derived instance GHC's derived
                    // context (`infer_derived_contexts`: what the class at
                    // each field type reduces to, nothing for a phantom
                    // parameter),
                    // while a builtin instance registered without one
                    // (context: None) keeps the structural rule — every
                    // argument needs the class itself.
                    Ty::Con(_) => {
                        // A Con head always has an InstHead; treat it as
                        // unsatisfiable if that ever changes.
                        let Some(h) = InstHead::of(head) else { return Entailment::Failed };
                        let Some(inst) = self.instances.get(&(class.to_string(), h)) else {
                            return Entailment::Failed;
                        };
                        match &inst.context {
                            Some(_) => self.instance_context_demands(inst, ty),
                            None => Entailment::Demands {
                                via: None,
                                subs: args.iter().map(|a| (class.to_string(), (*a).clone())).collect(),
                            },
                        }
                    }
                    // A type variable (or a rigid one) applied to arguments:
                    // no instance is looked up for an unknown constructor.
                    _ => Entailment::Stuck,
                }
            }
        }
    }

    /// The demands a context-carrying instance makes when used at `ty`: each
    /// context constraint, at the type its variable is bound to by the use.
    /// A context variable the use type does not determine is dropped
    /// (deferred, not rejected), and argument spines that don't line up defer
    /// wholesale — the monomorphizer gets to decide, over-rejection here
    /// would refuse valid programs.
    fn instance_context_demands<'a>(&self, inst: &'a InstanceInfo, ty: &Ty) -> Entailment<'a> {
        let Some(ctx) = &inst.context else { return Entailment::Deferred };
        // An EMPTY context demands nothing of any argument, however the
        // use spells them: the builtin `Monad ST` / `Either` / `LuaIO`
        // instances are registered at the bare constructor, and a use
        // binds the class variable to the partial application `ST s`,
        // whose spine is one longer than the head's — the positional match
        // below would defer that. Deferral is "satisfiable" too, but it
        // is also "undecided", which keeps `s` tied to the constraint in
        // a let/where group (`constraint_bound_vars`) and pinned a where-
        // bound ST helper to the rank-2 skolem under `runST`.
        if ctx.is_empty() && inst.applied.is_empty() {
            return Entailment::Demands { via: Some(inst), subs: vec![] };
        }
        match Self::match_instance_args(&inst.target_type, ty) {
            Some(binds) => {
                let mut subs: Vec<(String, Ty)> = ctx.iter()
                    .filter_map(|c| binds.get(&c.type_var)
                        .map(|t| (c.class_name.clone(), t.clone())))
                    .collect();
                // A constraint at an applied variable (`Show (f a)`) is
                // demanded at the type the use makes of it: `Show (Maybe
                // Int)` at `T Maybe Int`, and still `Show (g b)` — for the
                // enclosing context to provide — at `T g b`.
                subs.extend(inst.applied.iter()
                    .map(|(class, arg)| (class.clone(), arg.subst_names(&binds))));
                Entailment::Demands { via: Some(inst), subs }
            }
            None => Entailment::Deferred,
        }
    }

    /// An instance context as source text: `Show a, Show (f a)`.
    pub(super) fn show_instance_context(ctx: &[TyConstraint], applied: &[(String, Ty)]) -> String {
        ctx.iter()
            .map(|c| format!("{} {}", c.class_name, c.type_var))
            .chain(applied.iter()
                .map(|(class, arg)| format!("{} {}", class, crate::types::paren_ty(arg))))
            .collect::<Vec<_>>().join(", ")
    }

    /// Is `class ty` free of a part that can NEVER have an instance — a
    /// function, an IO/ST action, a concrete constructor with no registered
    /// instance? This is refutation only: a deferred node (type variable,
    /// rigid skolem) and a stuck one (an unreduced family application, an
    /// applied type variable) pass, because nothing here says they fail.
    /// It does not say the constraint is SOLVED: the callers that accept a
    /// constraint for good (`discharge_wanted_constraints`,
    /// `entailed_under_givens`) go on to demand a given for every stuck
    /// leaf (`stuck_leaves`) and every variable leaf.
    pub(super) fn has_instance(&self, class: &str, ty: &Ty) -> bool {
        match self.entail_step(class, ty) {
            Entailment::Satisfied | Entailment::Deferred | Entailment::Stuck => true,
            Entailment::Failed => false,
            Entailment::Demands { subs, .. } => {
                subs.iter().all(|(c, t)| self.has_instance(c, t))
            }
        }
    }

    /// Is `class ty` entailed by the instances in scope together with
    /// `givens` — (class, type variable) pairs, an instance declaration's
    /// context? The precise twin of `has_instance`: the same `entail_step`
    /// recursion, but a demand that bottoms out at a type VARIABLE is
    /// satisfied only when a given names that variable with a class that
    /// provides the demanded one (`class_satisfies`: `Ord a` gives `Eq a`).
    /// `has_instance` treats such a leaf as satisfiable because at a use
    /// site the enclosing definition's context discharges it later; an
    /// instance declaration has no later — its context IS the whole
    /// evidence (H2010 §4.3.2), so `instance Container [a]` without `Eq a`
    /// is refused here exactly as GHC refuses it. A stuck leaf (an applied
    /// type variable, an unreduced family application) is satisfied only by
    /// a given at exactly that type (`applied`). Err carries the first unmet
    /// demand: `(class, Var)` for a variable the givens do not cover,
    /// `(class, ty)` for a type that has no instance at all or no given.
    pub(super) fn entailed_under_givens(
        &self,
        givens: &[(String, String)],
        applied: &[(String, Ty)],
        class: &str,
        ty: &Ty,
    ) -> Result<(), (String, Ty)> {
        match self.entail_step(class, ty) {
            Entailment::Satisfied => Ok(()),
            Entailment::Failed => Err((class.to_string(), ty.clone())),
            Entailment::Deferred => match ty {
                Ty::Var(v) => {
                    let provided = givens.iter()
                        .any(|(g, gv)| *gv == v.name && self.class_satisfies(g, class));
                    if provided { Ok(()) } else { Err((class.to_string(), ty.clone())) }
                }
                _ => Ok(()),
            },
            // A type variable applied to arguments (`Show (f a)`) or an
            // unreduced family application (`Show (F a)`): no instance
            // decides it, so only a given at exactly that type does —
            // `Show (f a)` is not evidence for `Show (f Int)` (GHC: "Could
            // not deduce (Show (f Int)) from the context: Show (f a)").
            Entailment::Stuck => {
                if self.given_provides(&self.normal_givens(applied.iter().cloned()), class, ty) {
                    Ok(())
                } else {
                    Err((class.to_string(), ty.clone()))
                }
            }
            Entailment::Demands { subs, .. } => {
                for (c, t) in &subs {
                    self.entailed_under_givens(givens, applied, c, t)?;
                }
                Ok(())
            }
        }
    }

    /// The type variable at the head of an application (`f` of `f a b`);
    /// `None` for every other type, a bare variable included.
    pub(super) fn applied_var_head(ty: &Ty) -> Option<&TyVar> {
        let Ty::App(..) = ty else { return None };
        let mut head = ty;
        while let Ty::App(f, _) = head {
            head = f.as_ref();
        }
        match head {
            Ty::Var(v) => Some(v),
            _ => None,
        }
    }

    /// When `class ty` has no instance BECAUSE of what satisfying it reduces
    /// to — a registered instance's declared context, or the structural
    /// rule of a list, tuple or Maybe (the instance exists exactly when
    /// every component type has one) — say which demand failed, recursing
    /// while the failure is itself demand-shaped, so `Show (Tree (Tree
    /// Blob))` and `Ord [(Int, Blob)]` both bottom out at `Blob`. Returns
    /// None when the failure is not demand-shaped (no registered head
    /// instance, a function type, …); the plain "No instance" message
    /// already covers those.
    ///
    /// The structural half replaces a fixed hint that `NoInstance` once
    /// carried for Ord at every list, tuple and applied type — "mata-ll
    /// has no Ord instance for tuples, lists, or Maybe" — which stopped
    /// being true when Ord became structural over exactly those shapes and
    /// was never true of the other types it fired on (a map, an `Either`,
    /// a user type). What such a failure can truthfully say is the same
    /// for every class: which component lacks the instance.
    pub(super) fn context_failure_note(&self, class: &str, ty: &Ty) -> Option<String> {
        // Only types whose instance can reduce to demands get this note —
        // applied heads, lists, tuples (the plain "No instance" message
        // covers everything else); keep the gate so error text stays
        // stable for the rest.
        if !matches!(ty, Ty::App(_, _) | Ty::List(_) | Ty::Tuple(_)) {
            return None;
        }
        let Entailment::Demands { via, subs } = self.entail_step(class, ty) else {
            return None;
        };
        // A compound type in constraint position reads wrong without parens
        // ("Show Tree a" vs "Show (Tree a)").
        let paren = crate::types::paren_ty;
        let (c_class, bound) = subs.iter().find(|(c, t)| !self.has_instance(c, t))?;
        let here = match via.and_then(|inst| inst.context.as_ref().map(|ctx| (inst, ctx))) {
            Some((inst, ctx)) => {
                let ctx_str = Self::show_instance_context(ctx, &inst.applied);
                format!(
                    "there is an instance '({}) => {} {}', but using it at '{}' needs '{} {}'",
                    ctx_str, inst.class_name, paren(&inst.target_type), ty,
                    c_class, paren(bound))
            }
            None => format!("'{} {}' needs '{} {}'", class, paren(ty), c_class, paren(bound)),
        };
        Some(match self.context_failure_note(c_class, bound) {
            Some(deeper) => format!("{}; {}", here, deeper),
            None => format!("{}, and there is no instance '{} {}'",
                here, c_class, paren(bound)),
        })
    }

    /// Match a use type against a registered instance's target type,
    /// positionally: `Tree Int` against `Tree a` yields {a: Int}.
    /// Only plain-variable instance arguments bind anything. Returns None when
    /// the two argument spines have different lengths — the caller then defers
    /// rather than guessing.
    fn match_instance_args(inst_target: &Ty, use_ty: &Ty) -> Option<HashMap<String, Ty>> {
        // The structural container targets don't spell their arguments as
        // an App spine: `instance C [a]` is Ty::List(Var a) and
        // `instance C (a, b)` is Ty::Tuple([Var a, Var b]). Bind their
        // element variables positionally; the App peel below only sees
        // Con-headed instances and would bind NOTHING for these (an empty
        // binds map silently dropped the instance's whole context).
        match (inst_target, use_ty) {
            (Ty::List(ia), Ty::List(ua)) => {
                let mut binds = HashMap::new();
                if let Ty::Var(v) = ia.as_ref() {
                    binds.insert(v.name.clone(), ua.as_ref().clone());
                }
                return Some(binds);
            }
            (Ty::Tuple(ias), Ty::Tuple(uas)) if ias.len() == uas.len() => {
                let mut binds = HashMap::new();
                for (ia, ua) in ias.iter().zip(uas.iter()) {
                    if let Ty::Var(v) = ia {
                        binds.insert(v.name.clone(), ua.clone());
                    }
                }
                return Some(binds);
            }
            // `instance C (IO a)`: the action type is sugar too.
            (Ty::IO(ia), Ty::IO(ua)) => {
                let mut binds = HashMap::new();
                if let Ty::Var(v) = ia.as_ref() {
                    binds.insert(v.name.clone(), ua.as_ref().clone());
                }
                return Some(binds);
            }
            _ => {}
        }
        fn peel(ty: &Ty) -> Vec<&Ty> {
            let mut head = ty;
            let mut args = Vec::new();
            while let Ty::App(f, a) = head {
                args.push(a.as_ref());
                head = f.as_ref();
            }
            args.reverse();
            args
        }
        let inst_args = peel(inst_target);
        let use_args = peel(use_ty);
        if inst_args.len() != use_args.len() {
            return None;
        }
        let mut binds = HashMap::new();
        for (ia, ua) in inst_args.iter().zip(use_args.iter()) {
            if let Ty::Var(v) = ia {
                binds.insert(v.name.clone(), (*ua).clone());
            }
        }
        Some(binds)
    }

    /// Collect the type-variable leaves a `class ty` constraint ultimately
    /// needs an instance for (a list/tuple/Maybe of `a` needs `class a`; a
    /// context instance, derived or written, recurses at each bound
    /// context type). Same entailment rules as `has_instance` — both
    /// walk `entail_step` — so the two can no longer disagree about which
    /// demands a constraint decomposes into. Only variable leaves are
    /// collected; concrete constructors are assumed resolved (they passed
    /// `has_instance`). Skolems are left rigid/deferred.
    pub(super) fn collect_required_var_constraints(&self, class: &str, ty: &Ty, out: &mut Vec<(String, TyVar)>) {
        match self.entail_step(class, ty) {
            Entailment::Deferred => {
                if let Ty::Var(v) = ty {
                    out.push((class.to_string(), v.clone()));
                }
            }
            Entailment::Demands { subs, .. } => {
                for (c, t) in &subs {
                    self.collect_required_var_constraints(c, t, out);
                }
            }
            Entailment::Satisfied | Entailment::Failed | Entailment::Stuck => {}
        }
    }

    /// The stuck leaves of `class ty` (`Entailment::Stuck`): the
    /// constraints it reduces to through the instances that no instance
    /// decides — `Show (F a)` for `Show [F a]`. Each needs a given.
    pub(super) fn stuck_leaves(&self, class: &str, ty: &Ty, out: &mut Vec<(String, Ty)>) {
        match self.entail_step(class, ty) {
            Entailment::Stuck => {
                let leaf = (class.to_string(), ty.clone());
                if !out.contains(&leaf) {
                    out.push(leaf);
                }
            }
            Entailment::Demands { subs, .. } => {
                for (c, t) in &subs {
                    self.stuck_leaves(c, t, out);
                }
            }
            Entailment::Satisfied | Entailment::Failed | Entailment::Deferred => {}
        }
    }

    /// Does one of `givens` — declared constraints at compound types, in
    /// family-normal form — provide `class ty`? A given provides a
    /// constraint when it is at the same type (compared in family-normal
    /// form: `Show (F (G Int))` is the given `Show (F Bool)` when `G Int`
    /// is `Bool`) and its class is the wanted one or has it as a
    /// superclass (`Ord (F a)` gives `Eq (F a)`). The match is syntactic,
    /// as GHC's is: `Show [a]` is no evidence for `Show a` (an instance
    /// is not run backwards), nor `Show (f a)` for `Show (f Int)`.
    pub(super) fn given_provides(&self, givens: &[(String, Ty)], class: &str, ty: &Ty) -> bool {
        if matches!(ty, Ty::Var(_)) {
            return false;
        }
        let mut normal: Option<Ty> = None;
        givens.iter().any(|(g, gt)| {
            self.class_satisfies(g, class) && {
                let ty = normal.get_or_insert_with(|| self.reduce_family_ty(ty).unwrap_or_else(|| ty.clone()));
                gt == ty
            }
        })
    }

    /// Does a given of the wanted being judged (`local_givens`) provide
    /// `class ty`? The rule of `given_provides` — the same type, in
    /// family-normal form, at the class or a subclass of it; nothing is
    /// decomposed — over givens at any type.
    fn local_given_provides(&self, class: &str, ty: &Ty) -> bool {
        let mut normal: Option<Ty> = None;
        self.local_givens.iter().any(|(g, gt)| {
            self.class_satisfies(g, class) && {
                let ty = normal.get_or_insert_with(|| self.reduce_family_ty(ty).unwrap_or_else(|| ty.clone()));
                gt == ty
            }
        })
    }

    /// Prepare to judge one wanted: the type `ty` it is at, read at the
    /// end of its definition (`subst`) and through the equalities of the
    /// pattern matches it stands in (`givens`), and — in `local_givens`,
    /// for `entail_step` — the class constraints those matches give it,
    /// at their final types:
    ///
    ///   * the context of each matched constructor, at the types of its
    ///     match (`Applicative f` under a match on `Ev :: Applicative f
    ///     => Ev f` at `Ev f`);
    ///   * what is known of a rigid variable a match refined, at the
    ///     variable's image: under `a ~ (b, b)` the signature's `Show a`
    ///     IS `Show (b, b)` — GHC rewrites the given through the
    ///     equality. It is that one constraint and no more: `Show b` does
    ///     not follow from it (a given is not decomposed).
    ///
    /// A variable the wanted or a given mentions may have been solved to
    /// a refined rigid variable only after the match was left; reading
    /// everything through the equalities here is what makes the moment
    /// of solving irrelevant.
    pub(super) fn judge_under(
        &mut self,
        ty: &Ty,
        givens: Option<&Givens>,
        subst: &Subst,
        demote: &HashMap<u32, Ty>,
        renames: &HashMap<String, String>,
    ) -> Ty {
        self.local_givens.clear();
        self.local_givens_shown.clear();
        let rty = ty.apply_subst(subst);
        let Some(g) = givens else {
            return rty.demote_skolems(demote);
        };
        // The equalities at their final types, each image read through
        // the others (an image may mention a variable that was solved to
        // another refined index). Bounded: an image that came to mention
        // its own index is left as it is.
        let mut eqs: SkolemMap = g.eqs.iter().map(|(id, img)| (*id, img.apply_subst(subst))).collect();
        for _ in 0..4 {
            let before = eqs.clone();
            let mut changed = false;
            for (id, img) in eqs.iter_mut() {
                let mut others = before.clone();
                others.remove(id);
                let next = img.demote_skolems(&others);
                if next != *img {
                    *img = next;
                    changed = true;
                }
            }
            if !changed { break; }
        }
        let normal = |ck: &Self, t: Ty| ck.reduce_family_ty(&t).unwrap_or(t);
        // A given as a diagnostic shows it: the signature's variables
        // under the names the program wrote (they carry freshened names
        // here, as in the missing-context report).
        let spelled = |ck: &Self, t: &Ty| -> String {
            let mut shown = t.clone();
            for v in t.free_vars() {
                let source = renames.iter()
                    .find(|(_, fresh)| fresh.as_str() == v.name)
                    .map(|(src, _)| src)
                    .or_else(|| ck.instance_var_spelling.get(&v.name));
                if let Some(src) = source {
                    shown = shown.apply_subst(&Subst::singleton(
                        v.clone(),
                        Ty::Var(TyVar { name: src.clone(), id: v.id }),
                    ));
                }
            }
            paren_ty(&shown).to_string()
        };
        for cg in &g.classes {
            let at = normal(self, cg.ty.apply_subst(subst).demote_skolems(&eqs).demote_skolems(demote));
            self.local_givens_shown.push((
                cg.class.clone(),
                format!("{} {}", cg.class, spelled(self, &at)),
                format!("the context of constructor '{}'", self.source_name(&cg.con)),
            ));
            self.local_givens.push((cg.class.clone(), at));
        }
        let mut refined: Vec<&u32> = eqs.keys().collect();
        refined.sort();
        for id in refined {
            let Some(info) = self.existential_skolems.get(id) else { continue };
            let at = normal(self, eqs[id].demote_skolems(demote));
            for class in &info.givens {
                self.local_givens_shown.push((
                    class.clone(),
                    format!("{} {}", class, spelled(self, &at)),
                    format!("'{} {}' with '{} ~ {}' from the match", class, info.var, info.var, spelled(self, &at)),
                ));
                self.local_givens.push((class.clone(), at.clone()));
            }
        }
        // The same for the definition's own givens at compound types
        // (`ctx_givens`, over the demoted signature variables): `Show
        // [a]` in the signature is `Show [(b, b)]` under `a ~ (b, b)`.
        if !self.ctx_givens.is_empty() {
            let through: HashMap<TyVar, Ty> = eqs.iter()
                .filter_map(|(id, img)| match demote.get(id) {
                    Some(Ty::Var(v)) => Some((v.clone(), img.demote_skolems(demote))),
                    _ => None,
                })
                .collect();
            if !through.is_empty() {
                let through = Subst::from_map(through);
                let rewritten: Vec<(String, Ty, Ty)> = self.ctx_givens.iter()
                    .filter_map(|(class, t)| {
                        let at = t.apply_subst(&through);
                        (at != *t).then(|| (class.clone(), t.clone(), normal(self, at)))
                    })
                    .collect();
                for (class, written, at) in rewritten {
                    self.local_givens_shown.push((
                        class.clone(),
                        format!("{} {}", class, spelled(self, &at)),
                        format!("the context's '{} {}' under the match's equalities", class, spelled(self, &written)),
                    ));
                    self.local_givens.push((class, at));
                }
            }
        }
        rty.demote_skolems(&eqs).demote_skolems(demote)
    }

    /// GHC's "from the context: … bound by a pattern with constructor: …"
    /// for an unsolved `class …` that stands inside pattern matches which
    /// give the class (or a subclass of it) at another type: the given
    /// the program may have expected to cover it, and why it does not.
    /// `None` when no given of the matches is about the class.
    pub(super) fn match_given_note(&self, class: &str, wanted: &str) -> Option<String> {
        let about: Vec<String> = self.local_givens_shown.iter()
            .filter(|(g, _, _)| self.class_satisfies(g, class))
            .map(|(_, shown, from)| format!("'{}' ({})", shown, from))
            .collect();
        if about.is_empty() {
            return None;
        }
        Some(format!(
            "the pattern match around it gives {}, which is used at exactly the type it is stated at: \
             it is no evidence for '{}' (a given is used as it stands — it is not taken apart into \
             constraints on the parts of its type — and a constraint at one type says nothing of \
             another). GHC reports this as \"Could not deduce ({}) from the context: … bound by a \
             pattern with constructor: …\"",
            about.join(", "), wanted, wanted,
        ))
    }

    /// GHC's "from the context: …" for an unsolved `class …` in a
    /// definition whose context holds the class (or a subclass of it) at
    /// a compound type: the constraint the program may have expected to
    /// cover it, and why it does not. `None` when no given is about the
    /// class.
    pub(super) fn given_context_note(&self, class: &str, wanted: &str) -> Option<String> {
        let about: Vec<&str> = self.ctx_givens_shown.iter()
            .filter(|(g, _)| self.class_satisfies(g, class))
            .map(|(_, shown)| shown.as_str())
            .collect();
        if about.is_empty() {
            return None;
        }
        Some(format!(
            "the context provides '{}', which is used at exactly the type it is stated at: \
             it is no evidence for '{}' (an instance is not read backwards from its head \
             to its context, and a constraint at one type says nothing of another). GHC \
             reports this as \"Could not deduce ({}) from the context: {}\"",
            about.join("', '"), wanted, wanted,
            if about.len() == 1 { about[0].to_string() } else { format!("({})", about.join(", ")) },
        ))
    }

    /// `givens` in the form `given_provides` compares against: each
    /// argument in family-normal form, the constraints at a bare variable
    /// left out (they are the variable's own givens).
    pub(super) fn normal_givens(&self, givens: impl IntoIterator<Item = (String, Ty)>) -> Vec<(String, Ty)> {
        givens.into_iter()
            .map(|(c, t)| { let n = self.reduce_family_ty(&t).unwrap_or(t); (c, n) })
            .filter(|(_, t)| !matches!(t, Ty::Var(_)))
            .collect()
    }

    /// Why nothing decides the stuck leaf `class ty`, for a diagnostic's
    /// note: the reason its family application does not reduce
    /// (`types::family_stuck_note`), or — for a type variable applied to
    /// arguments — that an instance is found by a type's constructor.
    pub(super) fn stuck_leaf_note(&self, ty: &Ty) -> String {
        let normal = self.reduce_family_ty(ty).unwrap_or_else(|| ty.clone());
        if let Some(note) = crate::types::family_stuck_note(&normal, &self.ty_families) {
            return format!(
                "{}; an instance is found by the type constructor an application reduces to, \
                 so no instance can be chosen for it",
                note
            );
        }
        match Self::applied_var_head(ty) {
            Some(v) => format!(
                "an instance is found by a type's constructor, and in '{}' the constructor is \
                 the type variable '{}', which stands for whichever one the caller picks",
                ty, v.name
            ),
            None => format!(
                "an instance is found by a type's constructor, and '{}' has none that is known here",
                ty
            ),
        }
    }

    /// The type variables the pending wanted constraints keep MONOMORPHIC in
    /// a let/where group (the monomorphism restriction): those a constraint
    /// still needs something of once reduced through the instances —
    /// `Show [a]` needs `Show a`, so `a`; `Monad m` on a bare `m` needs `m`;
    /// `Monad (ST s)` needs nothing of `s` (the instance has an empty
    /// context), so `s` is free to generalize — exactly the variables GHC's
    /// residual constraints mention. Reading the wanted's free variables
    /// instead (as this used to) pinned `s` the moment `>>=` emitted its
    /// `Monad (ST s)`, and a where-bound ST helper used under `runST`
    /// then met the rank-2 skolem with ONE monomorphic type. A shape whose
    /// instance cannot be decided here (a variable-headed application, a
    /// stuck family) keeps every variable it mentions, as before. Once the
    /// group is generalized, `reduce_wanted_over` replaces each wanted that
    /// mentions a quantified variable by its residual, so no decided
    /// constraint reaches the function boundary as an undetermined one.
    pub(super) fn constraint_bound_vars(&self, subst: &Subst) -> HashSet<TyVar> {
        let mut out = HashSet::new();
        for Wanted { class, ty: cty, givens, .. } in &self.wanted {
            let rty = cty.apply_subst(subst);
            if rty.free_vars().is_empty() { continue; }
            let before = out.len();
            self.collect_constraint_bound_vars(class, &rty, &mut out);
            // A constraint that is still open may be one a pattern match
            // around it gives (`Wanted::givens`), at a type the match
            // does not know yet: `h Ev = pure 1` gives `Applicative p`
            // for the `p` of `h`'s parameter and wants `Applicative i`
            // for its result. Whether the two are one constraint is
            // decided by what `h` is applied to — so the given's
            // variables are as monomorphic as the wanted's: quantifying
            // `p` would cut the given off from every use.
            if out.len() > before && let Some(g) = givens {
                for cg in &g.classes {
                    out.extend(cg.ty.apply_subst(subst).free_vars());
                }
            }
        }
        out
    }

    pub(super) fn collect_constraint_bound_vars(&self, class: &str, ty: &Ty, out: &mut HashSet<TyVar>) {
        match self.entail_step(class, ty) {
            Entailment::Deferred | Entailment::Stuck => out.extend(ty.free_vars()),
            Entailment::Demands { subs, .. } => {
                for (c, t) in &subs {
                    self.collect_constraint_bound_vars(c, t, out);
                }
            }
            Entailment::Satisfied | Entailment::Failed => {}
        }
    }

    /// A let/where group has just been generalized over `quantified`: a
    /// pending wanted that mentions one of those variables is replaced by
    /// what it still demands once reduced through the instances (its
    /// residual: nothing for `Monad (ST s)`, `C a` for a `C (T s a)` whose
    /// instance context asks only `C a`). The quantified variable itself
    /// carries no residual constraint — `constraint_bound_vars` kept every
    /// variable that does monomorphic — so the wanted is decided as far as
    /// that variable goes, and leaving it in place would reach the function
    /// boundary as a constraint on a variable nothing determines (an
    /// "ambiguous" `s` the where-bound helper quantified). A wanted that
    /// mentions no quantified variable is left exactly as it is.
    ///
    /// `absorbed` are the quantified variables whose constraints went into
    /// the bindings' schemes (`local_constraints`): a residual `C a` at
    /// one of them is the scheme's context now — owed by each use of the
    /// binding, at the use's type — and is no longer wanted here.
    pub(super) fn reduce_wanted_over(
        &mut self,
        quantified: &HashSet<TyVar>,
        absorbed: &HashSet<TyVar>,
        subst: &Subst,
    ) {
        if quantified.is_empty() { return; }
        let wanted = std::mem::take(&mut self.wanted);
        for w in wanted {
            let rty = w.ty.apply_subst(subst);
            if !rty.free_vars().iter().any(|v| quantified.contains(v)) {
                self.wanted.push(w);
                continue;
            }
            self.residual_wanted(&w.class, &rty, &w, absorbed);
        }
    }

    /// What the pending wanted constraints say about the variables a
    /// local binding group could quantify (`candidates`), for a group
    /// that is generalized WITH its constraints (a closed group of
    /// function bindings — the monomorphism restriction does not apply):
    ///
    ///   * `simple`: the constraints that come down to a class at a bare
    ///     candidate variable (`Show a`; `Show [a]` through the list
    ///     instance) — the context of the generalized scheme, GHC's
    ///     inferred context;
    ///   * `pinned`: the variables that must stay monomorphic all the
    ///     same, because a constraint on them cannot be put in that form
    ///     here — one stuck on a shape no instance decides (`Show (f a)`,
    ///     an unreduced family application; GHC would quantify over the
    ///     constraint as it stands), or one raised under the givens of a
    ///     pattern match inside the binding, which may be what solves it
    ///     (the rule `constraint_bound_vars` states).
    ///
    /// `outer` is what the matches AROUND the group give
    /// (`Checker::region` where the group stands). A constraint raised
    /// under exactly those givens was raised by the group's own code
    /// outside any match of its own, and they cannot be what solves it at
    /// a variable the group quantifies — they are about the types of the
    /// enclosing definition; only the givens of a match inside a binding
    /// pin.
    pub(super) fn local_constraints(
        &self,
        subst: &Subst,
        candidates: &HashSet<TyVar>,
        outer: Option<&std::rc::Rc<Givens>>,
    ) -> (Vec<(String, TyVar)>, HashSet<TyVar>) {
        let mut simple: Vec<(String, TyVar)> = Vec::new();
        let mut pinned: HashSet<TyVar> = HashSet::new();
        for Wanted { class, ty: cty, givens, .. } in &self.wanted {
            let rty = cty.apply_subst(subst);
            if !rty.free_vars().iter().any(|v| candidates.contains(v)) { continue; }
            let own_givens = givens.as_ref()
                .filter(|g| !outer.is_some_and(|o| std::rc::Rc::ptr_eq(o, g)));
            if let Some(g) = own_givens {
                let before = pinned.len();
                self.collect_constraint_bound_vars(class, &rty, &mut pinned);
                if pinned.len() > before {
                    for cg in &g.classes {
                        pinned.extend(cg.ty.apply_subst(subst).free_vars());
                    }
                }
                continue;
            }
            let mut leaves: Vec<(String, Ty)> = Vec::new();
            self.residual_leaves(class, &rty, &mut leaves);
            for (lc, lty) in leaves {
                match lty {
                    Ty::Var(v) => {
                        if !simple.iter().any(|(c, sv)| *c == lc && *sv == v) {
                            simple.push((lc, v));
                        }
                    }
                    other => pinned.extend(other.free_vars()),
                }
            }
        }
        (simple, pinned)
    }

    /// What `class ty` comes down to once reduced through the givens and
    /// the instances: every constraint of the reduction that is not
    /// satisfied outright — at a variable, at a shape nothing decides
    /// here, or at a type with no instance.
    pub(super) fn residual_leaves(&self, class: &str, ty: &Ty, out: &mut Vec<(String, Ty)>) {
        match self.entail_step(class, ty) {
            Entailment::Satisfied => {}
            Entailment::Demands { subs, .. } => {
                for (c, t) in &subs {
                    self.residual_leaves(c, t, out);
                }
            }
            Entailment::Deferred | Entailment::Stuck | Entailment::Failed => {
                out.push((class.to_string(), ty.clone()));
            }
        }
    }

    /// Push the residual of `class ty` onto `wanted`: the constraint itself
    /// where it cannot be decided here (a variable, an undecided shape) or
    /// never holds (the boundary reports it), its demands' residuals where
    /// an instance reduces it, nothing where it is satisfied outright.
    fn residual_wanted(&mut self, class: &str, ty: &Ty, of: &Wanted, absorbed: &HashSet<TyVar>) {
        if let Ty::Var(v) = ty && absorbed.contains(v) {
            return;
        }
        let step = match self.entail_step(class, ty) {
            Entailment::Deferred | Entailment::Stuck | Entailment::Failed => None,
            Entailment::Satisfied => Some(Vec::new()),
            Entailment::Demands { subs, .. } => Some(subs),
        };
        match step {
            None => self.wanted.push(Wanted {
                class: class.to_string(),
                ty: ty.clone(),
                span: of.span,
                givens: of.givens.clone(),
            }),
            Some(subs) => {
                for (c, t) in subs {
                    self.residual_wanted(&c, &t, of, absorbed);
                }
            }
        }
    }

    /// True when a `declared` class provides `wanted`: they are the same class,
    /// or `wanted` is a transitive superclass of `declared`.
    pub(super) fn class_satisfies(&self, declared: &str, wanted: &str) -> bool {
        if declared == wanted { return true; }
        let mut stack = vec![declared.to_string()];
        let mut seen: HashSet<String> = HashSet::new();
        while let Some(c) = stack.pop() {
            if !seen.insert(c.clone()) { continue; }
            if let Some(info) = self.classes.get(&c) {
                for sup in &info.superclasses {
                    if sup == wanted { return true; }
                    stack.push(sup.clone());
                }
            }
        }
        false
    }

    /// Emit the wanted class constraints for a use of `name`, mapping each
    /// constrained variable to its freshly-instantiated type. Covers both
    /// built-in class methods (`show`/`==`/…) and any user/prelude function
    /// whose signature carries constraints (e.g. `print :: Show a => …`), so a
    /// constraint is checked wherever the function is called.
    pub(super) fn emit_use_constraints(&mut self, name: &str, inst_map: &HashMap<TyVar, Ty>) {
        // The constraints a use owes, as (class, argument) over the
        // variable names of the scheme the use instantiated: the method's
        // constraints — its class's and its own — then the function's
        // declared context in its at-use spelling
        // (`FnContext::at_use`: the scheme and this spelling are always
        // made together — `preregister_signatures`, then `check_function`).
        // The variable names are freshened ones, unique to that scheme,
        // so a local binder that shadows `name` matches none of them.
        let mut constraints: Vec<(String, Ty)> = self.method_context_args(name);
        if let Some(cx) = self.fn_contexts.get(name) {
            constraints.extend(cx.at_use.iter().cloned());
        }
        if constraints.is_empty() {
            return;
        }
        // One rule for every shape of argument: the wanted is the
        // constraint at the instantiation of its variables. At a bare
        // variable that is the type the use picked for it; at a compound
        // type (`Show (F a)`, `GEncode (Rep a)`, `Show (f a)`, `Size (Pair
        // a b)`) the argument with each variable replaced — owed by the
        // caller like any other, and solved where the use is: by a given
        // of the caller at that type, by an instance once a family
        // application reduces or an applied variable is bound (`f (1 ::
        // Int)` owes `Show (F Int)`). A constraint one of whose variables
        // the use did not instantiate is not a use of that scheme (a
        // shadowing local binder).
        let inst: HashMap<&str, &Ty> = inst_map.iter()
            .map(|(v, t)| (v.name.as_str(), t))
            .collect();
        for (class_name, arg) in constraints {
            let wanted = match &arg {
                Ty::Var(v) => match inst.get(v.name.as_str()) {
                    Some(t) => (*t).clone(),
                    None => continue,
                },
                _ => {
                    let vars = arg.free_vars();
                    if !vars.iter().all(|v| inst.contains_key(v.name.as_str())) {
                        continue;
                    }
                    let binds: HashMap<String, Ty> = vars.iter()
                        .map(|v| (v.name.clone(), inst[v.name.as_str()].clone()))
                        .collect();
                    arg.subst_names(&binds)
                }
            };
            self.want(class_name, wanted);
        }
    }

    /// A use of a local binding owes the context of its scheme
    /// (`Scheme::context`) at the use's instantiation — exactly what a use
    /// of a top-level function owes its declared context
    /// (`emit_use_constraints`).
    pub(super) fn emit_scheme_context(&mut self, scheme: &Scheme, inst_map: &HashMap<TyVar, Ty>) {
        if scheme.context.is_empty() {
            return;
        }
        let inst = Subst::from_map(inst_map.clone());
        for (class, arg) in &scheme.context {
            self.want(class.clone(), arg.apply_subst(&inst));
        }
    }

    /// The constraints the class method `method` carries, as (class,
    /// argument) pairs over the variable names of its signature, in the
    /// order of `method_constraints`: the class's own `C classvar` first
    /// (when the signature mentions the class variable), then the
    /// method's own context. Empty for a name that is no class method.
    pub(super) fn method_context_args(&self, method: &str) -> Vec<(String, Ty)> {
        if let Some(args) = self.method_constraint_args.get(method) {
            return args.clone();
        }
        self.method_constraints.get(method)
            .map(|cs| cs.iter()
                .map(|c| (c.class_name.clone(), Ty::Var(TyVar { name: c.type_var.clone(), id: u32::MAX })))
                .collect())
            .unwrap_or_default()
    }

    // --- Typeclass handling ---

    /// `in_prelude`: the declaration is the Prelude's own (`lib/Prelude.mll`),
    /// whose classes carry their `MINIMAL` pragma in the compiler
    /// (`prelude_source_class_minimal`) since the source form has none.
    pub(super) fn register_class(&mut self, name: &str, type_var: &str, superclasses: &[String], methods: &[ClassMethod], in_prelude: bool) {
        // The class variable's kind was already inferred, order-independently
        // and with superclass agreement, by `infer_class_kinds` (pass 1b)
        // and lives in `class_kinds`. `class Foldable t where foldr :: … ->
        // t a -> b` gives `t : Type -> Type` from the use `t a`, with no
        // annotation. Instance heads are later checked against this kind.
        let tv = TyVar { name: type_var.to_string(), id: u32::MAX };
        let mut method_types = Vec::new();
        let mut default_methods = HashMap::new();

        for method in methods {
            // What is reported about a method is reported at its
            // signature (`type_at`; the next declaration resets it).
            self.type_at = method.span.or(self.type_at);
            // A class method is a top-level binding: a second class
            // declaring the same name would overwrite the first's SCHEME in
            // env below while `method_constraints` kept the first's entry
            // (or_insert) — a use site would then typecheck against one
            // class's method type but check (and dispatch through) the
            // OTHER class's constraint, silently accepting ill-typed
            // programs. GHC rejects the duplicate declaration; so do we,
            // keeping the first registration intact.
            if let Some(owner) = self.classes.iter()
                .find(|(cn, ci)| cn.as_str() != name
                    && ci.methods.iter().any(|(m, _)| m == &method.name))
                .map(|(cn, _)| cn.clone())
            {
                self.push_error_ctx_note(
                    DiagnosticKind::Other(format!(
                        "Duplicate class method '{}': already declared by class '{}'",
                        method.name, owner)),
                    format!("declaration of class '{}'", name),
                    format!(
                        "class methods share the module's top-level namespace, so two \
                         classes cannot both declare '{}' — the second declaration \
                         would replace the first's method type while the first's \
                         class constraint stayed in force. GHC rejects this as a \
                         multiple declaration; rename one of the methods.",
                        method.name),
                );
                continue;
            }
            let ty = self.ast_type_to_ty(&method.ty);
            method_types.push((method.name.clone(), ty.clone()));

            // Register class method in env as polymorphic. Quantify EVERY
            // type variable of the signature — the class variable AND the
            // method's own variables (`myfmap :: (a -> b) -> f a -> f b`
            // quantifies a, b, f). Quantifying only the class variable left
            // a and b as shared free variables, so two uses of the method in
            // one definition had to agree on them: `myfmap (+1) (Just 1)`
            // then `myfmap not (Just True)` failed with a false
            // "Cannot unify Int with Bool". Each occurrence must get a
            // fresh instantiation of the full scheme, as GHC does.
            let mut qvars: Vec<TyVar> = ty.free_vars();
            if !qvars.iter().any(|v| v.name == tv.name) {
                qvars.push(tv.clone());
            }
            // Quantify the method's rigid multiplicity variables (`consume ::
            // a %m -> b` in a class) exactly like its type variables, so each
            // use — and each instance — instantiates them independently.
            let mut qmults = Vec::new();
            ty.collect_rigid_mults(&mut qmults);
            self.env.insert(method.name.clone(), Scheme::poly(qvars, qmults, ty.clone()));

            // Synthesize the class constraint carried by this method, exactly
            // as the builtin classes register it by hand (method_constraints
            // for show/==/foldr/mempty/…): a use of the method emits a wanted
            // `ClassName classVar`, mapped through the instantiation at the use
            // site. This is what makes an *undetermined* use — a
            // return-position-only method such as a nullary `def :: a`, whose
            // class variable no argument pins — a compile-time ambiguity error
            // (via check_function's discharge) instead of a runtime crash, and
            // a use at a concrete instance-less type a compile-time NoInstance.
            //
            // Scoped precisely to avoid over-constraining: emit ONLY when the
            // method's signature actually mentions the class variable. When it
            // does not (a degenerate `foo :: Int`), the wanted's variable
            // would be pinned by nothing and *every* use would be ambiguous —
            // so we leave such a method exactly as it compiles today rather
            // than newly rejecting it. When the variable appears in an
            // ARGUMENT (`op :: t a -> Int`), the constraint is still
            // emitted but the discharge machinery leaves it satisfied: the
            // argument's type is a `binder_type`, so the variable is
            // "determined" and never reported as ambiguous — the same reason
            // `show x` resolves silently while `show (read s)` does not.
            let mentions_class_var = ty.free_vars().iter().any(|v| v.name == type_var);
            let mut context: Vec<(String, Ty)> = Vec::new();
            if mentions_class_var {
                context.push((name.to_string(), Ty::Var(tv.clone())));
            }
            // The method's OWN context (`describeWith :: Show b => a -> b
            // -> String`, `eqm :: Eq a => a -> a -> Bool`, `showIt :: Show
            // (f b) => f b -> String`) is part of the method's type,
            // exactly as `traverse`'s `Applicative f` is part of
            // traverse's: it is quantified with the method's variables,
            // and each constraint joins the class's own in
            // `method_constraints` (with its structured argument in
            // `method_constraint_args`), from where the three consumers
            // carry it — a use emits it as a wanted at the instantiated
            // type (`emit_use_constraints`), an instance or default body
            // receives it as a given at the instance's type
            // (`method_context` in check_instance: `Eq a` at `instance C
            // [a]` is the given `Eq [a]`), and the monomorphizer's
            // dictionary convention gives it a dictionary parameter
            // (`method_dict_constraints`). `ast_type_to_ty` above strips
            // the context from the scheme, which is right: the scheme is
            // the method's TYPE, this list its CONTEXT, as for every
            // builtin method.
            for own in self.class_method_own_context(name, method, &ty) {
                if !context.contains(&own) {
                    context.push(own);
                }
            }
            if !context.is_empty() && !self.method_constraints.contains_key(&method.name) {
                self.method_constraints.insert(
                    method.name.clone(),
                    context.iter()
                        .map(|(cls, arg)| TyConstraint {
                            class_name: cls.clone(),
                            type_var: super::constraint_var_spelling(arg),
                        })
                        .collect(),
                );
                self.method_constraint_args.insert(method.name.clone(), context);
            }

            // Store default implementation if present
            if let Some(clauses) = &method.default_clauses {
                default_methods.insert(method.name.clone(), clauses.clone());
            }
        }

        // The minimal complete definition: GHC's rule for a class without a
        // `MINIMAL` pragma — every method without a default is required,
        // each a group of its own — unless the compiler holds the pragma
        // for this Prelude class. (A `{-# MINIMAL #-}` pragma in a source
        // class is not read: the lexer drops every pragma with an "ignored
        // pragma" warning.)
        let minimal = in_prelude.then(|| Self::prelude_source_class_minimal(name)).flatten()
            .unwrap_or_else(|| method_types.iter()
                .filter(|(m, _)| !default_methods.contains_key(m))
                .map(|(m, _)| vec![m.clone()])
                .collect());
        self.classes.insert(name.to_string(), ClassInfo {
            name: name.to_string(),
            type_var: type_var.to_string(),
            superclasses: superclasses.to_vec(),
            methods: method_types,
            default_methods,
            minimal,
        });
    }

    /// The constraints a class method's own signature context adds to the
    /// class's (see `register_class`), as (class, argument) pairs over the
    /// signature's variable names. Every shape GHC2021 admits is carried:
    /// a constraint on one of the method's own variables (Haskell 2010),
    /// on the class variable (ConstrainedClassMethods), at a compound
    /// type (FlexibleContexts). Rejected at the declaration, with the
    /// reason, is what GHC rejects there: a class that is not in scope,
    /// and a constraint that mentions a variable the method's type does
    /// not — ambiguous, since no use could ever determine the variable
    /// and so none could discharge the constraint. `ty` is the converted
    /// method type (context stripped).
    fn class_method_own_context(
        &mut self,
        class_name: &str,
        method: &ClassMethod,
        ty: &Ty,
    ) -> Vec<(String, Ty)> {
        let (constraints, _) = method.ty.signature_context();
        if constraints.is_empty() {
            return Vec::new();
        }
        let ctx = format!("the signature of method '{}' in class '{}'", method.name, class_name);
        let method_vars: HashSet<String> = ty.free_vars().into_iter().map(|v| v.name).collect();
        let mut own: Vec<(String, Ty)> = Vec::new();
        for c in constraints {
            // Known: a builtin or previously registered class, or any class
            // this module declares (registered by the kind pass, pass 1b,
            // whatever its position in the file).
            if !self.classes.contains_key(&c.class_name)
                && !self.class_kinds.contains_key(&c.class_name)
            {
                let kind = self.unknown_class(&c.class_name);
                self.push_error_ctx_note(kind, ctx,
                    format!(
                        "the context of a class method names the classes a use of the \
                         method must provide and an instance body may assume, so '{}' \
                         must be a class that is in scope here",
                        c.class_name));
                return Vec::new();
            }
            let arg = self.ast_type_to_ty(&c.type_arg);
            if let Some(stray) = arg.free_vars().into_iter().find(|v| !method_vars.contains(&v.name)) {
                self.push_error_ctx_note(
                    DiagnosticKind::Other(format!(
                        "Constraint '{} {}' in the signature of method '{}' mentions the type \
                         variable '{}', which the method's type does not",
                        c.class_name, crate::types::paren_ty(&arg), method.name, stray.name)),
                    ctx,
                    format!(
                        "nothing at a use of '{}' could determine '{}', so the constraint \
                         could never be discharged — GHC rejects the signature as ambiguous \
                         (\"Could not deduce ({} {}0)\").",
                        method.name, stray.name, c.class_name, stray.name));
                return Vec::new();
            }
            let entry = (c.class_name.clone(), arg);
            if !own.contains(&entry) {
                own.push(entry);
            }
        }
        own
    }

    /// Extract the head type constructor name from a Type.
    /// e.g. `Maybe a` -> "Maybe", `Int` -> "Int", `[a]` -> "List"
    pub(super) fn type_head_name(ty: &Type) -> Option<String> {
        match ty.bare() {
            Type::Con(name) => Some(name.clone()),
            Type::App(f, _) => Self::type_head_name(f),
            Type::List(_) => Some("List".to_string()),
            Type::IO(_) => Some("IO".to_string()),
            _ => None,
        }
    }

    /// Convert an instance's declared context to TyConstraints over the same
    /// variable names as the (unfreshened) target type. Only the Haskell-2010
    /// form `C tyvar` is accepted, and the variable must be bound by the
    /// instance head; anything else yields an error (when `report` is set —
    /// the silent pre-registration pass leaves reporting to `check_instance`)
    /// and is dropped, so downstream passes only ever see well-formed context
    /// entries.
    fn convert_instance_context(
        &mut self,
        class_name: &str,
        target_ty: &Ty,
        context: &[Constraint],
        report: bool,
    ) -> (Vec<TyConstraint>, Vec<(String, Ty)>) {
        let ty_str = format!("{}", target_ty);
        let head_vars: HashSet<String> =
            target_ty.free_vars().into_iter().map(|v| v.name).collect();
        let mut out = Vec::new();
        let mut applied: Vec<(String, Ty)> = Vec::new();
        for c in context {
            let ctx_str = format!("instance {} {}", class_name, ty_str);
            if !self.classes.contains_key(&c.class_name) {
                if report {
                    let kind = self.scope_error(&c.class_name).unwrap_or_else(|| DiagnosticKind::Other(format!(
                        "Unknown typeclass '{}' in instance context", c.class_name)));
                    self.push_error_ctx(kind, ctx_str);
                }
                continue;
            }
            let var = match c.type_arg.unspanned() {
                Type::Var(v) => v.clone(),
                other => {
                    // A type variable of the head applied to arguments
                    // (`Show (f a)`, `Show (f Int)`): nothing decides it
                    // before the head's variables are bound, so it is a
                    // constraint in its own right, carried beside the
                    // `Class variable` ones (`InstanceInfo::applied`).
                    let arg = self.ast_type_to_ty(other);
                    let mut head = &arg;
                    while let Ty::App(f, _) = head {
                        head = f.as_ref();
                    }
                    let applied_var = matches!(arg, Ty::App(..))
                        && matches!(head, Ty::Var(v) if head_vars.contains(&v.name));
                    if applied_var {
                        if let Some(stray) = arg.free_vars().into_iter()
                            .find(|v| !head_vars.contains(&v.name))
                        {
                            if report {
                                self.push_error_ctx(
                                    DiagnosticKind::Other(format!(
                                        "Constraint '{} {}' in the instance context mentions type variable '{}', which does not appear in the instance head '{}': a use of the instance could never determine what type '{}' is, so the constraint could never be satisfied",
                                        c.class_name, crate::types::paren_ty(&arg), stray.name, ty_str, stray.name)),
                                    ctx_str,
                                );
                            }
                            continue;
                        }
                        // The Paterson conditions (what GHC asks of an
                        // instance context without UndecidableInstances):
                        // no variable occurs more often in the constraint
                        // than in the head, and the constraint is smaller
                        // than the head. They are what makes resolution
                        // end: `Show (f (Fix f)) => Show (Fix f)` at `Fix
                        // Maybe` asks `Show (Maybe (Fix Maybe))`, which
                        // asks `Show (Fix Maybe)` again.
                        fn size(ty: &Ty, vars: &mut HashMap<String, usize>) -> usize {
                            match ty {
                                Ty::Var(v) => { *vars.entry(v.name.clone()).or_default() += 1; 1 }
                                Ty::App(f, a) => size(f, vars) + size(a, vars),
                                Ty::Arrow(a, b, _) => 1 + size(a, vars) + size(b, vars),
                                Ty::List(a) | Ty::IO(a) | Ty::LuaIO(_, a) | Ty::Forall(_, a) => 1 + size(a, vars),
                                Ty::Tuple(es) => 1 + es.iter().map(|e| size(e, vars)).sum::<usize>(),
                                Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) => 1,
                            }
                        }
                        let (mut in_arg, mut in_head) = (HashMap::new(), HashMap::new());
                        let (arg_size, head_size) = (size(&arg, &mut in_arg), size(target_ty, &mut in_head));
                        let repeated = in_arg.iter()
                            .find(|(v, n)| **n > in_head.get(*v).copied().unwrap_or(0))
                            .map(|(v, _)| v.clone());
                        if repeated.is_some() || arg_size >= head_size {
                            if report {
                                let why = match repeated {
                                    Some(v) => format!("the type variable '{}' occurs more often in it than in the instance head '{}'", v, ty_str),
                                    None => format!("it is not smaller than the instance head '{}'", ty_str),
                                };
                                self.push_error_ctx_note(
                                    DiagnosticKind::Other(format!(
                                        "Constraint '{} {}' in the instance context cannot be used: {}, so resolving the instance at a type could ask for the same instance again without end",
                                        c.class_name, crate::types::paren_ty(&arg), why)),
                                    ctx_str,
                                    "these are Haskell's conditions on instance contexts (the Paterson conditions); GHC lifts them with UndecidableInstances, which mata-ll does not have.",
                                );
                            }
                            continue;
                        }
                        if !applied.iter().any(|(k, t)| *k == c.class_name && *t == arg) {
                            applied.push((c.class_name.clone(), arg));
                        }
                        continue;
                    }
                    if report {
                        let shown = crate::types::paren_ty(&arg);
                        self.push_error_ctx_note(
                            DiagnosticKind::Other(format!(
                                "Constraint '{} {}' in the instance context must apply the class to a type variable of the instance head, bare (`C a`) or applied to arguments (`C (f a)`): a constraint at a concrete type constructor is decided by that constructor's own instance, which leaves the constraints on its variables to write here",
                                c.class_name, shown)),
                            ctx_str,
                            "GHC accepts any context type with FlexibleContexts; mata-ll supports `C a` and `C (f t …)` over the head's variables.",
                        );
                    }
                    continue;
                }
            };
            if !head_vars.contains(&var) {
                if report {
                    self.push_error_ctx(
                        DiagnosticKind::Other(format!(
                            "Constraint '{} {}' in the instance context mentions type variable '{}', which does not appear in the instance head '{}': a use of the instance could never determine what type '{}' is, so the constraint could never be satisfied",
                            c.class_name, var, var, ty_str, var)),
                        ctx_str,
                    );
                }
                continue;
            }
            out.push(TyConstraint { class_name: c.class_name.clone(), type_var: var });
        }
        (out, applied)
    }

    /// Register an instance's identity — its (class, head) key, its context
    /// and the mangled names of the methods it will provide — BEFORE any
    /// instance method body is type-checked. Instances are globally visible in
    /// Haskell, so a method body may use its own instance (a recursive `show`
    /// on `Tree a`) or one declared later in the module; checking bodies
    /// against an incomplete instance table would reject those. Mangled method
    /// names are deterministic (`<method>_<Display of the head type>`), so the full mapping is
    /// known before the bodies are checked; `check_instance` later re-registers
    /// the identical info. Silent by design: everything invalid (unknown
    /// class, headless target type, ill-formed context) is skipped here and
    /// reported by `check_instance`.
    pub(super) fn preregister_instance(
        &mut self,
        class_name: &str,
        target_type: &Type,
        context: &[Constraint],
        methods: &[InstanceMethod],
    ) {
        let target_ty = self.ast_type_to_ty(target_type);
        if InstHead::of(&target_ty).is_none() {
            return;
        }
        let Some(class_info) = self.classes.get(class_name).cloned() else { return; };
        let ty_str = format!("{}", target_ty);
        let provided: HashSet<&str> = methods.iter().map(|m| m.name.as_str()).collect();
        let mut method_fns = HashMap::new();
        for (method_name, _) in &class_info.methods {
            if provided.contains(method_name.as_str())
                || class_info.default_methods.contains_key(method_name)
            {
                let generated = minted(method_name, &ty_str);
                self.generated_names.insert(generated.clone(), method_name.clone());
                method_fns.insert(method_name.clone(), generated);
            }
        }
        let (ctx, applied) = self.convert_instance_context(class_name, &target_ty, context, false);
        self.register_instance(InstanceInfo {
            class_name: class_name.to_string(),
            target_type: target_ty,
            method_fns,
            context: Some(ctx),
            applied,
            derived: false,
        });
    }

    /// Is `ty` a valid instance HEAD — a type constructor applied only to
    /// DISTINCT type variables (`Int`, `[a]`, `Maybe a`, `(a, b)`, `Pair a
    /// b`)? Not `[Int]`, `Maybe Bool`, `Pair a a`. Dispatch keys on the
    /// head constructor alone, so anything more specific is ambiguous with the
    /// general head and is rejected.
    fn instance_head_general(ty: &Ty) -> bool {
        let args: Vec<&Ty> = match ty {
            Ty::List(e) => vec![e.as_ref()],
            Ty::Tuple(es) => es.iter().collect(),
            Ty::IO(e) => vec![e.as_ref()],
            Ty::App(_, _) => {
                let mut a = Vec::new();
                let mut cur = ty;
                while let Ty::App(f, x) = cur { a.push(x.as_ref()); cur = f.as_ref(); }
                a
            }
            // Con (nullary like Int), Unit, LuaIO, etc.: no ordinary type
            // arguments to constrain here — accept.
            _ => return true,
        };
        let mut seen = HashSet::new();
        args.iter().all(|arg| matches!(arg, Ty::Var(v) if seen.insert(v.name.clone())))
    }

    /// Haskell 2010 §4.3.2 for one instance (written or derived): every
    /// superclass constraint `S (T u1 … uk)` of `instance cx => C (T u1 …
    /// uk)` must be entailed by `cx` together with the instances in scope.
    /// That is instance resolution under the instance's context as the
    /// givens — `entailed_under_givens`, the same `entail_step` rules a use
    /// site resolves by — so a structural superclass instance (`Eq [a]`
    /// from `Eq a`), a registered one with a context (`Show (Tree a)` from
    /// `Show a`), a builtin one (`Eq Int`) and a context class that is a
    /// superclass of the needed one (`Ord a` gives `Eq a`) all count. A
    /// registry lookup keyed by the bare head (what this used to be)
    /// refused every list, tuple and Maybe head — those instances are
    /// synthesized by mono and have no entry — and could not tell
    /// `instance Eq a => Container [a]` from the context-free spelling
    /// GHC rejects. Every instance head is registered (`preregister_instance`,
    /// pass 4a's derives, the prelude) before any instance is checked, so
    /// a witness declared later in the module is found (T14).
    ///
    /// A DERIVED instance takes the same path with its derived context as
    /// the givens (`deriving (Ord)` on a type without `Eq` is "No instance
    /// for (Eq T) arising from the superclasses of an instance declaration"
    /// in GHC); its message names the deriving clause, since there is no
    /// instance text to point at (T18).
    pub(super) fn check_superclasses(
        &mut self,
        class_name: &str,
        target_ty: &Ty,
        ctx: &[TyConstraint],
        applied: &[(String, Ty)],
        origin: InstanceOrigin<'_>,
    ) {
        let Some(class_info) = self.classes.get(class_name).cloned() else { return };
        let givens: Vec<(String, String)> = ctx.iter()
            .map(|c| (c.class_name.clone(), c.type_var.clone()))
            .collect();
        let paren = crate::types::paren_ty;
        for superclass in &class_info.superclasses {
            let Err((need_class, need_ty)) =
                self.entailed_under_givens(&givens, applied, superclass, target_ty)
            else {
                continue;
            };
            let head = format!(
                "{}instance '{} {}' needs '{} {}' for its superclass '{}'",
                match origin { InstanceOrigin::Written => "", InstanceOrigin::Derived { .. } => "the derived " },
                class_name, paren(target_ty), superclass, paren(target_ty), superclass
            );
            let needed = format!("{} {}", need_class, paren(&need_ty));
            let msg = if matches!(need_ty, Ty::Var(_)) || Self::applied_var_head(&need_ty).is_some() {
                // The demand bottomed out at one of the head's type
                // variables (bare or applied): only the instance context
                // can provide it.
                let unprovided = if ctx.is_empty() && applied.is_empty() {
                    "and the instance has no context".to_string()
                } else {
                    format!(
                        "and the instance context '({})' does not provide it",
                        Self::show_instance_context(ctx, applied)
                    )
                };
                format!(
                    "{}, which needs '{}', {}: add '{}' to the instance context",
                    head, needed, unprovided, needed
                )
            } else if need_class == *superclass && need_ty == *target_ty {
                format!("{}, and there is no instance '{}'", head, needed)
            } else {
                format!(
                    "{}, which needs '{}', and there is no instance '{}'",
                    head, needed, needed
                )
            };
            match origin {
                InstanceOrigin::Written => self.push_error_ctx(
                    DiagnosticKind::Other(msg),
                    format!("instance {} {}", class_name, target_ty),
                ),
                InstanceOrigin::Derived { type_name } => self.push_error_ctx_note(
                    DiagnosticKind::Other(format!(
                        "No instance for '{}' arising from the deriving clause of '{}': {}",
                        needed, type_name, msg
                    )),
                    format!("data {}", type_name),
                    format!(
                        "a derived instance is checked like a written one: its superclasses \
                         must have instances. Add '{}' to the deriving clause of '{}' \
                         (or write 'instance {}'); GHC rejects this too (\"No instance for \
                         ({}) arising from the superclasses of an instance declaration\")",
                        superclass, type_name, needed, needed
                    ),
                ),
            }
        }
    }

    /// Does `ty` name a type constructor nothing defines (`type_name_defined`
    /// is false for it)? Such a reference was already reported where the
    /// type was written.
    fn ty_mentions_undefined_type(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Con(name) => !self.type_name_defined(name),
            Ty::App(f, a) => self.ty_mentions_undefined_type(f) || self.ty_mentions_undefined_type(a),
            Ty::Arrow(a, b, _) => self.ty_mentions_undefined_type(a) || self.ty_mentions_undefined_type(b),
            Ty::List(e) | Ty::IO(e) | Ty::LuaIO(_, e) | Ty::Forall(_, e) => self.ty_mentions_undefined_type(e),
            Ty::Tuple(es) => es.iter().any(|e| self.ty_mentions_undefined_type(e)),
            Ty::Var(_) | Ty::Unit | Ty::Skolem(..) | Ty::Promoted(_) => false,
        }
    }

    /// The deferred checks of pass 4a's derived instances (`DerivedObligation`),
    /// run in pass 4b once every written instance is preregistered: a
    /// derived instance may lean on an instance declared anywhere in the
    /// module — `instance Eq T` written below `data T … deriving (Ord)`, a
    /// field type whose own deriving clause comes later — exactly as a
    /// written instance may (T14). Two requirements, both entailed under
    /// the derived context (H2010 §11: the derived instance's context is
    /// the class at every field type, simplified; what does not simplify
    /// to a context constraint must hold outright):
    ///
    ///   * the superclasses, as for a written instance (`check_superclasses`);
    ///   * for the structural derives, the class at every field type —
    ///     `data P = P A deriving (Eq)` with no `Eq A` is GHC's "No instance
    ///     for (Eq A) arising from the first field of 'P' (type 'A')".
    ///
    /// The monomorphizer's "No instance for '==' on type 'A'" at the
    /// derived method remains as the backstop; this check is the one that
    /// names the deriving clause and the missing instance, at the data
    /// declaration (T18).
    pub(super) fn check_derived_obligations(&mut self) {
        let paren = crate::types::paren_ty;
        let obligations = std::mem::take(&mut self.derived_obligations);
        self.infer_derived_contexts(&obligations);
        for ob in obligations {
            if let Some(idx) = ob.decl_idx {
                self.set_decl_position(idx);
            }
            let (context, applied) = self.derived_instance_context(&ob);
            self.check_superclasses(
                &ob.class, &ob.target, &context, &applied,
                InstanceOrigin::Derived { type_name: &ob.type_name },
            );
            let givens: Vec<(String, String)> = context.iter()
                .map(|c| (c.class_name.clone(), c.type_var.clone()))
                .collect();
            // One report per missing instance: a type used by several
            // fields is reported once, at its first field.
            let mut reported: HashSet<String> = HashSet::new();
            for demand in &ob.demands {
                let (con, fty) = (&demand.con, &demand.field_ty);
                // A field naming a type that does not exist was reported at
                // the data declaration ("Unknown type 'Boolean'"); the
                // instance it then lacks is a consequence of that error, not
                // a second one — GHC stops at the scope error too.
                if self.ty_mentions_undefined_type(fty) {
                    continue;
                }
                let Err((need_class, need_ty)) =
                    self.entailed_under_givens(&givens, &applied, &ob.class, &demand.at)
                else {
                    continue;
                };
                let needed = format!("{} {}", need_class, paren(&need_ty));
                if !reported.insert(needed.clone()) {
                    continue;
                }
                let wanted = format!("{} {}", ob.class, paren(&demand.at));
                let via = if needed == wanted {
                    String::new()
                } else {
                    format!(", which needs '{}'", needed)
                };
                let type_name = ob.type_name.clone();
                let con_name = self.source_name(con).to_string();
                self.push_error_ctx_note(
                    DiagnosticKind::Other(format!(
                        "No instance for '{}' arising from a field of constructor '{}' \
                         (type '{}') in the deriving clause of '{}': the derived instance \
                         '{} {}' needs '{}'{}, and there is no instance '{}'",
                        needed, con_name, fty, type_name,
                        ob.class, paren(&ob.target), wanted, via, needed
                    )),
                    format!("data {}", type_name),
                    match need_ty {
                        // The class at an applied type variable that is
                        // not built from distinct type variables alone
                        // (`Show (f Int)`, `Show (f (Fix f))`): GHC puts
                        // only constraints over type variables in an
                        // inferred context and refuses the rest.
                        _ if Self::applied_var_head(&need_ty).is_some() => format!(
                            "a derived instance's context is inferred, and an inferred \
                             context holds constraints built from type variables only \
                             (`{c} a`, `{c} (f a)`); '{n}' is not one. GHC rejects this too \
                             (\"No instance for ({n}) arising from the first field of '{k}'\") \
                             and suggests a standalone deriving declaration, which mata-ll \
                             does not have: write `instance {n} => {c} {t}` by hand.",
                            c = ob.class, n = needed, k = con_name, t = paren(&ob.target)
                        ),
                        Ty::Arrow(..) | Ty::IO(_) | Ty::LuaIO(..) | Ty::Forall(..) => format!(
                            "a derived {} instance works through every field type's own \
                             instance, and a function or action has none (nothing can \
                             compare, show or bound one); GHC rejects this too (\"No \
                             instance for ({}) arising from the first field of '{}'\")",
                            ob.class, needed, con_name
                        ),
                        // The class at a type-family application that does
                        // not reduce while the type's parameters are unknown.
                        _ if crate::types::family_stuck_note(&need_ty, &self.ty_families).is_some() => format!(
                            "{}. A derived instance's context is inferred, and an inferred \
                             context holds constraints on type variables only, so '{n}' cannot \
                             be part of it. GHC rejects this too (\"No instance for ({n}) \
                             arising from the first field of '{k}'\") and suggests a \
                             standalone deriving declaration with the context written out, \
                             which mata-ll does not have; nor can a written instance's \
                             context hold a constraint at a type family application here. \
                             Give the field a type whose instance does not depend on the \
                             family, or write the function over '{t}' with '{n}' in its own \
                             signature's context instead of an instance.",
                            self.stuck_leaf_note(&need_ty),
                            n = needed, k = con_name, t = paren(&ob.target)
                        ),
                        _ => format!(
                            "a derived {} instance works through every field type's own \
                             instance. Give '{}' one — `deriving ({})` on its declaration, \
                             or a written instance; GHC rejects this too (\"No instance \
                             for ({}) arising from the first field of '{}'\")",
                            ob.class, paren(&need_ty), need_class, needed, con_name
                        ),
                    },
                );
            }
        }
        self.clear_decl_position();
    }

    /// The registered context of the instance `ob` describes.
    fn derived_instance_context(&self, ob: &DerivedObligation) -> (Vec<TyConstraint>, Vec<(String, Ty)>) {
        InstHead::of(&ob.target)
            .and_then(|h| self.instances.get(&(ob.class.clone(), h)))
            .map(|inst| (inst.context.clone().unwrap_or_default(), inst.applied.clone()))
            .unwrap_or_default()
    }

    /// May `ty` stand in an INFERRED context? GHC's rule for a derived
    /// instance (`validDerivPred`): the constraint's type is built from
    /// type variables alone, each occurring once — `f a`, `g (f a)`; not
    /// `f Int`, `f [a]`, `f a a` or `f (Fix f)`.
    fn inferable_applied(ty: &Ty) -> bool {
        fn walk(ty: &Ty, seen: &mut HashSet<String>) -> bool {
            match ty {
                Ty::Var(v) => seen.insert(v.name.clone()),
                Ty::App(f, a) => walk(f, seen) && walk(a, seen),
                _ => false,
            }
        }
        walk(ty, &mut HashSet::new())
    }

    /// What `class ty` still asks for once reduced through the instances
    /// (the same `entail_step` recursion as `has_instance`): `vars` gets
    /// the (class, type variable) leaves — the constraints an instance
    /// context carries in `InstanceInfo::context` — and `stuck` the
    /// leaves at a type variable APPLIED to arguments (`Show (f a)`),
    /// which no instance decides: context material too
    /// (`InstanceInfo::applied`) when they are built from type variables
    /// alone. A leaf with no instance at all contributes nothing: the
    /// obligation check reports it.
    fn derived_residual(
        &self,
        class: &str,
        ty: &Ty,
        vars: &mut Vec<(String, String)>,
        stuck: &mut Vec<(String, Ty)>,
    ) {
        match self.entail_step(class, ty) {
            Entailment::Deferred => {
                if let Ty::Var(v) = ty {
                    vars.push((class.to_string(), v.name.clone()));
                }
            }
            // An applied type variable is context material; an unreduced
            // family application is not (GHC infers no `Show (F a)`), and
            // the obligation check reports it.
            Entailment::Stuck => {
                if Self::applied_var_head(ty).is_some() {
                    stuck.push((class.to_string(), ty.clone()));
                }
            }
            Entailment::Demands { subs, .. } => {
                for (c, t) in &subs {
                    self.derived_residual(c, t, vars, stuck);
                }
            }
            Entailment::Satisfied | Entailment::Failed => {}
        }
    }

    /// Infer the context of every derived instance that has requirements
    /// (`DerivedObligation::demands`) — GHC's inference for a `deriving`
    /// clause: the instance needs its class at every demanded type and
    /// each superclass at its own head, and the context is what those
    /// simplify to through the instances in scope, the other derived
    /// instances of the module among them. Their contexts are unknowns of
    /// the same system (`data A a = A (B a)`, `data B a = B (A a) a`), so
    /// it is solved as GHC solves it: every context starts empty and is
    /// recomputed from the current ones until none changes. A context
    /// only ever grows, and there are finitely many (class, parameter)
    /// pairs, so this ends.
    ///
    /// What the result is NOT is "the class at every parameter that occurs
    /// in a field" (what it used to be): `data T a = T (Proxy a) deriving
    /// Show` over a `Proxy` whose own instance asks nothing of `a` has
    /// the empty context under GHC, and `show (T Proxy :: T (Int -> Int))`
    /// is a valid program.
    ///
    /// The instance context is also each method function's declared
    /// context (`fn_contexts`), from which the monomorphizer builds the
    /// dictionary parameters of the instance's dictionary form.
    fn infer_derived_contexts(&mut self, obligations: &[DerivedObligation]) {
        let inferred: Vec<&DerivedObligation> =
            obligations.iter().filter(|ob| !ob.demands.is_empty()).collect();
        loop {
            let mut changed = false;
            for ob in &inferred {
                let Some(head) = InstHead::of(&ob.target) else { continue };
                let key = (ob.class.clone(), head);
                let mut vars: Vec<(String, String)> = Vec::new();
                let mut stuck = Vec::new();
                for demand in &ob.demands {
                    self.derived_residual(&ob.class, &demand.at, &mut vars, &mut stuck);
                }
                let superclasses = self.classes.get(&ob.class)
                    .map(|ci| ci.superclasses.clone())
                    .unwrap_or_default();
                for superclass in &superclasses {
                    self.derived_residual(superclass, &ob.target, &mut vars, &mut stuck);
                }
                // Simplified as GHC writes it: each constraint once, and
                // none that another on the same variable provides (`Eq a`
                // beside `Ord a`); in the order of the head's parameters.
                let mut context: Vec<TyConstraint> = Vec::new();
                for (class, var) in &vars {
                    let implied = vars.iter().any(|(c, v)| {
                        v == var && c != class && self.class_satisfies(c, class)
                    });
                    let seen = context.iter()
                        .any(|c| c.class_name == *class && c.type_var == *var);
                    if !implied && !seen {
                        context.push(TyConstraint { class_name: class.clone(), type_var: var.clone() });
                    }
                }
                let params: Vec<String> = ob.target.free_vars()
                    .into_iter().map(|v| v.name).collect();
                context.sort_by_key(|c| params.iter().position(|p| *p == c.type_var)
                    .unwrap_or(usize::MAX));
                // The residuals at an applied type variable (`Show (f
                // a)`), which GHC keeps in the inferred context as they
                // are when they are built from type variables alone
                // (`inferable_applied`); the others are not context
                // material, and the obligation check reports them.
                let mut applied: Vec<(String, Ty)> = Vec::new();
                for (class, ty) in &stuck {
                    if !Self::inferable_applied(ty) {
                        continue;
                    }
                    let implied = stuck.iter().any(|(c, t)| {
                        t == ty && c != class && self.class_satisfies(c, class)
                    });
                    if !implied && !applied.iter().any(|(c, t)| c == class && t == ty) {
                        applied.push((class.clone(), ty.clone()));
                    }
                }
                let Some(inst) = self.instances.get_mut(&key) else { continue };
                let same = inst.context.as_ref().is_some_and(|old| {
                    old.len() == context.len() && old.iter().zip(&context)
                        .all(|(a, b)| a.class_name == b.class_name && a.type_var == b.type_var)
                }) && inst.applied == applied;
                if !same {
                    inst.context = Some(context);
                    inst.applied = applied;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        for ob in &inferred {
            let (context, applied) = self.derived_instance_context(ob);
            if context.is_empty() && applied.is_empty() {
                continue;
            }
            let declared: Vec<(String, Ty)> = context.iter().map(|c| (
                c.class_name.clone(),
                Ty::Var(TyVar { name: c.type_var.clone(), id: u32::MAX }),
            )).chain(applied.iter().cloned()).collect();
            for mangled in &ob.method_fns {
                self.fn_contexts.insert(mangled.clone(),
                    FnContext { declared: declared.clone(), ..FnContext::default() });
            }
        }
    }

    pub(super) fn check_instance(
        &mut self,
        class_name: &str,
        target_type: &Type,
        context: &[Constraint],
        methods: &[InstanceMethod],
    ) -> Vec<TFunction> {
        // A type-family application is no instance head: it is not a type
        // of its own but whatever it reduces to, and an instance attaches
        // to a type constructor. Lowering the head would reduce it and
        // declare the instance for the reduct without a word.
        if let Some(app) = self.family_application_in(target_type) {
            let head = super::kind::show_ast_type(target_type);
            self.push_error_ctx_note(
                DiagnosticKind::Other(format!(
                    "Illegal type family application '{}' in the instance head 'instance {} {}'",
                    app, class_name,
                    if head.contains(' ') { format!("({})", head) } else { head.clone() }
                )),
                format!("instance {} {}", class_name, head),
                "an instance is declared for a type constructor, which is what instance \
                 resolution looks up; a type family application names no constructor — it \
                 stands for the type it reduces to. Declare the instance for that type. GHC \
                 rejects this too (\"Illegal type synonym family application in \
                 instance\")".to_string(),
            );
            return vec![];
        }
        let target_ty = self.ast_type_to_ty(target_type);
        let ty_str = format!("{}", target_ty);

        // An instance must attach to a head constructor (a named type, a list,
        // a tuple, or ()). Function types, bare type variables, etc. have no
        // instance head — nothing could ever be resolved to such an instance.
        let target_head = match InstHead::of(&target_ty) {
            Some(h) => h,
            None => {
                self.push_error_ctx(
                    DiagnosticKind::Other(format!(
                        "Cannot define an instance for '{}': an instance must be \
                         for a named type constructor, a list, a tuple, or ()",
                        ty_str
                    )),
                    format!("instance {} {}", class_name, ty_str),
                );
                return vec![];
            }
        };

        // Instance dispatch keys on the head constructor alone (InstHead), so
        // the head's type arguments must be DISTINCT type variables — an
        // argument-specialized head like `Pretty [Int]` or `Pretty (Pair
        // Int Int)` shares its head (`List`, `Pair`) with `Pretty [a]`
        // / `Pretty (Pair a b)` and every other argument choice, and would
        // silently mis-dispatch (`pretty [True]` running the `[Int]` body).
        // Reject it — GHC needs FlexibleInstances/OverlappingInstances for such
        // heads, which mata-ll does not have.
        if !Self::instance_head_general(&target_ty) {
            self.push_error_ctx_note(
                DiagnosticKind::Other(format!(
                    "Instance head '{}' is too specific: an instance must be for a \
                     type constructor applied to DISTINCT type variables (e.g. \
                     '[a]', 'Maybe a', 'Pair a b'), not to concrete or repeated \
                     type arguments",
                    ty_str
                )),
                format!("instance {} {}", class_name, ty_str),
                format!(
                    "mata-ll resolves an instance by its head constructor only, so '{}' \
                     would be indistinguishable from every other argument choice at the \
                     same head and could silently mis-dispatch. GHC accepts this only \
                     with FlexibleInstances / OverlappingInstances, which mata-ll does \
                     not support.",
                    ty_str
                ),
            );
            return vec![];
        }

        // A second SOURCE instance for the same (class, head) — a duplicate or
        // an overlap that shares a head — is a compile error (GHC rejects
        // duplicate/overlapping instances). Registration is last-writer-wins, so
        // without this the later declaration would silently shadow the earlier.
        // Only local/imported instances are tracked: a user instance that
        // duplicates a Prelude one (e.g. `instance Foldable []`) shares the
        // Prelude's non-local class AND type, so the orphan check below already
        // rejects it — reporting it as a duplicate too would be redundant.
        if !self.checking_prelude
            && !self.checked_instance_heads.insert((class_name.to_string(), target_head.clone()))
        {
            self.push_error_ctx_note(
                DiagnosticKind::Other(format!(
                    "Duplicate instance '{} {}': an instance for this class and head \
                     constructor is already declared",
                    class_name, ty_str
                )),
                format!("instance {} {}", class_name, ty_str),
                "mata-ll allows one instance per (class, head constructor); two \
                 declarations that share a head — a repeat, or overlapping heads like \
                 '[a]' and '[Int]' — would mis-dispatch. Remove or merge one.",
            );
            return vec![];
        }

        // Orphan instance detection: either the class or the type must be local.
        // Only the MAIN module (`checking_local`) is checked. Imported modules —
        // the stdlib (JSON, Data.Generics, …) and user libraries alike — are
        // trusted to be coherent, exactly as the implicit Prelude is: mata-ll
        // compiles the whole program together, so there is no cross-build
        // incoherence for the orphan rule to guard against in library code, and
        // a stdlib module legitimately declares instances for builtin types it
        // codes against (`instance ToJSON Int`, the generic combinator
        // instances). The check still fires for the top-level program, where it
        // catches a user adding a rogue instance for a class and type they own
        // neither of. `local_classes`/`local_types` are the main module's own
        // declarations (see `check_module_with_local_start`).
        if self.orphan_check_enabled && self.checking_local && self.scope_error(class_name).is_none() {
            let type_head = Self::type_head_name(target_type);
            let class_is_local = self.local_classes.contains(class_name);
            let type_is_local = type_head.as_ref().is_some_and(|t| self.local_types.contains(t));
            if !class_is_local && !type_is_local {
                self.push_error_ctx(
                    DiagnosticKind::Other(format!(
                        "Orphan instance: neither class '{}' nor type '{}' is defined in this module",
                        class_name, ty_str
                    )),
                    format!("instance {} {}", class_name, ty_str),
                );
            }
        }

        let class_info = match self.classes.get(class_name) {
            Some(ci) => ci.clone(),
            None => {
                self.push_error_ctx(
                    self.unknown_class(class_name),
                    format!("instance {} {}", class_name, ty_str),
                );
                return vec![];
            }
        };

        // Hashable's instances are fixed: the scalar key types and the
        // structural shapes over them. Its methods are the compiler's own
        // evidence (the key encoder and order, see prelude.rs), which no
        // program can define, so an instance a program declares could
        // only be method-less — a key the runtime would silently hash by
        // table identity or reject at the first use.
        if class_name == "Hashable" {
            self.push_error_ctx_note(
                DiagnosticKind::Other(format!(
                    "cannot declare an instance of 'Hashable' for type '{}': \
                     HashMap keys are the scalar types (Int, Number, String, \
                     Bool, ByteString) and tuples, lists and Maybe of them",
                    ty_str
                )),
                format!("instance {} {}", class_name, ty_str),
                "Hashable has no GHC counterpart: it is mata-ll's HashMap key \
                 class, whose evidence (the key's encoding and order in the \
                 Lua table) the compiler supplies for the builtin key types \
                 only; to key a map by your own type, convert the key to one \
                 of them (a String or a tuple of its fields)",
            );
            return vec![];
        }

        // Validate and convert the declared context (reporting any ill-formed
        // entry); the well-formed part is registered on the instance so a use
        // site knows what to demand of the concrete type arguments. Converted
        // BEFORE the superclass check below, which reads it as the givens.
        let (ctx, applied) = self.convert_instance_context(class_name, &target_ty, context, true);

        // Superclass check, Haskell 2010 §4.3.2: for `instance cx => C (T u1
        // … uk)`, every superclass constraint `S (T u1 … uk)` must be
        // entailed by `cx` together with the instances in scope. That is
        // instance resolution under the instance's context as the givens —
        // `entailed_under_givens`, the same `entail_step` rules a use site
        // resolves by — so a structural superclass instance (`Eq [a]` from
        // `Eq a`), a registered one with a context (`Show (Tree a)` from
        // `Show a`), a builtin one (`Eq Int`) and a context class that is a
        // superclass of the needed one (`Ord a` gives `Eq a`) all count. A
        // registry lookup keyed by the bare head (what this used to be)
        // refused every list, tuple and Maybe head — those instances are
        // synthesized by mono and have no entry — and could not tell
        // `instance Eq a => Container [a]` from the context-free spelling
        // GHC rejects. Every instance head is registered (`preregister_instance`,
        // pass 4a's derives, the prelude) before any instance is checked, so
        // a witness declared later in the module is found (T14).
        self.check_superclasses(class_name, &target_ty, &ctx, &applied, InstanceOrigin::Written);

        let mut instance_info = InstanceInfo {
            class_name: class_name.to_string(),
            target_type: target_ty.clone(),
            method_fns: HashMap::new(),
            context: Some(ctx.clone()),
            applied: applied.clone(),
            derived: false,
        };

        let mut result_fns = Vec::new();
        let provided_methods: std::collections::HashSet<String> =
            methods.iter().map(|m| m.name.clone()).collect();

        // Substituting the class variable with the target type must not capture:
        // for `instance C [a]`, the target type's own `a` is a different variable
        // from the class's `a`, but both are spelled TyVar { name: "a", id: MAX }.
        // Substituting `a := [a]` directly makes apply_subst chase its own output
        // forever (a → [a] → [[a]] → …) and overflow the stack. Alpha-rename the
        // target type's variables to fresh ones first; only this freshened copy
        // is used to specialize method types — instance registration and error
        // messages keep the user's spelling.
        let mut renames: HashMap<TyVar, Ty> = HashMap::new();
        for v in target_ty.free_vars() {
            let fresh = self.fresh_var("_inst");
            renames.insert(v, fresh);
        }
        let fresh_target_ty = target_ty.apply_subst(&Subst::from_map(renames.clone()));
        self.instance_var_spelling = renames.iter()
            .filter_map(|(v, fresh)| match fresh {
                Ty::Var(f) => Some((f.name.clone(), v.name.clone())),
                _ => None,
            })
            .collect();

        // The declared context, re-expressed over the freshened instance
        // variables the specialized method types use. Registered as each
        // method's declared function context (fn_contexts) — exactly the
        // mechanism a constrained top-level function (`f :: Show a => …`)
        // uses — so a method body may use the context's class methods on the
        // instance's type variables, and check_function discharges those
        // wanteds against the declared context instead of rejecting them.
        let ctx_fresh: Vec<(String, Ty)> = ctx.iter().filter_map(|c| {
            let (_, fresh) = renames.iter().find(|(v, _)| v.name == c.type_var)?;
            let Ty::Var(_) = fresh else { return None };
            Some((c.class_name.clone(), fresh.clone()))
        })
        // The constraints at an applied variable follow, over the same
        // freshened variables: a function context holds them as it holds
        // a signature's `Show (f a)`.
        .chain(applied.iter().map(|(class, arg)| {
            (class.clone(), arg.apply_subst(&Subst::from_map(renames.clone())))
        }))
        .collect();

        // The class method's own constraints beyond the class's (`traverse`'s
        // `Applicative f`, a source class's `describeWith :: Show b => …`),
        // over the method type's variable names. The method's function at
        // this instance is a constrained function whose context is the
        // instance's context FOLLOWED BY these: `check_function` lets the
        // body assume both (the skolem givens), and the monomorphizer gives
        // both dictionary parameters when the function goes dictionary-
        // passing (past the specialization cap, or called from a
        // dictionary-passing body at a still-polymorphic `b`) — the
        // instance's dictionaries first, then the method's own, the order
        // the instance's dictionary form takes them in (`ensure_dictform`).
        // Kept apart from the context (a table of body givens alone), the
        // method's own constraints reached the body's givens only, and the
        // function past the cap became a type-erased shared copy whose
        // `show b` printed a constructor tag. The class's own constraint is
        // the instance itself (its context above says what the instance's
        // variables provide).
        //
        // Each of the method's constraints is taken at this instance: the
        // class variable in its argument is the instance's type, so `eqm
        // :: Eq a => a -> a -> Bool` declares `Eq [a]` at `instance C
        // [a]` — a given at a compound type like a signature's (GHC: the
        // method's context is instantiated with the instance type and
        // given to the body; it is the USE that owes `Eq [a]`, so an
        // instance whose type has no `Eq` is still an instance) — and a
        // constraint on the method's own variables is itself.
        let class_var = TyVar { name: class_info.type_var.clone(), id: u32::MAX };
        let at_instance = Subst::singleton(class_var.clone(), fresh_target_ty.clone());
        let method_context = |checker: &Self, method: &str| -> Vec<(String, Ty)> {
            let mut declared = ctx_fresh.clone();
            for (cls, arg) in checker.method_context_args(method) {
                if cls == class_name && arg == Ty::Var(class_var.clone()) {
                    continue;
                }
                let entry = (cls, arg.apply_subst(&at_instance));
                if !declared.contains(&entry) {
                    declared.push(entry);
                }
            }
            declared
        };

        // The instance as a context line names it: `K (Maybe a)`.
        let instance_shown = format!("{} {}", class_name, crate::types::paren_ty(&target_ty));
        for method_def in methods {
            // Find the class method's type
            let class_method_ty = class_info.methods.iter()
                .find(|(n, _)| n == &method_def.name)
                .map(|(_, ty)| ty.clone());

            let method_ty = match class_method_ty {
                Some(ty) => {
                    // Substitute the class type variable with the target type
                    // A family application over the class variable reduces
                    // at the instance (`m :: a -> Fn a` at `Int` is `Int ->
                    // Int -> Int` when `Fn Int = Int -> Int`): the method's
                    // type here is the reduced one, the type its equations
                    // are checked against and its uses see.
                    let tv = TyVar { name: class_info.type_var.clone(), id: u32::MAX };
                    let subst = Subst::singleton(tv, fresh_target_ty.clone());
                    let at_instance = ty.apply_subst(&subst);
                    self.reduce_family_ty(&at_instance).unwrap_or(at_instance)
                }
                None => {
                    self.push_error_ctx(
                        DiagnosticKind::Other(format!("'{}' is not a method of class '{}'",
                            method_def.name, class_name)),
                        format!("instance {} {}", class_name, ty_str),
                    );
                    continue;
                }
            };

            // The method's function at this instance: `show·Color`
            // (`ast::minted`: a spelling no source name has).
            let mangled_name = minted(&method_def.name, &ty_str);
            instance_info.method_fns.insert(method_def.name.clone(), mangled_name.clone());
            self.generated_names.insert(mangled_name.clone(), method_def.name.clone());
            if let Some(f) = &self.cur_file {
                self.fn_files.insert(mangled_name.clone(), f.clone());
            }
            self.def_origins.insert(mangled_name.clone(), DefOrigin::InstanceMethod {
                method: method_def.name.clone(),
                instance: instance_shown.clone(),
            });

            // Type-check the instance method against the specialized type,
            // with the instance's declared context and the method's own
            // constraints as its declared context.
            let declared = method_context(self, &method_def.name);
            if !declared.is_empty() {
                self.fn_contexts.insert(mangled_name.clone(),
                    FnContext { declared, ..FnContext::default() });
            }
            if let Some(tfun) = self.check_function(&mangled_name, &method_def.clauses, &method_ty) {
                result_fns.push(tfun);
            }
        }

        // Fill in default method implementations for any methods not provided by the instance
        for (method_name, method_ty) in &class_info.methods {
            if provided_methods.contains(method_name) {
                continue;
            }
            if let Some(default_clauses) = class_info.default_methods.get(method_name) {
                let tv = TyVar { name: class_info.type_var.clone(), id: u32::MAX };
                let subst = Subst::singleton(tv, fresh_target_ty.clone());
                let specialized_ty = method_ty.apply_subst(&subst);
                let specialized_ty = self.reduce_family_ty(&specialized_ty).unwrap_or(specialized_ty);

                let mangled_name = minted(method_name, &ty_str);
                instance_info.method_fns.insert(method_name.clone(), mangled_name.clone());
                self.generated_names.insert(mangled_name.clone(), method_name.clone());
                if let Some(f) = &self.cur_file {
                    self.fn_files.insert(mangled_name.clone(), f.clone());
                }
                self.default_sites.insert(mangled_name.clone(), (self.decl_at, self.cur_file.clone()));
                self.def_origins.insert(mangled_name.clone(), DefOrigin::DefaultMethod {
                    method: method_name.clone(),
                    class: class_name.to_string(),
                    instance: instance_shown.clone(),
                });

                // A default body is checked at this instance's type, so it
                // gets the same declared context as an explicit method body.
                let declared = method_context(self, method_name);
                if !declared.is_empty() {
                    self.fn_contexts.insert(mangled_name.clone(),
                        FnContext { declared, ..FnContext::default() });
                }
                // The class variable scopes over the default method's body
                // (`scoped_tyvars`); here it is the instance's type.
                self.class_scoped = Some((class_info.type_var.clone(), fresh_target_ty.clone()));
                if let Some(tfun) = self.check_function(&mangled_name, default_clauses, &specialized_ty) {
                    result_fns.push(tfun);
                }
            }
        }

        self.instance_var_spelling.clear();
        self.warn_missing_methods(class_name, &target_ty, &class_info, &provided_methods);

        self.register_instance(instance_info);

        result_fns
    }

    /// GHC's `-Wmissing-methods`, at the instance declaration: one warning
    /// per group of the class's minimal complete definition
    /// (`ClassInfo::minimal`) that the instance leaves empty. A warning,
    /// not an error, because the program is still GHC's: a required method
    /// with no default is absent — its use is a compile error here
    /// ("No instance for '<method>' on type '<T>'", where GHC fails at run
    /// time) — and a mutual pair with neither half given recurses between
    /// the two defaults at the first use, under GHC and here alike. The
    /// derived instances never come through here (each defines every
    /// method), nor do the builtin ones.
    fn warn_missing_methods(
        &mut self,
        class_name: &str,
        target_ty: &Ty,
        class_info: &ClassInfo,
        provided: &std::collections::HashSet<String>,
    ) {
        let paren = crate::types::paren_ty;
        let head = format!("instance '{} {}'", class_name, paren(target_ty));
        for group in &class_info.minimal {
            if group.iter().any(|m| provided.contains(m)) {
                continue;
            }
            let quoted: Vec<String> = group.iter().map(|m| format!("'{}'", m)).collect();
            let (msg, note) = match quoted.as_slice() {
                [] => continue,
                [one] => (
                    format!("{} gives no {}, and the class has no default for it", head, one),
                    format!(
                        "a use of {} at '{}' is a compile error here (\"No instance for {} on type \
                         '{}'\"); GHC accepts the instance with this same warning \
                         (-Wmissing-methods) and fails at run time at the first use",
                        one, paren(target_ty), one, paren(target_ty)
                    ),
                ),
                [first, second] => (
                    format!(
                        "{} gives neither {} nor {}: one of them is required (the other follows from it)",
                        head, first, second
                    ),
                    format!(
                        "the class defines each of {} and {} in terms of the other, so with neither \
                         given a use of either one recurses without end at run time; GHC accepts \
                         the instance with this same warning (-Wmissing-methods), and the program \
                         loops at the first use there as it does here",
                        first, second
                    ),
                ),
                many => (
                    format!(
                        "{} gives none of {}: one of them is required (the others follow from it)",
                        head, many.join(", ")
                    ),
                    format!(
                        "the class defines each of {} in terms of the others, so with none given a \
                         use of any one recurses without end at run time; GHC accepts the instance \
                         with this same warning (-Wmissing-methods)",
                        many.join(", ")
                    ),
                ),
            };
            self.push_warning_span(
                DiagnosticKind::Other(msg),
                format!("instance {} {}", class_name, target_ty),
                None,
                vec![note],
            );
        }
    }

    /// Expose instances for the monomorphizer
    pub fn get_instances(&self) -> &HashMap<(String, InstHead), InstanceInfo> {
        &self.instances
    }

    /// The class constraints each class method carries, by method name —
    /// the class's own `C classvar` and, for a method such as `traverse`,
    /// its additional ones (`Applicative f`). The monomorphizer's
    /// dictionary convention gives the additional ones their own
    /// dictionaries (see mono's `method_dict_constraints`).
    pub fn get_method_constraints(&self) -> &HashMap<String, Vec<TyConstraint>> {
        &self.method_constraints
    }

    /// The structured argument of every `get_method_constraints` entry,
    /// parallel to it by position, over the variable names of the
    /// method's signature (`method_context_args`): how the monomorphizer
    /// carries a method's constraint on the class variable or at a
    /// compound type, which no variable name keys.
    pub fn get_method_constraint_args(&self) -> HashMap<String, Vec<(String, Ty)>> {
        self.method_constraints.keys()
            .map(|m| (m.clone(), self.method_context_args(m)))
            .collect()
    }

    /// Expose the constructor table for the monomorphizer (the existential
    /// constructors' declared field types and contexts drive dictionary
    /// capture — see mono's `ex_ctors`).
    pub fn get_constructors(&self) -> &HashMap<String, ConInfo> {
        &self.constructors
    }

    /// Typeclass constraints per function for dictionary passing, in the
    /// declared (source) spelling. A view synthesized from `fn_contexts`:
    /// each constraint's `type_var` is its argument variable's name, or an
    /// inert placeholder for a compound argument (which no name-keyed
    /// consumer can match — compound constraints are routed by their
    /// structured argument, `get_fn_constraint_args`).
    pub fn get_fn_constraints(&self) -> HashMap<String, Vec<TyConstraint>> {
        self.fn_contexts.iter()
            .map(|(name, cx)| (name.clone(), cx.declared.iter()
                .map(|(cls, arg)| TyConstraint {
                    class_name: cls.clone(),
                    type_var: constraint_var_spelling(arg),
                })
                .collect()))
            .collect()
    }

    /// The declared constraints re-expressed over each checked function's
    /// FINAL type variable names (see check_function) — the names on the
    /// TFunction the monomorphizer sees. The dictionary-passing rewrite
    /// matches constraint variables against that type, so it must use these;
    /// the source-name spelling in `get_fn_constraints` never matches it.
    /// A constraint whose final argument is not a bare variable falls back
    /// to its at-use spelling, matching nothing by name (as intended).
    pub fn get_fn_dict_constraints(&self) -> HashMap<String, Vec<TyConstraint>> {
        self.fn_contexts.iter()
            .filter(|(_, cx)| !cx.at_dict.is_empty())
            .map(|(name, cx)| (name.clone(), cx.at_dict.iter().zip(cx.at_use.iter())
                .map(|((cls, arg), (_, use_arg))| TyConstraint {
                    class_name: cls.clone(),
                    type_var: match arg {
                        Ty::Var(v) => v.name.clone(),
                        _ => constraint_var_spelling(use_arg),
                    },
                })
                .collect()))
            .collect()
    }

    /// Expose class definitions for the monomorphizer
    pub fn get_classes(&self) -> &HashMap<String, ClassInfo> {
        &self.classes
    }

    /// The structured argument type of each function's constraints (parallel,
    /// by declaration order, to `get_fn_constraints`), so dictionary passing
    /// can handle a compound constraint like `GEncode (Rep a)` whose
    /// `type_var` string is opaque. Final-name spelling for checked
    /// functions, declared spelling otherwise.
    pub fn get_fn_constraint_args(&self) -> HashMap<String, Vec<(String, Ty)>> {
        self.fn_contexts.iter()
            .map(|(name, cx)| {
                let args = if cx.at_dict.is_empty() { &cx.declared } else { &cx.at_dict };
                (name.clone(), args.clone())
            })
            .collect()
    }

    /// Expose the lowered closed-type-family equations so monomorphization can
    /// reduce a family application (`Rep T`) to its concrete representation
    /// before dispatching a class method on it (the Generics substrate leaves
    /// `Rep a` in a method's dispatch type until `a` is pinned here).
    pub fn get_ty_families(&self) -> &crate::types::TyFamilies {
        &self.ty_families
    }
}

// --- Wanted type equalities ---

/// One equality in `Checker::settle_equalities`'s work list.
struct EqItem {
    eq: WantedEq,
    /// Raised by the unification being settled (or left of such a one):
    /// should it turn out false right here, the unification fails.
    fresh: bool,
    /// Not looked at yet.
    unexamined: bool,
}

/// Can the equality `l ~ r` still change — is there a variable in it that
/// inference may yet solve? One without is decided for good where it
/// stands: an application over rigid types only reduces, or it never will.
fn equality_open(l: &Ty, r: &Ty) -> bool {
    !l.free_vars().is_empty()
        || !r.free_vars().is_empty()
        || l.has_flexible_mult()
        || r.has_flexible_mult()
}

impl Checker {
    /// The wanted equalities after a unification: `deferred` are the ones
    /// that unification could not decide (`types::unify_deferring`), `s`
    /// is its substitution. Every equality that waits and mentions a
    /// variable `s` solves is unified again at the solved types — GHC's
    /// rule that a wanted `F a ~ t` is rewritten when `a` is. It then
    ///
    ///   * holds (the application reduced to the other side): it is gone,
    ///     and what it bound on the way is added to the substitution — which
    ///     may solve a variable of the next one, so this runs to a fixpoint;
    ///   * still waits, possibly as smaller equalities (`F [b] ~ (Int, c)`
    ///     with `F [b] = (G b, Bool)` leaves `G b ~ Int` and binds `c`);
    ///   * is false: a mismatch. One of the unification under way fails
    ///     that unification, where the caller blames it as it blames every
    ///     mismatch. One that had been waiting is not this unification's
    ///     fault — the expression that raised it is what does not fit —
    ///     so it is kept as failed and reported there at the function
    ///     boundary (`discharge_wanted_equalities`), while inference goes
    ///     on.
    ///
    /// An equality with nothing left for inference to solve (`F a ~ Bool`
    /// at a rigid `a`) is false at once: it can never become true, and
    /// saying so where it is met is what the unifier did before there was
    /// anything to wait for.
    ///
    /// `own_givens`: the givens of the constructor pattern whose match
    /// this is, which hold for the equalities it raised.
    ///
    /// Returns `s` extended by the bindings the equalities gave. Nothing
    /// is kept of a call that fails.
    pub(super) fn settle_equalities(
        &mut self,
        s: Subst,
        deferred: Vec<(Ty, Ty)>,
        own_givens: Option<&SkolemMap>,
    ) -> Result<Subst, DiagnosticKind> {
        let touches = |eq: &WantedEq, s: &Subst| {
            eq.failed.is_none() && (eq.lhs.mentions_subst(s) || eq.rhs.mentions_subst(s))
        };
        if deferred.is_empty() && !self.wanted_eqs.iter().any(|eq| touches(eq, &s)) {
            return Ok(s);
        }
        let mut work: Vec<EqItem> = self.wanted_eqs.iter()
            .map(|eq| EqItem { eq: eq.clone(), fresh: false, unexamined: false })
            .collect();
        if !deferred.is_empty() {
            let mut givens = self.eq_givens.clone();
            if let Some(own) = own_givens {
                Self::extend_givens(&mut givens, own.clone());
            }
            let span = self.eq_site.or(self.expr_at).or(self.arising_at).or(self.clause_span);
            let ctx = self.context_now();
            for (lhs, rhs) in deferred {
                work.push(EqItem {
                    eq: WantedEq { lhs, rhs, span, ctx: ctx.clone(), givens: givens.clone(), failed: None },
                    fresh: true,
                    unexamined: true,
                });
            }
        }
        let mut s = s;
        loop {
            let mut bound_more = false;
            let mut next: Vec<EqItem> = Vec::with_capacity(work.len());
            for item in work {
                if !(item.unexamined || touches(&item.eq, &s)) {
                    next.push(item);
                    continue;
                }
                let EqItem { eq, fresh, .. } = item;
                // The equality at the types solved so far. A variable that
                // was solved to a rigid index reads as what the enclosing
                // match proved the index to be.
                let read = |t: &Ty| t.apply_subst(&s).demote_skolems(&eq.givens);
                let (l, r) = (read(&eq.lhs), read(&eq.rhs));
                let mut left: Vec<(Ty, Ty)> = Vec::new();
                let outcome = unify_deferring(&l, &r, &self.ty_families, &mut left).and_then(|s2| {
                    let left: Vec<(Ty, Ty)> = left.into_iter()
                        .map(|(cl, cr)| (cl.apply_subst(&s2), cr.apply_subst(&s2)))
                        .collect();
                    match left.iter().find(|(cl, cr)| !equality_open(cl, cr)) {
                        Some((cl, cr)) => Err(DiagnosticKind::Mismatch(cl.clone(), cr.clone())),
                        None => Ok((s2, left)),
                    }
                });
                match outcome {
                    Ok((s2, left)) => {
                        for (lhs, rhs) in left {
                            next.push(EqItem {
                                eq: WantedEq { lhs, rhs, ..eq.clone() },
                                fresh,
                                unexamined: false,
                            });
                        }
                        if s2.ty_domain().next().is_some() || s2.mult_domain().next().is_some() {
                            s = s.compose(&s2);
                            bound_more = true;
                        }
                    }
                    Err(e) if fresh => return Err(e),
                    Err(e) => next.push(EqItem {
                        eq: WantedEq { lhs: l, rhs: r, failed: Some(e), ..eq },
                        fresh,
                        unexamined: false,
                    }),
                }
            }
            work = next;
            if !bound_more {
                break;
            }
        }
        self.wanted_eqs = std::rc::Rc::new(work.into_iter().map(|item| item.eq).collect());
        Ok(s)
    }

    /// The type variables the equalities that wait still mention. Such a
    /// variable is not the binding's to generalize (the equality ties it
    /// to the others it mentions — GHC quantifies over the equality
    /// itself, which a mata-ll scheme cannot carry; see HASKDIFF, "Type
    /// families") and not one a default may pick (GHC defaults a variable
    /// only when every constraint on it is a class constraint on the
    /// variable itself: `h 1 False` at `h :: a -> F a -> F a` is "the
    /// type variable 'a0' is ambiguous", whatever `F Integer` is).
    pub(super) fn equality_bound_vars(&self, subst: &Subst) -> HashSet<TyVar> {
        let mut out = HashSet::new();
        for eq in self.wanted_eqs.iter() {
            out.extend(eq.lhs.apply_subst(subst).free_vars());
            out.extend(eq.rhs.apply_subst(subst).free_vars());
        }
        out
    }

    /// The wanted equalities at the function boundary: every one that
    /// still waits or has failed is reported, at the expression it arose
    /// at. `subst` is the function's final substitution (the caller has
    /// settled the equalities against it, `settle_equalities`). Returns
    /// whether one was reported — the class constraints of the definition
    /// are then not judged: what an unsolved equality would have
    /// determined is not known (GHC reports no unsolved class constraint
    /// beside an unsolved equality either).
    ///
    /// An equality that still waits is one nothing in the definition
    /// decides: its application's argument is a type no use fixes (GHC:
    /// "Couldn't match type 'F a0' with 'Bool'. The type variable 'a0' is
    /// ambiguous"). There is nobody to hand it to — the language has no
    /// equality constraints for a signature to declare.
    pub(super) fn discharge_wanted_equalities(&mut self, name: &str, span: Span, subst: &Subst) -> bool {
        let eqs = std::mem::take(&mut self.wanted_eqs);
        // One equality is reported once per definition, at its first place
        // in the source, however many expressions raise it (`hf True 2 ::
        // Bool` wants `F a ~ Bool` of the argument and of the annotation;
        // GHC solves the second wanted from the first and reports one).
        let mut order: Vec<&WantedEq> = eqs.iter().collect();
        order.sort_by_key(|eq| eq.span.map(|s| (s.line, s.col)));
        let mut said: Vec<String> = Vec::new();
        for eq in order {
            let at = eq.span.unwrap_or(span);
            let ctx = eq.ctx.clone().unwrap_or_else(|| self.def_context(name));
            let l = eq.lhs.apply_subst(subst);
            let r = eq.rhs.apply_subst(subst);
            let (kind, notes) = match &eq.failed {
                Some(e) => {
                    let mut notes = Vec::new();
                    // The mismatch names the types the application came
                    // to; the equality the expression asked for is what
                    // connects it to the source.
                    let mismatch = matches!(
                        e,
                        DiagnosticKind::Mismatch(..) | DiagnosticKind::RigidMismatch(..)
                            | DiagnosticKind::MultiplicityMismatch(..)
                            | DiagnosticKind::PolytypeMismatch { .. }
                    );
                    if !mismatch {
                        notes.push(format!(
                            "found while deciding whether '{}' and '{}' are the same type, \
                             which the expression needs",
                            l, r
                        ));
                    } else if !matches!(e, DiagnosticKind::Mismatch(a, b) if (a, b) == (&l, &r)) {
                        notes.push(format!(
                            "the expression needs '{}' and '{}' to be the same type, and with \
                             the types the rest of the definition determines they are not",
                            l, r
                        ));
                    }
                    (e.clone(), notes)
                }
                None => {
                    let mut notes = Vec::new();
                    for t in [&l, &r] {
                        // An application over rigid types only is explained
                        // where the diagnostic is pushed
                        // (`existential_provenance_notes`); this is the one
                        // that waits for a type inference never found.
                        let open = crate::types::stuck_family_application(t, &self.ty_families)
                            .is_some_and(|app| !app.free_vars().is_empty());
                        if !open {
                            continue;
                        }
                        let Some(why) = crate::types::family_stuck_note(t, &self.ty_families) else {
                            continue;
                        };
                        let note = format!(
                            "{} — and nothing in the definition determines it, so the two types \
                             can be shown neither equal nor different. GHC rejects this too \
                             (\"The type variable … is ambiguous\"); annotate the expression \
                             whose type decides the application",
                            why
                        );
                        if !notes.contains(&note) {
                            notes.push(note);
                        }
                    }
                    (DiagnosticKind::Mismatch(l.clone(), r.clone()), notes)
                }
            };
            // (An equality is the same one written either way round.)
            let mut sides = [format!("{:?}", l), format!("{:?}", r)];
            sides.sort();
            let key = format!("{:?} {:?}", std::mem::discriminant(&kind), sides);
            if said.contains(&key) {
                continue;
            }
            said.push(key);
            self.push_error_span(kind, ctx, at);
            if let Some(diag) = self.errors.last_mut() {
                for note in notes {
                    if !diag.notes.contains(&note) {
                        diag.notes.push(note);
                    }
                }
            }
        }
        !said.is_empty()
    }
}
