use std::collections::{HashMap, HashSet};
use std::fmt;

/// A typeclass constraint on a type variable, e.g. Show a
#[derive(Debug, Clone)]
pub struct TyConstraint {
    pub class_name: String,
    pub type_var: String,
}

/// Kind of a type expression. Kinds classify types the way types classify
/// values: a complete type (`Int`, `Maybe String`) has kind `Type`, and a
/// type constructor that still needs arguments has an arrow kind (`Maybe` is
/// `Type -> Type`, `Either` is `Type -> Type -> Type`). Kinds are written the
/// way GHC writes them (`Type`, `Type -> Type`); mata-ll has no surface
/// syntax for kind annotations — every kind is inferred (see
/// typechecker/kind.rs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// Regular types: Int, String, Maybe Int
    Type,
    /// Type-level string literals (used in FFI type families)
    Symbol,
    /// Function type constructor: Type -> Type (e.g., Maybe, [])
    Arrow(Box<Kind>, Box<Kind>),
    /// The kind a monomorphic data type promotes to under DataKinds: `data Nat
    /// = Z | S Nat` gives the kind `Nat`, inhabited by the promoted
    /// constructors `'Z :: Nat` and `'S :: Nat -> Nat`. The string is the data
    /// type's name. (Only parameterless, non-GADT, non-existential data types
    /// promote to a real kind — that keeps promotion monomorphic, with no kind
    /// polymorphism; every other data type keeps the `Type` approximation.)
    Promoted(String),
    /// A kind-unification variable, used only DURING kind inference
    /// (typechecker/kind.rs). Every variable left unconstrained when a
    /// declaration has been fully walked is defaulted to `Type` — exactly
    /// GHC's Haskell-2010 kind defaulting — so no `Var` ever survives into
    /// the registered kind tables or into a diagnostic.
    Var(u32),
}

impl Kind {
    /// Build `k1 -> k2`.
    pub fn arrow(from: Kind, to: Kind) -> Kind {
        Kind::Arrow(Box::new(from), Box::new(to))
    }

    /// Number of arguments this kind still expects: `Type` is 0,
    /// `Type -> Type` is 1, `(Type -> Type) -> Type` is 1.
    pub fn arity(&self) -> usize {
        match self {
            Kind::Arrow(_, rest) => 1 + rest.arity(),
            _ => 0,
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Kind::Type => write!(f, "Type"),
            Kind::Symbol => write!(f, "Symbol"),
            // Arrow kinds are right-associative like arrow types, so a
            // higher-kinded argument needs parentheses: (Type -> Type) -> Type.
            Kind::Arrow(a, b) => match a.as_ref() {
                Kind::Arrow(..) => write!(f, "({}) -> {}", a, b),
                _ => write!(f, "{} -> {}", a, b),
            },
            Kind::Promoted(name) => write!(f, "{}", name),
            Kind::Var(id) => write!(f, "k{}", id),
        }
    }
}

/// Multiplicity of a function arrow (linear types): how often the function
/// may USE the argument this arrow binds. `a -> b` is `a %Many -> b` (no
/// restriction, every plain arrow); `a %1 -> b` promises the argument is
/// consumed EXACTLY once (linear — GHC's LinearTypes semantics: a second
/// use is an error and so is dropping it; see typechecker/usage.rs for the
/// enforcement and its boundary). Multiplicity is a type-CHECKING discipline only: it is never
/// consulted after type checking, so monomorphization, codegen and the
/// emitted Lua are identical with or without `%1` annotations.
///
/// `Var` is a multiplicity unification variable. Arrows the inference engine
/// invents (the expected arrow at an application, a lambda's own arrows) get
/// a fresh one so they adopt whichever multiplicity the program unifies them
/// with — that is how a lambda checked against a `%1` parameter learns its
/// binder is linear. A variable left unconstrained means no `%1` annotation
/// ever reached the arrow, and every consumer treats it as `Many`.
///
/// `Rigid` is a NAMED multiplicity variable from a signature (`a %m -> b`):
/// the multiplicity-polymorphism counterpart of a signature type variable.
/// Inside the definition that declared it, it is rigid — it unifies only
/// with itself, so the body cannot silently specialize `%m` to `One` or
/// `Many` behind the callers' backs, and the usage checker treats a binder
/// bound at a `%m` arrow pessimistically (a caller may instantiate `m` to
/// `1`). At every USE of the definition, `Scheme` instantiation replaces it
/// with a fresh flexible `Var`, which then adopts whatever the call site
/// provides — that is how `apply :: (a %m -> b) -> a %m -> b` keeps a `%1`
/// argument linear while staying usable with unrestricted functions.
///
/// Equality and hashing are deliberately multiplicity-BLIND (see the manual
/// impls below): multiplicity must never change a type's identity, so every
/// existing `Ty` comparison, map key and cache behaves exactly as it did
/// before multiplicities existed. Only `unify` (which handles the slot
/// explicitly) and the linear-usage checker ever look at it.
#[derive(Debug, Clone, Copy)]
pub enum Mult {
    /// `a %1 -> b`: the argument must be consumed exactly once (linear).
    One,
    /// `a -> b` / `a %Many -> b`: unrestricted (GHC's ω).
    Many,
    /// A multiplicity unification variable (ids from `Checker::fresh_mult`,
    /// a namespace separate from type-variable ids).
    Var(u32),
    /// A named signature multiplicity variable (`a %m -> b`), rigid inside
    /// its own definition and freshened to a flexible `Var` at each use (ids
    /// share the `fresh_mult` counter, so an id is only ever one flavor).
    Rigid(u32),
}

// Multiplicity-blind identity: any Mult equals any Mult, and hashing adds
// nothing. This keeps `Ty`'s derived Eq/Hash exactly as they were before the
// multiplicity slot existed — a `%1` arrow and a plain arrow are the SAME
// type for lookup/caching purposes, and only unification distinguishes them.
impl PartialEq for Mult {
    fn eq(&self, _other: &Mult) -> bool {
        true
    }
}
impl Eq for Mult {}
impl std::hash::Hash for Mult {
    fn hash<H: std::hash::Hasher>(&self, _state: &mut H) {}
}

/// Internal type representation used by the type checker.
/// Separate from the AST's Type to allow for unification variables.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ty {
    /// Concrete type: Int, String, Bool, Number
    Con(String),
    /// Type variable (rigid or unification)
    Var(TyVar),
    /// Function type: a -> b (the `Mult` is the arrow's multiplicity;
    /// plain `->` is `Mult::Many`)
    Arrow(Box<Ty>, Box<Ty>, Mult),
    /// Type application: Maybe a, Tree Int
    App(Box<Ty>, Box<Ty>),
    /// List type: [a]
    List(Box<Ty>),
    /// IO type: IO a
    IO(Box<Ty>),
    /// Scoped Lua IO: LuaIO s a (s is a phantom scope variable)
    LuaIO(TyVar, Box<Ty>),
    /// Unit type: ()
    Unit,
    /// Rank-2 forall: forall s. ty
    Forall(TyVar, Box<Ty>),
    /// Rigid skolem constant — cannot unify with anything except itself.
    /// Created during rank-2 type checking to enforce polymorphism requirements.
    Skolem(String, u32),
    /// Tuple type: (a, b, c)
    Tuple(Vec<Ty>),
    /// Promoted data constructor (DataKinds): 'Empty, 'NonEmpty
    Promoted(String),
}

impl Ty {
    pub fn arrow(from: Ty, to: Ty) -> Ty {
        Ty::Arrow(Box::new(from), Box::new(to), Mult::Many)
    }

    /// Build an arrow with an explicit multiplicity (`%1`, or a fresh
    /// multiplicity variable for inference-invented arrows).
    pub fn arrow_m(from: Ty, to: Ty, mult: Mult) -> Ty {
        Ty::Arrow(Box::new(from), Box::new(to), mult)
    }

    pub fn app(f: Ty, a: Ty) -> Ty {
        // Normalize: App(Con("[]"), a) → List(a), App(Con("IO"), a) → IO(a)
        if let Ty::Con(ref name) = f {
            match name.as_str() {
                "[]" => return Ty::List(Box::new(a)),
                "IO" => return Ty::IO(Box::new(a)),
                _ => {}
            }
        }
        // A tuple or function type constructor (`Ty::tuple_con`,
        // `Ty::arrow_con`) that this argument saturates is the tuple or the
        // function type. Such a constructor only comes out of a type-family
        // equation whose pattern `f a` matched one (`as_type_app`).
        if let Ty::App(..) = f {
            let mut head = &f;
            let mut given = 0usize;
            while let Ty::App(g, _) = head {
                head = g;
                given += 1;
            }
            if let Ty::Con(name) = head {
                if Ty::tuple_con_arity(name) == Some(given + 1) {
                    let mut elems = Vec::with_capacity(given + 1);
                    let mut cur = f;
                    while let Ty::App(g, x) = cur {
                        elems.push(*x);
                        cur = *g;
                    }
                    elems.reverse();
                    elems.push(a);
                    return Ty::Tuple(elems);
                }
                if given == 1 && let Some(mult) = Ty::arrow_con_mult(name) {
                    let Ty::App(_, from) = f else { unreachable!() };
                    return Ty::Arrow(from, Box::new(a), mult);
                }
            }
        }
        Ty::App(Box::new(f), Box::new(a))
    }

    /// The type constructor of the `n`-tuple, `(,)` for a pair: what a
    /// type-family pattern `f a` binds `f` to (applied to all components
    /// but the last) when it matches a tuple. It is not a type the source
    /// language can write; `Ty::app` turns its saturated application back
    /// into the tuple.
    pub fn tuple_con(n: usize) -> Ty {
        Ty::Con(format!("({})", ",".repeat(n.saturating_sub(1))))
    }

    /// The arity of the tuple constructor `name` names, if it is one.
    fn tuple_con_arity(name: &str) -> Option<usize> {
        let inner = name.strip_prefix('(')?.strip_suffix(')')?;
        (!inner.is_empty() && inner.bytes().all(|b| b == b',')).then(|| inner.len() + 1)
    }

    /// The function type constructor of a multiplicity: `(->)` for the
    /// unrestricted arrow, `(%1 ->)` for the linear one (GHC's `FUN 'Many`
    /// and `FUN 'One`). See `tuple_con`.
    pub fn arrow_con(mult: Mult) -> Option<Ty> {
        match mult {
            Mult::Many => Some(Ty::Con("(->)".into())),
            Mult::One => Some(Ty::Con("(%1 ->)".into())),
            Mult::Var(_) | Mult::Rigid(_) => None,
        }
    }

    fn arrow_con_mult(name: &str) -> Option<Mult> {
        match name {
            "(->)" => Some(Mult::Many),
            "(%1 ->)" => Some(Mult::One),
            _ => None,
        }
    }

    /// This type with every variable NAMED in `binds` replaced by its
    /// image, all at once (an image is never substituted into again, so
    /// `a := [a]` is fine). Applications are rebuilt through `Ty::app`:
    /// `f a` at `f := []` is the list type, not an application of the
    /// list constructor. How an instance context's constraint at an
    /// applied variable (`Show (f a)`) is read at a use of the instance.
    pub fn subst_names(&self, binds: &HashMap<String, Ty>) -> Ty {
        let go = |t: &Ty| t.subst_names(binds);
        match self {
            Ty::Var(v) => binds.get(&v.name).cloned().unwrap_or_else(|| self.clone()),
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) => self.clone(),
            Ty::App(f, a) => Ty::app(go(f), go(a)),
            Ty::Arrow(a, b, m) => Ty::Arrow(Box::new(go(a)), Box::new(go(b)), m.clone()),
            Ty::List(a) => Ty::List(Box::new(go(a))),
            Ty::IO(a) => Ty::IO(Box::new(go(a))),
            Ty::LuaIO(x, a) => Ty::LuaIO(x.clone(), Box::new(go(a))),
            Ty::Forall(v, a) => Ty::Forall(v.clone(), Box::new(go(a))),
            Ty::Tuple(es) => Ty::Tuple(es.iter().map(go).collect()),
        }
    }

    pub fn io(inner: Ty) -> Ty {
        Ty::IO(Box::new(inner))
    }

    pub fn lua_io(scope: TyVar, inner: Ty) -> Ty {
        Ty::LuaIO(scope, Box::new(inner))
    }

    pub fn list(inner: Ty) -> Ty {
        Ty::List(Box::new(inner))
    }

    /// Build a multi-argument function type: a -> b -> c -> ret
    pub fn fun(args: &[Ty], ret: Ty) -> Ty {
        args.iter().rev().fold(ret, |acc, arg| Ty::arrow(arg.clone(), acc))
    }

    /// Number of top-level arrows: `a -> b -> c` is 2, `Con` is 0.
    pub fn arrow_arity(&self) -> usize {
        match self {
            Ty::Arrow(_, rest, _) => 1 + rest.arrow_arity(),
            _ => 0,
        }
    }

    /// The final result type after peeling all top-level arrows.
    pub fn return_type(&self) -> &Ty {
        match self {
            Ty::Arrow(_, rest, _) => rest.return_type(),
            other => other,
        }
    }

    /// Split a function type into its argument types and final result.
    /// `a -> b -> c` becomes `([a, b], c)`.
    pub fn peel_arrows(&self) -> (Vec<&Ty>, &Ty) {
        let mut args = Vec::new();
        let mut cur = self;
        while let Ty::Arrow(a, b, _) = cur {
            args.push(a.as_ref());
            cur = b.as_ref();
        }
        (args, cur)
    }

    /// Collect all free type variables
    pub fn free_vars(&self) -> Vec<TyVar> {
        match self {
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) => vec![],
            Ty::Var(v) => vec![v.clone()],
            Ty::Arrow(a, b, _) | Ty::App(a, b) => {
                let mut vars = a.free_vars();
                for v in b.free_vars() {
                    if !vars.contains(&v) {
                        vars.push(v);
                    }
                }
                vars
            }
            Ty::List(a) | Ty::IO(a) => a.free_vars(),
            Ty::LuaIO(s, a) => {
                let mut vars = vec![s.clone()];
                for v in a.free_vars() {
                    if !vars.contains(&v) { vars.push(v); }
                }
                vars
            }
            Ty::Forall(v, inner) => {
                inner.free_vars().into_iter().filter(|fv| fv != v).collect()
            }
            Ty::Tuple(elems) => {
                let mut vars = vec![];
                for e in elems {
                    for v in e.free_vars() {
                        if !vars.contains(&v) { vars.push(v); }
                    }
                }
                vars
            }
        }
    }

    /// Collect the ids of every rigid multiplicity variable (`Mult::Rigid`)
    /// on this type's arrows. These are what `Checker::generalize` quantifies
    /// (`Scheme::mult_vars`) and instantiation freshens; flexible `Mult::Var`s
    /// are never quantified — a definition is only checked against the
    /// polymorphic reading of a multiplicity when the variable was rigid
    /// while its body was checked (see `Mult`).
    pub fn collect_rigid_mults(&self, out: &mut Vec<u32>) {
        match self {
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) | Ty::Var(_) => {}
            Ty::Arrow(a, b, m) => {
                if let Mult::Rigid(id) = m
                    && !out.contains(id) {
                        out.push(*id);
                    }
                a.collect_rigid_mults(out);
                b.collect_rigid_mults(out);
            }
            Ty::App(a, b) => {
                a.collect_rigid_mults(out);
                b.collect_rigid_mults(out);
            }
            Ty::List(a) | Ty::IO(a) | Ty::LuaIO(_, a) | Ty::Forall(_, a) =>
                a.collect_rigid_mults(out),
            Ty::Tuple(elems) => for e in elems { e.collect_rigid_mults(out); },
        }
    }

    /// Is there an arrow in this type whose multiplicity inference has not
    /// decided (`Mult::Var`)?
    pub fn has_flexible_mult(&self) -> bool {
        match self {
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) | Ty::Var(_) => false,
            Ty::Arrow(a, b, m) => {
                matches!(m, Mult::Var(_)) || a.has_flexible_mult() || b.has_flexible_mult()
            }
            Ty::App(a, b) => a.has_flexible_mult() || b.has_flexible_mult(),
            Ty::List(a) | Ty::IO(a) | Ty::LuaIO(_, a) | Ty::Forall(_, a) => a.has_flexible_mult(),
            Ty::Tuple(es) => es.iter().any(|e| e.has_flexible_mult()),
        }
    }

    /// Collect the ids of EVERY multiplicity variable on this type's arrows —
    /// flexible (`Mult::Var`) and rigid (`Mult::Rigid`) alike. This is the
    /// "could a substitution's multiplicity bindings rewrite this type?"
    /// footprint: `apply_subst` resolves both kinds through `resolve_mult`, so
    /// both belong in the cache the environment uses to skip untouched
    /// schemes (`TypeEnv`). Contrast `collect_rigid_mults`, which answers the
    /// narrower generalization question.
    pub fn collect_mult_ids(&self, out: &mut Vec<u32>) {
        match self {
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) | Ty::Var(_) => {}
            Ty::Arrow(a, b, m) => {
                if let Mult::Var(id) | Mult::Rigid(id) = m
                    && !out.contains(id) {
                        out.push(*id);
                    }
                a.collect_mult_ids(out);
                b.collect_mult_ids(out);
            }
            Ty::App(a, b) => {
                a.collect_mult_ids(out);
                b.collect_mult_ids(out);
            }
            Ty::List(a) | Ty::IO(a) | Ty::LuaIO(_, a) | Ty::Forall(_, a) =>
                a.collect_mult_ids(out),
            Ty::Tuple(elems) => for e in elems { e.collect_mult_ids(out); },
        }
    }

    /// Conservative "could `subst` change this type at all?" test: true when
    /// the type mentions any variable, LuaIO scope, or arrow multiplicity in
    /// the substitution's domain. Used to skip the clone-heavy `apply_subst`
    /// when it would be an identity — false here GUARANTEES identity, while
    /// a true may still be an identity (e.g. a `Forall` shadowing the bound
    /// variable), which merely falls back to the full application.
    pub fn mentions_subst(&self, subst: &Subst) -> bool {
        if subst.map.is_empty() && subst.mults.is_empty() {
            return false;
        }
        match self {
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) => false,
            Ty::Var(v) => subst.map.contains_key(v),
            Ty::Arrow(a, b, m) => {
                (matches!(m, Mult::Var(id) | Mult::Rigid(id) if subst.mults.contains_key(id)))
                    || a.mentions_subst(subst) || b.mentions_subst(subst)
            }
            Ty::App(a, b) => a.mentions_subst(subst) || b.mentions_subst(subst),
            Ty::List(a) | Ty::IO(a) => a.mentions_subst(subst),
            Ty::LuaIO(s, a) => subst.map.contains_key(s) || a.mentions_subst(subst),
            // Conservative: the bound variable shadows a binding of the same
            // name, but treating that rare case as "mentioned" only costs a
            // redundant full application (which restricts correctly).
            Ty::Forall(v, inner) => subst.map.contains_key(v) || inner.mentions_subst(subst),
            Ty::Tuple(elems) => elems.iter().any(|e| e.mentions_subst(subst)),
        }
    }

    /// Apply a substitution to this type
    pub fn apply_subst(&self, subst: &Subst) -> Ty {
        self.apply_subst_d(subst, 0)
    }

    /// `apply_subst` with a RE-ENTRY depth: `depth` counts how many times a
    /// variable resolved to a structured image whose contents are then
    /// substituted again. Every per-unification occurs check keeps a single
    /// substitution acyclic, but COMPOSING two individually-sound
    /// substitutions can produce a self-referential image (`{a → [b]}`
    /// composed with `{b → [a]}` flattens to `a → [[a]]`), on which the
    /// re-entry recursion never terminates — a native stack overflow
    /// instead of any diagnostic (F7). Past the cap the image is returned
    /// unsubstituted: only an already-inconsistent (infinite-type)
    /// substitution can reach it, and stopping degrades to a stale type
    /// where continuing crashed the process. Structural recursion into a
    /// type's own children keeps the current depth — the children are
    /// smaller, so only variable resolution can grow the walk.
    fn apply_subst_d(&self, subst: &Subst, depth: u32) -> Ty {
        /// Re-entry cap: generous against deep legitimate chains (the
        /// var→var chain below already caps at 100), tiny against the
        /// calibrated 2 GiB compiler stack.
        const REENTRY_CAP: u32 = 512;
        match self {
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) => self.clone(),
            Ty::Var(v) => {
                // Follow substitution chain iteratively to avoid stack overflow
                // from cyclic or long transitive mappings (e.g., a→b, b→c, c→Int)
                let mut current = v;
                let mut chain = 0;
                loop {
                    if let Some(ty) = subst.lookup(current) {
                        if let Ty::Var(next) = ty {
                            chain += 1;
                            if chain > 100 { return ty.clone(); }
                            current = next;
                        } else if depth >= REENTRY_CAP {
                            return ty.clone();
                        } else {
                            return ty.apply_subst_d(subst, depth + 1);
                        }
                    } else {
                        return Ty::Var(current.clone());
                    }
                }
            }
            Ty::Arrow(a, b, m) => Ty::arrow_m(
                a.apply_subst_d(subst, depth), b.apply_subst_d(subst, depth), subst.resolve_mult(*m)),
            Ty::App(a, b) => Ty::app(a.apply_subst_d(subst, depth), b.apply_subst_d(subst, depth)),
            Ty::List(a) => Ty::list(a.apply_subst_d(subst, depth)),
            Ty::IO(a) => Ty::io(a.apply_subst_d(subst, depth)),
            Ty::LuaIO(s, a) => {
                let new_s = if let Some(Ty::Var(sv)) = subst.lookup(s) {
                    sv.clone()
                } else {
                    s.clone()
                };
                Ty::lua_io(new_s, a.apply_subst_d(subst, depth))
            }
            Ty::Forall(v, inner) => {
                let mut restricted = subst.clone();
                restricted.remove(v);
                Ty::Forall(v.clone(), Box::new(inner.apply_subst_d(&restricted, depth)))
            }
            Ty::Tuple(elems) => Ty::Tuple(elems.iter().map(|e| e.apply_subst_d(subst, depth)).collect()),
        }
    }

    /// Replace signature skolem constants by the types they demote to, keyed
    /// by skolem id. Used ONCE per function, after its body has been checked
    /// rigidly against the skolemized signature, to turn each signature skolem
    /// back into the fresh flexible variable the caller-visible type and every
    /// downstream pass expect. A skolem id not in the map is left rigid (an
    /// existential skolem, which must never be demoted). Kept off the hot
    /// `Subst` path so the substitution type carried on every inference frame
    /// stays small.
    pub fn demote_skolems(&self, demote: &HashMap<u32, Ty>) -> Ty {
        match self {
            Ty::Skolem(_, id) => match demote.get(id) {
                Some(t) => t.clone(),
                None => self.clone(),
            },
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Var(_) => self.clone(),
            Ty::Arrow(a, b, m) =>
                Ty::Arrow(Box::new(a.demote_skolems(demote)), Box::new(b.demote_skolems(demote)), *m),
            Ty::App(a, b) => Ty::app(a.demote_skolems(demote), b.demote_skolems(demote)),
            Ty::List(a) => Ty::list(a.demote_skolems(demote)),
            Ty::IO(a) => Ty::io(a.demote_skolems(demote)),
            Ty::LuaIO(s, a) => Ty::lua_io(s.clone(), a.demote_skolems(demote)),
            Ty::Forall(v, inner) => Ty::Forall(v.clone(), Box::new(inner.demote_skolems(demote))),
            Ty::Tuple(elems) => Ty::Tuple(elems.iter().map(|e| e.demote_skolems(demote)).collect()),
        }
    }

    /// Does any skolem constant occur in this type? The cheap pre-check
    /// before a `demote_skolems` walk over a whole environment.
    pub fn mentions_skolem(&self) -> bool {
        match self {
            Ty::Skolem(..) => true,
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Var(_) => false,
            Ty::Arrow(a, b, _) | Ty::App(a, b) => a.mentions_skolem() || b.mentions_skolem(),
            Ty::List(a) | Ty::IO(a) | Ty::LuaIO(_, a) | Ty::Forall(_, a) => a.mentions_skolem(),
            Ty::Tuple(elems) => elems.iter().any(|e| e.mentions_skolem()),
        }
    }

    /// Check if a specific skolem occurs in this type (for escape check)
    pub fn contains_skolem(&self, name: &str, id: u32) -> bool {
        match self {
            Ty::Skolem(n, i) => n == name && *i == id,
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Var(_) => false,
            Ty::Arrow(a, b, _) | Ty::App(a, b) => a.contains_skolem(name, id) || b.contains_skolem(name, id),
            Ty::List(a) | Ty::IO(a) => a.contains_skolem(name, id),
            Ty::LuaIO(_, a) => a.contains_skolem(name, id),
            Ty::Forall(_, inner) => inner.contains_skolem(name, id),
            Ty::Tuple(elems) => elems.iter().any(|e| e.contains_skolem(name, id)),
        }
    }

    /// Collect every distinct skolem constant occurring in this type, as
    /// (name, id) pairs. Used to attach provenance notes to diagnostics that
    /// mention a skolem (existential unpacking vs rank-2 sealing).
    pub fn collect_skolems(&self, out: &mut Vec<(String, u32)>) {
        match self {
            Ty::Skolem(n, i) => {
                if !out.iter().any(|(on, oi)| on == n && oi == i) {
                    out.push((n.clone(), *i));
                }
            }
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Var(_) => {}
            Ty::Arrow(a, b, _) | Ty::App(a, b) => {
                a.collect_skolems(out);
                b.collect_skolems(out);
            }
            Ty::List(a) | Ty::IO(a) | Ty::LuaIO(_, a) | Ty::Forall(_, a) => a.collect_skolems(out),
            Ty::Tuple(elems) => for e in elems { e.collect_skolems(out); },
        }
    }

    /// Check if a type variable occurs in this type (for occurs check)
    pub fn occurs(&self, v: &TyVar) -> bool {
        match self {
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) => false,
            Ty::Var(w) => v == w,
            Ty::Arrow(a, b, _) | Ty::App(a, b) => a.occurs(v) || b.occurs(v),
            Ty::List(a) | Ty::IO(a) => a.occurs(v),
            Ty::LuaIO(s, a) => v == s || a.occurs(v),
            Ty::Forall(_, inner) => inner.occurs(v),
            Ty::Tuple(elems) => elems.iter().any(|e| e.occurs(v)),
        }
    }
}

