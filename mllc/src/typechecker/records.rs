//! Records: what a field label means, in the four constructs that use one.
//!
//! A field is a component of a CONSTRUCTOR. `data S = A { v :: Int } | B {
//! w :: Int, v :: Int }` declares `v` as component 0 of `A` and component
//! 1 of `B`, and `Dot` in `Circle { name :: String } | Dot` has no `name`
//! at all. Haskell 2010 defines every record construct by translation to
//! the positional form of the constructor it is used with (§3.15, §3.17.2):
//!
//!   * construction `C { f = e }` is `C e1 … ek` with each `e` at its
//!     field's position in `C` (`record_construction`; for a constructor
//!     declared without field names, whose one form is `C {}`,
//!     `fieldless_construction`);
//!   * the pattern `C { f = p }` is `C p1 … pk`, `p` at the position of `f`
//!     in `C` and `_` everywhere else — so `C {}` matches any value built
//!     with `C`, record constructor or not (`record_pattern`);
//!   * the selector `f` is `\x -> case x of { C1 … y … -> y; … }` over the
//!     constructors that have `f` (`define_selectors`);
//!   * the update `e { f = v }` is `case e of { C1 x1 … xk -> C1 x1 … v …
//!     xk; … }` over the constructors that have every updated field
//!     (`record_update`).
//!
//! All four read ONE table, `Checker::con_record_fields` — a constructor's
//! field names in declaration order — through `field_position`. The
//! translations produce the AST or TIR of the positional form, so no stage
//! after this one knows that a constructor was declared with field names
//! (code generation keeps one fast path of its own, a field read by index,
//! for a field that sits at one position in every constructor of its type:
//! `direct_slot`).

use super::*;

/// How a selector is compiled.
enum Selector {
    /// The field is a component of every constructor of its type, at the
    /// same position: reading it is one table index (the 1-based slot of
    /// the runtime value), whatever the constructor.
    Direct(usize),
    /// The field's position depends on the constructor, or some
    /// constructor lacks it: a function that matches on the constructor.
    Matching(Vec<Clause>),
}

impl Checker {
    /// The position of field `field` among the components of constructor
    /// `con` (0-based, declaration order), when `con` has such a field.
    /// THE (constructor, field) lookup.
    pub(super) fn field_position(&self, con: &str, field: &str) -> Option<usize> {
        self.con_record_fields.get(con)?.iter().position(|f| f == field)
    }

    /// The number of components of constructor `con`.
    fn con_arity(&self, con: &str) -> Option<usize> {
        self.constructors.get(con).map(|info| info.field_types.len())
    }

    /// The error for a label `label` used with constructor `con`, which
    /// has no such field. GHC tells the two cases apart, and so does this:
    /// a label that is a field of something else ("Constructor ‘Circle’
    /// does not have field ‘w’") and a label that is no field ("Not in
    /// scope: ‘zz’"). Import resolution has decided which: a label the
    /// module's scope binds to a field arrives as that field's canonical
    /// name, any other as written (`modules::Rename::field_of`).
    fn no_such_field(&self, con: &str, label: &str) -> DiagnosticKind {
        let con_shown = self.source_name(con).to_string();
        let is_field = self.record_fields.contains_key(label);
        let declared = match self.con_record_fields.get(con) {
            Some(fs) if !fs.is_empty() => format!(
                "'{}' is declared with the field{} {}",
                con_shown,
                if fs.len() == 1 { "" } else { "s" },
                fs.iter().map(|f| format!("'{}'", self.source_name(f))).collect::<Vec<_>>().join(", "),
            ),
            _ => format!(
                "'{con_shown}' is declared without field names, so the one record form \
                 it takes is the empty one, '{con_shown} {{}}', which stands for the \
                 constructor applied to as many wildcards (or, in an expression, \
                 arguments) as it has components"
            ),
        };
        let message = if is_field {
            format!("Constructor '{}' does not have field '{}'", con_shown, self.source_name(label))
        } else {
            format!("Not in scope: record field '{label}'")
        };
        DiagnosticKind::Scope { message, notes: vec![declared] }
    }

