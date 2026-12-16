//! Typed Intermediate Representation
//!
//! Like the AST but every expression carries its resolved type.
//! Produced by the type checker, consumed by the monomorphizer and codegen.

use crate::types::{Ty, Subst};

#[derive(Debug, Clone)]
pub struct TModule {
    pub data_defs: Vec<TDataDef>,
    /// Data definitions dropped by constructor-level DCE (`dce.rs`): no kept
    /// function constructs (`Con`) or pattern-matches any of their
    /// constructors, so no constructor function is emitted for them. Codegen
    /// still REGISTERS them (constructor tags, LuaDict keys, FFI field types)
    /// because a value of such a type can flow through kept code without ever
    /// being constructed or matched there — e.g. a LuaDict record built by
    /// the Lua host and consumed only through field accessors, whose keyed
    /// layout comes from this metadata. Empty until DCE runs.
    pub dropped_data_defs: Vec<TDataDef>,
    pub functions: Vec<TFunction>,
    /// Instance method implementations, keyed as "ClassName_Type_method"
    pub instance_fns: Vec<TFunction>,
    pub has_main: bool,
    /// Functions exported to Lua
    pub exports: Vec<String>,
    /// Canonical name -> the name its module declares it under, for every
    /// declaration import resolution renamed (see
    /// `ast::Resolution::source_names`). What the program shows at runtime
    /// is the declared name: an export's key in the Lua return table, a
    /// function named in a runtime error message.
    pub source_names: std::collections::HashMap<String, String>,
    /// Record field accessors: (field_name, lua_index)
    pub record_accessors: Vec<(String, usize)>,
    /// Newtype CONSTRUCTOR names (zero-cost wrappers: a saturated
    /// application is erased by newtype_erase.rs; the unapplied constructor
    /// is a forcing identity function).
    pub newtypes: Vec<String>,
    /// The newtype constructors no kept function names (dce.rs): still
    /// newtype constructors to every question about the name, but no
    /// function is emitted for them — the constructor function exists for
    /// a FIRST-CLASS use, and a saturated one was erased long before.
    pub dropped_newtypes: Vec<String>,
    /// Newtype TYPE names — the type-side twin of `newtypes` (a constructor
    /// may be named differently from its type: `newtype Rad = MkRad Double`).
    /// Codegen's result-WHNF gate consults this; keying it on the
    /// constructor list silently mis-claimed WHNF for such newtypes.
    pub newtype_types: Vec<String>,
    /// The named types as the FFI boundary reads them (boundary.rs): what
    /// each newtype wraps, the keys and field types of each `LuaDict`
    /// record, which types are string enums. Built once by the typechecker,
    /// which validates every boundary signature against it; codegen renders
    /// the conversions from the same table.
    pub boundary: std::rc::Rc<crate::boundary::BoundaryTypes>,
    /// TIR pass-order witnesses: each pass records itself here and
    /// debug_asserts its prerequisite ran (the dependency order
    /// compile_impl's pipeline comment states — mono, fold, split, dce; the
    /// two verify checks and codegen assert without recording). A reorder
    /// fails its first debug run instead of miscompiling quietly.
    pub passes_run: Vec<&'static str>,
}

#[derive(Debug, Clone)]
pub struct TDataDef {
    pub name: String,
    pub type_vars: Vec<String>,
    pub constructors: Vec<TConstructor>,
    /// True when the type derives `LuaDict`. Two shapes qualify:
    /// - a single record constructor, laid out as a Lua table keyed by field
    ///   name (`{width = …, height = …}`) instead of a positional array; or
    /// - an all-nullary sum type (every constructor has zero fields), whose
    ///   runtime value at the Lua boundary is a *string* — the constructor's
    ///   `tag` (`TConstructor::tag`) — instead of the
    ///   usual positional integer.
    ///
    /// Both exist for interop with Lua APIs that speak dictionaries / string
    /// enums. See codegen's LuaDict handling.
    pub is_luadict: bool,
}

#[derive(Debug, Clone)]
pub struct TConstructor {
    /// The canonical name (`A.Node`): the key of every reference.
    pub name: String,
    /// The tag the constructor presents at external boundaries — the
    /// runtime string of a LuaDict enum constructor (and a derived JSON
    /// codec's tag): the `as "tag"` rename when present, the name its
    /// module declares it under otherwise. Never the canonical name.
    pub tag: String,
    pub fields: TConFields,
    /// Which fields are declared strict (`P !Int Int`; Haskell 2010
    /// §4.2.1), parallel to the fields; empty when none is. Read by one
    /// pass, `strict_fields.rs`, which makes every construction evaluate
    /// those fields; after it nothing needs the flags to be correct.
    pub strict: Vec<bool>,
}

impl TConstructor {
    /// The tag this constructor presents at external boundaries.
    pub fn effective_tag(&self) -> &str {
        &self.tag
    }
}

#[derive(Debug, Clone)]
pub enum TConFields {
    Positional(Vec<Ty>),
    Named(Vec<TRecordField>),
}

/// A typed named record field: its canonical name (the accessor's), and
/// the key it presents at external boundaries — the runtime Lua table key
/// of a LuaDict record (and a derived JSON codec's object key): the
/// `name as "key"` rename when present, the field's source name otherwise.
/// Never the canonical name.
#[derive(Debug, Clone)]
pub struct TRecordField {
    pub name: String,
    pub key: String,
    pub ty: Ty,
}

impl TRecordField {
    /// The name this field presents at external boundaries (Lua table key,
    /// JSON object key).
    pub fn effective_key(&self) -> &str {
        &self.key
    }
}

#[derive(Debug, Clone)]
pub struct TFunction {
    pub name: String,
    pub ty: Ty,
    pub clauses: Vec<TClause>,
    /// If true, this is a monomorphized specialization
    pub specialized: bool,
    /// The name a monomorphized specialization was generated from
    /// (`sum` for `sum·LInt`; the instance method's generated name
    /// `foldl'·[]` for `foldl'·[]·IntTIntT…`) — set only by mono's
    /// specialization constructors. Consumers that key behavior on a
    /// Prelude function's identity (the list-pipeline fusion, through
    /// codegen's `fn_origin`) resolve through this and `ast::minted_parts`
    /// instead of parsing the mangled spelling.
    pub spec_origin: Option<String>,
    /// Dictionary parameters of a dictionary-passing function (one per
    /// constraint, in declaration order), each `(class_name, param_name)`:
    /// `("Show", "__dict1_Show")`, `("Show", "__dict2_Show")` for `(Show a,
    /// Show b)`. Minted by one function of the monomorphizer
    /// (`dict_param_name`): the position keeps two constraints of one
    /// class apart. The parameter is a variable of the function's body
    /// like any other, spelled in Lua through `sanitize_name` (a class's
    /// canonical name may carry a module prefix: `__dict1_JSON.GFields`).
    pub dict_params: Vec<(String, String)>,
    /// True only for compiler-DERIVED Eq/Ord instance methods (`eq_T`,
    /// `ord_compare__T`, `ord_lt__T`, …) from a `deriving` clause. Their
    /// bodies force every argument to WHNF on every path by construction:
    /// structural comparison must inspect both constructor tags before any
    /// clause — including the `_ == _ = False` catch-all — can be selected.
    /// The demand analysis pins their strictness row to all-true, which the
    /// clause-wise AND over the wildcard catch-all otherwise under-approximates
    /// to all-false (see `PRIMITIVE_BINOP_METHODS` in demand.rs for the
    /// primitive-type analogue). Never set for USER-WRITTEN instances, whose
    /// methods may legitimately be lazy in an argument. Monomorphization
    /// clones the function, so specializations of a derived method keep the
    /// marker.
    pub derived_strict: bool,
}