/// Where a type stands in a larger one, for the printer: what may be
/// written there without parentheses. The three levels are the grammar's
/// (Haskell 2010 §4.1.2 `type`, `btype`, `atype`), which is also the
/// grammar `Parser::parse_type` reads, so what is printed parses back to
/// the type it was printed from.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum TyPos {
    /// The whole type, a list's or tuple's component: anything.
    Top,
    /// An arrow's result: an arrow, but no `forall` (the parser reads a
    /// quantifier at the start of a type only).
    Result,
    /// The left of an arrow: an application, but no arrow and no `forall`.
    ArrowLhs,
    /// The head of an application: a name or another application.
    AppHead,
    /// An argument of an application: an atom.
    Arg,
}

impl Ty {
    /// THE printer of types (`Display` is this at `TyPos::Top`). `IO a`
    /// and `LuaIO s a` are applications like any other: they are
    /// parenthesised as an argument, and so is their own argument (`IO (IO
    /// Int)` — it once printed `IO IO Int`, and `Maybe (IO Int)` as `Maybe
    /// IO Int`, Q132). A quantified type is parenthesised everywhere but
    /// at the top.
    fn write_at(&self, f: &mut fmt::Formatter<'_>, pos: TyPos) -> fmt::Result {
        let parens = match self {
            Ty::Con(_) | Ty::Promoted(_) | Ty::Var(_) | Ty::Skolem(..)
            | Ty::Unit | Ty::List(_) | Ty::Tuple(_) => false,
            Ty::Forall(..) => pos > TyPos::Top,
            Ty::Arrow(..) => pos > TyPos::Result,
            Ty::App(..) => pos > TyPos::AppHead,
            Ty::IO(_) | Ty::LuaIO(..) => pos > TyPos::ArrowLhs,
        };
        if parens {
            write!(f, "(")?;
            self.write_at(f, TyPos::Top)?;
            return write!(f, ")");
        }
        match self {
            Ty::Con(name) => write!(f, "{}", name),
            Ty::Promoted(name) => write!(f, "'{}", name),
            Ty::Var(v) => write!(f, "{}", v),
            Ty::Arrow(a, b, m) => {
                // A `%1` arrow renders its annotation; `Many` and an
                // unconstrained multiplicity variable render as the plain
                // arrow they behave as. A rigid multiplicity variable renders
                // as the conventional `%m` (its source name is not carried).
                let arrow = match m {
                    Mult::One => "%1 ->",
                    Mult::Rigid(_) => "%m ->",
                    _ => "->",
                };
                a.write_at(f, TyPos::ArrowLhs)?;
                write!(f, " {} ", arrow)?;
                b.write_at(f, TyPos::Result)
            }
            Ty::App(a, b) => {
                a.write_at(f, TyPos::AppHead)?;
                write!(f, " ")?;
                b.write_at(f, TyPos::Arg)
            }
            Ty::List(a) => write!(f, "[{}]", a),
            Ty::IO(a) => {
                write!(f, "IO ")?;
                a.write_at(f, TyPos::Arg)
            }
            Ty::LuaIO(s, a) => {
                write!(f, "LuaIO {} ", s)?;
                a.write_at(f, TyPos::Arg)
            }
            Ty::Forall(v, inner) => write!(f, "forall {}. {}", v, inner),
            Ty::Skolem(name, _) => write!(f, "{}", name),
            Ty::Unit => write!(f, "()"),
            Ty::Tuple(elems) => {
                write!(f, "(")?;
                for (i, e) in elems.iter().enumerate() {
                    if i > 0 { write!(f, ", ")?; }
                    write!(f, "{}", e)?;
                }
                write!(f, ")")
            }
        }
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_at(f, TyPos::Top)
    }
}

/// The head constructor a typeclass instance attaches to — the *structured*
/// identity under which instances are registered by the typechecker and
/// resolved by the monomorphizer. mata-ll instances are per-head-constructor
/// (an `instance C (Pair a b)` is the one and only C instance for `Pair`), so
/// this key is exact. It replaces the old Display-string keys ("Pair a b",
/// "[a]", "[Int]"), which required prefix probes and positional guessing
/// to relate a use-site type to its instance.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum InstHead {
    /// A named type constructor: `Int`, `Maybe`, `Pair`, `IO`, `ST`, …
    Con(String),
    /// The list constructor `[]`.
    List,
    /// A tuple constructor of the given arity.
    Tuple(usize),
    /// The unit type `()`.
    Unit,
}

impl InstHead {
    /// The head constructor of a type, when it has one. `Maybe a`, `Pair x y`
    /// and bare `Pair` all yield `Con("Pair")`-style heads; sugared list/IO
    /// forms normalize to the same head as their constructor spelling
    /// (`[a]` and `[] a` are both `List`; `IO a` and the `IO` constructor are
    /// both `Con("IO")`). Variables, skolems, functions and promoted
    /// constructors have no instance head.
    pub fn of(ty: &Ty) -> Option<InstHead> {
        match ty {
            Ty::Con(n) if n == "[]" => Some(InstHead::List),
            // The tuple constructor (`Ty::tuple_con`), bare or applied to
            // fewer components than it takes (`(,) a`, the head of the
            // pair's Functor instance): the same head as the tuple type.
            Ty::Con(n) if Ty::tuple_con_arity(n).is_some() => {
                Ty::tuple_con_arity(n).map(InstHead::Tuple)
            }
            Ty::Con(n) => Some(InstHead::Con(n.clone())),
            Ty::List(_) => Some(InstHead::List),
            Ty::IO(_) => Some(InstHead::Con("IO".into())),
            Ty::LuaIO(_, _) => Some(InstHead::Con("LuaIO".into())),
            Ty::Unit => Some(InstHead::Unit),
            Ty::Tuple(elems) => Some(InstHead::Tuple(elems.len())),
            Ty::App(f, _) => InstHead::of(f),
            Ty::Forall(_, inner) => InstHead::of(inner),
            Ty::Var(_) | Ty::Skolem(..) | Ty::Arrow(..) | Ty::Promoted(_) => None,
        }
    }
}

impl fmt::Display for InstHead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InstHead::Con(n) => write!(f, "{}", n),
            InstHead::List => write!(f, "[]"),
            InstHead::Tuple(n) => write!(f, "({})", ",".repeat(n.saturating_sub(1))),
            InstHead::Unit => write!(f, "()"),
        }
    }
}

/// Type variable identifier
#[derive(Debug, Clone, Eq)]
pub struct TyVar {
    pub name: String,
    pub id: u32,
}

/// Identity is (name, id), as the old derives had it — but compare the id
/// first (a fresh variable's id is unique, so almost every inequality is
/// decided by one integer compare) and hash only the id plus a two-byte
/// digest of the name instead of siphashing the whole string. Type variables
/// key the checker's hottest maps (substitutions, environment footprints);
/// full string hashing was a measurable share of typechecking long
/// functions. Equal variables have equal ids and names, so they hash equal;
/// user-written variables (which all share `id: u32::MAX`) stay spread by
/// the name digest.
impl PartialEq for TyVar {
    fn eq(&self, other: &TyVar) -> bool {
        self.id == other.id && self.name == other.name
    }
}

impl std::hash::Hash for TyVar {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_u32(self.id);
        state.write_u8(self.name.len() as u8);
        state.write_u8(self.name.as_bytes().first().copied().unwrap_or(0));
    }
}

/// What stands between the stem and the number in the name of a type
/// variable the compiler numbered (`TyVar::numbered`): `a°7246` is the
/// checker's own copy of a signature's `a`, `_i°700` a variable inference
/// made up. The lexer takes the character in no identifier (its
/// identifiers are ASCII), so no variable a program wrote has such a name,
/// and a message can tell the two apart by spelling alone: rendering names
/// every numbered variable for the reader (`VarNames`), and a diagnostic
/// that still shows the mark is caught by the audit
/// (`audit::generated_names`).
pub const VAR_MARK: char = '\u{b0}';

impl TyVar {
    /// The variable number `id` made from `stem`: a signature variable's
    /// source name, or an inference prefix (`_i`, `_w`, …).
    pub fn numbered(stem: &str, id: u32) -> TyVar {
        TyVar { name: format!("{stem}{VAR_MARK}{id}"), id }
    }

    /// The name this variable was numbered from — the name the program
    /// wrote, for a copy of a signature variable — and the name itself for
    /// a variable that was never numbered. Exact, where trimming trailing
    /// digits was not: `t1` numbered is `t1°1519`, whose stem is `t1`.
    pub fn stem(&self) -> &str {
        var_stem(&self.name)
    }
}

/// `TyVar::stem` of a variable given by name.
pub fn var_stem(name: &str) -> &str {
    name.split_once(VAR_MARK).map_or(name, |(stem, _)| stem)
}

impl fmt::Display for TyVar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)
    }
}

/// A type scheme: forall a b. constraint => type
/// Used for polymorphic bindings.
#[derive(Debug, Clone)]
pub struct Scheme {
    pub vars: Vec<TyVar>,
    /// Quantified multiplicity variables: the `Mult::Rigid` ids of `ty` that
    /// belong to this scheme (multiplicity polymorphism, `a %m -> b`).
    /// Instantiation replaces each with a fresh flexible `Mult::Var`, so
    /// every use of the scheme picks its own multiplicity — exactly parallel
    /// to `vars`. Only RIGID multiplicities are ever quantified: a flexible
    /// `Mult::Var` left on a type was not checked polymorphically (its
    /// definition's usage accounting read it as `Many`), so freshening it
    /// per use would let a call site claim `%1` behavior the definition was
    /// never held to.
    pub mult_vars: Vec<u32>,
    pub ty: Ty,
    /// The class constraints of a LOCAL binding's scheme (`forall a. Show
    /// a => a -> String`), each over the scheme's quantified variables: a
    /// `where`/`let` binding generalized with the constraints its body
    /// left on the variables it quantifies, or one whose signature has a
    /// context. A use owes each at its instantiation. Empty for every
    /// other scheme: a top-level function's context lives in
    /// `Checker::fn_contexts`, a class method's in its class.
    pub context: Vec<(String, Ty)>,
    /// What kind of binder the scheme belongs to (`Binder`).
    pub binder: Binder,
}

/// What binds a name of the type environment, as far as the rule for
/// generalizing a local binding asks (GHC's MonoLocalBinds, which GADTs
/// and TypeFamilies switch on: a local binding group is generalized only
/// when it is CLOSED). The rule is GHC's `isClosedBndrGroup`:
///
///   * a top-level or imported name is closed (`Global`);
///   * a lambda-, case-, pattern- or do-bound variable is not (`Lambda`);
///   * a `let`/`where`-bound name is closed (`Let { closed: true, .. }`)
///     when its group was generalized, its own right-hand side mentions no
///     open variable and its type has no free type variable; otherwise it
///     is open, and `type_closed` says whether its TYPE is closed all the
///     same — which is what a group that mentions it needs to be
///     generalized (a binding with a signature that names no enclosing
///     type variable, `n :: Int; n = x`, is such a name: nothing a group
///     could quantify can occur in its type).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binder {
    Global,
    Lambda,
    /// `group` names the declaration group the binding belongs to
    /// (`Checker::open_groups`).
    Let { closed: bool, type_closed: bool, group: u32 },
}

impl Scheme {
    pub fn mono(ty: Ty) -> Scheme {
        Scheme { vars: vec![], mult_vars: vec![], ty, context: vec![], binder: Binder::Global }
    }

    /// The scheme of a variable a lambda, a pattern or a `<-` binds.
    pub fn lambda(ty: Ty) -> Scheme {
        Scheme { vars: vec![], mult_vars: vec![], ty, context: vec![], binder: Binder::Lambda }
    }

    /// A quantified scheme without a context, of a global name.
    pub fn poly(vars: Vec<TyVar>, mult_vars: Vec<u32>, ty: Ty) -> Scheme {
        Scheme { vars, mult_vars, ty, context: vec![], binder: Binder::Global }
    }

    pub fn apply_subst(&self, subst: &Subst) -> Scheme {
        // Don't substitute bound variables. Cloning the whole substitution
        // just to restrict it is expensive when the substitution is large
        // (it deep-clones every image), so only do it when the substitution
        // actually binds one of this scheme's bound variables.
        let needs_restrict = self.vars.iter().any(|v| subst.map.contains_key(v))
            || self.mult_vars.iter().any(|id| subst.mults.contains_key(id));
        let restricted;
        let subst = if needs_restrict {
            let mut r = subst.clone();
            for v in &self.vars {
                r.remove(v);
            }
            for id in &self.mult_vars {
                r.remove_mult(*id);
            }
            restricted = r;
            &restricted
        } else {
            subst
        };
        Scheme {
            vars: self.vars.clone(),
            mult_vars: self.mult_vars.clone(),
            ty: self.ty.apply_subst(subst),
            context: self.context.iter().map(|(c, t)| (c.clone(), t.apply_subst(subst))).collect(),
            binder: self.binder,
        }
    }

    pub fn free_vars(&self) -> Vec<TyVar> {
        self.ty.free_vars()
            .into_iter()
            .filter(|v| !self.vars.contains(v))
            .collect()
    }
}

impl fmt::Display for Scheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.vars.is_empty() {
            write!(f, "{}", self.ty)
        } else {
            let vars: Vec<String> = self.vars.iter().map(|v| v.name.clone()).collect();
            write!(f, "forall {}. {}", vars.join(" "), self.ty)
        }
    }
}