    /// The positional application the record construction `con { fields }`
    /// stands for, `con` a constructor declared with the field names
    /// `names` (Haskell 2010 §3.15.2): each field's value at the field's
    /// position in the constructor. Every field has to be given (HASKDIFF:
    /// GHC accepts an omitted lazy field with a warning and leaves it
    /// undefined).
    pub(super) fn record_construction(
        &self,
        con: &str,
        names: &[String],
        fields: &[(String, Expr)],
    ) -> Result<Expr, DiagnosticKind> {
        let mut args: Vec<Option<&Expr>> = vec![None; names.len()];
        for (label, value) in fields {
            match names.iter().position(|n| n == label) {
                Some(i) => args[i] = Some(value),
                None => return Err(DiagnosticKind::Other(format!(
                    "Unknown field '{}' for constructor '{}'",
                    self.source_name(label), con
                ))),
            }
        }
        if let Some(i) = args.iter().position(|a| a.is_none()) {
            return Err(DiagnosticKind::Other(format!(
                "Missing field '{}' in constructor '{}'",
                names[i], con
            )));
        }
        Ok(args.into_iter().flatten().fold(Expr::Con(con.to_string()), |acc, arg| {
            Expr::App(Box::new(acc), Box::new(arg.clone()))
        }))
    }

    /// The positional application the record construction `con { fields }`
    /// stands for, `con` a constructor declared WITHOUT field names. It has
    /// no label to give, so the one form is `con {}`, and §3.15.2 reads it
    /// like any other construction: the constructor applied to all its
    /// components, each one not mentioned being undefined — `Just {}` is
    /// `Just ⊥`, a VALUE of the constructor's type (`case Just {} of Just
    /// _ -> 1` is 1), never the constructor function. Forcing such a
    /// component raises GHC's "Missing field in record construction"; a
    /// STRICT component cannot be left out (§3.15.2: a compile-time error,
    /// GHC's "does not have the required strict field(s)"). GHC warns
    /// about the construction (-Wmissing-fields), and so does this.
    pub(super) fn fieldless_construction(
        &mut self,
        con: &str,
        fields: &[(String, Expr)],
    ) -> Result<Expr, DiagnosticKind> {
        if let Some((label, _)) = fields.first() {
            return Err(self.no_such_field(con, label));
        }
        let arity = self.con_arity(con).unwrap_or(0);
        let shown = self.source_name(con).to_string();
        let strict = self.con_strict_fields.get(con).cloned().unwrap_or_default();
        if strict.iter().take(arity).any(|s| *s) {
            return Err(DiagnosticKind::Scope {
                message: format!("Constructor '{shown}' does not have the required strict field(s)"),
                notes: vec![format!(
                    "'{shown} {{}}' builds a '{shown}' whose components are all left \
                     undefined, and a strict component ('!') is evaluated when the value \
                     is built — so the construction could only fail. Apply '{shown}' to \
                     its arguments instead (GHC rejects this construction too)."
                )],
            });
        }
        if arity > 0 {
            let message = format!("Fields of '{shown}' not initialised");
            let at = self.arising_at;
            let repeated = self.warnings.iter().any(|w| {
                w.span == at && matches!(&w.kind, DiagnosticKind::Other(m) if *m == message)
            });
            if !repeated {
                let ctx = self.ctx_stack.last().cloned().unwrap_or_default();
                self.push_warning_span(
                    DiagnosticKind::Other(message),
                    ctx,
                    at,
                    vec![format!(
                        "'{shown} {{}}' is '{shown}' applied to {arity} undefined \
                         component{}: the value is built, and using a component raises \
                         \"{}\" at run time. GHC accepts the construction with this same \
                         warning (-Wmissing-fields).",
                        if arity == 1 { "" } else { "s" },
                        crate::ast::MISSING_FIELD_FAILURE,
                    )],
                );
            }
        }
        let missing = Expr::App(
            Box::new(Expr::Var(WiredIn::Error.name().to_string())),
            Box::new(Expr::Lit(Literal::Str(crate::ast::MISSING_FIELD_FAILURE.as_bytes().to_vec()))),
        );
        Ok((0..arity).fold(Expr::Con(con.to_string()), |acc, _| {
            Expr::App(Box::new(acc), Box::new(missing.clone()))
        }))
    }