#[derive(Debug, Clone)]
pub struct TClause {
    pub patterns: Vec<TPattern>,
    pub guards: Vec<TGuard>,
    /// `Some` for a plain clause, `None` when `guards` is non-empty — a
    /// guarded clause's guard chain IS its body (same structural exclusion
    /// as `ast::Clause`; this used to be a typed `Var("undefined")`
    /// sentinel every pass processed for nothing).
    pub body: Option<TExpr>,
    pub where_binds: Vec<TLocalDef>,
    /// Source location of the clause this was checked from. `None` for
    /// compiler-synthesized clauses (derived instances, generated impls).
    /// Downstream passes (the monomorphizer) use it to give their
    /// diagnostics a source location.
    pub span: Option<crate::ast::Span>,
}

#[derive(Debug, Clone)]
pub struct TGuard {
    pub condition: TExpr,
    pub body: TExpr,
}

#[derive(Debug, Clone)]
pub struct TLocalDef {
    pub name: String,
    pub patterns: Vec<TPattern>,
    pub body: TExpr,
    /// Set only INSIDE the type checker, on a binding whose scheme has a
    /// class context (`LocalScheme`); `Checker::specialize_locals` turns
    /// every such binding into one copy per type it is used at before the
    /// checker hands a function on, so no later stage sees one.
    pub scheme: Option<Box<LocalScheme>>,
}

/// The scheme of a `where`/`let` binding that is polymorphic in type
/// variables with class constraints (`go :: Show b => b -> String`, or a
/// function binding generalized with the constraints its body raised):
/// the binding's type and the constrained variables it quantifies. A use
/// of the binding is at an instance of `ty`; what it binds `vars` to is
/// the copy that use takes (`typechecker/localspec.rs`).
#[derive(Debug, Clone)]
pub struct LocalScheme {
    pub ty: Ty,
    pub vars: Vec<crate::types::TyVar>,
}

impl LocalScheme {
    fn map_types(mut self: Box<Self>, f: &impl Fn(&Ty) -> Ty) -> Box<Self> {
        self.ty = f(&self.ty);
        self
    }
}

/// Every expression carries its resolved type.
#[derive(Debug, Clone)]
pub struct TExpr {
    pub kind: TExprKind,
    pub ty: Ty,
    /// Where the expression this was checked from begins in the source
    /// (`ast::Expr::start`, set by the checker's `infer_expr` /
    /// `check_expr_typed`); `None` for an expression the compiler wrote.
    /// Read by what reports about typed expressions after inference — the
    /// linear-usage check, the monomorphizer, the check of FFI uses — to
    /// point at the expression instead of the head of its equation. The
    /// passes that rewrite the tree keep it where they keep the node
    /// (`apply_subst`); a node a later pass builds has none, and its
    /// diagnostics fall back to the enclosing equation.
    pub span: Option<crate::ast::Span>,
}

impl TExpr {
    pub fn new(kind: TExprKind, ty: Ty) -> Self {
        TExpr { kind, ty, span: None }
    }

    /// This expression as beginning at `span`, unless it already says
    /// where it begins.
    pub fn at(mut self, span: Option<crate::ast::Span>) -> Self {
        if self.span.is_none() {
            self.span = span;
        }
        self
    }

    /// Apply a substitution to all types in this expression tree.
    /// Uses iterative right-spine processing for bind chains (from do-blocks)
    /// to avoid stack overflow on deeply nested expressions.
    pub fn apply_subst(self, subst: &Subst) -> Self {
        // Walk the right spine of bind chains iteratively, collecting
        // frames on the heap. Only recurse for non-spine children.
        enum SpineFrame {
            Bind { ty: Ty, op: String, lhs: TExpr, lambda_ty: Ty, params: Vec<(String, Ty)>, at: [Option<crate::ast::Span>; 2] },
            Seq { ty: Ty, op: String, lhs: TExpr, at: Option<crate::ast::Span> },
            Let { ty: Ty, binds: Vec<TLocalDef>, at: Option<crate::ast::Span> },
        }

        let mut spine: Vec<SpineFrame> = Vec::new();
        let mut current = self;

        loop {
            match current.kind {
                TExprKind::InfixApp { ref op, .. } if op == ">>=" || op == ">>" => {
                    let ty = current.ty.apply_subst(subst);
                    let at = current.span;
                    if let TExprKind::InfixApp { op, lhs, rhs } = current.kind {
                        if op == ">>=" {
                            let rhs_ty = rhs.ty.clone();
                            let rhs_at = rhs.span;
                            if let TExprKind::Lambda { params, body } = rhs.kind {
                                let lhs = lhs.apply_subst(subst);
                                let lambda_ty = rhs_ty.apply_subst(subst);
                                let params = params.into_iter().map(|(n, t)| (n, t.apply_subst(subst))).collect();
                                spine.push(SpineFrame::Bind { ty, op, lhs, lambda_ty, params, at: [at, rhs_at] });
                                current = *body;
                                continue;
                            }
                        }
                        // >> or >>= without Lambda rhs
                        let lhs = lhs.apply_subst(subst);
                        spine.push(SpineFrame::Seq { ty, op, lhs, at });
                        current = *rhs;
                        continue;
                    }
                    unreachable!();
                }
                TExprKind::Let { binds, body } if !spine.is_empty() => {
                    let ty = current.ty.apply_subst(subst);
                    let at = current.span;
                    let binds = binds.into_iter().map(|b| TLocalDef {
                        name: b.name,
                        patterns: b.patterns.into_iter().map(|p| p.apply_subst(subst)).collect(),
                        body: b.body.apply_subst(subst),
                        scheme: b.scheme.map(|s| s.map_types(&|t| t.apply_subst(subst))),
                    }).collect();
                    spine.push(SpineFrame::Let { ty, binds, at });
                    current = *body;
                    continue;
                }
                _ => break,
            }
        }

        // Process terminal node with normal recursion (bounded depth)
        let mut result = current.apply_subst_node(subst);

        // Reconstruct spine bottom-up
        for frame in spine.into_iter().rev() {
            result = match frame {
                SpineFrame::Bind { ty, op, lhs, lambda_ty, params, at } => TExpr { span: at[0],
                    kind: TExprKind::InfixApp {
                        op,
                        lhs: Box::new(lhs),
                        rhs: Box::new(TExpr { span: at[1],
                            kind: TExprKind::Lambda { params, body: Box::new(result) },
                            ty: lambda_ty,
                        }),
                    },
                    ty,
                },
                SpineFrame::Seq { ty, op, lhs, at } => TExpr { span: at,
                    kind: TExprKind::InfixApp { op, lhs: Box::new(lhs), rhs: Box::new(result) },
                    ty,
                },
                SpineFrame::Let { ty, binds, at } => TExpr { span: at,
                    kind: TExprKind::Let { binds, body: Box::new(result) },
                    ty,
                },
            };
        }
        result
    }