/// Substitution: mapping from type variables to types. Multiplicity
/// variables (see `Mult`) live in their own map: they are a separate
/// namespace from type variables and are only ever read back through
/// `resolve_mult` when a substitution is applied to an arrow type.
#[derive(Debug, Clone)]
pub struct Subst {
    map: HashMap<TyVar, Ty>,
    mults: HashMap<u32, Mult>,
}

impl Subst {
    pub fn empty() -> Subst {
        Subst { map: HashMap::new(), mults: HashMap::new() }
    }

    pub fn from_map(map: HashMap<TyVar, Ty>) -> Subst {
        Subst { map, mults: HashMap::new() }
    }

    /// A substitution over type variables AND multiplicity variables at once
    /// (scheme instantiation renames both namespaces in one application).
    pub fn from_parts(map: HashMap<TyVar, Ty>, mults: HashMap<u32, Mult>) -> Subst {
        Subst { map, mults }
    }

    /// True when this substitution binds no type variables (multiplicity-only
    /// substitutions still count as empty here; callers use it to skip a no-op
    /// merge of type bindings).
    /// Is some variable outside `own` bound to a type that mentions `v`?
    pub fn binds_outside_to(&self, v: &TyVar, own: &[TyVar]) -> bool {
        self.map.iter().any(|(k, t)| !own.contains(k) && t.free_vars().contains(v))
    }

    pub fn is_type_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn singleton(v: TyVar, ty: Ty) -> Subst {
        let mut map = HashMap::new();
        map.insert(v, ty);
        Subst { map, mults: HashMap::new() }
    }

    /// A substitution binding one multiplicity variable.
    pub fn mult_singleton(id: u32, m: Mult) -> Subst {
        let mut mults = HashMap::new();
        mults.insert(id, m);
        Subst { map: HashMap::new(), mults }
    }

    /// Resolve a multiplicity through this substitution, following variable
    /// chains (with the same defensive depth cap as type-variable chains).
    /// `Rigid` ids are looked up too: unification never binds a rigid
    /// variable (see `unify_mult`), so the only bindings keyed by one are the
    /// fresh-variable renamings scheme instantiation builds — everywhere else
    /// a rigid variable resolves to itself.
    pub fn resolve_mult(&self, m: Mult) -> Mult {
        let mut cur = m;
        let mut depth = 0;
        while let Mult::Var(id) | Mult::Rigid(id) = cur {
            match self.mults.get(&id) {
                Some(next) => {
                    // A self-mapping or an over-long chain ends the walk.
                    if matches!(next, Mult::Var(nid) | Mult::Rigid(nid) if *nid == id) { break; }
                    depth += 1;
                    if depth > 100 { break; }
                    cur = *next;
                }
                None => break,
            }
        }
        cur
    }

    pub fn lookup(&self, v: &TyVar) -> Option<&Ty> {
        self.map.get(v)
    }

    pub fn remove(&mut self, v: &TyVar) {
        self.map.remove(v);
    }

    /// Drop any binding for one multiplicity-variable id (the multiplicity
    /// counterpart of `remove`, used by `Scheme::apply_subst` to keep a
    /// substitution away from the scheme's bound multiplicity variables).
    pub fn remove_mult(&mut self, id: u32) {
        self.mults.remove(&id);
    }

    /// Compose two substitutions: apply self first, then other
    /// (other ∘ self)(t) = other(self(t))
    pub fn compose(&self, other: &Subst) -> Subst {
        let mut result: HashMap<TyVar, Ty> = self.map
            .iter()
            .map(|(k, v)| (k.clone(), v.apply_subst(other)))
            .collect();
        for (k, v) in &other.map {
            result.entry(k.clone()).or_insert_with(|| v.clone());
        }
        // Multiplicity bindings compose the same way: resolve self's images
        // through other, then take other's bindings for anything self left
        // unbound.
        let mut mults: HashMap<u32, Mult> = self.mults
            .iter()
            .map(|(k, v)| (*k, other.resolve_mult(*v)))
            .collect();
        for (k, v) in &other.mults {
            mults.entry(*k).or_insert(*v);
        }
        Subst { map: result, mults }
    }

    /// In-place `compose`: exactly `*self = self.compose(other)`, without
    /// rebuilding the map. `compose` clones every entry of `self` (key and
    /// image) to apply `other` to the images; on the accumulate-in-a-loop
    /// pattern (`subst = subst.compose(&s)` once per do-statement) that walk
    /// makes a long function quadratic in its length. Here an image is
    /// rewritten only when it actually mentions `other`'s domain
    /// (`Ty::mentions_subst`); an untouched image — the overwhelming case,
    /// since `other` binds this step's fresh variables — is left alone, and
    /// no keys are recloned. The resulting map is identical to `compose`'s:
    /// images stay flattened, so variable chains stay short.
    pub fn compose_with(&mut self, other: &Subst) {
        if other.map.is_empty() && other.mults.is_empty() {
            return;
        }
        for v in self.map.values_mut() {
            if v.mentions_subst(other) {
                *v = v.apply_subst(other);
            }
        }
        for (k, v) in &other.map {
            self.map.entry(k.clone()).or_insert_with(|| v.clone());
        }
        if !other.mults.is_empty() {
            for m in self.mults.values_mut() {
                *m = other.resolve_mult(*m);
            }
        }
        for (k, v) in &other.mults {
            self.mults.entry(*k).or_insert(*v);
        }
    }

    /// Does this substitution bind the given type variable?
    pub fn binds_var(&self, v: &TyVar) -> bool {
        self.map.contains_key(v)
    }

    /// Does this substitution bind the given multiplicity variable id?
    pub fn binds_mult(&self, id: u32) -> bool {
        self.mults.contains_key(&id)
    }

    /// The type variables this substitution binds.
    pub fn ty_domain(&self) -> impl Iterator<Item = &TyVar> {
        self.map.keys()
    }

    /// `Ty::demote_skolems` over every image of the substitution. A
    /// where/let binding checked against its own signature's skolems
    /// demotes them right after the check (`check_local_sig`), so the
    /// substitution threaded through the enclosing clause never carries a
    /// local signature's skolem.
    pub fn demote_skolems(&self, demote: &HashMap<u32, Ty>) -> Subst {
        Subst {
            map: self.map.iter().map(|(k, v)| (k.clone(), v.demote_skolems(demote))).collect(),
            mults: self.mults.clone(),
        }
    }

    /// The multiplicity-variable ids this substitution binds.
    pub fn mult_domain(&self) -> impl Iterator<Item = u32> + '_ {
        self.mults.keys().copied()
    }

    /// Merge two INDEPENDENT substitutions (e.g. from two clauses of the same
    /// function, each checked against the same signature). Plain `compose`
    /// keeps `self`'s binding when both bind the same variable and silently
    /// DROPS `other`'s — severing everything reachable only through the
    /// dropped binding (a later clause's body types lose their link to the
    /// signature, so their class constraints and instantiations can no longer
    /// be related to it). Merging instead unifies the two images when they
    /// are compatible, so both bindings hold in the result.
    ///
    /// The two clause substitutions agree on every signature variable by
    /// construction: each clause binds it to the SAME rigid skolem
    /// (`check_clause` skolemizes the signature before its patterns), and a
    /// GADT refinement is a clause-local given, never a binding here — so
    /// a clause's `a ~ Int` can neither narrow the function's type nor
    /// reach another clause's constraints. The remaining variables are
    /// clause-local and fresh, so two images can conflict only when the
    /// unifier cannot equate them (an unreduced type-family application);
    /// `self`'s image is kept then, as `compose` would.
    pub fn merge(&self, other: &Subst) -> Subst {
        let mut result = self.compose(other);
        for (v, t_other) in &other.map {
            if self.map.contains_key(v) {
                let img_self = Ty::Var(v.clone()).apply_subst(&result);
                let img_other = t_other.apply_subst(&result);
                if let Ok(mgu) = unify(&img_self, &img_other) {
                    result = result.compose(&mgu);
                }
            }
        }
        result
    }
}

/// A substitution that ACCUMULATES over a long sequence of composition steps
/// (one per do-block statement), with a reverse index over its images so each
/// step no longer walks the whole map.
///
/// `Subst::compose` (and the in-place `compose_with`) must rewrite every
/// stored image through the incoming substitution to keep images flattened —
/// an O(accumulated size) walk per step, which made typechecking a long
/// do-block quadratic in its length even after the walk stopped allocating.
/// Here each index maps a variable to the entry keys whose images might
/// mention it, so a step rewrites exactly the images the incoming
/// substitution can change (usually none: it binds the step's fresh
/// variables) and the composed result is IDENTICAL to `Subst::compose`'s —
/// images stay flattened, chains stay short.
///
/// Index entries are stale-tolerant: a rewritten image keeps its old index
/// entries (they are re-checked with `mentions_subst` and skipped when they
/// no longer apply, each at most once, since processing an incoming variable
/// consumes its index bucket).
#[derive(Debug, Clone)]
pub struct AccSubst {
    subst: Subst,
    /// type variable -> keys of `subst.map` whose image may mention it
    /// (free type variables and LuaIO scopes).
    var_index: HashMap<TyVar, Vec<TyVar>>,
    /// multiplicity id -> keys of `subst.map` whose image may carry it on an
    /// arrow (flexible or rigid: `apply_subst` resolves both).
    mult_index: HashMap<u32, Vec<TyVar>>,
    /// multiplicity id -> keys of `subst.mults` whose VALUE may reference it.
    mult_val_index: HashMap<u32, Vec<u32>>,
}

impl std::ops::Deref for AccSubst {
    type Target = Subst;
    fn deref(&self) -> &Subst { &self.subst }
}

impl Default for AccSubst {
    fn default() -> Self { Self::new() }
}

impl AccSubst {
    pub fn new() -> AccSubst {
        AccSubst {
            subst: Subst::empty(),
            var_index: HashMap::new(),
            mult_index: HashMap::new(),
            mult_val_index: HashMap::new(),
        }
    }

    /// The plain substitution, for handing the accumulated result onward.
    pub fn into_subst(self) -> Subst {
        self.subst
    }

    /// Record where image `img` (stored under key `k`) must be revisited: at
    /// every type variable it mentions and every arrow multiplicity it
    /// carries. A `Forall`-bound variable needs no entry — `apply_subst`
    /// restricts it away, so a binding of it cannot rewrite the image — and
    /// `free_vars` already excludes it.
    fn index_image(&mut self, k: &TyVar, img: &Ty) {
        for v in img.free_vars() {
            self.var_index.entry(v).or_default().push(k.clone());
        }
        let mut mults = Vec::new();
        img.collect_mult_ids(&mut mults);
        for id in mults {
            self.mult_index.entry(id).or_default().push(k.clone());
        }
    }

    fn index_mult_value(&mut self, k: u32, m: Mult) {
        if let Mult::Var(id) | Mult::Rigid(id) = m {
            self.mult_val_index.entry(id).or_default().push(k);
        }
    }

    /// `self = other ∘ self`, exactly as `Subst::compose` computes it, but
    /// touching only the entries `other` can affect (found via the indexes)
    /// instead of walking the whole accumulated map.
    pub fn compose_with(&mut self, other: &Subst) {
        if other.map.is_empty() && other.mults.is_empty() {
            return;
        }
        // Images that may mention other's domain: consume the index buckets
        // of every incoming variable. A key can sit in several buckets, so
        // dedup before rewriting.
        let mut cand: Vec<TyVar> = Vec::new();
        for w in other.map.keys() {
            if let Some(ks) = self.var_index.remove(w) {
                cand.extend(ks);
            }
        }
        for id in other.mults.keys() {
            if let Some(ks) = self.mult_index.remove(id) {
                cand.extend(ks);
            }
        }
        if !cand.is_empty() {
            let mut seen: HashSet<TyVar> = HashSet::with_capacity(cand.len());
            for k in cand {
                if !seen.insert(k.clone()) {
                    continue;
                }
                let Some(img) = self.subst.map.get(&k) else { continue };
                if !img.mentions_subst(other) {
                    continue; // stale index entry; drops here, checked once
                }
                let new_img = img.apply_subst(other);
                self.index_image(&k, &new_img);
                self.subst.map.insert(k, new_img);
            }
        }
        // Multiplicity values that may reference other's domain.
        let mut mcand: Vec<u32> = Vec::new();
        for id in other.mults.keys() {
            if let Some(ks) = self.mult_val_index.remove(id) {
                mcand.extend(ks);
            }
        }
        if !mcand.is_empty() {
            mcand.sort_unstable();
            mcand.dedup();
            for k in mcand {
                if let Some(m) = self.subst.mults.get(&k).copied() {
                    let resolved = other.resolve_mult(m);
                    self.index_mult_value(k, resolved);
                    self.subst.mults.insert(k, resolved);
                }
            }
        }
        // Adopt other's bindings for anything self leaves unbound (compose
        // keeps self's binding on conflict). Adopted images are stored AS IS,
        // exactly as `compose` stores them.
        for (k, v) in &other.map {
            if !self.subst.map.contains_key(k) {
                self.index_image(k, v);
                self.subst.map.insert(k.clone(), v.clone());
            }
        }
        for (k, v) in &other.mults {
            if !self.subst.mults.contains_key(k) {
                self.index_mult_value(*k, *v);
                self.subst.mults.insert(*k, *v);
            }
        }
    }
}

/// Closed type-family equations in `Ty` form, used to reduce family
/// applications DURING unification (not just at AST-conversion time). Each
/// family maps to its equations in declaration order; an equation is
/// `(argument patterns, result)`, both already lowered to `Ty` with the
/// equation's pattern variables as `Ty::Var`. Built once by the typechecker
/// after type families are registered (see `Checker::build_ty_families`); the
/// unifier holds a borrow of it.
///
/// Beside the equations a family carries its ARITY (the number of
/// parameters its header declares: an application with more arguments is
/// the family applied to that many, and the reduct applied to the rest)
/// and, per equation, which EARLIER equations it is compatible with (see
/// `tf_compatible`) — the pairs a reduction need not test for apartness.
#[derive(Debug, Clone, Default)]
pub struct TyFamilies {
    eqs: HashMap<String, Vec<(Vec<Ty>, Ty)>>,
    arity: HashMap<String, usize>,
    /// `compat[name][i][j]` for `j < i`: equation `i` is compatible with
    /// the earlier equation `j`.
    compat: HashMap<String, Vec<Vec<bool>>>,
}

impl TyFamilies {
    pub fn new() -> TyFamilies {
        TyFamilies::default()
    }
    pub fn insert(&mut self, name: String, arity: usize, equations: Vec<(Vec<Ty>, Ty)>) {
        let compat = (0..equations.len())
            .map(|i| (0..i).map(|j| tf_compatible(&equations[j], &equations[i])).collect())
            .collect();
        self.compat.insert(name.clone(), compat);
        self.arity.insert(name.clone(), arity);
        self.eqs.insert(name, equations);
    }
    /// Append one equation to an existing family. Used by `deriving (Generic)`
    /// to extend the compiler-managed `Rep` family with `Rep T = <rep>` — one
    /// new clause per derive. The family's key count is unchanged, so the
    /// lazy `build_ty_families` rebuild (keyed on count) never discards it.
    pub fn add_equation(&mut self, name: &str, args: Vec<Ty>, result: Ty) {
        self.arity.entry(name.to_string()).or_insert(args.len());
        let eqs = self.eqs.entry(name.to_string()).or_default();
        let new = (args, result);
        let row = eqs.iter().map(|earlier| tf_compatible(earlier, &new)).collect();
        eqs.push(new);
        self.compat.entry(name.to_string()).or_default().push(row);
    }
    pub fn is_empty(&self) -> bool {
        self.eqs.is_empty()
    }
    pub fn len(&self) -> usize {
        self.eqs.len()
    }
    fn get(&self, name: &str) -> Option<&Vec<(Vec<Ty>, Ty)>> {
        self.eqs.get(name)
    }
    pub fn contains(&self, name: &str) -> bool {
        self.eqs.contains_key(name)
    }
    /// The number of arguments the family `name` reduces on.
    fn arity_of(&self, name: &str) -> usize {
        self.arity.get(name).copied().unwrap_or(0)
    }
    /// Is equation `i` of `name` compatible with its earlier equation `j`?
    fn compatible(&self, name: &str, i: usize, j: usize) -> bool {
        self.compat.get(name)
            .and_then(|rows| rows.get(i))
            .and_then(|row| row.get(j))
            .copied()
            .unwrap_or(false)
    }
}

/// Reduction fuel for one `tf_normalize` call: an upper bound on the number of
/// family-reduction steps, so a non-terminating family (`Loop x = Loop x`)
/// is reported as a divergence instead of looping (or overflowing the stack)
/// forever. Real programs reduce a small, bounded number of steps.
const TF_FUEL: u32 = 100_000;

/// Peel an application spine `F a1 a2 … an` into `(F, [a1, …, an])`.
fn peel_app(ty: &Ty) -> (&Ty, Vec<&Ty>) {
    let mut head = ty;
    let mut args = Vec::new();
    while let Ty::App(f, a) = head {
        args.push(a.as_ref());
        head = f.as_ref();
    }
    args.reverse();
    (head, args)
}

/// Is `ty` an application headed by a type family that did NOT reduce — i.e.
/// a STUCK family application? (Its outermost head is a family name, but no
/// equation matched, typically because a scrutinee position holds a type
/// variable.) Such an application is irreducible for now and must NOT be
/// unified structurally: a family is not assumed injective, so `F a ~ F b`
/// may not conclude `a ~ b`. It is equal to a syntactically identical one
/// and a variable can be bound to it; whether it is equal to any other
/// type is not decided while it is stuck (`unify_deferring`).
fn is_stuck_family_app(ty: &Ty, fams: &TyFamilies) -> bool {
    let (head, _args) = peel_app(ty);
    matches!(head, Ty::Con(name) if fams.contains(name))
}

/// `ty` read as the application of a type constructor to its LAST argument,
/// as GHC reads every type: `T a b` is `(T a) b`, a list `[] a`, an action
/// `IO a`, a scoped action `(LuaIO s) a`, a tuple `((,) a) b`
/// (`Ty::tuple_con`) and a function type `((->) a) b` (`Ty::arrow_con`).
/// A pattern `f a` of a type-family equation matches through this view.
/// `None` for a type that is no application, and for a function type whose
/// multiplicity is not decided yet (its constructor is not known).
fn as_type_app(ty: &Ty) -> Option<(Ty, Ty)> {
    match ty {
        Ty::App(f, a) => Some((f.as_ref().clone(), a.as_ref().clone())),
        Ty::List(e) => Some((Ty::Con("[]".into()), e.as_ref().clone())),
        Ty::IO(e) => Some((Ty::Con("IO".into()), e.as_ref().clone())),
        Ty::LuaIO(s, e) => Some((
            Ty::App(Box::new(Ty::Con("LuaIO".into())), Box::new(Ty::Var(s.clone()))),
            e.as_ref().clone(),
        )),
        Ty::Tuple(es) if es.len() >= 2 => {
            let (last, init) = es.split_last()?;
            let partial = init.iter().fold(Ty::tuple_con(es.len()), |f, e| {
                Ty::App(Box::new(f), Box::new(e.clone()))
            });
            Some((partial, last.clone()))
        }
        Ty::Arrow(from, to, m) => {
            let con = Ty::arrow_con(*m)?;
            Some((Ty::App(Box::new(con), from.clone()), to.as_ref().clone()))
        }
        _ => None,
    }
}

/// Is the head of the application spine of `ty` a type variable (`f a`,
/// `f a b`)?
fn has_var_head(ty: &Ty) -> bool {
    let (head, args) = peel_app(ty);
    !args.is_empty() && matches!(head, Ty::Var(_))
}