    /// The positional pattern the record pattern `name { fields }` stands
    /// for (Haskell 2010 §3.17.2): the pattern of each named field at the
    /// field's position in the constructor, a wildcard at every other. The
    /// field patterns are taken as they are; `lower_pattern` lowers the
    /// record patterns inside them.
    pub(super) fn record_pattern(
        &self,
        name: &str,
        fields: &[(String, Pattern)],
    ) -> Result<Pattern, DiagnosticKind> {
        let arity = self.con_arity(name).ok_or_else(|| self.unbound_constructor(name))?;
        let mut args: Vec<Option<Pattern>> = vec![None; arity];
        for (label, pat) in fields {
            let pos = self.field_position(name, label)
                .ok_or_else(|| self.no_such_field(name, label))?;
            // The parser rejects a label written twice; two spellings of
            // one field (`px` and `M.px`) meet here.
            if args[pos].is_some() {
                return Err(DiagnosticKind::Other(format!(
                    "Duplicate field name '{}' in record pattern",
                    self.source_name(label),
                )));
            }
            args[pos] = Some(pat.clone());
        }
        Ok(Pattern::Constructor {
            name: name.to_string(),
            args: args.into_iter().map(|a| a.unwrap_or(Pattern::Wildcard)).collect(),
        })
    }

    /// Replace every record pattern in `pat` by its positional pattern. A
    /// record pattern that has none (an unknown constructor, a label that
    /// is no field of it) stays: inference reports it where it stands, with
    /// the context every other pattern error has (`check_pattern`).
    fn lower_pattern(&self, pat: &mut Pattern) {
        if let Pattern::Record { name, fields } = pat
            && let Ok(positional) = self.record_pattern(name, fields)
        {
            *pat = positional;
        }
        match pat {
            Pattern::Var(_) | Pattern::Wildcard | Pattern::LitPat(_) => {}
            Pattern::Constructor { args: ps, .. }
            | Pattern::Tuple(ps)
            | Pattern::Lowered { written: ps, .. } => {
                for p in ps {
                    self.lower_pattern(p);
                }
            }
            Pattern::Record { fields, .. } => {
                for (_, p) in fields {
                    self.lower_pattern(p);
                }
            }
            Pattern::Paren(inner)
            | Pattern::As(_, inner)
            | Pattern::Bang(inner)
            | Pattern::Spanned(_, inner) => self.lower_pattern(inner),
            Pattern::Lazy { .. } => unreachable!("the parser lowers every lazy pattern"),
            Pattern::OpChain(_) => unreachable!("{}", crate::fixity::UNGROUPED),
        }
    }

    /// The record patterns of the whole program become positional
    /// constructor patterns, in place. Runs once every type declaration is
    /// registered (a pattern may use a constructor declared later in the
    /// file or in another module) and before anything reads a pattern.
    pub(super) fn lower_record_patterns(&self, module: &mut Module) {
        module.for_each_pattern_mut(&mut |p| self.lower_pattern(p));
    }