    /// Rebuild this node with `f` applied to every DIRECT child expression:
    /// operands, guard conditions and bodies, let-binding bodies,
    /// record-update values, dictionary arguments — every `TExpr` exactly one
    /// level down, and nothing deeper. Recursion is the caller's choice, so a
    /// pass with its own depth strategy (e.g. `apply_subst`'s iterative
    /// bind-chain spine) keeps it.
    ///
    /// This is THE enumeration of `TExprKind`'s children: every rewriting
    /// pass goes through here (or `visit_children_mut`), and there is
    /// deliberately no `_ => ...` fallback, so a variant added to `TExprKind`
    /// fails to compile until its children are routed — instead of silently
    /// escaping some of the passes, which is how `DictMethod`'s child
    /// expression historically got skipped by hand-rolled walkers.
    pub fn map_children(self, f: &mut impl FnMut(TExpr) -> TExpr) -> TExpr {
        let TExpr { kind, ty, span } = self;
        let kind = match kind {
            k @ (TExprKind::Var(_)
            | TExprKind::Con(_)
            | TExprKind::Lit(_)
            | TExprKind::OpFunc(_)
            | TExprKind::DictAccess { .. }) => k,
            TExprKind::App(a, b) => TExprKind::App(Box::new(f(*a)), Box::new(f(*b))),
            TExprKind::Lambda { params, body } => TExprKind::Lambda {
                params,
                body: Box::new(f(*body)),
            },
            TExprKind::InfixApp { op, lhs, rhs } => TExprKind::InfixApp {
                op,
                lhs: Box::new(f(*lhs)),
                rhs: Box::new(f(*rhs)),
            },
            TExprKind::Negate(e) => TExprKind::Negate(Box::new(f(*e))),
            TExprKind::Paren(e) => TExprKind::Paren(Box::new(f(*e))),
            TExprKind::If { cond, then_branch, else_branch } => TExprKind::If {
                cond: Box::new(f(*cond)),
                then_branch: Box::new(f(*then_branch)),
                else_branch: Box::new(f(*else_branch)),
            },
            TExprKind::Case { scrutinee, branches } => TExprKind::Case {
                scrutinee: Box::new(f(*scrutinee)),
                branches: branches.into_iter().map(|b| TCaseBranch {
                    pattern: b.pattern,
                    guards: b.guards.into_iter().map(|g| TGuard {
                        condition: f(g.condition),
                        body: f(g.body),
                    }).collect(),
                    body: b.body.map(&mut *f),
                }).collect(),
            },
            TExprKind::Let { binds, body } => TExprKind::Let {
                binds: binds.into_iter().map(|b| TLocalDef {
                    name: b.name,
                    patterns: b.patterns,
                    body: f(b.body),
                    scheme: b.scheme,
                }).collect(),
                body: Box::new(f(*body)),
            },
            TExprKind::SpecCall { original, specialized, args } => TExprKind::SpecCall {
                original,
                specialized,
                args: args.into_iter().map(&mut *f).collect(),
            },
            TExprKind::Tuple(elems) => {
                TExprKind::Tuple(elems.into_iter().map(&mut *f).collect())
            }
            TExprKind::DictMethod { dict, method_name, nullary } => TExprKind::DictMethod {
                dict: Box::new(f(*dict)),
                method_name,
                nullary,
            },
            TExprKind::DictCall { func_name, dict_args, value_args } => TExprKind::DictCall {
                func_name,
                dict_args: dict_args.into_iter().map(&mut *f).collect(),
                value_args: value_args.into_iter().map(&mut *f).collect(),
            },
            TExprKind::RecordUpdate { record, updates, num_fields } => TExprKind::RecordUpdate {
                record: Box::new(f(*record)),
                updates: updates.into_iter().map(|(n, i, e)| (n, i, f(e))).collect(),
                num_fields,
            },
            TExprKind::OutgoingCallback { callee, arity, run_io, sig, index } => {
                TExprKind::OutgoingCallback { callee: Box::new(f(*callee)), arity, run_io, sig, index }
            }
            TExprKind::FfiMaybeArg { value } => {
                TExprKind::FfiMaybeArg { value: Box::new(f(*value)) }
            }
        };
        TExpr { span, kind, ty }
    }

    /// Read-only twin of [`map_children`](Self::map_children): `f` on every
    /// direct child expression, same single-enumeration guarantee, for the
    /// collector passes (verify, dce, demand's reference and rebinding scans,
    /// mono's type-variable scan) that once each carried a hand-rolled copy
    /// of the child list — one of which had drifted (`_ => {}`).
    pub fn for_each_child<'s>(&'s self, f: &mut impl FnMut(&'s TExpr)) {
        match &self.kind {
            TExprKind::Var(_)
            | TExprKind::Con(_)
            | TExprKind::Lit(_)
            | TExprKind::OpFunc(_)
            | TExprKind::DictAccess { .. } => {}
            TExprKind::App(a, b) => {
                f(a);
                f(b);
            }
            TExprKind::Lambda { body, .. } => f(body),
            TExprKind::InfixApp { lhs, rhs, .. } => {
                f(lhs);
                f(rhs);
            }
            TExprKind::Negate(e) | TExprKind::Paren(e) => f(e),
            TExprKind::If { cond, then_branch, else_branch } => {
                f(cond);
                f(then_branch);
                f(else_branch);
            }
            TExprKind::Case { scrutinee, branches } => {
                f(scrutinee);
                for b in branches {
                    for g in &b.guards {
                        f(&g.condition);
                        f(&g.body);
                    }
                    if let Some(bb) = &b.body { f(bb); }
                }
            }
            TExprKind::Let { binds, body } => {
                for b in binds {
                    f(&b.body);
                }
                f(body);
            }
            TExprKind::SpecCall { args, .. } => {
                for a in args {
                    f(a);
                }
            }
            TExprKind::Tuple(elems) => {
                for e in elems {
                    f(e);
                }
            }
            TExprKind::DictMethod { dict, .. } => f(dict),
            TExprKind::DictCall { dict_args, value_args, .. } => {
                for a in dict_args {
                    f(a);
                }
                for a in value_args {
                    f(a);
                }
            }
            TExprKind::RecordUpdate { record, updates, .. } => {
                f(record);
                for (_, _, e) in updates {
                    f(e);
                }
            }
            TExprKind::OutgoingCallback { callee, .. } => f(callee),
            TExprKind::FfiMaybeArg { value } => f(value),
        }
    }

    /// In-place twin of [`map_children`](Self::map_children): `f` on every
    /// direct child expression, same single-enumeration guarantee.
    pub fn visit_children_mut(&mut self, f: &mut impl FnMut(&mut TExpr)) {
        match &mut self.kind {
            TExprKind::Var(_)
            | TExprKind::Con(_)
            | TExprKind::Lit(_)
            | TExprKind::OpFunc(_)
            | TExprKind::DictAccess { .. } => {}
            TExprKind::App(a, b) => {
                f(a);
                f(b);
            }
            TExprKind::Lambda { body, .. } => f(body),
            TExprKind::InfixApp { lhs, rhs, .. } => {
                f(lhs);
                f(rhs);
            }
            TExprKind::Negate(e) | TExprKind::Paren(e) => f(e),
            TExprKind::If { cond, then_branch, else_branch } => {
                f(cond);
                f(then_branch);
                f(else_branch);
            }
            TExprKind::Case { scrutinee, branches } => {
                f(scrutinee);
                for b in branches {
                    for g in &mut b.guards {
                        f(&mut g.condition);
                        f(&mut g.body);
                    }
                    if let Some(bb) = &mut b.body { f(bb); }
                }
            }
            TExprKind::Let { binds, body } => {
                for b in binds {
                    f(&mut b.body);
                }
                f(body);
            }
            TExprKind::SpecCall { args, .. } => {
                for a in args {
                    f(a);
                }
            }
            TExprKind::Tuple(elems) => {
                for e in elems {
                    f(e);
                }
            }
            TExprKind::DictMethod { dict, .. } => f(dict),
            TExprKind::DictCall { dict_args, value_args, .. } => {
                for a in dict_args {
                    f(a);
                }
                for a in value_args {
                    f(a);
                }
            }
            TExprKind::RecordUpdate { record, updates, .. } => {
                f(record);
                for (_, _, e) in updates {
                    f(e);
                }
            }
            TExprKind::OutgoingCallback { callee, .. } => f(callee),
            TExprKind::FfiMaybeArg { value } => f(value),
        }
    }

    /// Apply substitution to a single node (non-spine). The child
    /// expressions route through `map_children` (recursing via the
    /// spine-aware `apply_subst`); only the non-expression payloads that
    /// carry types — lambda parameters and patterns — need their own arms.
    fn apply_subst_node(self, subst: &Subst) -> Self {
        let span = self.span;
        let ty = self.ty.apply_subst(subst);
        let kind = match self.kind {
            TExprKind::Lambda { params, body } => TExprKind::Lambda {
                params: params.into_iter().map(|(n, t)| (n, t.apply_subst(subst))).collect(),
                body,
            },
            TExprKind::Case { scrutinee, branches } => TExprKind::Case {
                scrutinee,
                branches: branches.into_iter().map(|b| TCaseBranch {
                    pattern: b.pattern.apply_subst(subst),
                    guards: b.guards,
                    body: b.body,
                }).collect(),
            },
            TExprKind::Let { binds, body } => TExprKind::Let {
                binds: binds.into_iter().map(|b| TLocalDef {
                    name: b.name,
                    patterns: b.patterns.into_iter().map(|p| p.apply_subst(subst)).collect(),
                    body: b.body,
                    scheme: b.scheme.map(|s| s.map_types(&|t| t.apply_subst(subst))),
                }).collect(),
                body,
            },
            other => other,
        };
        TExpr { span, kind, ty }.map_children(&mut |c| c.apply_subst(subst))
    }