/// Match a family-equation pattern against an actual `Ty` argument, binding
/// the pattern's variables (by NAME — an equation's variables are its own
/// fresh names). A pattern constructor/promoted/app position requires the
/// actual to have that exact shape: a `Ty::Var` in the actual where the
/// pattern expects `'Z` or `'S _` does NOT match, which is exactly how a
/// closed family gets "stuck" on an unknown type variable rather than
/// committing to an equation. Non-linear patterns (a variable used twice)
/// must bind consistently.
///
/// Every monotype an equation may be written with has its arm (GHC allows
/// any type without a family application or a `forall` on an equation's
/// left-hand side; `Checker::check_family_equations` rejects those two at
/// the declaration): a function type matches a function type of the same
/// multiplicity — `a -> b` is the unrestricted arrow and `a %1 -> b` the
/// linear one, two different type constructors as in GHC, and `a %m -> b`
/// either (`tf_match_mult`) — and an application `f a` matches whatever
/// `as_type_app` reads as one.
fn tf_match(pat: &Ty, actual: &Ty, binds: &mut HashMap<String, Ty>) -> bool {
    match pat {
        Ty::Var(v) => match binds.get(&v.name) {
            Some(prev) => prev == actual,
            None => {
                binds.insert(v.name.clone(), actual.clone());
                true
            }
        },
        Ty::Con(n) => matches!(actual, Ty::Con(m) if m == n),
        Ty::Promoted(n) => matches!(actual, Ty::Promoted(m) if m == n),
        Ty::Unit => matches!(actual, Ty::Unit),
        Ty::App(pf, pa) => match as_type_app(actual) {
            Some((af, aa)) => tf_match(pf, &af, binds) && tf_match(pa, &aa, binds),
            None => false,
        },
        Ty::List(pe) => matches!(actual, Ty::List(ae) if tf_match(pe, ae, binds)),
        Ty::IO(pe) => matches!(actual, Ty::IO(ae) if tf_match(pe, ae, binds)),
        Ty::LuaIO(ps, pe) => matches!(actual, Ty::LuaIO(as_, ae)
            if tf_match(&Ty::Var(ps.clone()), &Ty::Var(as_.clone()), binds)
                && tf_match(pe, ae, binds)),
        Ty::Tuple(ps) => matches!(actual, Ty::Tuple(as_)
            if ps.len() == as_.len()
                && ps.iter().zip(as_).all(|(p, a)| tf_match(p, a, binds))),
        Ty::Arrow(pa, pb, pm) => matches!(actual, Ty::Arrow(aa, ab, am)
            if tf_match_mult(*pm, *am, binds)
                && tf_match(pa, aa, binds) && tf_match(pb, ab, binds)),
        // A quantified type is no pattern (rejected at the declaration) and a
        // skolem never occurs in one.
        Ty::Forall(..) | Ty::Skolem(..) => false,
    }
}

/// The key a pattern's multiplicity variable is bound under in a match's
/// binding map (which is keyed by type-variable name; no type variable is
/// spelled with a `%`).
fn tf_mult_key(id: u32) -> String {
    format!("%{}", id)
}

/// Match a pattern arrow's multiplicity against an actual arrow's. A
/// multiplicity VARIABLE of the pattern (`F (a %m -> b)`, lowered to
/// `Mult::Rigid`) matches any multiplicity and is bound to it — carried
/// in the binding map as the multiplicity of a placeholder arrow — and a
/// second occurrence must meet the same one. `One` and `Many` match
/// themselves.
fn tf_match_mult(pat: Mult, actual: Mult, binds: &mut HashMap<String, Ty>) -> bool {
    match pat {
        Mult::Rigid(id) | Mult::Var(id) => {
            let key = tf_mult_key(id);
            match binds.get(&key) {
                Some(Ty::Arrow(_, _, prev)) => *prev == actual,
                Some(_) => false,
                None => {
                    binds.insert(key, Ty::arrow_m(Ty::Unit, Ty::Unit, actual));
                    true
                }
            }
        }
        Mult::One | Mult::Many => tf_mult_decided(pat, actual) == Some(true),
    }
}

/// Do a pattern arrow's multiplicity and an actual arrow's agree?
/// `Some(true)`/`Some(false)` when both are known (`One`, `Many`), `None`
/// while the actual one is still a multiplicity variable: the arrow could
/// turn out either way, so the pattern neither matches nor is apart.
fn tf_mult_decided(pat: Mult, actual: Mult) -> Option<bool> {
    match (pat, actual) {
        (Mult::One, Mult::One) | (Mult::Many, Mult::Many) => Some(true),
        (Mult::One, Mult::Many) | (Mult::Many, Mult::One) => Some(false),
        _ => None,
    }
}

/// Substitute an equation's matched pattern variables into its result type.
/// Applications are rebuilt through `Ty::app`: a result `f b` at `f := []`
/// is the list type.
fn tf_subst(ty: &Ty, binds: &HashMap<String, Ty>) -> Ty {
    match ty {
        Ty::Var(v) => binds.get(&v.name).cloned().unwrap_or_else(|| ty.clone()),
        Ty::App(f, a) => Ty::app(tf_subst(f, binds), tf_subst(a, binds)),
        Ty::Arrow(a, b, m) => {
            let m = match m {
                Mult::Rigid(id) | Mult::Var(id) => match binds.get(&tf_mult_key(*id)) {
                    Some(Ty::Arrow(_, _, bound)) => *bound,
                    _ => *m,
                },
                Mult::One | Mult::Many => *m,
            };
            Ty::arrow_m(tf_subst(a, binds), tf_subst(b, binds), m)
        }
        Ty::List(e) => Ty::list(tf_subst(e, binds)),
        Ty::IO(e) => Ty::io(tf_subst(e, binds)),
        Ty::LuaIO(s, e) => {
            let s = match binds.get(&s.name) {
                Some(Ty::Var(bound)) => bound.clone(),
                _ => s.clone(),
            };
            Ty::lua_io(s, tf_subst(e, binds))
        }
        Ty::Tuple(es) => Ty::Tuple(es.iter().map(|e| tf_subst(e, binds)).collect()),
        Ty::Forall(v, inner) => Ty::Forall(v.clone(), Box::new(tf_subst(inner, binds))),
        Ty::Con(_) | Ty::Promoted(_) | Ty::Unit | Ty::Skolem(..) => ty.clone(),
    }
}

/// Could `pat` and `actual` be made EQUAL by some substitution of their
/// variables? The negation is GHC's *apartness*: a closed-family clause may
/// only be skipped in favor of a later one when the argument can never come
/// to match it. Variables on either side are flexible and bind through one
/// shared map (pattern variables are renamed apart first — an equation's
/// names are its own and may collide with the argument's). A family
/// application on the ARGUMENT side is a wildcard: it could reduce to
/// anything later, so it is never apart from anything. Conservative in the
/// stuck direction — when unsure, the reduction stays stuck rather than
/// committing to a possibly-wrong later clause.
fn tf_maybe_unifiable(pat: &Ty, actual: &Ty, binds: &mut HashMap<String, Ty>, fams: &TyFamilies) -> bool {
    // Resolve a variable through the binding map (one step at a time).
    fn walk(t: &Ty, binds: &HashMap<String, Ty>) -> Ty {
        let mut cur = t.clone();
        while let Ty::Var(v) = &cur {
            match binds.get(&v.name) {
                Some(next) if next != &cur => cur = next.clone(),
                _ => break,
            }
        }
        cur
    }
    let a = walk(pat, binds);
    let b = walk(actual, binds);
    if is_stuck_family_app(&b, fams) || is_stuck_family_app(&a, fams) {
        return true;
    }
    match (&a, &b) {
        // A skolem is a rigid but UNKNOWN type — the caller chooses it. For
        // apartness it behaves exactly like a variable: it could later turn out
        // to be `'Z` (or anything), so it is never apart from a pattern, and a
        // closed family applied to it must stay STUCK rather than fall through
        // to a catch-all clause. (A concrete argument would have reduced an
        // earlier clause; a skolem cannot, so the family is irreducible on it.)
        (Ty::Skolem(..), _) | (_, Ty::Skolem(..)) => true,
        (Ty::Var(v), other) | (other, Ty::Var(v)) => {
            // Bind (no occurs check: an occurs failure would make them
            // apart, but claiming "maybe unifiable" only errs toward stuck).
            if other == &Ty::Var(v.clone()) {
                return true;
            }
            binds.insert(v.name.clone(), other.clone());
            true
        }
        (Ty::Con(x), Ty::Con(y)) => x == y,
        (Ty::Promoted(x), Ty::Promoted(y)) => x == y,
        (Ty::Unit, Ty::Unit) => true,
        (Ty::App(f1, a1), Ty::App(f2, a2)) => {
            tf_maybe_unifiable(f1, f2, binds, fams) && tf_maybe_unifiable(a1, a2, binds, fams)
        }
        (Ty::List(x), Ty::List(y)) | (Ty::IO(x), Ty::IO(y)) | (Ty::LuaIO(_, x), Ty::LuaIO(_, y)) => {
            tf_maybe_unifiable(x, y, binds, fams)
        }
        (Ty::Tuple(xs), Ty::Tuple(ys)) if xs.len() == ys.len() => {
            xs.iter().zip(ys).all(|(x, y)| tf_maybe_unifiable(x, y, binds, fams))
        }
        (Ty::Arrow(f1, a1, m1), Ty::Arrow(f2, a2, m2)) => {
            tf_mult_decided(*m1, *m2) != Some(false)
                && tf_maybe_unifiable(f1, f2, binds, fams)
                && tf_maybe_unifiable(a1, a2, binds, fams)
        }
        // An application against a type that is one in constructor form
        // (`as_type_app`). A function type whose multiplicity is not
        // decided has no constructor to compare yet: it could still be an
        // application of whatever a variable head stands for.
        (app @ Ty::App(f1, a1), other @ (Ty::List(_) | Ty::IO(_) | Ty::LuaIO(..) | Ty::Tuple(_) | Ty::Arrow(..)))
        | (other @ (Ty::List(_) | Ty::IO(_) | Ty::LuaIO(..) | Ty::Tuple(_) | Ty::Arrow(..)), app @ Ty::App(f1, a1)) => {
            match as_type_app(other) {
                Some((f2, a2)) => {
                    tf_maybe_unifiable(f1, &f2, binds, fams) && tf_maybe_unifiable(a1, &a2, binds, fams)
                }
                None => matches!(other, Ty::Arrow(..)) && has_var_head(app),
            }
        }
        // Different shapes (constructor vs list, promoted vs con, …): apart.
        _ => false,
    }
}

/// Rename a type's variables with `prefix`, so that the variables of an
/// equation can never collide with those of the argument it is tested
/// against, or with another equation's, inside one binding map.
fn tf_rename_vars(ty: &Ty, prefix: &str) -> Ty {
    let rename = |v: &TyVar| TyVar { name: format!("{}{}", prefix, v.name), id: v.id };
    match ty {
        Ty::Var(v) => Ty::Var(rename(v)),
        Ty::App(f, a) => Ty::app(tf_rename_vars(f, prefix), tf_rename_vars(a, prefix)),
        Ty::Arrow(a, b, m) => Ty::arrow_m(tf_rename_vars(a, prefix), tf_rename_vars(b, prefix), *m),
        Ty::List(e) => Ty::list(tf_rename_vars(e, prefix)),
        Ty::IO(e) => Ty::io(tf_rename_vars(e, prefix)),
        Ty::LuaIO(s, e) => Ty::lua_io(rename(s), tf_rename_vars(e, prefix)),
        Ty::Tuple(es) => Ty::Tuple(es.iter().map(|e| tf_rename_vars(e, prefix)).collect()),
        Ty::Forall(v, inner) => Ty::Forall(v.clone(), Box::new(tf_rename_vars(inner, prefix))),
        _ => ty.clone(),
    }
}

/// Rename an equation pattern's variables so they can never collide with the
/// argument's variables inside the shared apartness binding map.
fn tf_rename_pat_vars(ty: &Ty) -> Ty {
    tf_rename_vars(ty, "__tfpat_")
}

/// Are two equations of one closed family COMPATIBLE (GHC's
/// `compatibleBranches`)? They are when no type can match both left-hand
/// sides, or when every type that does is given the same result by both:
/// the left-hand sides unify and the unifier makes the right-hand sides
/// syntactically equal. A later equation may fire on an argument that is
/// not apart from an earlier, compatible one — whichever of the two
/// eventually applies, the result is the same type:
///
/// ```haskell
/// type family And a b where
///   And 'True b = b
///   And a 'True = a
/// ```
///
/// `And x 'True` reduces to `x` by the second equation although the first
/// could still apply once `x` is known: at `x := 'True` both say `'True`.
/// Left-hand sides that unify only through an infinite type (`F a a` and
/// `F b [b]`) are not compatible — GHC's unifier answers "maybe apart"
/// there, because a family can produce such a type.
fn tf_compatible(earlier: &(Vec<Ty>, Ty), later: &(Vec<Ty>, Ty)) -> bool {
    if earlier.0.len() != later.0.len() {
        return false;
    }
    let side = |eq: &(Vec<Ty>, Ty), prefix: &str| {
        (
            Ty::Tuple(eq.0.iter().map(|p| tf_rename_vars(p, prefix)).collect()),
            tf_rename_vars(&eq.1, prefix),
        )
    };
    // A pattern's multiplicity variable is rigid as lowered; here it is
    // one more thing the unifier may bind.
    let side = |eq: &(Vec<Ty>, Ty), prefix: &str| {
        let (lhs, rhs) = side(eq, prefix);
        (tf_flex_mults(&lhs), tf_flex_mults(&rhs))
    };
    let (lhs1, rhs1) = side(earlier, "__tfc1_");
    let (lhs2, rhs2) = side(later, "__tfc2_");
    match unify_inner(&lhs1, &lhs2, &TyFamilies::new(), &mut Deferred::off()) {
        Ok(s) => rhs1.apply_subst(&s) == rhs2.apply_subst(&s),
        Err(DiagnosticKind::OccursCheck(..)) => false,
        Err(_) => true,
    }
}

/// `ty` with every rigid multiplicity variable made a flexible one.
fn tf_flex_mults(ty: &Ty) -> Ty {
    match ty {
        Ty::Arrow(a, b, m) => {
            let m = match m {
                Mult::Rigid(id) => Mult::Var(*id),
                other => *other,
            };
            Ty::arrow_m(tf_flex_mults(a), tf_flex_mults(b), m)
        }
        Ty::App(f, a) => Ty::App(Box::new(tf_flex_mults(f)), Box::new(tf_flex_mults(a))),
        Ty::List(e) => Ty::list(tf_flex_mults(e)),
        Ty::IO(e) => Ty::io(tf_flex_mults(e)),
        Ty::LuaIO(s, e) => Ty::lua_io(s.clone(), tf_flex_mults(e)),
        Ty::Tuple(es) => Ty::Tuple(es.iter().map(tf_flex_mults).collect()),
        Ty::Forall(v, inner) => Ty::Forall(v.clone(), Box::new(tf_flex_mults(inner))),
        _ => ty.clone(),
    }
}

/// The outcome of one reduction attempt on a saturated family application.
enum TfStep {
    /// Equation fired; the reduct.
    Reduced(Ty),
    /// Every equation is apart from the arguments: no instantiation of
    /// their variables can ever make one apply.
    NoEquation,
    /// The application does not reduce NOW: the equation at index `by`
    /// neither matches the arguments nor is apart from them. `matched` is
    /// the later equation the arguments do match, when there is one — it
    /// may not fire while `by` could still apply.
    Blocked { matched: Option<usize>, by: usize },
}

/// One reduction attempt of the family `name` on exactly its arity of
/// arguments.
///
/// GHC closed-family semantics: equations are tried top-to-bottom, and the
/// first whose pattern MATCHES fires only if the argument is *apart* from
/// every earlier equation it is not compatible with (`tf_compatible`) —
/// i.e. no substitution of the argument's variables could make such an
/// equation apply. A symbolic argument that merely fails to match an
/// earlier, more specific clause (`IsZero n` against `IsZero 'Z`) is NOT
/// apart from it, so the application stays STUCK instead of wrongly
/// committing to the catch-all. For ground arguments matching and
/// unifiability coincide, so ground reductions are unchanged.
fn tf_step(name: &str, args: &[&Ty], fams: &TyFamilies) -> TfStep {
    let Some(equations) = fams.get(name) else { return TfStep::NoEquation };
    let not_apart = |pats: &[Ty]| {
        let mut ubinds: HashMap<String, Ty> = HashMap::new();
        pats.len() == args.len()
            && pats.iter().zip(args).all(|(p, a)| {
                tf_maybe_unifiable(&tf_rename_pat_vars(p), a, &mut ubinds, fams)
            })
    };
    for (i, (pats, result)) in equations.iter().enumerate() {
        if pats.len() != args.len() {
            continue;
        }
        let mut binds: HashMap<String, Ty> = HashMap::new();
        if pats.iter().zip(args).all(|(p, a)| tf_match(p, a, &mut binds)) {
            for (j, (ppats, _)) in equations[..i].iter().enumerate() {
                if !fams.compatible(name, i, j) && not_apart(ppats) {
                    return TfStep::Blocked { matched: Some(i), by: j };
                }
            }
            return TfStep::Reduced(tf_subst(result, &binds));
        }
    }
    match equations.iter().position(|(pats, _)| not_apart(pats)) {
        Some(by) => TfStep::Blocked { matched: None, by },
        None => TfStep::NoEquation,
    }
}

/// `ty` as a family applied to its arity of arguments, and the arguments
/// beyond it: `(family, its arguments, the rest)`. `None` when `ty` is not
/// headed by a family or has fewer arguments than the family takes (an
/// unsaturated application is rejected where it is written).
fn tf_saturated<'a>(ty: &'a Ty, fams: &TyFamilies) -> Option<(&'a str, Vec<&'a Ty>, Vec<&'a Ty>)> {
    let (head, mut args) = peel_app(ty);
    let Ty::Con(name) = head else { return None };
    if !fams.contains(name) {
        return None;
    }
    let arity = fams.arity_of(name);
    if args.len() < arity {
        return None;
    }
    let extra = args.split_off(arity);
    Some((name.as_str(), args, extra))
}

/// Try to reduce ONE outermost step of a family application. Returns the
/// reduced type, or `None` when `ty` is not a (saturated) family application
/// or is stuck (`tf_step`). A family that reduces to a type constructor
/// may be applied to more arguments than it takes (`Head (Maybe Int) Bool`
/// with `Head (f a) = f`): the reduct is applied to the rest.
fn tf_reduce_head(ty: &Ty, fams: &TyFamilies) -> Option<Ty> {
    let (name, args, extra) = tf_saturated(ty, fams)?;
    match tf_step(name, &args, fams) {
        TfStep::Reduced(reduct) => {
            Some(extra.into_iter().fold(reduct, |f, a| Ty::app(f, a.clone())))
        }
        TfStep::NoEquation | TfStep::Blocked { .. } => None,
    }
}