    /// How the selector of `field` is compiled, `None` for a field that
    /// has no selector of this kind: a newtype's (the identity, generated
    /// with the newtype) or one of existential type that is not at one
    /// position (it has no selector at all, and nothing to index).
    fn selector(&self, field: &str, type_name: &str) -> Option<Selector> {
        if self.newtype_types.contains(type_name) {
            return None;
        }
        let cons = self.type_cons.get(type_name)?;
        let sites: Vec<(&String, Option<usize>)> =
            cons.iter().map(|c| (c, self.field_position(c, field))).collect();
        if let Some(slot) = Self::direct_slot(&sites) {
            return Some(Selector::Direct(slot));
        }
        if self.existential_fields.contains_key(field) {
            return None;
        }
        // `f (C1 _ … y … _) = y` per constructor that has the field, and
        // GHC's failure for the constructors that do not.
        const PICKED: &str = "__sel";
        let clause = |pattern: Pattern, body: Expr| Clause {
            patterns: vec![pattern],
            guards: Vec::new(),
            body: Some(body),
            where_binds: Vec::new(),
            span: Span::new(0, 0),
            raw_guards: None,
            operand_cons: Vec::new(),
        };
        let mut clauses = Vec::new();
        for (con, pos) in &sites {
            let Some(pos) = pos else { continue };
            let arity = self.con_arity(con)?;
            let args = (0..arity)
                .map(|i| if i == *pos { Pattern::Var(PICKED.to_string()) } else { Pattern::Wildcard })
                .collect();
            clauses.push(clause(
                Pattern::Constructor { name: (*con).clone(), args },
                Expr::Var(PICKED.to_string()),
            ));
        }
        if sites.iter().any(|(_, pos)| pos.is_none()) {
            clauses.push(clause(
                Pattern::Wildcard,
                Self::runtime_error(&format!(
                    "No match in record selector {}",
                    self.source_name(field),
                )),
            ));
        }
        Some(Selector::Matching(clauses))
    }

    /// The runtime slot of a field that every one of its type's
    /// constructors has at the same position: a single-constructor value
    /// is the table of its components, a value of a type with several
    /// constructors carries its tag in slot 1 and the components after it.
    fn direct_slot(sites: &[(&String, Option<usize>)]) -> Option<usize> {
        let first = sites.first()?.1?;
        if sites.iter().any(|(_, pos)| *pos != Some(first)) {
            return None;
        }
        Some(if sites.len() == 1 { first + 1 } else { first + 2 })
    }

    /// `error "msg"`, as the compiler writes it after import resolution.
    fn runtime_error(msg: &str) -> Expr {
        Expr::App(
            Box::new(Expr::Var(WiredIn::Error.name().to_string())),
            Box::new(Expr::Lit(Literal::Str(msg.as_bytes().to_vec()))),
        )
    }

    /// Define the selector of every record field of a data type: the list
    /// of fields code generation reads by index, and, appended to
    /// `functions`, the selectors that match on the constructor — checked
    /// like a function the program wrote, at the type the field was
    /// registered with. In name order: the accessors' and functions' slots
    /// in the emitted program follow it, and `record_fields` is a HashMap.
    pub(super) fn define_selectors(&mut self, functions: &mut Vec<TFunction>) -> Vec<(String, usize)> {
        let mut fields: Vec<(String, String)> = self.record_fields.iter()
            .map(|(f, t)| (f.clone(), t.clone()))
            .collect();
        fields.sort();
        let mut direct = Vec::new();
        for (field, type_name) in fields {
            match self.selector(&field, &type_name) {
                Some(Selector::Direct(slot)) => direct.push((field, slot)),
                Some(Selector::Matching(clauses)) => {
                    let Some(scheme) = self.env.lookup(&field).cloned() else { continue };
                    if let Some(tfun) = self.check_function(&field, &clauses, &scheme.ty) {
                        functions.push(tfun);
                    }
                }
                None => {}
            }
        }
        direct
    }