    /// In-place counterpart of `Ty::demote_skolems` for a whole expression
    /// tree: rewrite this node's type and recurse into every child. App/cons
    /// chains here are shallow (a comprehension's deep spine lives in the
    /// bind-chain form, handled the same as any other child), so plain
    /// recursion is bounded. Child expressions route through
    /// `visit_children_mut`; only the non-expression payloads that carry
    /// types (lambda parameters, patterns) need their own arms.
    pub fn demote_skolems(&mut self, demote: &std::collections::HashMap<u32, Ty>) {
        self.map_types(&|t| t.demote_skolems(demote));
    }

    /// Rewrite every type this expression tree carries with `f`, in place:
    /// each node's own type, the types of lambda parameters, and the types
    /// inside case and let patterns. THE coverage list for a whole-tree
    /// type rewrite that is not a substitution (`demote_skolems`, the
    /// type-family normalization of `TClause::normalize_types`).
    pub fn map_types(&mut self, f: &impl Fn(&Ty) -> Ty) {
        self.ty = f(&self.ty);
        match &mut self.kind {
            TExprKind::Lambda { params, .. } => {
                for (_, t) in params.iter_mut() { *t = f(t); }
            }
            TExprKind::Case { branches, .. } => {
                for b in branches.iter_mut() { b.pattern.map_types(f); }
            }
            TExprKind::Let { binds, .. } => {
                for bind in binds.iter_mut() {
                    for p in bind.patterns.iter_mut() { p.map_types(f); }
                    if let Some(s) = &mut bind.scheme { s.ty = f(&s.ty); }
                }
            }
            _ => {}
        }
        self.visit_children_mut(&mut |c| c.map_types(f));
    }
}

impl TPattern {
    pub fn apply_subst(self, subst: &Subst) -> Self {
        match self {
            TPattern::Var(n, ty) => TPattern::Var(n, ty.apply_subst(subst)),
            TPattern::Constructor { name, args, mut givens } => {
                givens.map_types(&|t| t.apply_subst(subst));
                TPattern::Constructor {
                    name,
                    args: args.into_iter().map(|p| p.apply_subst(subst)).collect(),
                    givens,
                }
            }
            TPattern::Paren(p) => TPattern::Paren(Box::new(p.apply_subst(subst))),
            TPattern::Tuple(ps) => TPattern::Tuple(ps.into_iter().map(|p| p.apply_subst(subst)).collect()),
            TPattern::As(n, p) => TPattern::As(n, Box::new(p.apply_subst(subst))),
            TPattern::Bang(p) => TPattern::Bang(Box::new(p.apply_subst(subst))),
            TPattern::LitPat(l, ty) => TPattern::LitPat(l, ty.apply_subst(subst)),
            TPattern::LitEq { eq, value } => TPattern::LitEq {
                eq: eq.apply_subst(subst),
                value: value.apply_subst(subst),
            },
            other => other, // Wildcard
        }
    }

    /// In-place skolem demotion for pattern type annotations (see
    /// `Ty::demote_skolems`).
    pub fn demote_skolems(&mut self, demote: &std::collections::HashMap<u32, Ty>) {
        self.map_types(&|t| t.demote_skolems(demote));
    }

    /// Rewrite every type annotation of this pattern with `f` (see
    /// `TExpr::map_types`).
    pub fn map_types(&mut self, f: &impl Fn(&Ty) -> Ty) {
        match self {
            TPattern::Var(_, ty) => *ty = f(ty),
            TPattern::Constructor { args, givens, .. } => {
                givens.map_types(f);
                for p in args.iter_mut() { p.map_types(f); }
            }
            TPattern::Paren(p) => p.map_types(f),
            TPattern::As(_, p) | TPattern::Bang(p) => p.map_types(f),
            TPattern::Tuple(ps) => { for p in ps.iter_mut() { p.map_types(f); } }
            TPattern::LitPat(_, ty) => *ty = f(ty),
            TPattern::LitEq { eq, value } => {
                eq.map_types(f);
                value.map_types(f);
            }
            TPattern::Wildcard => {}
        }
    }
}

impl TClause {
    /// Rebuild every top-level expression this clause owns with `f`: guard
    /// conditions and bodies, the clause body, and each where-binding body.
    /// This is THE coverage list for whole-clause rewrites — the
    /// monomorphizer's fixpoint loops previously inlined it four times and
    /// disagreed (guard expressions were silently skipped in dictionary
    /// contexts).
    pub fn map_exprs(&mut self, f: &mut impl FnMut(TExpr) -> TExpr) {
        fn take(e: &mut TExpr) -> TExpr {
            std::mem::replace(e, TExpr::new(TExprKind::Lit(TLiteral::Unit), Ty::Unit))
        }
        for g in &mut self.guards {
            g.condition = f(take(&mut g.condition));
            g.body = f(take(&mut g.body));
        }
        self.body = self.body.take().map(&mut *f);
        for wb in &mut self.where_binds {
            wb.body = f(take(&mut wb.body));
        }
    }

    pub fn apply_subst(self, subst: &Subst) -> Self {
        TClause {
            span: self.span,
            patterns: self.patterns.into_iter().map(|p| p.apply_subst(subst)).collect(),
            guards: self.guards.into_iter().map(|g| TGuard {
                condition: g.condition.apply_subst(subst),
                body: g.body.apply_subst(subst),
            }).collect(),
            body: self.body.map(|b| b.apply_subst(subst)),
            where_binds: self.where_binds.into_iter().map(|b| TLocalDef {
                name: b.name, patterns: b.patterns.into_iter().map(|p| p.apply_subst(subst)).collect(),
                body: b.body.apply_subst(subst),
                scheme: b.scheme.map(|s| s.map_types(&|t| t.apply_subst(subst))),
            }).collect(),
        }
    }

    /// Demote every signature skolem in this clause's type annotations back to
    /// its flexible variable (see `Ty::demote_skolems`). Applied once, after a
    /// function's body has been checked rigidly, so the emitted TIR carries the
    /// caller-visible flexible types the monomorphizer expects — not the rigid
    /// skolems used only to reject an over-general body.
    pub fn demote_skolems(&mut self, demote: &std::collections::HashMap<u32, Ty>) {
        self.map_types(&|t| t.demote_skolems(demote));
    }

    /// Rewrite every type this clause carries with `f` (see
    /// `TExpr::map_types`).
    pub fn map_types(&mut self, f: &impl Fn(&Ty) -> Ty) {
        for p in &mut self.patterns { p.map_types(f); }
        for g in &mut self.guards {
            g.condition.map_types(f);
            g.body.map_types(f);
        }
        if let Some(b) = &mut self.body { b.map_types(f); }
        for b in &mut self.where_binds {
            for p in &mut b.patterns { p.map_types(f); }
            b.body.map_types(f);
            if let Some(s) = &mut b.scheme { s.ty = f(&s.ty); }
        }
    }

    /// Bring every type of this clause to type-family normal form: each
    /// family application that reduces is replaced by its reduct. The
    /// types of a typed tree are read structurally by everything after the
    /// checker — a function value has as many parameters as its type has
    /// arrows, a method is resolved by its type's head constructor — and a
    /// reducible application hides that structure: `Fn Int`, with `Fn Int
    /// = Int -> Int`, is a function type that shows no arrow. Unification
    /// reduces as it goes but stores the types it was given, and a
    /// substitution (`a := Int` into `Fn a`) builds a reducible
    /// application out of a stuck one; so this is applied wherever a
    /// clause's types have just been substituted — the checker's final
    /// substitution, the monomorphizer's per-copy one. What stays
    /// unreduced after it waits on a type variable.
    pub fn normalize_types(&mut self, fams: &crate::types::TyFamilies) {
        if fams.is_empty() {
            return;
        }
        // Most types of a program mention no family at all, also in a
        // program that declares some: those are left as they are, without
        // being rebuilt.
        self.map_types(&|t| {
            if !crate::types::mentions_type_family(t, fams) {
                return t.clone();
            }
            crate::types::reduce_type_families(t, fams).unwrap_or_else(|_| t.clone())
        });
    }
}