/// Why the first unreduced family application in `ty` does not reduce, as
/// a sentence for a diagnostic note; `None` when `ty` holds no family
/// application. `ty` is taken in normal form (what `reduce_type_families`
/// returns). The innermost application is explained: an outer one waits on
/// it.
pub fn family_stuck_note(ty: &Ty, fams: &TyFamilies) -> Option<String> {
    let app = tf_innermost_app(ty, fams)?;
    let (name, args, _extra) = tf_saturated(app, fams)?;
    // The family applied to its own arguments, without the rest.
    let core = tf_core_app(name, &args);
    let equations = fams.get(name)?;
    let lhs = |i: usize| {
        let eq = &equations[i];
        eq.0.iter().fold(Ty::Con(name.to_string()), |f, p| Ty::App(Box::new(f), Box::new(tf_show_pattern(p))))
    };
    // What the application waits on: its type variables (a rigid signature
    // variable is a skolem while its body is checked).
    let mut unknown: Vec<String> = Vec::new();
    for v in core.free_vars() {
        let shown = tf_show_var(&v.name);
        if !unknown.contains(&shown) {
            unknown.push(shown);
        }
    }
    let mut skolems: Vec<(String, u32)> = Vec::new();
    core.collect_skolems(&mut skolems);
    for (n, _) in skolems {
        if !unknown.contains(&n) {
            unknown.push(n);
        }
    }
    let waits_on = match unknown.len() {
        0 => None,
        1 => Some(format!("the type variable '{}'", unknown[0])),
        _ => Some(format!(
            "the type variables {}",
            unknown.iter().map(|n| format!("'{}'", n)).collect::<Vec<_>>().join(", ")
        )),
    };
    Some(match tf_step(name, &args, fams) {
        TfStep::Reduced(_) => return None,
        TfStep::NoEquation => {
            if equations.is_empty() {
                format!(
                    "the type family application '{}' can never reduce: the type family '{}' has no equations",
                    core, name
                )
            } else {
                format!(
                    "the type family application '{}' can never reduce: no equation of the closed type family '{}' matches it (its equations are for {}), and nothing else can ever give it a meaning",
                    core,
                    name,
                    {
                        // A family can have an equation per type of the
                        // program (`Rep`, one per derived `Generic`): name
                        // a few.
                        const SHOWN: usize = 4;
                        let mut listed: Vec<String> = (0..equations.len().min(SHOWN))
                            .map(|i| format!("'{}'", lhs(i)))
                            .collect();
                        if equations.len() > SHOWN {
                            listed.push(format!("{} more", equations.len() - SHOWN));
                        }
                        listed.join(", ")
                    }
                )
            }
        }
        TfStep::Blocked { matched, by } => match (waits_on, matched) {
            (Some(w), Some(i)) => format!(
                "the type family application '{}' does not reduce: it matches the equation for '{}', but a closed type family takes the FIRST equation that applies, and the earlier equation for '{}' would apply instead for some choice of {} — so which type this is stays undecided",
                core, lhs(i), lhs(by), w
            ),
            (Some(w), None) => format!(
                "the type family application '{}' does not reduce: which equation of '{}' applies (the one for '{}' could) depends on {}, which is not known here",
                core, name, lhs(by), w
            ),
            // No type variable is unknown, and still an equation neither
            // matches nor is ruled out: an arrow whose multiplicity
            // inference has not decided.
            (None, _) => format!(
                "the type family application '{}' does not reduce: whether the equation for '{}' applies depends on the multiplicity of a function type in it, which is not known here",
                core, lhs(by)
            ),
        },
    })
}

/// The first innermost family application in `ty`: one none of whose
/// arguments holds another.
fn tf_innermost_app<'a>(ty: &'a Ty, fams: &TyFamilies) -> Option<&'a Ty> {
    let inner = match ty {
        Ty::App(f, a) => tf_innermost_app(a, fams).or_else(|| tf_innermost_app(f, fams)),
        Ty::Arrow(a, b, _) => tf_innermost_app(a, fams).or_else(|| tf_innermost_app(b, fams)),
        Ty::List(e) | Ty::IO(e) | Ty::LuaIO(_, e) | Ty::Forall(_, e) => tf_innermost_app(e, fams),
        Ty::Tuple(es) => es.iter().find_map(|e| tf_innermost_app(e, fams)),
        Ty::Con(_) | Ty::Var(_) | Ty::Unit | Ty::Skolem(..) | Ty::Promoted(_) => None,
    };
    inner.or_else(|| tf_saturated(ty, fams).map(|_| ty))
}

/// The family `name` applied to exactly `args`.
fn tf_core_app(name: &str, args: &[&Ty]) -> Ty {
    args.iter().fold(Ty::Con(name.to_string()), |f, a| Ty::App(Box::new(f), Box::new((*a).clone())))
}

/// The first unreduced family application in `ty` (in normal form), as
/// the family applied to its own arguments. `None` when there is none.
pub fn stuck_family_application(ty: &Ty, fams: &TyFamilies) -> Option<Ty> {
    let app = tf_innermost_app(ty, fams)?;
    let (name, args, _extra) = tf_saturated(app, fams)?;
    Some(tf_core_app(name, &args))
}

/// A wildcard of a family pattern is a variable with a parser-made name
/// (`ast::MINT` in it); show it as the `_` the source wrote.
fn tf_show_var(name: &str) -> String {
    if name.contains(crate::ast::MINT) { "_".to_string() } else { name.to_string() }
}

/// An equation pattern for display: wildcards as `_`.
fn tf_show_pattern(ty: &Ty) -> Ty {
    match ty {
        Ty::Var(v) => Ty::Var(TyVar { name: tf_show_var(&v.name), id: v.id }),
        Ty::App(f, a) => Ty::App(Box::new(tf_show_pattern(f)), Box::new(tf_show_pattern(a))),
        Ty::Arrow(a, b, m) => Ty::arrow_m(tf_show_pattern(a), tf_show_pattern(b), *m),
        Ty::List(e) => Ty::list(tf_show_pattern(e)),
        Ty::IO(e) => Ty::io(tf_show_pattern(e)),
        Ty::LuaIO(s, e) => Ty::lua_io(s.clone(), tf_show_pattern(e)),
        Ty::Tuple(es) => Ty::Tuple(es.iter().map(tf_show_pattern).collect()),
        Ty::Forall(v, inner) => Ty::Forall(v.clone(), Box::new(tf_show_pattern(inner))),
        _ => ty.clone(),
    }
}

/// Normalize the SUB-TERMS of `ty` (recursively) without touching `ty`'s own
/// head — so an inner family application is reduced before an outer one tries
/// to match on it (`Plus (Plus 'Z 'Z) m` needs the inner reduced first). The
/// recursion depth here is bounded by the type's structural nesting, never by
/// the number of reduction steps.
fn tf_normalize_children(ty: &Ty, fams: &TyFamilies, fuel: &mut u32) -> Result<Ty, DiagnosticKind> {
    Ok(match ty {
        Ty::App(f, a) =>
            Ty::app(tf_normalize(f, fams, fuel)?, tf_normalize(a, fams, fuel)?),
        Ty::Arrow(a, b, m) =>
            Ty::arrow_m(tf_normalize(a, fams, fuel)?, tf_normalize(b, fams, fuel)?, *m),
        Ty::List(e) => Ty::list(tf_normalize(e, fams, fuel)?),
        Ty::IO(e) => Ty::io(tf_normalize(e, fams, fuel)?),
        Ty::LuaIO(s, e) => Ty::lua_io(s.clone(), tf_normalize(e, fams, fuel)?),
        Ty::Tuple(es) => Ty::Tuple(
            es.iter().map(|e| tf_normalize(e, fams, fuel)).collect::<Result<_, _>>()?,
        ),
        Ty::Forall(v, inner) =>
            Ty::Forall(v.clone(), Box::new(tf_normalize(inner, fams, fuel)?)),
        other => other.clone(),
    })
}

/// Reduce every closed-type-family application in `ty` to normal form: first
/// its sub-terms, then its head repeatedly, until nothing reduces (a fixpoint)
/// or `fuel` is exhausted (divergence). A family application that gets stuck on
/// a type variable is left in place — a normal, deferred outcome, not an error.
///
/// The head-reduction fixpoint is an ITERATIVE loop, not recursion: a
/// non-terminating family (`Loop x = Loop x`) must burn fuel and report a
/// divergence, never grow the call stack until it overflows.
fn tf_normalize(ty: &Ty, fams: &TyFamilies, fuel: &mut u32) -> Result<Ty, DiagnosticKind> {
    let mut cur = tf_normalize_children(ty, fams, fuel)?;
    loop {
        match tf_reduce_head(&cur, fams) {
            None => return Ok(cur),
            Some(reduced) => {
                // Charge fuel by the SIZE of the reduced type, not a flat 1 per
                // step. A GROWING family (`Grow x = Grow (Maybe x)`) enlarges
                // its argument every step, so a flat per-step budget lets it
                // build an enormous type before the step limit — O(fuel^2) work,
                // effectively a hang. Charging by size bounds total work and
                // reports the divergence quickly, the same as a same-size loop.
                let cost = ty_size_up_to(&reduced, *fuel);
                if cost >= *fuel {
                    let (head, _) = peel_app(&cur);
                    let name = match head { Ty::Con(n) => n.clone(), _ => "?".to_string() };
                    return Err(DiagnosticKind::TypeFamilyDivergence(name));
                }
                *fuel -= cost;
                // The reduced result may expose new inner family apps.
                cur = tf_normalize_children(&reduced, fams, fuel)?;
            }
        }
    }
}

/// Count the nodes in `ty`, stopping as soon as the count reaches `cap`
/// (returns `cap` then). Used to charge type-family reduction fuel by the size
/// of each reduced type without ever walking a runaway (growing) type in full.
fn ty_size_up_to(ty: &Ty, cap: u32) -> u32 {
    fn go(ty: &Ty, cap: u32, acc: &mut u32) {
        if *acc >= cap { return; }
        *acc += 1;
        match ty {
            Ty::Arrow(a, b, _) | Ty::App(a, b) => { go(a, cap, acc); go(b, cap, acc); }
            Ty::List(a) | Ty::IO(a) | Ty::LuaIO(_, a) | Ty::Forall(_, a) => go(a, cap, acc),
            Ty::Tuple(es) => for e in es { go(e, cap, acc); if *acc >= cap { break; } },
            _ => {}
        }
    }
    let mut acc = 0;
    go(ty, cap, &mut acc);
    acc
}

/// Reduce every closed-type-family application in `ty` to normal form using
/// `fams`. Public entry point for the typechecker's eager (concrete)
/// reduction, which shares this ITERATIVE, fuel-bounded normalizer with the
/// unifier so a divergent family reports an error instead of overflowing the
/// stack. Returns the normal form, or a `TypeFamilyDivergence` error.
pub fn reduce_type_families(ty: &Ty, fams: &TyFamilies) -> Result<Ty, DiagnosticKind> {
    if fams.is_empty() {
        return Ok(ty.clone());
    }
    let mut fuel = TF_FUEL;
    tf_normalize(ty, fams, &mut fuel)
}

/// Does `ty` name a type family anywhere? (A type that does not is its own
/// normal form.)
pub fn mentions_type_family(ty: &Ty, fams: &TyFamilies) -> bool {
    match ty {
        Ty::Con(name) => fams.contains(name),
        Ty::Var(_) | Ty::Unit | Ty::Skolem(..) | Ty::Promoted(_) => false,
        Ty::App(a, b) | Ty::Arrow(a, b, _) => mentions_type_family(a, fams) || mentions_type_family(b, fams),
        Ty::List(e) | Ty::IO(e) | Ty::LuaIO(_, e) | Ty::Forall(_, e) => mentions_type_family(e, fams),
        Ty::Tuple(es) => es.iter().any(|e| mentions_type_family(e, fams)),
    }
}

/// Unification with no type families in scope — the fast path used by
/// `Subst::merge` and preserved for callers that never see family types.
pub fn unify(t1: &Ty, t2: &Ty) -> Result<Subst, DiagnosticKind> {
    unify_tf(t1, t2, &TyFamilies::new())
}

/// A map from skolem id to the type that stands in for the skolem: the
/// shape `Ty::demote_skolems` applies. It serves two purposes that never
/// mix: DEMOTION (a signature skolem back to its flexible variable once the
/// body has been checked) and GADT REFINEMENT (a rigid index to the concrete
/// type a constructor pattern proves it equal to, for one match branch —
/// the local type equality Haskell's GADT matching introduces).
pub type SkolemMap = HashMap<u32, Ty>;

/// Unification that may REFINE a skolem: the pattern-matching unifier for
/// a GADT constructor. Matching `I :: Int -> E Int` against a scrutinee of
/// type `E a` with `a` rigid is not a mismatch — inside that branch `a` IS
/// `Int` (GHC's local type equality `a ~ Int`). The result is the ordinary
/// substitution over flexible variables plus the branch's GIVENS: each
/// skolem the match equates with another type, as a `SkolemMap` the caller
/// applies to the branch's view of the environment and expected type and
/// then forgets (the equality holds in that branch only; nothing outside
/// it ever learns `a ~ Int`, which is what keeps the refinement local).
///
/// Only an INDEX is refinable — a skolem inside the arguments of the type
/// constructor being matched. The head of the scrutinee type must be that
/// type constructor itself: the equality a constructor pattern proves is
/// between its result type's index and the scrutinee's (`G Int ~ G a`
/// gives `a ~ Int`), and a scrutinee whose whole type is a rigid variable
/// (`f :: a -> Int; f (Just _) = 1`, or the same `case` over `a`) matches
/// no constructor at all — GHC: "Couldn't match expected type 'a' with
/// actual type 'Maybe a0'; 'a' is a rigid type variable". Such a head is
/// handed to the plain unifier, which reports exactly that rigidity.
///
/// Mechanically, every skolem of either side becomes a bindable variable
/// carrying the skolem's own (unique) id for the duration of one ordinary
/// unification, and the resulting bindings are sorted afterwards: a binding
/// OF such a variable is a given (with the variables mapped back to their
/// skolems in its image), a binding of a flexible variable is an ordinary
/// binding. A skolem variable that was equated with a bare flexible
/// variable is turned around (`flex := skolem`): the flexible variable is
/// the one that adopts the rigid type, no refinement is needed.
pub fn unify_refining(
    t1: &Ty, t2: &Ty, fams: &TyFamilies, deferred: &mut Vec<(Ty, Ty)>,
) -> Result<(Subst, SkolemMap), DiagnosticKind> {
    let mut sks: Vec<(String, u32)> = Vec::new();
    t1.collect_skolems(&mut sks);
    t2.collect_skolems(&mut sks);
    if sks.is_empty() || head_is_skolem(t1) || head_is_skolem(t2) {
        return Ok((unify_deferring(t1, t2, fams, deferred)?, SkolemMap::new()));
    }
    let as_var = |name: &str, id: u32| TyVar { name: format!("__sk_{}", name), id };
    let mut promote: SkolemMap = HashMap::new();
    let mut back: HashMap<TyVar, Ty> = HashMap::new();
    for (name, id) in &sks {
        promote.insert(*id, Ty::Var(as_var(name, *id)));
        back.insert(as_var(name, *id), Ty::Skolem(name.clone(), *id));
    }
    let back = Subst::from_map(back);
    let mut raw_deferred: Vec<(Ty, Ty)> = Vec::new();
    let raw = unify_deferring(&t1.demote_skolems(&promote), &t2.demote_skolems(&promote), fams, &mut raw_deferred)
        .map_err(|e| match e {
            // Report the failure over the ORIGINAL types: the promoted
            // variables are an internal device and must not be shown.
            DiagnosticKind::Mismatch(a, b) => DiagnosticKind::Mismatch(a.apply_subst(&back), b.apply_subst(&back)),
            DiagnosticKind::RigidMismatch(a, b) => DiagnosticKind::RigidMismatch(a.apply_subst(&back), b.apply_subst(&back)),
            DiagnosticKind::PolytypeMismatch { poly, other } =>
                DiagnosticKind::PolytypeMismatch { poly: poly.apply_subst(&back), other: other.apply_subst(&back) },
            DiagnosticKind::OccursCheck(v, t) => {
                let v = match back.map.get(&v) {
                    Some(Ty::Skolem(n, i)) => TyVar { name: n.clone(), id: *i },
                    _ => v,
                };
                DiagnosticKind::OccursCheck(v, t.apply_subst(&back))
            }
            other => other,
        })?;
    let mut map: HashMap<TyVar, Ty> = HashMap::new();
    let mut givens = SkolemMap::new();
    for (v, img) in &raw.map {
        let img = img.apply_subst(&back);
        if let Some(sk) = back.map.get(v) {
            match img {
                Ty::Var(flex) if !back.map.contains_key(&flex) => {
                    map.insert(flex, sk.clone());
                }
                img => {
                    givens.insert(v.id, img);
                }
            }
        } else {
            map.insert(v.clone(), img);
        }
    }
    let subst = Subst::from_parts(map, raw.mults.clone());
    // A given's image is resolved through the flexible bindings, so the
    // caller may apply the two in either order.
    for img in givens.values_mut() {
        *img = img.apply_subst(&subst);
    }
    // An equality the match left undecided is one between the ORIGINAL
    // types: the promoted variables go back to their skolems, and the
    // match's own givens hold for it (`G a (F a)` against `G Int Bool`
    // leaves `F a ~ Bool` beside `a ~ Int`, which is `F Int ~ Bool`).
    for (l, r) in raw_deferred {
        let read = |t: Ty| t.apply_subst(&raw).apply_subst(&back).demote_skolems(&givens);
        deferred.push((read(l), read(r)));
    }
    Ok((subst, givens))
}

/// Is the outermost head of `t` — the type constructor position of an
/// application spine — a rigid skolem? (`a`, `f Int` for a rigid `f`.)
fn head_is_skolem(t: &Ty) -> bool {
    let mut head = t;
    while let Ty::App(f, _) = head {
        head = f;
    }
    matches!(head, Ty::Skolem(..))
}

/// Unification that reduces closed-type-family applications to normal form on
/// both sides before matching, so length arithmetic like `Plus 'Z m ~ m` and
/// `Plus ('S n) m ~ 'S (Plus n m)` succeeds. When `fams` is empty this is the
/// plain syntactic unifier (no normalization overhead).
///
/// An equality this unifier cannot decide — one side is a family
/// application that does not reduce (yet) and the other is a different
/// type — is a MISMATCH here: this is the unifier for a caller that has
/// nowhere to keep an undecided equality (`Subst::merge`, a probe). The
/// checker's own unification is `unify_deferring`.
pub fn unify_tf(t1: &Ty, t2: &Ty, fams: &TyFamilies) -> Result<Subst, DiagnosticKind> {
    unify_go(t1, t2, fams, &mut Deferred::off())
}

/// `unify_tf` for the type checker: an equality that cannot be decided
/// where it is met is not refused but handed back in `deferred`, as the
/// pair of (normal-form) types that must turn out equal, and unification
/// goes on as if it held. GHC's rule for a wanted equality over a type
/// family application: `F a ~ Bool` is neither true nor false while `a` is
/// unknown, so it waits — the caller (`Checker::unify`) keeps it beside
/// the wanted class constraints and looks at it again whenever a variable
/// it mentions is solved.
///
/// What is deferred:
///   * a family application that does not reduce against any type that is
///     not syntactically the same application (a family is not injective:
///     `F a ~ F b` says nothing about `a` and `b`, so it waits like every
///     other such equality and binds nothing);
///   * a variable against a type that mentions it only inside family
///     applications (`a ~ F a`, `a ~ [F a]` are no occurs-check failures:
///     the application may reduce to a type without `a`).
///
/// A pair is recorded as it stood when it was met; the caller applies the
/// returned substitution to it.
pub fn unify_deferring(
    t1: &Ty, t2: &Ty, fams: &TyFamilies, deferred: &mut Vec<(Ty, Ty)>,
) -> Result<Subst, DiagnosticKind> {
    if fams.is_empty() {
        return unify_inner(t1, t2, fams, &mut Deferred::off());
    }
    let mut sink = Deferred { on: true, eqs: std::mem::take(deferred) };
    let r = unify_go(t1, t2, fams, &mut sink);
    *deferred = sink.eqs;
    r
}

/// Where a unification keeps the equalities it cannot decide
/// (`unify_deferring`), or `off` for one that refuses them (`unify_tf`).
struct Deferred {
    on: bool,
    eqs: Vec<(Ty, Ty)>,
}

impl Deferred {
    fn off() -> Deferred {
        Deferred { on: false, eqs: Vec::new() }
    }
}

/// One unification step: both sides to family normal form, then the
/// structural core.
fn unify_go(t1: &Ty, t2: &Ty, fams: &TyFamilies, defer: &mut Deferred) -> Result<Subst, DiagnosticKind> {
    if fams.is_empty() {
        return unify_inner(t1, t2, fams, defer);
    }
    let mut fuel = TF_FUEL;
    let n1 = tf_normalize(t1, fams, &mut fuel)?;
    let n2 = tf_normalize(t2, fams, &mut fuel)?;
    unify_inner(&n1, &n2, fams, defer)
}