    /// The record update `expr { updates }` (Haskell 2010 §3.15.3).
    pub(super) fn record_update(
        &mut self,
        expr: &Expr,
        updates: &[(String, Expr)],
        env: &TypeEnv,
    ) -> Result<(TExpr, Ty, Subst), DiagnosticKind> {
        // The type is the one the first field belongs to; every other
        // field has to be a field of the same type, and none twice.
        let unknown = |f: &str| DiagnosticKind::Other(format!("Unknown record field '{f}'"));
        let first_field = &updates[0].0;
        let type_name = self.record_fields.get(first_field)
            .ok_or_else(|| unknown(first_field))?
            .clone();
        for (i, (field, _)) in updates.iter().enumerate() {
            let field_tn = self.record_fields.get(field).ok_or_else(|| unknown(field))?;
            if *field_tn != type_name {
                return Err(DiagnosticKind::Other(format!(
                    "Field '{}' belongs to type '{}', not '{}'",
                    field, field_tn, type_name
                )));
            }
            if updates[..i].iter().any(|(f, _)| f == field) {
                return Err(DiagnosticKind::Other(format!(
                    "Duplicate field name '{}' in record update",
                    self.source_name(field),
                )));
            }
            if let Some(con) = self.existential_fields.get(field) {
                // The new value's type would have to match a type
                // that was erased when the record was packed —
                // unknowable. Rebuild the record with its
                // constructor instead.
                return Err(DiagnosticKind::Other(format!(
                    "Field '{}' of constructor '{}' has an existential type and cannot be record-updated: the type the new value must have was erased when the record was packed, so there is nothing to check the new value against. Rebuild the value with '{}' instead",
                    field, con, con)));
            }
        }

        // The constructors the update applies to: those that have every
        // updated field, each with the fields' positions in it.
        let cons = self.type_cons.get(&type_name).cloned().unwrap_or_default();
        let sites: Vec<(String, Vec<usize>)> = cons.iter()
            .filter_map(|con| {
                let positions: Option<Vec<usize>> = updates.iter()
                    .map(|(f, _)| self.field_position(con, f))
                    .collect();
                Some((con.clone(), positions?))
            })
            .collect();
        if sites.is_empty() {
            return Err(DiagnosticKind::Scope {
                message: format!(
                    "No constructor of '{}' has all these fields: {}",
                    self.source_name(&type_name),
                    updates.iter()
                        .map(|(f, _)| format!("'{}'", self.source_name(f)))
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
                notes: vec![
                    "a record update rebuilds the value with the constructor it has, so \
                     the fields of one update must all be fields of one constructor; \
                     update them in separate steps, or match on the constructor."
                        .to_string(),
                ],
            });
        }

        // A data type with one constructor: the value is the table of its
        // components, and the update is a copy of that table with the
        // updated slots replaced — `TExprKind::RecordUpdate`, which code
        // generation writes as exactly that (and, for a `LuaDict` record,
        // as the copy of a table keyed by field name).
        if cons.len() == 1 && !self.newtype_types.contains(&type_name) {
            let (con, positions) = &sites[0];
            let num_fields = self.con_arity(con).unwrap_or(0);
            let (rec_te, rec_ty, mut subst) = self.infer_expr(expr, env)?;
            // The typing of the Report's translation, `case e of C x1 … xk
            // -> C x1 … v … xk`, read off the CONSTRUCTOR: the record has
            // the constructor's result type at one instantiation of the
            // type's variables and the update's value at another; a
            // component that is kept has one type in both, and a new value
            // has its field's type in the second. So an update may change
            // the type — `(T 1 2) { val = "s" }` — in the variables that
            // only updated fields mention, as in GHC. (The field's selector
            // in the environment once served here; a local variable
            // spelled like the field — `let px = 50 in p { px = px }` —
            // shadows it there, and the new value was then typed in
            // isolation: a literal defaulted to Integer inside an Int
            // field.)
            let info = self.constructors.get(con).cloned()
                .ok_or_else(|| self.unbound_constructor(con))?;
            let instantiate = |checker: &mut Self| {
                let mut tv_map = HashMap::new();
                for tv in &info.type_vars {
                    tv_map.insert(tv.clone(), checker.fresh_var("_u"));
                }
                Subst::from_map(tv_map)
            };
            let (before, after) = (instantiate(self), instantiate(self));
            // A record that is not of the constructor's type is what is
            // wrong; a new value of the wrong type, below, is.
            let s = self.unify(&rec_ty.apply_subst(&subst), &info.result_type.apply_subst(&before))
                .inspect_err(|_| self.blame(expr.fault()))?;
            subst = subst.compose(&s);
            for (i, field_ty) in info.field_types.iter().enumerate() {
                if positions.contains(&i) {
                    continue;
                }
                let s = self.unify(
                    &field_ty.apply_subst(&before).apply_subst(&subst),
                    &field_ty.apply_subst(&after).apply_subst(&subst),
                )?;
                subst = subst.compose(&s);
            }
            let mut typed_updates = Vec::new();
            for ((field_name, field_expr), pos) in updates.iter().zip(positions) {
                let env2 = env.applied(&subst);
                let (te, val_ty, s) = self.infer_expr(field_expr, &env2)?;
                subst = subst.compose(&s);
                let field_ty = info.field_types[*pos].apply_subst(&after);
                let s = self.unify(&field_ty.apply_subst(&subst), &val_ty.apply_subst(&subst))
                    .inspect_err(|_| self.blame(field_expr.fault()))?;
                subst = subst.compose(&s);
                typed_updates.push((field_name.clone(), pos + 1, te));
            }
            let result_ty = info.result_type.apply_subst(&after).apply_subst(&subst);
            return Ok((TExpr::new(TExprKind::RecordUpdate {
                record: Box::new(rec_te),
                updates: typed_updates,
                num_fields,
            }, result_ty.clone()), result_ty, subst));
        }

        // Every other type — several constructors, or a newtype, whose
        // value is its one component — by the Report's translation:
        //
        //   let v1 = e1; … in case expr of
        //     C1 x1 … xk -> C1 x1 … v1 … xk      (per constructor in `sites`)
        //     _          -> error "…"            (when a constructor is not)
        //
        // The new values are bound once, outside the match, so each is
        // written once whatever the number of constructors, and stays as
        // lazy as a constructor argument is.
        let value = |i: usize| format!("__upd_v{i}");
        let kept = |i: usize| format!("__upd_x{i}");
        let mut branches = Vec::new();
        for (con, positions) in &sites {
            let arity = self.con_arity(con).unwrap_or(0);
            let updated = |i: usize| positions.iter().position(|p| *p == i);
            let args = (0..arity)
                .map(|i| match updated(i) {
                    Some(_) => Pattern::Wildcard,
                    None => Pattern::Var(kept(i)),
                })
                .collect();
            let body = (0..arity).fold(Expr::Con(con.clone()), |acc, i| {
                // The variable that holds a new value stands for that
                // value, at its position: a value of the wrong type is
                // reported where the update wrote it.
                let arg = match updated(i) {
                    Some(u) => match updates[u].1.start() {
                        Some(at) => Expr::Var(value(u)).at(at),
                        None => Expr::Var(value(u)),
                    },
                    None => Expr::Var(kept(i)),
                };
                Expr::App(Box::new(acc), Box::new(arg))
            });
            branches.push(CaseBranch {
                pattern: Pattern::Constructor { name: con.clone(), args },
                guards: Vec::new(),
                body: Some(body),
            });
        }
        if sites.len() < cons.len() {
            branches.push(CaseBranch {
                pattern: Pattern::Wildcard,
                guards: Vec::new(),
                body: Some(Self::runtime_error("Non-exhaustive patterns in record update")),
            });
        }
        let binds = updates.iter()
            .enumerate()
            .map(|(i, (_, e))| LocalDef::new(value(i), Vec::new(), e.clone()))
            .collect();
        let desugared = Expr::Let {
            binds,
            body: Box::new(Expr::Case { scrutinee: Box::new(expr.clone()), branches }),
        };
        self.infer_expr(&desugared, env)
    }
}