/// A statically known host function as an FFI declaration names it, with
/// the declared shape of what one call of it hands back.
///
/// `name` is the host function exactly as the declaration spelled it — a
/// bare or dotted path (`string.rep`), or `:method` for a method call on
/// the first argument. Codegen keeps that one-character dispatch; it is a
/// property of host names, not of this encoding.
///
/// `tuple` is `Some(n)` when the DECLARED result of one call is a
/// top-level n-tuple: a Lua function hands several values back as multiple
/// return values, so the call's first n values are the tuple's elements.
/// `None` is every other result — exactly one value, the call's first.
/// The fact is taken from the declaration (`HostFn::declared`), never
/// from the monomorphized type of a use: a declared type VARIABLE
/// instantiated at a tuple (the threaded state of a fold-style host
/// function) is one value the host holds and hands back, not n of them.
///
/// `sig` is the import's declared signature (boundary.rs): the boundary
/// form of every argument and of the result is computed from it at each
/// use, instantiated at the use's types.
#[derive(Debug, Clone)]
pub struct HostFn {
    pub name: String,
    pub tuple: Option<usize>,
    pub sig: std::rc::Rc<crate::boundary::ImportSig>,
}

impl HostFn {
    /// The host function `name` whose one call is declared to hand back
    /// `payload` — the declared result with its effect and convention
    /// wrappers already peeled by the caller (`IO`, the `Either String _`
    /// of a guarded form, the list of an iterator).
    pub fn declared(name: &str, sig: std::rc::Rc<crate::boundary::ImportSig>) -> Self {
        HostFn { name: name.to_string(), tuple: Self::tuple_arity(&sig.payload), sig }
    }

    /// How many return values of one host call a declared result consumes
    /// when it is a top-level tuple; `None` for a result that is one
    /// value. THE result-count rule of the FFI boundary: every position
    /// where a host function's call results cross in — an import of any
    /// form, a host callback handed to an exported function — asks here,
    /// with the DECLARED type of what the call hands back.
    pub fn tuple_arity(payload: &Ty) -> Option<usize> {
        crate::boundary::tuple_arity(payload)
    }
}

/// What a `SpecCall` dispatches to. Previously a `helper:payload` STRING
/// protocol, encoded in mono / the typechecker's FFI lowering / derive and
/// re-parsed independently by codegen, DCE and demand analysis — fragile
/// because an embedded function name may itself contain ':' (an instance
/// method of a type operator, `gFields_:*: a b_…`), so every parser had to
/// split exactly the way its encoder joined. The typed vocabulary makes
/// the payloads unmistakable; nothing parses anything.
///
/// Host-function convention (`Host`, `Io`, `Iter`, `Try`, `Pcall`,
/// `IoPcall`): each carries a [`HostFn`] — the host function exactly as
/// the FFI declaration spelled it, and the one fact about the DECLARED
/// result the call itself must know (how many of the call's return values
/// the result consumes). Everything else about the result is read off the
/// node's type at emission.
#[derive(Debug, Clone)]
pub enum SpecKind {
    /// Pure FFI (`LuaPure`): `host(args…)`, result type-decoded.
    Host(HostFn),
    /// IO FFI (`LuaIO`): the call wrapped as an action closure.
    Io(HostFn),
    /// LuaIterator FFI: drain the host iterator into a list; the declared
    /// result shape is that of one iterator step (the list's element).
    Iter(HostFn),
    /// LuaTry / LuaCatch / LuaIOCatch FFI: the host call under the
    /// `(value, err)` convention or `pcall`; the declared result shape is
    /// that of the success payload (the `a` of `Either String a`).
    Try(HostFn),
    Pcall(HostFn),
    IoPcall(HostFn),
    /// A Lua constant path (`math.pi`) — read, not called.
    Const(String),
    /// Runtime element-wise helpers, threading one element function
    /// (a mata-ll function name, `lua_ref`-resolved at emission).
    ListEq(String),
    MaybeEq(String),
    ShowList(String),
    ShowMaybe(String),
    /// Tuple `==`: one eq function per element, in element order.
    TupleEq(Vec<String>),
    /// Structural `/=`: GHC's class default `not (a == b)` over the named
    /// structural `==` of the same shape.
    NotEq(String),
    /// Structural `showsPrec`: the runtime precedence rule
    /// (`__mll_shows_prec d (show x) s`) over the named typed `show` of
    /// the same shape.
    ShowsPrecOf(String),
    /// Structural Ord (A16), mirroring the Eq family: lexicographic list /
    /// Maybe `compare` threading the element comparator.
    ListCmp(String),
    MaybeCmp(String),
    /// Tuple `compare`: one comparator per element, in element order.
    TupleCmp(Vec<String>),
    /// Structural `<` of the two shapes whose GHC instance is a derived
    /// one that generates `<` itself (see `OrdFromLt`). `MaybeLt` threads
    /// the element's `<` (`Nothing < Just _`, `Just a < Just b = a < b`).
    /// `TupleLt` is `compare` on every element but the last — one
    /// comparator per such element, in `cmps` — and the last element's
    /// own `<`, `lt`.
    MaybeLt(String),
    TupleLt { cmps: Vec<String>, lt: String },
    /// Structural-key HashMap threading (A17). `KeyEnc*` build the
    /// injective string encoder for a structural key type, threading
    /// element encoders exactly as ListEq threads element eqs (the scalar
    /// base is the runtime `__mll_key_scalar`). `HmOp` is one hm operation
    /// rewritten at a key type the scalar path cannot serve: at a
    /// structural shape the keyed operations thread `enc`, and the writes
    /// (`hmInsert`, `hmFromList`) also `cmp` (the A16 structural compare,
    /// which the runtime stamps on the map handle — a map carries its own
    /// key order); the sorted iteration operations thread nothing and
    /// read the handle's. `erased` marks an iteration operation at a key
    /// type nobody knows (a type variable in a body no evidence reaches):
    /// the runtime picks the flavor from the handle's tag. `number` marks
    /// an operation at key type `Number`: the scalar store under the
    /// Number flavor (`__mll_hmn_*`), whose writes stamp the handle and
    /// whose enumerators hand keys back as doubles — Lua 5.3+ stores an
    /// integral float key as an integer, and a Number is a double on every
    /// host (neither `enc` nor `cmp` is threaded; the scalar order holds).
    KeyEncList(String),
    KeyEncMaybe(String),
    KeyEncTuple(Vec<String>),
    HmOp { op: String, enc: Option<String>, cmp: Option<String>, erased: bool, number: bool },
    /// An Ord operator/selector of a shape whose GHC instance defines
    /// `compare` alone — the list — so every other method is the class
    /// default over it: `op` is the method as written ("<", "<=", ">",
    /// ">=", "max", "min"), `cmp` the generated compare's name. Ordering
    /// is its constructor index at runtime (LT=1, EQ=2, GT=3), and the
    /// defaults all ask one question, "is `compare` GT": `x <= y` and
    /// `x > y` of `compare x y`, `x < y` and `x >= y` of `compare y x`
    /// (base: `x < y = not (y <= x)`, `x >= y = y <= x`), `max`/`min`
    /// select by `x <= y`.
    OrdFromCmp { op: String, cmp: String },
    /// An Ord operator/selector of a shape whose GHC instance is a derived
    /// one with at most three constructors — `Maybe` and the tuples — so
    /// `<` is generated (`lt`, a `MaybeLt`/`TupleLt` function) and the
    /// rest follow from it as the deriving mechanism writes them:
    /// `a <= b = not (b < a)`, `a > b = b < a`, `a >= b = not (a < b)`,
    /// and `max`/`min` the class defaults over that `<=`. `op` is one of
    /// "<=", ">", ">=", "max", "min".
    OrdFromLt { op: String, lt: String },
    /// Derived tuple-show projection: force field `idx` (1-based).
    TupGet(usize),
    /// The constructor's DECLARATION INDEX (1-based) of a value of the
    /// multi-constructor type `type_name`, read off the value's runtime
    /// representation in O(1) — the one argument is forced to WHNF. The
    /// derived `Ord` and `Eq` of a `deriving` clause are built on it: H2010
    /// §11.1 orders constructors by declaration position, and `compare`,
    /// `==` and the relational operators of a derived instance decide a
    /// cross-constructor pair by this index alone, so the instance is one
    /// clause per constructor (plus one index comparison) instead of one
    /// per constructor PAIR — the quadratic form that LuaJIT refused to
    /// load from 66 constructors ("control structure too long", O10/M15).
    /// Codegen owns the representation (`data_constructor_stmts`) and
    /// reads the index from wherever that representation keeps it: the
    /// value itself for an integer-tagged enum, slot 1 of a tagged sum
    /// value, and a per-type string-to-index table for a LuaDict string
    /// enum. Never emitted for a single-constructor type, whose values
    /// carry no tag.
    ConTag { type_name: String },
    /// Dictionary table literal `{ m = impl, … }` for a concrete instance.
    Dict { class: String, methods: Vec<(String, String)> },
    /// Constructed dictionary for a parameterized instance: each method is
    /// the dictionary-form implementation partially applied to the context
    /// dictionaries, which arrive as the call's args.
    /// Constructed dictionary for a parameterized instance. Each method is
    /// (class method name, dictform implementation name, VALUE arity):
    /// arity > 0 emits a closure over the context dictionaries; arity 0 is
    /// a nullary method (`def`, `mempty`-likes) whose field must hold the
    /// VALUE — built by calling the dictform with the dictionaries at
    /// construction time — because every dictionary consumer reads nullary
    /// fields as values (static dictionaries store the resolved CAF), F23.
    ///
    /// `head` names the instance the dictionary is composed from (`None`
    /// for a structural shape's synthesized dictionary): the method list
    /// of an instance grows while the monomorphizer runs — a method used
    /// through a dictionary at a new arrow shape adds a field to every
    /// dictionary of its class (`Monomorphizer::method_shapes`) — so the
    /// list a node was built with is brought up to date from the
    /// instance's once the dictionary phase is final.
    DictCtor {
        class: String,
        head: Option<crate::types::InstHead>,
        methods: Vec<(String, String, usize)>,
    },
    /// A demand for the dictionary of a GROUND type: the placeholder the
    /// monomorphizer's rewrite passes leave at the site, replaced by the
    /// `Dict` or `DictCtor` it decides on once its fixpoint is final —
    /// when the set of dictionary-passing functions can no longer change
    /// (`Monomorphizer::materialize_dicts`). Never leaves mono.
    DictDemand { class: String, ty: Ty },
}