/// Does `v` occur in `ty` outside every family application? Such an
/// occurrence is rigid — no reduction can remove it — so `v ~ ty` has no
/// solution (the occurs check); an occurrence inside an application may
/// reduce away.
fn occurs_outside_families(ty: &Ty, v: &TyVar, fams: &TyFamilies) -> bool {
    if let Some((_, _, extra)) = tf_saturated(ty, fams) {
        // The arguments beyond the family's arity are outside it.
        return extra.iter().any(|t| occurs_outside_families(t, v, fams));
    }
    match ty {
        Ty::Var(w) => w == v,
        Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) => false,
        Ty::App(a, b) | Ty::Arrow(a, b, _) => {
            occurs_outside_families(a, v, fams) || occurs_outside_families(b, v, fams)
        }
        Ty::List(e) | Ty::IO(e) => occurs_outside_families(e, v, fams),
        Ty::LuaIO(s, e) => s == v || occurs_outside_families(e, v, fams),
        Ty::Forall(bound, inner) => bound != v && occurs_outside_families(inner, v, fams),
        Ty::Tuple(es) => es.iter().any(|e| occurs_outside_families(e, v, fams)),
    }
}

/// Unify two arrow multiplicities. Equal constants unify; a flexible
/// multiplicity variable binds to the other side (or trivially to itself);
/// `One` vs `Many` is a genuine mismatch (`None` — the caller builds the
/// diagnostic, which needs the full arrow types for a readable message).
/// A RIGID variable (a signature's `%m`) unifies only with itself: inside
/// the definition that declared it, `m` stands for whichever multiplicity a
/// caller will pick, so the body may not pin it to `One`, `Many`, or a
/// different rigid variable — the same reason a rigid type variable rejects
/// concrete types. (A flexible variable binding TO a rigid one is fine; that
/// is how an inference-invented arrow adopts the signature's `%m`.)
fn unify_mult(m1: Mult, m2: Mult) -> Option<Subst> {
    match (m1, m2) {
        (Mult::One, Mult::One) | (Mult::Many, Mult::Many) => Some(Subst::empty()),
        (Mult::Var(v), Mult::Var(w)) if v == w => Some(Subst::empty()),
        (Mult::Rigid(v), Mult::Rigid(w)) if v == w => Some(Subst::empty()),
        (Mult::Var(v), m) | (m, Mult::Var(v)) => Some(Subst::mult_singleton(v, m)),
        _ => None,
    }
}

/// The structural core of unification. `t1`/`t2` are already in
/// family-normal-form when `fams` is non-empty; recursive calls go back
/// through `unify_go` so a substitution that exposes a new reduction is
/// re-normalized. `defer` takes the equalities that cannot be decided
/// (`unify_deferring`).
fn unify_inner(t1: &Ty, t2: &Ty, fams: &TyFamilies, defer: &mut Deferred) -> Result<Subst, DiagnosticKind> {
    match (t1, t2) {
        (Ty::Con(a), Ty::Con(b)) if a == b => Ok(Subst::empty()),
        (Ty::Promoted(a), Ty::Promoted(b)) if a == b => Ok(Subst::empty()),
        (Ty::Unit, Ty::Unit) => Ok(Subst::empty()),

        // Two FRESH flexible variables (user-written variables carry
        // `id: u32::MAX` and keep the old left-binds-first behavior below):
        // either binding direction is a most general unifier, so bind the
        // YOUNGER (higher id) to the older. Direction matters for compile
        // time, not meaning: inference threads one variable through a long
        // chain of statements (e.g. the shared `Num` variable of a do-block
        // full of numeric `let`s), and binding old := new moves that chain's
        // representative every statement — re-pointing every accumulated
        // substitution image that mentions it, which is quadratic in program
        // length. Binding new := old keeps the representative stable, so
        // each statement touches only its own bindings.
        (Ty::Var(v), Ty::Var(w))
            if v != w && v.id != u32::MAX && w.id != u32::MAX =>
        {
            if v.id > w.id {
                Ok(Subst::singleton(v.clone(), Ty::Var(w.clone())))
            } else {
                Ok(Subst::singleton(w.clone(), Ty::Var(v.clone())))
            }
        }

        // A quantified type unifies only with a quantified type of the same
        // shape: same number of binders (nested `Forall`s recurse here one
        // binder at a time; a binder-count mismatch ends in the arm below),
        // bodies equal up to renaming of the bound variables, and the
        // bound variable captured by nothing. Both binders are renamed to
        // ONE fresh rigid constant and the bodies unified under it; a
        // binding whose image mentions the constant would carry the bound
        // variable out of its quantifier (`forall a. a -> b0` against
        // `forall a. a -> a` must not bind `b0 := a`), so it is rejected.
        // The constant itself never leaves this arm: on success no image
        // mentions it, on failure the error names the two quantified types.
        // This is the ONLY way a `Forall` unifies. Checking an argument
        // against a higher-rank parameter is not unification — the App
        // rule in infer.rs skolemizes the parameter's quantifier and checks
        // the argument against the rigid body — so a `Forall` reaching this
        // function means two signatures spell the same polymorphic demand
        // (`h :: (forall a. a -> a) -> Int; h = applyBoth`), never that a
        // polymorphic argument is being supplied.
        (Ty::Forall(v1, b1), Ty::Forall(v2, b2)) => {
            let constant = fresh_forall_constant(&v1.name);
            let deferred_before = defer.eqs.len();
            let s = unify_go(
                &b1.apply_subst(&Subst::singleton(v1.clone(), constant.clone())),
                &b2.apply_subst(&Subst::singleton(v2.clone(), constant.clone())),
                fams, defer,
            ).map_err(|_| DiagnosticKind::Mismatch(t1.clone(), t2.clone()))?;
            let Ty::Skolem(cname, cid) = &constant else { unreachable!() };
            if s.map.values().any(|img| img.contains_skolem(cname, *cid)) {
                return Err(DiagnosticKind::Mismatch(t1.clone(), t2.clone()));
            }
            // Nor may the constant leave in an equality that waits: it
            // would be judged where the bound variable is not in scope.
            if defer.eqs[deferred_before..].iter().any(|(l, r)| {
                l.contains_skolem(cname, *cid) || r.contains_skolem(cname, *cid)
            }) {
                return Err(DiagnosticKind::Mismatch(t1.clone(), t2.clone()));
            }
            Ok(s)
        }

        // A quantified type against anything else — a monotype, a rigid
        // skolem, or a flexible unification variable — is an error, and the
        // flexible-variable case is the important one: binding `a0 := forall
        // a. a -> a` is impredicative instantiation, which GHC (without
        // ImpredicativeTypes) refuses too. Allowing it is how a rank-2
        // function passed through `map`, `.`, `flip`, a list or a
        // lambda-bound variable used to reach its parameter with the
        // quantifier instantiated at one type: `map applyBoth [not]`
        // typechecked, and `f True` inside `applyBoth` then crashed on
        // `f 1`. The error says which route is legal (direct application or
        // `$`, both of which go through the App rule's skolemization).
        (Ty::Forall(..), other) | (other, Ty::Forall(..)) => {
            let poly = if matches!(t1, Ty::Forall(..)) { t1 } else { t2 };
            Err(DiagnosticKind::PolytypeMismatch { poly: poly.clone(), other: other.clone() })
        }

        (Ty::Var(v), t) | (t, Ty::Var(v)) => {
            if t == &Ty::Var(v.clone()) {
                Ok(Subst::empty())
            } else if t.occurs(v) {
                // `a ~ F a`: the variable occurs only where a reduction
                // may remove it, so this is an equality that waits, not an
                // infinite type (GHC does not report an occurs check under
                // a type family either).
                if defer.on && !occurs_outside_families(t, v, fams) {
                    defer.eqs.push((Ty::Var(v.clone()), t.clone()));
                    return Ok(Subst::empty());
                }
                Err(DiagnosticKind::OccursCheck(v.clone(), t.clone()))
            } else {
                Ok(Subst::singleton(v.clone(), t.clone()))
            }
        }

        // Stuck (irreducible) type-family applications. After normalization
        // these did not reduce — a scrutinee is a type variable no equation
        // matches yet. Such an application is equal to itself
        // (`Plus n m ~ Plus n m`, which is exactly what a length-tracking
        // recursion produces, and `Rep a ~ Rep a` inside a function
        // generic in `a`), and whether it is equal to anything else is not
        // known here: `F a ~ Bool` holds or fails once `a` is known. A
        // family is NOT assumed injective, so two applications of one
        // family are not unified argument by argument either — `F a ~ F b`
        // does not say `a ~ b` (with `F Int = F Bool` both would be wrong
        // to conclude), it waits like any other. The equality is handed
        // to the caller to keep (`unify_deferring`); a unifier with
        // nowhere to keep it refuses it. A stuck application versus a
        // type variable was already handled by the `Var` arm above (which
        // binds the variable to it, with the occurs check).
        (a, b) if is_stuck_family_app(a, fams) || is_stuck_family_app(b, fams) => {
            if a == b {
                return Ok(Subst::empty());
            }
            if defer.on {
                defer.eqs.push((a.clone(), b.clone()));
                return Ok(Subst::empty());
            }
            Err(DiagnosticKind::Mismatch(a.clone(), b.clone()))
        }

        (Ty::Arrow(a1, b1, m1), Ty::Arrow(a2, b2, m2)) => {
            // Multiplicities unify invariantly, exactly like GHC's linear
            // arrows: `%1` and a plain `->` are different arrows, and a
            // variable adopts whichever side is concrete. Rejecting
            // Many-into-One is what keeps the linear promise sound — an
            // unrestricted function flowing into a `%1`-typed position could
            // duplicate (or drop) the argument the `%1` type claims is
            // consumed exactly once.
            let s0 = unify_mult(*m1, *m2)
                .ok_or_else(|| DiagnosticKind::MultiplicityMismatch(t1.clone(), t2.clone()))?;
            let s1 = unify_go(&a1.apply_subst(&s0), &a2.apply_subst(&s0), fams, defer)?;
            let s01 = s0.compose(&s1);
            let s2 = unify_go(&b1.apply_subst(&s01), &b2.apply_subst(&s01), fams, defer)?;
            Ok(s01.compose(&s2))
        }

        (Ty::App(a1, b1), Ty::App(a2, b2)) => {
            let s1 = unify_go(a1, a2, fams, defer)?;
            let s2 = unify_go(&b1.apply_subst(&s1), &b2.apply_subst(&s1), fams, defer)?;
            Ok(s1.compose(&s2))
        }

        (Ty::List(a), Ty::List(b)) => unify_go(a, b, fams, defer),
        (Ty::IO(a), Ty::IO(b)) => unify_go(a, b, fams, defer),
        (Ty::LuaIO(s1, a), Ty::LuaIO(s2, b)) => {
            let s = unify_go(&Ty::Var(s1.clone()), &Ty::Var(s2.clone()), fams, defer)?;
            let s2 = unify_go(&a.apply_subst(&s), &b.apply_subst(&s), fams, defer)?;
            Ok(s.compose(&s2))
        }

        (Ty::Tuple(a), Ty::Tuple(b)) if a.len() == b.len() => {
            let mut s = Subst::empty();
            for (ea, eb) in a.iter().zip(b.iter()) {
                let si = unify_go(&ea.apply_subst(&s), &eb.apply_subst(&s), fams, defer)?;
                s = s.compose(&si);
            }
            Ok(s)
        }

        // A tuple is its constructor applied to its components, the last
        // one the argument of the application (`as_type_app`): `f a` meets
        // `(x, y)` with `f := (,) x` and `a := y`, as in GHC. That is the
        // type at which the classes over a container's element see a
        // pair (`fmap`, `sum`, `traverse` at `((,) x)`).
        (Ty::App(f, a), Ty::Tuple(es)) | (Ty::Tuple(es), Ty::App(f, a)) if es.len() >= 2 => {
            let (partial, last) = as_type_app(&Ty::Tuple(es.clone()))
                .expect("a tuple of two or more components is an application");
            let s1 = unify_go(f, &partial, fams, defer)?;
            let s2 = unify_go(&a.apply_subst(&s1), &last.apply_subst(&s1), fams, defer)?;
            Ok(s1.compose(&s2))
        }

        // Allow App(f, a) to unify with List(b) by treating [] as App(Con("[]"), ...)
        (Ty::App(f, a), Ty::List(b)) | (Ty::List(b), Ty::App(f, a)) => {
            let s1 = unify_go(f, &Ty::Con("[]".into()), fams, defer)?;
            let s2 = unify_go(&a.apply_subst(&s1), &b.apply_subst(&s1), fams, defer)?;
            Ok(s1.compose(&s2))
        }

        // Allow App(m, a) to unify with IO(b) by treating IO as App(Con("IO"), ...)
        (Ty::App(f, a), Ty::IO(b)) | (Ty::IO(b), Ty::App(f, a)) => {
            let s1 = unify_go(f, &Ty::Con("IO".into()), fams, defer)?;
            let s2 = unify_go(&a.apply_subst(&s1), &b.apply_subst(&s1), fams, defer)?;
            Ok(s1.compose(&s2))
        }

        // Allow App(m, a) to unify with LuaIO(s, b) by treating LuaIO as App(App(Con("LuaIO"), s), ...)
        (Ty::App(f, a), Ty::LuaIO(s, b)) | (Ty::LuaIO(s, b), Ty::App(f, a)) => {
            let lua_io_s = Ty::App(Box::new(Ty::Con("LuaIO".into())), Box::new(Ty::Var(s.clone())));
            let s1 = unify_go(f, &lua_io_s, fams, defer)?;
            let s2 = unify_go(&a.apply_subst(&s1), &b.apply_subst(&s1), fams, defer)?;
            Ok(s1.compose(&s2))
        }

        // Skolem: rigid type constant, only unifies with itself
        (Ty::Skolem(a, i), Ty::Skolem(b, j)) if a == b && i == j => Ok(Subst::empty()),
        (Ty::Skolem(..), _t) | (_t, Ty::Skolem(..)) => {
            Err(DiagnosticKind::RigidMismatch(t1.clone(), t2.clone()))
        }

        _ => Err(DiagnosticKind::Mismatch(t1.clone(), t2.clone())),
    }
}

/// The rigid constant both binders of two quantified types are renamed to
/// while their bodies are unified (see the `Forall`/`Forall` arm of
/// `unify_inner`). Ids count down from the top of the range, far above
/// anything the checker's own counter (`Checker::next_var`, which also
/// numbers its skolems) reaches, so the constant can never coincide with a
/// signature, existential or higher-rank skolem of the program; `u32::MAX`
/// itself is left alone (it marks user-written type variables).
fn fresh_forall_constant(name: &str) -> Ty {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(u32::MAX - 1);
    Ty::Skolem(name.to_string(), NEXT.fetch_sub(1, Ordering::Relaxed))
}

/// One structured compiler diagnostic, shared by the parser, the typechecker
/// and the monomorphizer: what went wrong (`kind`), where in the source
/// (`span`), inside which definition (`context`), plus optional mata-ll
/// specific `note:` lines explaining a deviation from GHC.
#[derive(Debug)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub context: Option<String>,
    pub span: Option<crate::ast::Span>,
    /// The file the span refers to, when known. Rendered as `at file:line:col`
    /// instead of the bare `at line:col`. Only set where the compiler actually
    /// knows the file (the CLI passes the source path via
    /// `CompileOptions::source_name`); `None` keeps the historical rendering.
    pub file: Option<String>,
    /// Extra explanatory lines rendered as `note: …` after the location.
    /// (Type-error kinds additionally derive a builtin note via `hint()`.)
    pub notes: Vec<String>,
    /// True when the error was produced while checking the implicit Prelude's
    /// own declarations rather than the user's code (or their imports). Such
    /// an error can only be caused by the user's program interfering with the
    /// Prelude — the Prelude alone always compiles — so `lib.rs` replaces
    /// these with a diagnosis of the interference (e.g. a redefined Prelude
    /// name) instead of showing errors at source lines the user never wrote.
    pub baseline: bool,
    /// The source line the span points into, filled by the enrichment pass in
    /// lib.rs (`attach_excerpts`) just before a `CompileError::Type` is
    /// returned — construction sites never set it, so no error path has to
    /// carry source text around. Rendered as a gutter-plus-caret block under
    /// the `at …` line. `None` (no span, unknown file, or a span past the
    /// text) renders nothing, keeping the historical output.
    pub excerpt: Option<String>,
    /// How to spell the program's canonical declaration names in this
    /// diagnostic (see `DisplayNames`). Attached by lib.rs next to the
    /// excerpt; construction sites leave it `None`, which renders every
    /// name as it stands.
    pub names: Option<DisplayNames>,
}

/// How a diagnostic spells the names the compiler made: THE respelling of
/// every diagnostic (`DisplayNames::spell`, applied by `Diagnostic`'s
/// `Display` to the message, the context line and every note). A message
/// is built from the names the passes work with; four families of those
/// are no names of the program, and each is given the spelling its author
/// can find in the source:
///
///   * a canonical declaration name (`canonical`): import resolution names
///     every declaration of an imported module `Module.name`
///     (modules.rs), and its placeholders for a reference that denotes
///     nothing (`<scope error N>`, `ast::Resolution`) are in the same
///     table — shown as written (`insert`, not `Data.Map.insert`);
///   * a generated definition (`ast::minted`: the method of an instance
///     `area·Shapes.Sq`, a specialization, a dictionary form) — shown as
///     the source name it was generated from (`area`), from `generated`
///     where the checker registered the definition (an instance head is a
///     printed type and may contain spaces, which no reading of the name
///     alone can delimit) and from the name's stem otherwise;
///   * a type variable the compiler numbered (`VAR_MARK`) — named for the
///     reader by `VarNames`, one naming for the whole diagnostic;
///   * a reference the parser or import resolution wrote for a source
///     name: a respelled local binder (`ast::local_binder`), a wired-in
///     reference (`WiredIn::reference`), a field selection
///     (`ast::field_selection`) — shown as the name they stand for.
///
/// A binder the compiler invented for something the program has no name
/// for (`__pat_3`, `__pgj_1`, …) has no spelling to give back: a
/// diagnostic describes such a thing in words where it is built, and
/// `audit::generated_names` fails the test suite on one that does not.
#[derive(Clone, Default)]
pub struct DisplayNames {
    canonical: std::sync::Arc<HashMap<String, String>>,
    generated: std::sync::Arc<HashMap<String, String>>,
}

impl DisplayNames {
    pub fn new(canonical: HashMap<String, String>) -> Self {
        DisplayNames { canonical: std::sync::Arc::new(canonical), generated: Default::default() }
    }

    /// With the checker's table of generated definitions (`Checker::
    /// generated_names`: generated name -> the source name it stands for).
    pub fn with_generated(mut self, generated: HashMap<String, String>) -> Self {
        self.generated = std::sync::Arc::new(generated);
        self
    }

    /// `text` as a diagnostic shows it (see the type's comment). `vars`
    /// is the diagnostic's naming of numbered type variables.
    pub fn spell(&self, text: &str, vars: &VarNames) -> String {
        let text = vars.apply(text);
        let text = self.spell_generated(&text);
        let text = spell_written(&text);
        spell_names(&text, &self.canonical)
    }

    /// Generated definition names as the source names they stand for.
    fn spell_generated<'t>(&self, text: &'t str) -> std::borrow::Cow<'t, str> {
        use crate::ast::MINT;
        if !text.contains(MINT) {
            return std::borrow::Cow::Borrowed(text);
        }
        // Registered names first, longest first, so that a name is not
        // read as a shorter one it starts with.
        let mut text = text.to_string();
        let mut known: Vec<(&String, &String)> = self.generated.iter()
            .filter(|(name, _)| text.contains(name.as_str()))
            .collect();
        known.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(b.0)));
        for (name, shown) in known {
            text = text.replace(name.as_str(), shown);
        }
        // What is left is read by shape: the stem, then everything the
        // name was minted at — a run of name characters (a specialization
        // suffix, a canonical type name) and further separators.
        let is_rest = |c: char| c.is_alphanumeric() || "_'.[]".contains(c) || c == MINT || c == VAR_MARK;
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        let mut copied = 0;
        while i < chars.len() {
            if chars[i] != MINT {
                i += 1;
                continue;
            }
            // The stem is kept as it stands (a parser-made type wildcard
            // `_·3` is the `_` it was written as); what it was minted at
            // is dropped.
            out.extend(&chars[copied..i]);
            let mut end = i + 1;
            while end < chars.len() && is_rest(chars[end]) {
                end += 1;
            }
            // A sentence's own punctuation is not part of the name.
            while end > i + 1 && matches!(chars[end - 1], '.' | '\'') {
                end -= 1;
            }
            copied = end;
            i = end;
        }
        out.extend(&chars[copied..]);
        std::borrow::Cow::Owned(out)
    }
}