#[derive(Debug, Clone)]
pub enum TExprKind {
    Var(String),
    Con(String),
    Lit(TLiteral),
    App(Box<TExpr>, Box<TExpr>),
    Lambda {
        params: Vec<(String, Ty)>,
        body: Box<TExpr>,
    },
    InfixApp {
        op: String,
        lhs: Box<TExpr>,
        rhs: Box<TExpr>,
    },
    Negate(Box<TExpr>),
    If {
        cond: Box<TExpr>,
        then_branch: Box<TExpr>,
        else_branch: Box<TExpr>,
    },
    /// TOTAL in every tree that has left the type checker: the
    /// alternatives are proven to match every value of the scrutinee's
    /// type and to yield a result for it, or the last one is the
    /// alternative that fails (`TCaseBranch::match_failure`). A pass that
    /// builds a case builds a total one, and no emitter has to add a
    /// failure behind a case to keep its end from being left open.
    Case {
        scrutinee: Box<TExpr>,
        branches: Vec<TCaseBranch>,
    },
    Let {
        binds: Vec<TLocalDef>,
        body: Box<TExpr>,
    },
    Paren(Box<TExpr>),
    OpFunc(String),
    /// A call to a runtime helper, an FFI lowering, or a synthesized
    /// dictionary — the typed dispatch (`SpecKind`) plus the source-level
    /// name it stands for (`original`, what DCE keeps live and demand
    /// analysis keys rows by).
    SpecCall {
        original: String,
        specialized: SpecKind,
        args: Vec<TExpr>,
    },
    Tuple(Vec<TExpr>),
    /// Access a method from a typeclass dictionary parameter.
    ///
    /// `nullary`: the class declares the method without arguments
    /// (`minBound :: a`, `mempty :: a`) and without constraints of its own,
    /// so the dictionary field holds the method's VALUE — a CAF slot, which
    /// may be an unevaluated thunk — and not a function. A function-valued
    /// field is WHNF as read (every method implementation is emitted as a
    /// real Lua function); a value field is a thunk-or-value like any
    /// variable read, and the backend's WHNF and cheapness judgments
    /// (`is_cheap_with`, `expr_yields_whnf`) must treat it as one. Decided by
    /// the monomorphizer from the class signature (`method_is_nullary`), the
    /// same arity rule that decides the field's shape in a constructed
    /// dictionary (`SpecKind::DictCtor`).
    DictAccess {
        dict_param: String,
        method_name: String,
        nullary: bool,
    },
    /// Access a method from a dictionary EXPRESSION (a constructed
    /// dictionary, e.g. the `[a]` dictionary built from the element
    /// dictionary inside a dictionary-passing body). The `dict_param`
    /// form above is the common special case of a plain parameter.
    /// `nullary` as for `DictAccess`.
    DictMethod {
        dict: Box<TExpr>,
        method_name: String,
        nullary: bool,
    },
    /// Call a dictionary-passing function with explicit dictionaries.
    DictCall {
        func_name: String,
        dict_args: Vec<TExpr>,
        value_args: Vec<TExpr>,
    },
    /// Record update: copy record, overwrite specific fields
    /// Fields are (field_name, lua_index, new_value)
    RecordUpdate {
        record: Box<TExpr>,
        updates: Vec<(String, usize, TExpr)>,
        num_fields: usize,
    },
    /// An mata-ll callback passed *out* to a Lua FFI function. Lowers to an
    /// n-ary Lua function that uncurries `callee`, marshals each argument and
    /// the result, and (for effectful callbacks) runs the returned action.
    /// The marshalling is the boundary form of the callback's DECLARED
    /// position (`sig`, `index`), instantiated at `callee.ty` — which
    /// monomorphization has by then fixed — so both edges of the callback
    /// (host→callback arguments, callback→host result) and the enclosing
    /// call's own edges are converted by one description: the threaded
    /// state, which the declaration names, is untouched on all four, and
    /// every other position crosses by the type of the use.
    OutgoingCallback {
        callee: Box<TExpr>,
        /// Number of positional arguments the Lua host will pass.
        arity: usize,
        /// The callback returns an action that must be run for its effect.
        run_io: bool,
        /// The import the callback is an argument of, and which argument:
        /// the callback's boundary form is that declared position's
        /// (boundary.rs), instantiated at `callee.ty`.
        sig: std::rc::Rc<crate::boundary::ImportSig>,
        index: usize,
    },
    /// An FFI argument whose *declared* type in the FFI signature is `Maybe a`
    /// (or a newtype over one) — an optional Lua parameter. At the boundary `Just x` unwraps to `x`
    /// and `Nothing` becomes nil; codegen additionally drops the trailing run
    /// of nil optionals so the Lua callee sees them as genuinely omitted
    /// (arg-count-sensitive hosts like `math.random` distinguish nil from
    /// absent). The flag is decided from the FFI declaration
    /// (`boundary::Cx::import_arg` answering `Optional`), not the value's
    /// monomorphized type: a type variable instantiated at `Maybe` is a
    /// value argument. Only ever appears directly inside a SpecCall arg
    /// list built by `generate_ffi_function`.
    FfiMaybeArg {
        value: Box<TExpr>,
    },
}

#[derive(Debug, Clone)]
pub struct TCaseBranch {
    pub pattern: TPattern,
    pub guards: Vec<TGuard>,
    /// Same body/guards exclusion as [`TClause`]. Inside the type checker
    /// alone there is a third state, the fall-off marker (`fall_off`).
    pub body: Option<TExpr>,
}

impl TCaseBranch {
    /// The fall-off marker: the last alternative of a case the checker
    /// could not prove total, standing for "no alternative matched" —
    /// `_` with no right-hand side at all, neither a body nor a guard. It
    /// exists from the case's coverage check until the enclosing binding's
    /// usage check has read the case as written; then the checker gives it
    /// its right-hand side, the match failure (`lower_match_failures`), and
    /// no later stage ever sees an alternative without one.
    pub fn fall_off() -> TCaseBranch {
        TCaseBranch { pattern: TPattern::Wildcard, guards: Vec::new(), body: None }
    }

    /// Is this the fall-off marker (`fall_off`)?
    pub fn is_fall_off(&self) -> bool {
        self.body.is_none() && self.guards.is_empty()
    }

    /// The alternative that fails, at result type `ty`: `_ -> error
    /// "Non-exhaustive patterns in case"`. The checker writes it as the
    /// last alternative of every case it could not prove total (see
    /// `lower_match_failures` in the type checker, which states the
    /// invariant), so it is reached exactly by the values no alternative
    /// of the program took.
    pub fn match_failure(ty: Ty) -> TCaseBranch {
        TCaseBranch {
            pattern: TPattern::Wildcard,
            guards: Vec::new(),
            body: Some(match_failure_expr(ty)),
        }
    }

    /// Is this the alternative that fails (`match_failure`)? It is an
    /// alternative like any other to everything that emits or rewrites a
    /// case. The one thing that reads it apart is a JOIN over the
    /// alternatives — "what does every alternative force", "what does
    /// every alternative return": the failure is bottom, forces nothing
    /// and returns nothing, and so is no party to such a join. Leaving it
    /// in would have an accumulator that every alternative of the program
    /// forces count as lazy because the failure does not force it. Forcing
    /// it at entry then changes one thing, which of two errors a call
    /// raises that fails to match AND whose argument is itself an error —
    /// the latitude the entry force of a function without a matching
    /// equation already takes (`first_clause_forces_on_every_path`), and
    /// GHC's own under its imprecise exceptions.
    ///
    /// Read by shape: the checker's alternative carries no mark, and an
    /// alternative a program writes in exactly these words is the same
    /// bottom, to which the same reasoning applies.
    pub fn is_match_failure(&self) -> bool {
        matches!(self.pattern, TPattern::Wildcard)
            && self.guards.is_empty()
            && self.body.as_ref().is_some_and(|b| matches!(
                &b.kind,
                TExprKind::App(f, msg)
                    if matches!(&f.kind, TExprKind::Var(n) if n == crate::ast::WiredIn::Error.name())
                        && matches!(&msg.kind, TExprKind::Lit(TLiteral::Str(s))
                            if s == crate::ast::CASE_FAILURE.as_bytes())
            ))
    }
}

/// `error "Non-exhaustive patterns in case"` at type `ty`: what a case
/// evaluates to for a value none of its alternatives takes.
pub fn match_failure_expr(ty: Ty) -> TExpr {
    let string = Ty::Con("String".into());
    TExpr::new(
        TExprKind::App(
            Box::new(TExpr::new(
                TExprKind::Var(crate::ast::WiredIn::Error.name().to_string()),
                Ty::arrow(string.clone(), ty.clone()),
            )),
            Box::new(TExpr::new(
                TExprKind::Lit(TLiteral::Str(crate::ast::CASE_FAILURE.as_bytes().to_vec())),
                string,
            )),
        ),
        ty,
    )
}

impl TClause {
    /// The body of a guard-free clause. Callers dispatch on
    /// `guards.is_empty()` first; a guarded clause has no single body (its
    /// guard chain is the body), so calling this on one is a compiler bug.
    pub fn plain_body(&self) -> &TExpr {
        self.body.as_ref().expect("guard-free clause carries a body")
    }
}

impl TCaseBranch {
    /// See [`TClause::plain_body`] — same invariant.
    pub fn plain_body(&self) -> &TExpr {
        self.body.as_ref().expect("guard-free case branch carries a body")
    }
}


/// What a match on a constructor brings into scope for the alternative it
/// guards — GHC's givens of a pattern match — as the passes after the
/// checker need them.
///
/// `vars` is the type each variable of the constructor's CONTEXT stands
/// for at this match, by the variable's name in the constructor's
/// signature: the rigid skolem minted for an existential variable (`a` of
/// `forall a. Show a => MkBox a`), and whatever the scrutinee's type makes
/// of a variable that reaches the result type (`f` of `Ev :: Applicative f
/// => Ev f` matched at `Ev g` is `g`). The monomorphizer binds the
/// dictionaries the constructor captured to the constraints at THESE
/// types. Every existential skolem is named after its constructor's
/// variable, so the name alone cannot tell a nested existential pattern's
/// skolem from this one's (`B (A y) p q`, both over `a`): the types on the
/// node are the only binding.
///
/// `eqs` is the type equalities the match proved: each rigid variable of
/// the scrutinee's type the constructor's result type refined, with its
/// image (`a ~ (b, b)` for `P :: E b -> E b -> E (b, b)` matched at `E
/// a`; `b` is then a rigid variable this match introduced). The checker
/// has already read the alternative's types through them; the
/// monomorphizer reads them the other way: in a copy where `a` is `(Int,
/// Int)` the equality says what `b` is, and where `a` stays a variable a
/// dictionary held for `a` is the dictionary at the image.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MatchGivens {
    pub vars: Vec<(String, Ty)>,
    pub eqs: Vec<(Ty, Ty)>,
}

/// The equalities of `patterns` (`MatchGivens::eqs`) whose left side is
/// still a rigid skolem, as one map from the skolem to its image — the
/// form `Ty::demote_skolems` applies. An enclosing pattern's image is read
/// through the equalities of the patterns nested in it (`a ~ (b, b)` with
/// `b ~ Int` below is `a ~ (Int, Int)`).
fn skolem_eqs<'a>(patterns: impl IntoIterator<Item = &'a TPattern>) -> std::collections::HashMap<u32, Ty> {
    let mut eqs: Vec<(Ty, Ty)> = Vec::new();
    for p in patterns {
        p.collect_eqs(&mut eqs);
    }
    let mut map: std::collections::HashMap<u32, Ty> = std::collections::HashMap::new();
    for (lhs, image) in eqs {
        let Ty::Skolem(_, id) = lhs else { continue };
        let one = std::collections::HashMap::from([(id, image.clone())]);
        for img in map.values_mut() {
            *img = img.demote_skolems(&one);
        }
        map.insert(id, image.demote_skolems(&map));
    }
    map
}

impl TExpr {
    /// Read the types of every case alternative through the equalities
    /// its pattern proved (`TClause::read_through_match_eqs`).
    fn read_through_match_eqs(&mut self) {
        if let TExprKind::Case { branches, .. } = &mut self.kind {
            for b in branches.iter_mut() {
                let map = skolem_eqs(std::iter::once(&b.pattern));
                if map.is_empty() {
                    continue;
                }
                for g in &mut b.guards {
                    g.condition.map_types(&|t| t.demote_skolems(&map));
                    g.body.map_types(&|t| t.demote_skolems(&map));
                }
                if let Some(body) = &mut b.body {
                    body.map_types(&|t| t.demote_skolems(&map));
                }
            }
        }
        self.visit_children_mut(&mut |c| c.read_through_match_eqs());
    }
}