/// The table is program-wide and attached to every diagnostic; a `{:?}` of
/// a diagnostic (a failed `expect` on a compile result) names its size
/// instead of dumping it once per error.
impl fmt::Debug for DisplayNames {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DisplayNames({} names, {} generated)", self.canonical.len(), self.generated.len())
    }
}

/// The names one diagnostic gives the type variables the compiler numbered
/// (`VAR_MARK`), read off its whole text — message, context and notes —
/// in the order they appear, so a variable has one name wherever the
/// diagnostic mentions it. A copy of a signature variable keeps the name
/// the signature wrote (`a°7246` is `a`; it printed as `a7246`, Q129); a
/// second variable of that stem, and a variable inference made up (a stem
/// in the compiler's `_` namespace), take the next unused letter `a`, `b`,
/// …, `z`, `a1`, …. A name is used when a quoted part of the text — where
/// types and names stand — already shows it.
#[derive(Default)]
pub struct VarNames(HashMap<String, String>);

impl VarNames {
    pub fn of(texts: &[&str]) -> VarNames {
        let mut marked: Vec<(String, String)> = Vec::new();
        let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
        let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '\'' || c == crate::ast::MINT;
        for text in texts {
            if !text.contains(VAR_MARK) {
                continue;
            }
            let chars: Vec<char> = text.chars().collect();
            let mut quoted = false;
            let mut i = 0;
            while i < chars.len() {
                let c = chars[i];
                if c == '\'' {
                    let before_word = i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_');
                    let after_space = i + 1 >= chars.len() || chars[i + 1].is_whitespace();
                    if !quoted && !before_word && !after_space {
                        quoted = true;
                    } else if quoted && !chars.get(i + 1).is_some_and(|n| n.is_alphanumeric() || *n == '_') {
                        quoted = false;
                    }
                    i += 1;
                    continue;
                }
                if !(c.is_ascii_alphabetic() || c == '_') {
                    i += 1;
                    continue;
                }
                let mut j = i;
                while j < chars.len() && is_name(chars[j]) && !(chars[j] == '\'' && quoted
                    && !chars.get(j + 1).is_some_and(|n| is_name(*n) || *n == VAR_MARK)) {
                    j += 1;
                }
                if chars.get(j) == Some(&VAR_MARK) {
                    let mut k = j + 1;
                    while k < chars.len() && chars[k].is_ascii_digit() {
                        k += 1;
                    }
                    let token: String = chars[i..k].iter().collect();
                    let stem: String = chars[i..j].iter().collect();
                    if !marked.iter().any(|(t, _)| *t == token) {
                        marked.push((token, stem));
                    }
                    i = k;
                } else {
                    if quoted && c.is_ascii_lowercase() {
                        used.insert(chars[i..j].iter().collect());
                    }
                    i = j.max(i + 1);
                }
            }
        }
        let mut names = HashMap::new();
        let mut counter = 0usize;
        for (token, stem) in marked {
            let name = if !stem.is_empty() && !stem.starts_with('_') && !used.contains(&stem) {
                stem
            } else {
                loop {
                    let candidate = pretty_var_name(counter);
                    counter += 1;
                    if !used.contains(&candidate) { break candidate; }
                }
            };
            used.insert(name.clone());
            names.insert(token, name);
        }
        VarNames(names)
    }

    /// `text` with every numbered variable under its name.
    fn apply<'t>(&self, text: &'t str) -> std::borrow::Cow<'t, str> {
        if !text.contains(VAR_MARK) {
            return std::borrow::Cow::Borrowed(text);
        }
        // Longest token first: `a°12` is not a prefix reading of `a°123`.
        let mut tokens: Vec<(&String, &String)> = self.0.iter().collect();
        tokens.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(b.0)));
        let mut out = text.to_string();
        for (token, name) in tokens {
            out = out.replace(token.as_str(), name);
        }
        std::borrow::Cow::Owned(out)
    }
}

/// The references the parser and import resolution write for a source
/// name, as that name: `__local_error` (`ast::local_binder`), `<wired-in
/// error>` (`WiredIn::reference`), `<field x>` (`ast::field_selection`).
fn spell_written(text: &str) -> std::borrow::Cow<'_, str> {
    let mut out = std::borrow::Cow::Borrowed(text);
    for (prefix, close) in crate::ast::WRITTEN_FOR_A_SOURCE_NAME {
        while let Some(at) = out.find(prefix) {
            let rest = &out[at + prefix.len()..];
            let name_len = match close {
                Some(c) => match rest.find(*c) {
                    Some(n) => n,
                    None => break,
                },
                None => rest
                    .find(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '\''))
                    .unwrap_or(rest.len()),
            };
            let name = rest[..name_len].to_string();
            let end = at + prefix.len() + name_len + close.map_or(0, char::len_utf8);
            let mut s = out.into_owned();
            s.replace_range(at..end, &name);
            out = std::borrow::Cow::Owned(s);
        }
    }
    out
}

/// Rewrite the canonical names in `text` to their display spelling. A
/// candidate token is a maximal run of identifier characters and dots,
/// extended over a trailing operator when the run ends in a dot (the
/// canonical name of an operator: `Vec.<+>`); a sentence-final dot is not
/// part of a name, so a miss retries without trailing dots. Tokens absent
/// from the table (file names, prose) are copied through unchanged. Import
/// resolution's placeholders (`<scope error N>`, see `ast::Resolution`)
/// are bracketed, not word-shaped, and are matched as a whole.
pub(crate) fn spell_names(text: &str, names: &HashMap<String, String>) -> String {
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'' || c == '.';
    let is_sym = |c: char| "!#$%&*+/<=>?@\\^|-~:.".contains(c);
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '<'
            && let Some(len) = chars[i..].iter().position(|&c| c == '>')
            && let Some(shown) = names.get(&chars[i..=i + len].iter().collect::<String>())
        {
            out.push_str(shown);
            i += len + 1;
            continue;
        }
        if !is_word(chars[i]) || chars[i] == '.' || chars[i] == '\'' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let mut j = i;
        while j < chars.len() && is_word(chars[j]) {
            j += 1;
        }
        let mut k = j;
        if chars[j - 1] == '.' {
            while k < chars.len() && is_sym(chars[k]) {
                k += 1;
            }
        }
        let mut end = k;
        let mut hit = None;
        loop {
            let token: String = chars[i..end].iter().collect();
            if let Some(shown) = names.get(&token) {
                hit = Some((i, shown.clone()));
                break;
            }
            if end > i + 1 && (chars[end - 1] == '.' || chars[end - 1] == '\'') {
                end -= 1;
            } else {
                break;
            }
        }
        match hit {
            Some((from, shown)) => {
                out.extend(&chars[i..from]);
                out.push_str(&shown);
                i = end;
            }
            None => {
                out.extend(&chars[i..j]);
                i = j;
            }
        }
    }
    out
}

impl Diagnostic {
    pub fn new(kind: DiagnosticKind) -> Self {
        Diagnostic { kind, context: None, span: None, file: None, notes: Vec::new(), baseline: false, excerpt: None, names: None }
    }

    pub fn in_context(kind: DiagnosticKind, ctx: impl Into<String>) -> Self {
        Diagnostic { kind, context: Some(ctx.into()), span: None, file: None, notes: Vec::new(), baseline: false, excerpt: None, names: None }
    }

    /// A parse error at a known source location. Rendered inline as
    /// `"{msg} at {line}:{col}"` — the parser's historical format.
    pub fn parse_at(msg: impl Into<String>, span: crate::ast::Span) -> Self {
        Diagnostic {
            kind: DiagnosticKind::Parse(msg.into()),
            context: None,
            span: Some(span),
            file: None,
            notes: Vec::new(),
            baseline: false,
            excerpt: None,
            names: None,
        }
    }

}

#[derive(Debug, Clone)]
pub enum DiagnosticKind {
    Mismatch(Ty, Ty),
    RigidMismatch(Ty, Ty),
    /// Two function types whose shapes line up but whose arrows disagree
    /// about multiplicity: one side is `a %1 -> b` (argument consumed
    /// exactly once) and the other a plain `a -> b` (no restriction). They
    /// are not interchangeable — letting an unrestricted function stand
    /// where a `%1` one is required would let it use an argument twice (or
    /// drop it) that the `%1` type promises is consumed exactly once.
    MultiplicityMismatch(Ty, Ty),
    /// A quantified type (`forall a. a -> a`, the type of a higher-rank
    /// parameter) met a type that is not a quantified type of the same
    /// shape: a monotype, or a flexible unification variable. The
    /// quantifier is a parameter's demand for a value that works at EVERY
    /// `a`; equating it with one specific type, or binding a variable to
    /// it (which some other use would then fix at one type), would let a
    /// value of one type pass where every type was promised. `poly` is
    /// the quantified side, `other` the side it met.
    PolytypeMismatch { poly: Ty, other: Ty },
    OccursCheck(TyVar, Ty),
    UnboundVariable(String),
    UnboundConstructor(String),
    PatternArgCount { constructor: String, expected: usize, got: usize },
    NonExhaustive(String),
    TypeSigMismatch { name: String, declared: Ty, inferred: Ty },
    /// A `where`/`let` binding's body does not have its declared type.
    /// `declared` is the signature as written (source variable names);
    /// `shadowed` names a signature variable that spells the same as a rigid
    /// variable of the enclosing signature occurring in `inferred` — the
    /// two are different variables (a local signature's are its own), which
    /// the message says outright since both print under one name.
    LocalSigMismatch { name: String, declared: Ty, inferred: Ty, shadowed: Option<String> },
    /// A class constraint with no matching instance, e.g. `Show (a -> b)`.
    NoInstance { class: String, ty: Ty },
    /// A class constraint left over with a type variable that nothing in the
    /// definition determines, e.g. `show Nothing` (the element of the `Maybe`
    /// is never fixed). No instance can be chosen, so it is rejected.
    AmbiguousType { class: String, ty: Ty },
    /// A class method is used on a signature-quantified type variable whose
    /// class the function's declared context does not provide, e.g.
    /// `poly :: a -> String; poly x = show x` (needs `Show a`, none declared).
    /// There is no instance for a bare rigid variable, so the evidence is
    /// missing and it must be rejected.
    MissingContextConstraint { class: String, ty: Ty },
    /// An existentially quantified type variable, skolemized when its data
    /// constructor was unpacked in a pattern, occurs in a type that outlives
    /// the pattern match (the match's result type, or the enclosing
    /// function's type). The concrete type was erased when the value was
    /// packed, so nothing outside the match may see or name it.
    ExistentialEscape { var: String, con: String, ty: Ty },
    /// A type reference names a type that was never defined: no builtin,
    /// data/newtype declaration, type alias, or type family has this name.
    /// Rejected at the reference so it cannot flow downstream as an opaque
    /// type and resurface as a misleading error (e.g. a missing Show
    /// instance on a type that does not exist).
    UnknownType(String),
    /// A type expression sits in a position that requires a different kind
    /// than the one it has — a bare `Maybe` (kind `Type -> Type`) where a
    /// complete type is required, or a type variable used both applied
    /// (`t a`) and bare (`t`) in the same signature. The strings are the
    /// type as the user wrote it; the kinds are fully defaulted.
    KindMismatch { ty: String, expected: Kind, found: Kind },
    /// A complete type (kind `Type`) is applied to a type argument, e.g.
    /// `Maybe Int Bool` (the inner `Maybe Int` is already complete,
    /// so the application to `Bool` is meaningless) or `Int a`.
    /// `is_var` selects the wording: applying a type VARIABLE that another
    /// use in the same declaration already fixed at kind Type is a
    /// two-kinds-for-one-variable conflict, not a saturated constructor.
    KindSaturatedApp { ty: String, arg: String, is_var: bool, kind: Kind },
    /// A type application whose argument has the wrong kind for the
    /// constructor's parameter, e.g. `HashMap Maybe Int`: HashMap's
    /// first parameter must be a complete type, but `Maybe` still needs an
    /// argument.
    KindArgMismatch { func: String, arg: String, expected: Kind, found: Kind },
    /// An instance head whose kind does not match the class variable's kind:
    /// `instance Foldable Int` (Foldable's methods apply the class
    /// variable to an element type, so an instance must supply a
    /// `Type -> Type` constructor) or `instance Show Maybe` (Show constrains
    /// complete types).
    InstanceKindMismatch { class: String, class_var: String, target: String, expected: Kind, found: Kind },
    /// A closed type family did not terminate while reducing (e.g.
    /// `type family Loop x where Loop x = Loop x`): reduction hit its step
    /// bound. The string is the family's name. Reported instead of looping
    /// (or overflowing the stack) forever.
    TypeFamilyDivergence(String),
    /// A syntax error. The message is rendered verbatim, with the span (when
    /// present) appended inline as ` at line:col` — the parser's historical
    /// format, unlike type errors which put the location on its own line.
    Parse(String),
    /// A reference that denotes no declaration in its module's scope, as
    /// import resolution diagnosed it (`ast::ScopeError::Explained`): the
    /// message and its notes are in the user's own spelling and are
    /// rendered verbatim.
    Scope { message: String, notes: Vec<String> },
    Other(String),
}

/// Quote a rendered type for a message, but not a promoted constructor: its
/// leading tick already sets it off, so `'True` prints as `'True`, not the
/// doubled `''True'`.
fn quote_ty(s: &str) -> String {
    if s.starts_with('\'') { s.to_string() } else { format!("'{}'", s) }
}

/// Render the i-th friendly type-variable name: a, b, … z, a1, b1, …
/// A type rendered for constraint position (`Show (Tree a)`, `Num (a -> b)`):
/// a compound type is parenthesized, a plain one is not — one rule for every
/// message that names a class applied to a type.
pub(crate) fn paren_ty(t: &Ty) -> String {
    struct Arg<'a>(&'a Ty);
    impl fmt::Display for Arg<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            self.0.write_at(f, TyPos::Arg)
        }
    }
    Arg(t).to_string()
}

pub(crate) fn pretty_var_name(i: usize) -> String {
    let letter = (b'a' + (i % 26) as u8) as char;
    let suffix = i / 26;
    if suffix == 0 { letter.to_string() } else { format!("{}{}", letter, suffix) }
}

/// True when one side is `String` and the other is a list — mata-ll's most
/// common confusion, since String is not `[Char]` here. A still-polymorphic
/// container shape `t a` counts as list-like too: it is what a
/// Foldable-generic function (length, null, sum, elem, …) expects, and
/// passing a String there is the same confusion.
fn is_string_list_mismatch(a: &Ty, b: &Ty) -> bool {
    let is_str = |t: &Ty| matches!(t, Ty::Con(n) if n == "String");
    let is_listish = |t: &Ty| matches!(t, Ty::List(_))
        || matches!(t, Ty::App(f, _) if matches!(f.as_ref(), Ty::Var(_)));
    (is_str(a) && is_listish(b)) || (is_listish(a) && is_str(b))
}

impl Diagnostic {
    /// An optional mata-ll-specific explanation appended below the error.
    /// A note computed from the kind's payload (unlike `hint`, which is a
    /// fixed text per kind): the rigid-multiplicity explanation, printed in
    /// the structured note position — it was once spliced into the message
    /// with "\nnote:", ahead of the location line and unindented.
    fn kind_note(&self) -> Option<&'static str> {
        match &self.kind {
            DiagnosticKind::MultiplicityMismatch(a, b) => {
                let mut rigids = Vec::new();
                a.collect_rigid_mults(&mut rigids);
                b.collect_rigid_mults(&mut rigids);
                (!rigids.is_empty()).then_some(
                    "'%m ->' is a multiplicity VARIABLE from a signature — the caller \
                     chooses whether it is '%1' or unrestricted, so inside this \
                     definition it cannot be assumed to be either one",
                )
            }
            _ => None,
        }
    }

    fn hint(&self) -> Option<&'static str> {
        match &self.kind {
            DiagnosticKind::Mismatch(a, b) | DiagnosticKind::RigidMismatch(a, b)
                if is_string_list_mismatch(a, b) =>
                Some("in mata-ll String is opaque — it is the Lua string (a byte array), \
                      NOT [Char] — so it does not unify with [a], and list operations \
                      (++, map, length, intercalate, …) do not accept it. To join Strings \
                      use the Semigroup operator (<>): `\"a\" <> \"b\"`; to join a list of \
                      Strings, fold it with <> or use mconcat (there is no ++/intercalate \
                      for String). See HASKDIFF.md, \"Strings and ByteStrings\"."),
            DiagnosticKind::NoInstance { class, ty: Ty::Arrow(..) | Ty::IO(_) | Ty::LuaIO(_, _) }
                if matches!(class.as_str(), "Show" | "Eq" | "Ord") =>
                Some("functions and IO actions have no Show, Eq or Ord instance — there is no \
                      way to render or compare them."),
            DiagnosticKind::PolytypeMismatch { .. } =>
                Some("GHC rejects this the same way: without ImpredicativeTypes a \
                      'forall' type is never instantiated through a type variable, \
                      and `f $ x` is the one special case (typed exactly like `f x`). \
                      mata-ll also has no Quick Look, so an operator section such as \
                      `($ x) f` or `(. f) g`, which GHC lets through, needs the same \
                      rewrite to a direct application."),
            DiagnosticKind::MultiplicityMismatch(..) =>
                Some("to pass a '%1' function where an ordinary one is expected, \
                      wrap it in a lambda: '\\x -> f x' makes no single-use promise. \
                      The other direction (an ordinary function where '%1' is \
                      required) is rejected outright, because the function might \
                      use its argument more than once. GHC's LinearTypes behave \
                      the same way."),
            DiagnosticKind::AmbiguousType { .. } =>
                Some("add a type annotation to pin the type down, e.g. \
                      `show (Nothing :: Maybe Int)`. This is Haskell's ambiguity \
                      rule (GHC: \"Ambiguous type variable\"): a class constraint \
                      whose type no caller and no annotation can ever fix has no \
                      instance to pick."),
            DiagnosticKind::MissingContextConstraint { .. } =>
                Some("a bare polymorphic variable has no instance unless the signature \
                      requires one. GHC reports this as \"add (C a) to the context\"."),
            DiagnosticKind::ExistentialEscape { .. } =>
                Some("the concrete type was erased when the value was packed into the \
                      constructor, so no code outside the match can know what it is. Use \
                      the value inside the match (e.g. apply the functions packed \
                      alongside it), or repack it into the existential before returning."),
            DiagnosticKind::InstanceKindMismatch { expected, found, .. } => match (expected, found) {
                (Kind::Arrow(..), Kind::Type) =>
                    Some("a class over containers takes the bare, unapplied constructor \
                          as its instance head: write 'instance C []', not \
                          'instance C [a]' (and 'instance C Maybe', not \
                          'instance C (Maybe a)'). The class variable stands for the \
                          container itself; the element type stays polymorphic."),
                (Kind::Type, Kind::Arrow(..)) =>
                    Some("this class constrains complete types, so the instance head \
                          must apply the constructor to type arguments, e.g. \
                          'instance C (T a)'. GHC reports this as \"Expecting one \
                          more argument\"."),
                _ => None,
            },
            DiagnosticKind::KindMismatch { expected: Kind::Type, found: Kind::Arrow(..), .. } =>
                Some("mata-ll infers every kind from how types are used — there are \
                      no kind annotations — so the fix is to apply the constructor \
                      to its missing argument(s). GHC reports this as \"Expecting \
                      one more argument\"."),
            DiagnosticKind::UnknownType(name) => match name.as_str() {
                "Boolean" =>
                    Some("the boolean type is spelled 'Bool', as in Haskell."),
                "Char" =>
                    Some("mata-ll has no Char type — String is opaque, not [Char]. \
                          Individual characters are Int byte codes; see strByte and \
                          strChar in LString."),
                "Double" | "Float" =>
                    Some("the floating-point type is spelled 'Number' (Lua's number type); \
                          GHC's Double and Float do not exist in mata-ll."),
                _ => None,
            },
            _ => None,
        }
    }
}