impl TClause {
    /// Read the types of everything a GADT match guards through the
    /// equalities the match proved: inside the alternative of `GI :: G
    /// Int` matched at `G a`, `a` IS `Int`, and every type there says so.
    /// The checker types an alternative in the refined environment, so
    /// nearly every type already does; the ones that do not are those
    /// inference connected to the refined index only after the
    /// alternative was left (`k = \y -> case g of GI -> show y`, with `k`
    /// applied to an `a` later: `y` was an unknown while the alternative
    /// was checked). The typed tree is read by type from here on — a
    /// method is dispatched at the type its use carries — so the
    /// alternative must carry the type the wanted was solved at. Applied
    /// once, to the finally substituted clause, while the refined
    /// variables are still the rigid skolems the equalities name.
    pub fn read_through_match_eqs(&mut self) {
        let map = skolem_eqs(&self.patterns);
        if !map.is_empty() {
            let f = |t: &Ty| t.demote_skolems(&map);
            for g in &mut self.guards {
                g.condition.map_types(&f);
                g.body.map_types(&f);
            }
            if let Some(b) = &mut self.body { b.map_types(&f); }
            for b in &mut self.where_binds {
                for p in &mut b.patterns { p.map_types(&f); }
                b.body.map_types(&f);
                if let Some(s) = &mut b.scheme { s.ty = f(&s.ty); }
            }
        }
        for g in &mut self.guards {
            g.condition.read_through_match_eqs();
            g.body.read_through_match_eqs();
        }
        if let Some(b) = &mut self.body { b.read_through_match_eqs(); }
        for b in &mut self.where_binds {
            b.body.read_through_match_eqs();
        }
    }
}

impl MatchGivens {
    pub fn is_empty(&self) -> bool {
        self.vars.is_empty() && self.eqs.is_empty()
    }

    pub fn map_types(&mut self, f: &impl Fn(&Ty) -> Ty) {
        for (_, t) in self.vars.iter_mut() { *t = f(t); }
        for (l, r) in self.eqs.iter_mut() { *l = f(l); *r = f(r); }
    }
}

#[derive(Debug, Clone)]
pub enum TPattern {
    Var(String, Ty),
    Wildcard,
    Constructor {
        name: String,
        args: Vec<TPattern>,
        /// What THIS match brings into scope (`MatchGivens`), recorded by
        /// the checker when it checks the pattern. Empty for a constructor
        /// without a context that refines nothing, and for every
        /// synthesized pattern (`TPattern::ctor`).
        givens: MatchGivens,
    },
    /// Literal pattern with the TYPE the scrutinee was checked at. An
    /// integer literal pattern is Num-polymorphic in the source (Haskell
    /// 2010 §3.17.2: it matches when the scrutinee `== fromInteger k`),
    /// and the type is what decides the comparison. At the host-number
    /// types codegen emits it directly — a native `==` against the
    /// literal's exact `Int` or `Number` value, the bignum compare at
    /// `Integer`; at a type whose `==` and `fromInteger` are functions
    /// the monomorphizer rewrites the pattern to `LitEq`; a type still
    /// unresolved when codegen runs (a local binding left polymorphic)
    /// keeps the runtime's type-directed `__mll_lit_eq`.
    LitPat(TLiteral, Ty),
    /// An integer literal pattern at a type whose equality is not a host
    /// operator: GHC's `scrutinee == fromInteger k`, resolved by the
    /// monomorphizer (`literal_pattern_use`). `eq` is the type's `==` —
    /// an instance function at a known type, a dictionary read inside a
    /// dictionary-passing body — and `value` the converted literal: a
    /// module-level constant (`fromInteger_T (k :: Integer)`, converted
    /// once, never per match) at a known type, the dictionary's
    /// `fromInteger` over the literal otherwise. Codegen emits the
    /// condition `eq(scrutinee, value)`. Forces its scrutinee exactly as
    /// `LitPat` does and binds nothing.
    LitEq { eq: TExpr, value: TExpr },
    Paren(Box<TPattern>),
    Tuple(Vec<TPattern>),
    /// As-pattern: `xs@(x : rest)` — binds the name to the whole scrutinee
    /// while also matching the inner pattern against it. Forces exactly
    /// when the inner pattern forces (the name alone binds lazily).
    As(String, Box<TPattern>),
    /// Bang pattern `!p` (GHC's BangPatterns): matching evaluates the
    /// scrutinee to weak head normal form, then matches the inner pattern
    /// against it. It forces its scrutinee whatever the inner pattern is
    /// (`forces_scrutinee`) and can fail exactly when the inner pattern
    /// can; `!x` binds the evaluated value.
    Bang(Box<TPattern>),
}

impl TPattern {
    /// A constructor pattern that brings nothing into scope — every
    /// pattern the compiler synthesizes (derived instances, the
    /// monomorphizer's dispatch cases, newtype selectors); only the
    /// checker's pattern walk records givens and builds the variant directly.
    /// The type equalities this pattern's constructor matches proved
    /// (`MatchGivens::eqs`), an enclosing pattern's before those of the
    /// patterns in its fields.
    pub fn collect_eqs(&self, out: &mut Vec<(Ty, Ty)>) {
        match self {
            TPattern::Constructor { args, givens, .. } => {
                out.extend(givens.eqs.iter().cloned());
                for a in args { a.collect_eqs(out); }
            }
            TPattern::Paren(p) | TPattern::As(_, p) | TPattern::Bang(p) => p.collect_eqs(out),
            TPattern::Tuple(ps) => { for p in ps { p.collect_eqs(out); } }
            TPattern::Var(..) | TPattern::Wildcard | TPattern::LitPat(..) | TPattern::LitEq { .. } => {}
        }
    }

    pub fn ctor(name: String, args: Vec<TPattern>) -> TPattern {
        TPattern::Constructor { name, args, givens: MatchGivens::default() }
    }

    /// Does matching this pattern force its scrutinee to WHNF? `Var` and
    /// `Wildcard` bind lazily, `Paren` is transparent, an as-pattern
    /// forces exactly when its inner pattern does, and everything else
    /// inspects the value (constructor tag, literal compare, deeper
    /// destructuring). THE strictness question every emitter and analysis
    /// asks of a pattern — GHC's top-to-bottom, left-to-right laziness
    /// turns on it.
    pub fn forces_scrutinee(&self) -> bool {
        match self {
            TPattern::Var(..) | TPattern::Wildcard => false,
            TPattern::Paren(inner) => inner.forces_scrutinee(),
            TPattern::As(_, inner) => inner.forces_scrutinee(),
            TPattern::Constructor { .. } | TPattern::LitPat(..) | TPattern::LitEq { .. }
            | TPattern::Tuple(_) | TPattern::Bang(_) => true,
        }
    }

    /// The name this pattern binds to the WHOLE value — a `Var`'s name or
    /// an as-pattern's outer binder (`Paren`-transparent); `None` for
    /// anything that only destructures.
    pub fn top_binder(&self) -> Option<&str> {
        match self {
            TPattern::Var(n, _) => Some(n),
            TPattern::As(n, _) => Some(n),
            // `!x` names the whole value like `x` (and forces it, which
            // `forces_scrutinee` answers).
            TPattern::Paren(inner) | TPattern::Bang(inner) => inner.top_binder(),
            _ => None,
        }
    }

    /// Call `f` on every variable this pattern binds, in source order —
    /// THE enumeration of a pattern's binders (the demand, mono and inline
    /// walkers all need it; each once carried its own copy).
    pub fn for_each_var(&self, f: &mut impl FnMut(&str)) {
        match self {
            TPattern::Var(name, _) => f(name),
            TPattern::As(name, inner) => {
                f(name);
                inner.for_each_var(f);
            }
            TPattern::Wildcard | TPattern::LitPat(..) | TPattern::LitEq { .. } => {}
            TPattern::Constructor { args, .. } => {
                for a in args { a.for_each_var(f); }
            }
            TPattern::Paren(inner) | TPattern::Bang(inner) => inner.for_each_var(f),
            TPattern::Tuple(elems) => {
                for e in elems { e.for_each_var(f); }
            }
        }
    }

    /// The variables this pattern binds, in source order.
    pub fn bound_vars(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.for_each_var(&mut |v| out.push(v.to_string()));
        out
    }
}

#[derive(Debug, Clone)]
pub enum TLiteral {
    Integer(i64),
    /// A too-large-for-i64 integer literal (an `Integer`), kept as its decimal
    /// string; codegen emits `__int_from_decimal`.
    BigInteger(String),
    Number(f64),
    /// A string literal as its decoded BYTE sequence — see `Literal::Str`.
    Str(Vec<u8>),
    Bool(bool),
    Unit,
}