impl Diagnostic {
    /// Render the message of `self.kind` into `f`. Returns `true` when the
    /// rendering is already COMPLETE (a parse error, which carries its
    /// location and notes inline); `false` when the location, excerpt and
    /// notes still follow.
    fn write_message(&self, f: &mut String) -> Result<bool, fmt::Error> {
        use fmt::Write;
        match &self.kind {
            DiagnosticKind::Mismatch(a, b) => {
                write!(f, "Cannot unify '{}' with '{}'", a, b)?
            }
            DiagnosticKind::RigidMismatch(a, b) => {
                write!(f, "Cannot match '{}' with '{}': a rigid type variable stands for one specific type that is not visible here, so it cannot be assumed to be any particular type",
                    a, b)?
            }
            DiagnosticKind::PolytypeMismatch { poly, other } => {
                let var = match poly {
                    Ty::Forall(v, _) => v.name.clone(),
                    _ => "a".to_string(),
                };
                let met = match other {
                    Ty::Var(_) => format!("the type variable '{}'", other),
                    _ => format!("'{}'", other),
                };
                write!(f, "Cannot match the polymorphic type '{}' with {}: a parameter of type 'forall {}. …' wants a value that works at EVERY type '{}', and only an argument applied to that parameter directly (or with '$') is checked for that; reaching the parameter through another function — 'map', '.', 'flip', 'const', a list, a lambda-bound or do-bound variable — would fix '{}' at one type on the way. Apply the function directly, or with '$'",
                    poly, met, var, var, var)?
            }
            DiagnosticKind::MultiplicityMismatch(a, b) => {
                let mut rigids = Vec::new();
                a.collect_rigid_mults(&mut rigids);
                b.collect_rigid_mults(&mut rigids);
                write!(f, "Cannot match '{}' with '{}': the arrows disagree about how often the function may use its argument — '%1 ->' promises the argument is consumed exactly once, while a plain '->' makes no such promise, so the two function types are not interchangeable",
                    a, b)?;
            }
            DiagnosticKind::OccursCheck(v, ty) => {
                let vt = Ty::Var(v.clone());
                write!(f, "Infinite type: {} occurs in {}", vt, ty)?
            }
            DiagnosticKind::UnboundVariable(name) =>
                write!(f, "Unbound variable: {}", name)?,
            DiagnosticKind::UnboundConstructor(name) =>
                write!(f, "Unknown constructor: {}", name)?,
            DiagnosticKind::PatternArgCount { constructor, expected, got } =>
                write!(f, "Constructor {} expects {} args, got {}",
                    constructor, expected, got)?,
            DiagnosticKind::NonExhaustive(name) =>
                write!(f, "Non-exhaustive patterns in {}", name)?,
            DiagnosticKind::TypeSigMismatch { name, declared, inferred } => {
                write!(f, "Type signature for '{}' doesn't match: declared {}, inferred {}",
                    name, declared, inferred)?
            }
            DiagnosticKind::LocalSigMismatch { name, declared, inferred, shadowed } => {
                write!(f, "Type signature for the local binding '{}' doesn't match: declared {}, inferred {}",
                    name, declared, inferred)?;
                if let Some(v) = shadowed {
                    write!(f, " — the '{}' of this local signature is a new type variable, not the '{}' of the enclosing signature: a local signature's variables are its own unless the enclosing signature binds them with a written 'forall' (GHC's ScopedTypeVariables)",
                        v, v)?;
                }
            }
            DiagnosticKind::NoInstance { class, ty } => {
                write!(f, "No instance for '{} {}'", class, paren_ty(&ty))?
            }
            DiagnosticKind::AmbiguousType { class, ty } => {
                write!(f, "Ambiguous type: nothing here determines the type '{}', so no '{}' instance can be chosen for it",
                    paren_ty(&ty), class)?
            }
            DiagnosticKind::MissingContextConstraint { class, ty } => {
                // Verbatim: the construction site already carries the
                // signature's SOURCE spelling (mapped back through the
                // freshening renames, or digit-trimmed there for the
                // alpha-renamed instance-method case). Trimming HERE
                // mangled user variables that themselves end in digits
                // (`t1` displayed as `t`).
                let v = match ty {
                    Ty::Var(tv) => tv.name.clone(),
                    other => format!("{}", other),
                };
                let v = if v.is_empty() { "a".to_string() } else { v };
                write!(f, "No instance for '{} {}': the type variable '{}' is only as general as the signature says, and the signature does not require '{} {}'. Add it to the context, e.g. '({} {}) => …'",
                    class, v, v, class, v, class, v)?
            }
            DiagnosticKind::ExistentialEscape { var, con, ty } => {
                write!(f, "Existential type variable '{}' escapes its scope: '{}' is hidden by constructor '{}' and exists only inside the pattern match that unpacks it, but here it leaks into the type '{}', which outlives the match",
                    var, var, con, ty)?
            }
            DiagnosticKind::UnknownType(name) =>
                write!(f, "Unknown type '{}': nothing in this program or its imports defines a type with this name — it is not a builtin, and no data, newtype, type alias, or type family declaration for it is in scope", name)?,
            DiagnosticKind::TypeFamilyDivergence(name) =>
                write!(f, "Type family '{}' did not terminate: reducing an application of it exceeded the reduction step limit, so it appears to be non-terminating (e.g. an equation whose result reduces to itself)", name)?,
            DiagnosticKind::KindMismatch { ty, expected, found } => {
                // Tailor the two common shapes: an unsaturated constructor
                // where a complete type belongs, and the reverse.
                match (expected, found) {
                    (Kind::Type, Kind::Arrow(..)) => {
                        let n = found.arity();
                        write!(f, "Kind error: '{}' has kind {} — it is a type constructor that still needs {} more type argument{} before it is a complete type — but it is used here where a complete type (kind Type) is required",
                            ty, found, n, if n == 1 { "" } else { "s" })?
                    }
                    (Kind::Arrow(..), Kind::Type) =>
                        write!(f, "Kind error: '{}' has kind Type (a complete type), but it is used here as a type constructor of kind {} — something that must still be applied to type arguments",
                            ty, expected)?,
                    _ =>
                        write!(f, "Kind error: '{}' has kind {}, but its position here requires kind {}",
                            ty, found, expected)?,
                }
            }
            DiagnosticKind::KindSaturatedApp { ty, arg, is_var, kind } => {
                if *is_var {
                    write!(f, "Kind error: the type variable '{}' is applied to the type argument '{}' here, but its use elsewhere in this declaration makes it a complete type (kind Type) — a single type variable cannot be used at two different kinds",
                        ty, arg)?
                } else {
                    write!(f, "Kind error: '{}' is applied to the type argument '{}', but '{}' has kind {} — it is already a complete type and takes no type arguments",
                        ty, arg, ty, kind)?
                }
            }
            DiagnosticKind::KindArgMismatch { func, arg, expected, found } =>
                // `arg` may be a promoted constructor (`'True`), whose leading
                // tick already delimits it — avoid the doubled `''True'`.
                write!(f, "Kind error: in this type application, '{}' needs an argument of kind {}, but {} has kind {}",
                    func, expected, quote_ty(arg), found)?,
            DiagnosticKind::InstanceKindMismatch { class, class_var, target, expected, found } =>
                write!(f, "Kind error: 'instance {} {}' is ill-kinded: the methods of class '{}' use its type variable '{}' at kind {}, but '{}' has kind {}",
                    class, target, class, class_var, expected, target, found)?,
            DiagnosticKind::Parse(msg) => {
                // Parse errors keep their historical inline position:
                // `Expected X, found Y at [file:]3:7` (`render` puts the
                // source line and the notes under it).
                write!(f, "{}", msg)?;
                if let Some(span) = &self.span {
                    match &self.file {
                        Some(file) => write!(f, " at {}:{}:{}", file, span.line, span.col)?,
                        None => write!(f, " at {}:{}", span.line, span.col)?,
                    }
                }
                return Ok(true);
            }
            DiagnosticKind::Scope { message, .. } => write!(f, "{}", message)?,
            DiagnosticKind::Other(msg) => write!(f, "{}", msg)?,
        }
        Ok(false)
    }

    /// `text` as this diagnostic shows it (see `DisplayNames`).
    fn spell(&self, text: &str, vars: &VarNames) -> String {
        static NO_TABLES: std::sync::OnceLock<DisplayNames> = std::sync::OnceLock::new();
        self.names.as_ref()
            .unwrap_or_else(|| NO_TABLES.get_or_init(DisplayNames::default))
            .spell(text, vars)
    }

    /// True for the kinds whose message quotes a name the USER wrote that
    /// resolved to nothing. Such a message is rendered verbatim: `A.helper`
    /// reported unbound must not be respelled just because some module `A`
    /// has a private `helper` of its own.
    fn quotes_unresolved_name(&self) -> bool {
        matches!(self.kind,
            DiagnosticKind::Scope { .. }
            | DiagnosticKind::UnboundVariable(_)
            | DiagnosticKind::UnboundConstructor(_)
            | DiagnosticKind::UnknownType(_))
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.render(f, true)
    }
}

impl Diagnostic {
    /// What the diagnostic itself says: its rendering without the line of
    /// source under the position, which is the program's text and not the
    /// compiler's (the audit reads this, audit.rs).
    pub fn without_excerpt(&self) -> String {
        struct Bare<'a>(&'a Diagnostic);
        impl fmt::Display for Bare<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.render(f, false)
            }
        }
        Bare(self).to_string()
    }

    /// The source line under a gutter, caret under the column (when
    /// `shown`, and the line is known).
    fn write_excerpt(&self, f: &mut fmt::Formatter<'_>, shown: bool) -> fmt::Result {
        if let (Some(text), Some(span), true) = (&self.excerpt, &self.span, shown) {
            let gutter = span.line.to_string();
            let pad = " ".repeat(gutter.len());
            // The caret sits under the span's (1-based) column, clamped to
            // the line's end. Columns are counted in characters; the
            // enrichment pass replaces tabs with spaces so the count aligns.
            let caret_offset = span.col.saturating_sub(1).min(text.chars().count());
            write!(f, "\n  {} | {}", gutter, text)?;
            write!(f, "\n  {} | {}^", pad, " ".repeat(caret_offset))?;
        }
        Ok(())
    }

    fn render(&self, f: &mut fmt::Formatter<'_>, excerpt: bool) -> fmt::Result {
        let mut message = String::new();
        if self.write_message(&mut message)? {
            // A syntax error: the message is in the program's own words
            // (it quotes tokens) and is written as it stands.
            f.write_str(&message)?;
            self.write_excerpt(f, excerpt)?;
            for note in &self.notes {
                write!(f, "\n  note: {}", note)?;
            }
            return Ok(());
        }
        // One naming of the numbered type variables for everything the
        // diagnostic says (`VarNames`).
        let vars = {
            let mut texts: Vec<&str> = vec![&message];
            texts.extend(self.context.as_deref());
            texts.extend(self.notes.iter().map(String::as_str));
            VarNames::of(&texts)
        };
        if self.quotes_unresolved_name() {
            f.write_str(&message)?;
        } else {
            f.write_str(&self.spell(&message, &vars))?;
        }
        // `at [file:]line:col` — the file prefix appears only when known.
        let loc = |span: &crate::ast::Span| match &self.file {
            Some(file) => format!("{}:{}:{}", file, span.line, span.col),
            None => format!("{}:{}", span.line, span.col),
        };
        if let Some(ctx) = &self.context {
            let ctx = self.spell(ctx, &vars);
            if let Some(span) = &self.span {
                write!(f, "\n  at {}, in {}", loc(span), ctx)?;
            } else {
                write!(f, "\n  in {}", ctx)?;
            }
        } else if let Some(span) = &self.span {
            write!(f, "\n  at {}", loc(span))?;
        }
        // The source line under a gutter, caret under the column (see the
        // `excerpt` field — filled by lib.rs's enrichment pass, never by an
        // error construction site):
        //       12 | let x = bar baz
        //          |         ^
        self.write_excerpt(f, excerpt)?;
        if let Some(hint) = self.hint() {
            write!(f, "\n  note: {}", hint)?;
        }
        if let Some(note) = self.kind_note() {
            write!(f, "\n  note: {}", note)?;
        }
        if let DiagnosticKind::Scope { notes, .. } = &self.kind {
            for note in notes {
                write!(f, "\n  note: {}", note)?;
            }
        }
        for note in &self.notes {
            write!(f, "\n  note: {}", self.spell(note, &vars))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod spell_names_tests {
    use super::*;

    fn names(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    /// Canonical names are respelled as whole tokens only: inside quotes,
    /// before sentence punctuation, with an operator base — and never as a
    /// fragment of a longer name, a file name or a mangled name.
    #[test]
    fn canonical_names_are_respelled_as_whole_tokens() {
        let table = names(&[
            ("A.helper", "helper"),
            ("Data.Map.insert", "insert"),
            ("Vec.<+>", "<+>"),
            ("Main.head", "head"),
            ("<scope error 3>", "Config"),
        ]);
        let spell = |text: &str| spell_names(text, &table);
        assert_eq!(spell("in definition of 'A.helper'"), "in definition of 'helper'");
        assert_eq!(spell("uses Data.Map.insert."), "uses insert.");
        assert_eq!(spell("operator 'Vec.<+>' here"), "operator '<+>' here");
        assert_eq!(spell("Cannot unify 'Int' with '<scope error 3>'"), "Cannot unify 'Int' with 'Config'");
        assert_eq!(spell("at A.mll:4:3, in 'Main.head'"), "at A.mll:4:3, in 'head'");
        assert_eq!(spell("'XA.helper' and 'A.helperx'"), "'XA.helper' and 'A.helperx'");
        assert_eq!(spell("a < b and c > d"), "a < b and c > d");
    }
}

#[cfg(test)]
mod apply_subst_tests {
    use super::*;

    /// F7: composing two individually occurs-safe substitutions can
    /// produce a self-referential image ({a → [b]} ∘ {b → [a]} flattens to
    /// a → [[a]]); applying such a substitution must TERMINATE (re-entry
    /// cap) instead of overflowing the native stack. The result on an
    /// inconsistent (infinite-type) substitution is unspecified beyond
    /// termination.
    #[test]
    fn cyclic_composed_subst_application_terminates() {
        let a = TyVar { name: "a".into(), id: 1 };
        let b = TyVar { name: "b".into(), id: 2 };
        let s1 = Subst::singleton(a.clone(), Ty::list(Ty::Var(b.clone())));
        let s2 = Subst::singleton(b.clone(), Ty::list(Ty::Var(a.clone())));
        let composed = s1.compose(&s2);
        // The composed image is self-referential; this call used to recurse
        // without bound.
        let _ = Ty::Var(a.clone()).apply_subst(&composed);
        let _ = Ty::Var(b).apply_subst(&composed);

        // A legitimate deep-but-finite chain still resolves fully.
        let c = TyVar { name: "c".into(), id: 3 };
        let s = Subst::singleton(a.clone(), Ty::list(Ty::Var(c.clone())))
            .compose(&Subst::singleton(c, Ty::Con("Int".into())));
        assert_eq!(
            format!("{}", Ty::Var(a).apply_subst(&s)),
            format!("{}", Ty::list(Ty::Con("Int".into())))
        );
    }
}

#[cfg(test)]
mod deferred_equality_tests {
    use super::*;

    fn var(name: &str, id: u32) -> Ty {
        Ty::Var(TyVar { name: name.into(), id })
    }

    fn con(name: &str) -> Ty {
        Ty::Con(name.into())
    }

    fn app(f: &str, a: Ty) -> Ty {
        Ty::App(Box::new(con(f)), Box::new(a))
    }

    /// `F Int = Bool; F Bool = Int`.
    fn families() -> TyFamilies {
        let mut fams = TyFamilies::new();
        fams.insert("F".into(), 1, vec![
            (vec![con("Int")], con("Bool")),
            (vec![con("Bool")], con("Int")),
        ]);
        fams
    }

    /// An application that does not reduce against another type is handed
    /// back, binding nothing; the unifier with nowhere to keep it refuses.
    #[test]
    fn an_undecided_equality_is_deferred_not_refused() {
        let fams = families();
        let fa = app("F", var("a", 1));
        let mut deferred = Vec::new();
        let s = unify_deferring(&fa, &con("Bool"), &fams, &mut deferred).expect("deferred");
        assert!(s.is_type_empty());
        assert_eq!(deferred, vec![(fa.clone(), con("Bool"))]);
        assert!(matches!(unify_tf(&fa, &con("Bool"), &fams), Err(DiagnosticKind::Mismatch(..))));
        // Inside a constructor, beside a binding the same call makes.
        let pair = |x: Ty, y: Ty| Ty::Tuple(vec![x, y]);
        let mut deferred = Vec::new();
        let s = unify_deferring(
            &pair(fa.clone(), var("a", 1)), &pair(con("Bool"), con("Int")), &fams, &mut deferred,
        ).expect("deferred");
        assert_eq!(s.lookup(&TyVar { name: "a".into(), id: 1 }), Some(&con("Int")));
        assert_eq!(deferred, vec![(fa, con("Bool"))]);
    }

    /// Once the argument is known the application reduces, and the
    /// equality holds or is a mismatch between the reduct and the type.
    #[test]
    fn a_decidable_equality_is_decided() {
        let fams = families();
        let mut deferred = Vec::new();
        assert!(unify_deferring(&app("F", con("Int")), &con("Bool"), &fams, &mut deferred).is_ok());
        assert!(deferred.is_empty());
        let e = unify_deferring(&app("F", con("Int")), &con("Int"), &fams, &mut deferred);
        assert!(matches!(e, Err(DiagnosticKind::Mismatch(a, b)) if a == con("Bool") && b == con("Int")));
    }

    /// A family is not injective: `F a ~ F b` binds neither variable, and
    /// the same application is equal to itself.
    #[test]
    fn two_applications_of_a_family_bind_nothing() {
        let fams = families();
        let (fa, fb) = (app("F", var("a", 1)), app("F", var("b", 2)));
        let mut deferred = Vec::new();
        let s = unify_deferring(&fa, &fb, &fams, &mut deferred).expect("deferred");
        assert!(s.is_type_empty());
        assert_eq!(deferred, vec![(fa.clone(), fb)]);
        let mut deferred = Vec::new();
        assert!(unify_deferring(&fa, &fa, &fams, &mut deferred).is_ok());
        assert!(deferred.is_empty());
    }

    /// `a ~ F a` waits (the application may reduce to a type without
    /// `a`); `a ~ [F a]` too; `a ~ (a, F a)` is the occurs check.
    #[test]
    fn a_variable_under_its_own_application_is_no_occurs_failure() {
        let fams = families();
        let a = var("a", 1);
        let fa = app("F", a.clone());
        let mut deferred = Vec::new();
        assert!(unify_deferring(&a, &fa, &fams, &mut deferred).expect("deferred").is_type_empty());
        assert_eq!(deferred, vec![(a.clone(), fa.clone())]);
        let mut deferred = Vec::new();
        assert!(unify_deferring(&a, &Ty::list(fa.clone()), &fams, &mut deferred).is_ok());
        assert_eq!(deferred.len(), 1);
        let rigid = Ty::Tuple(vec![a.clone(), fa.clone()]);
        assert!(matches!(
            unify_deferring(&a, &rigid, &fams, &mut Vec::new()),
            Err(DiagnosticKind::OccursCheck(..))
        ));
        assert!(matches!(unify_tf(&a, &fa, &fams), Err(DiagnosticKind::OccursCheck(..))));
    }
}
