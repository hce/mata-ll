# mata-ll Compiler Internals

A map of how `mllc` turns a `.mll` source file into Lua, written so the
internals can be picked up and maintained without re-deriving them from
scratch. It documents the *why* and the invariants, not just the *what* —
the code is the source of truth for the *what*.

> Drafted by reading the code at commit `e1d2bdf`. Where it disagrees with
> the code, the code wins — fix this file. Section anchors use
> `file.rs:function` so they stay clickable as line numbers drift.

---

## 1. The pipeline at a glance

Everything is orchestrated by `mllc/src/lib.rs:compile`. The stages, in order:

| # | Stage | Entry point | Input → Output |
|---|-------|-------------|----------------|
| 1 | Lex | `lexer::lex` | source text → `Vec<Token>` |
| 2 | Parse | `parser::parse` | tokens → `ast::Module` (infix expressions, patterns and types still flat: `Expr::OpChain`, `Expr::Section`, `Pattern::OpChain`, `Type::OpChain`) |
| 3 | Resolve imports | `modules::ModuleLoader::resolve_imports` | module → module (imported decls merged, every reference bound to a canonical name — the program's in its module's scope, the compiler's own to their Prelude entities —, operator chains grouped; see §9) |
| 4 | Prepend prelude | `parse_prelude` + merge in `compile` | → single `ast::Module` |
| 5 | Desugar do-notation | `desugar::desugar_module` | AST → AST |
| 6 | Type check | `typechecker::Checker::check_module_with_local_start` | AST → **TIR** (`tir::TModule`); its last step, `strict_fields::lower`, writes the evaluation of strict constructor fields into the TIR (below) |
| 7 | Monomorphize | `mono::Monomorphizer::run` | TIR → TIR (specialized) |
| 8 | Verify | `verify::check` | TIR → TIR (unchanged; errors if an invariant is violated) |
| 9 | Constant fold | `fold::fold_module` | TIR → TIR |
| 10 | Erase newtype constructors | `newtype_erase::erase` | TIR → TIR (every saturated `N e` of a newtype constructor `N` becomes `e`, so the later passes weigh the expression that is computed) |
| 11 | Split deep expressions | `split::split_module` | TIR → TIR (sub-expressions past the host parser's nesting and register budgets hoisted into `let`s; see §7a) |
| 12 | Dead-code elimination | `dce::eliminate` | TIR → TIR (unreachable functions dropped) |
| 13 | Codegen (+ demand analysis) | `codegen::generate` | TIR → Lua source `String` |

Two ordering facts that are easy to get wrong and matter:

- **Demand (strictness) analysis is not a top-level stage.** It runs
  *inside* codegen: `codegen::generate` (`codegen/mod.rs`) calls
  `crate::demand::analyze(module)` first and stores the result in
  `cg.demand_info`. So it sees the *monomorphized, folded* TIR.
- **Constant folding runs after monomorphization on purpose.** Before mono,
  `==`, `<`, `<>` etc. are unresolved typeclass methods. After mono they are
  concrete functions (`eq_Integer`, `ord_gt__Number`, `semigroup_String`),
  which `fold.rs` pattern-matches as `App(App(Var(name), lhs), rhs)` and
  reduces. Folding earlier would miss most opportunities.

- **Layout is one property of the parser's token stream.** The lexer marks
  every line start with `Indent(n)`, `n` the line's indentation, and
  decides nothing. The parser keeps the innermost layout context
  (`Parser::layout`, a `Layout`): the column of the implicit block whose
  items it is reading (the module's declarations, a class/instance body,
  a GADT's constructors, a type family's equations, a `where`/`let`
  group, a `do` block, a `case`'s alternatives) or none (the module
  header, and the inside of any `{ … }` — a block written with explicit
  braces as much as a record's). Its token access (`peek`,
  `advance`, `at`, `expect`, `nth`) reads a mark indented PAST the block's
  column as whitespace (Haskell 2010 §10.3's continuation case), so no
  parse site knows that a construct may span lines; `advance` on a `{`
  pushes the context onto `Parser::brace_stack` and makes it `Explicit`
  until the matching `}` (§10.3's context 0 on every brace, record braces
  included — parentheses and brackets get none). A mark AT the column
  is the block's `;`, one LEFT of it the block's `}`; only the block
  loops read them (`skip_separators`, `at_block_end`), and the `}` stays
  in the stream for the enclosing context, which reads it as its own
  continuation, separator or closer — the report's `L` re-reading `<n>`
  against the outer context. A laid-out block's items are parsed
  under `in_layout(Layout::Block(col), …)` (one place: `block_items`),
  which restores the enclosing
  context on success and failure alike, and a `Checkpoint` carries the
  context so a failed speculative parse never leaves an inner block's
  column in force. A line whose first token no item of the block can
  begin with closes the block (the parse-error(t) rule) and the token
  belongs to the enclosing construct; a token nothing open can take is
  `parse error on input 't'` (`parse_error_on_input`, `err_expected`),
  with a note stating the rule and the column.

- **A qualified name is one lexeme.** Haskell 2010 §2.4 makes `M.x`,
  `M.Just`, `Data.Map.Map` and `O.<+>` single tokens (`qvarid`, `qconid`,
  `qvarsym`, `modid → {conid .} conid`), and so does `lexer::lex`: after
  a constructor name, a `.` glued to a following name joins it — a conid
  extends the module path, a varid closes `Token::QualIdent`, a symbol
  run closes `Token::QualOperator`, all under maximal munch
  (`lex_qualifier_tail`). The dot stays the composition operator with a
  space on either side (`Just . f`, `Just .f`), before a digit or a
  bracket (`(Just.)` is a left section), before a keyword (`M.where`),
  a reserved operator (`M.->`) or a comment (`M.--`); a lowercase head
  is never a module (`r.field` stays the parser's field access). This is
  the whole mechanism — the parser consumes the three tokens wherever a
  name may be referred to (atoms, infix chains, sections, backticks,
  patterns, types, record construction, module headers and imports,
  whose dotted names arrive as one `QualUpperIdent`) and refuses them
  wherever a name is bound (`qualified_binder_error`: GHC's "Qualified
  name in binding position"; a qualified signature and a qualified
  fixity declaration have their own errors). Import resolution sees the
  spelling as written, `Rename::v`/`t`/`c` look it up in the alias
  tables, and a qualified spelling nothing answers is unbound with the
  reason (`Rename::unbound_qualified`: the alias's modules do not export
  the name / no import declares the alias). Consequences GHC shares:
  `Just.f` is the qualified name `Just.f`, `[Monday..]` is the qualified
  operator `Monday..` (write `[Monday ..]`), and an import alias may
  share its spelling with a data constructor — `M.f` and `f M` never
  meet. Until 2026-11 the qualified-identifier case was assembled in the
  parser from adjacent tokens, the lowercase case by collapsing the
  field-access shape `App(Var <field f>, Con M)` in import resolution,
  and the operator case did not exist (the lexer had glued `.<+>` into
  one operator), which cost `O.<+>`, `` `O.plus` `` and the alias that
  shares a constructor's name.

- **There is one block, delimited three ways.** §10.3 defines layout
  as the insertion of `{`, `;` and `}`, so a block written with those
  tokens and a laid-out one are the same production, and the parser
  has one reader for it. `Parser::open_block`, called after a layout
  keyword (`where`, `let`, `do`, `of`), answers how the block is
  delimited — `Block::Braces` (the next token is `{`, on this line or a
  later one at any column; it is consumed, and `advance` makes the
  context `Explicit` until the matching `}`), `Block::Implicit(col)`
  (the column of the next token) or `Block::Empty` — and
  `Parser::block_items` reads the items of all three with ONE loop
  (`block_loop`) and the construct's item reader, a closure that reads
  one item and says whether there was one: separators
  (`skip_separators`), an item, then a separator or the end. The
  delimitations differ only in what the end is. A laid-out block ends
  at a line indented less, at the end of the file, and by the
  parse-error(t) rule — a token no item begins with (the closure's
  `Ok(false)`), a closer of an enclosing construct (`at_block_closer`),
  or any token that follows a complete item without a separator; the
  token is left for the enclosing construct. An explicit block ends at
  its `}` and nowhere else (`close_braces`: anything else there is
  "parse error on input", with a note naming the `{`; the end of the
  file is GHC's "possibly incorrect indentation or mismatched
  brackets"). Eight constructs go through `block_items` — a GADT's
  constructors, class and instance bodies (`open_body_block`), a
  family's equations, the local declarations of `where`/`let` (one
  reader for a function's `where`, an alternative's, a let-expression,
  a do-`let`, a guard's and a comprehension's `let`), `case`, `do`, and
  the module's body in braces; the laid-out module calls `block_loop`
  itself, because it alone recovers from a failed item and reads on
  (in braces no line stands at a known column, so there the first
  error is the report). Until 2026-12 these were nine hand-written
  loops — eight laid-out ones and the braces of `case`, the only
  explicit form there was — and no loop
  asked for a separator after an item — `where a +++ b = a + b infixl 6
  +++` read two items. Nesting needs no rule of its own: the context
  is a single value that `advance` suspends at `{` and `in_layout`
  restores, so a laid-out block inside braces has whatever column its
  first item has (§10.3's context 0), and braces inside a laid-out
  block hide every line start up to their `}`.

- **A block may be empty, and a body may be absent.** `open_block`
  answers `Block::Empty` when the token after a layout keyword is not
  indented past the enclosing block — §10.3's `{}` — and every block
  construct takes that as "no items" (a `let` group included: `let in
  e`, and a do-`let` followed by the block's next line, bind nothing). Three productions rest on it
  (2026-11): the body of a class or instance is the block after `where`
  *if there is one* (`Parser::open_body_block`; `instance C T`,
  `instance C T where` and `where` on its own line are one declaration,
  and a token that continues a `where`-less head is reported there with
  the reason); a data declaration reads constructors only after an `=`
  (`data Void` has an empty `constructors` list, which `data V where`
  already produced); and a `case` keeps whatever alternatives its block
  holds, none included. A syntax error on a
  line that follows a line-ending `case … of` gets a note saying that
  the case is empty and why (`empty_case_note`), since the token GHC and
  mata-ll both stop at (`->`) says nothing about indentation.

- **A right-hand side has one grammar and one lowering.** Haskell 2010
  writes it twice — §4.4.3 `rhs → = exp [where decls] | gdrhs [where
  decls]` for a declaration, §3.13 `alt → pat -> exp [where decls] | pat
  gdpat [where decls]` for a case alternative — and the two differ in
  one token. `Parser::parse_rhs(sep, …)` reads both: the guard chain
  (`parse_guard_chain`, which always took the separator), else `sep` and
  a body, then `parse_where`. It returns an `Rhs` (body, or a
  `GuardChain` that is `Plain` when every qualifier is boolean and `Raw`
  when one binds) and the `where` group. `parse_case_alt` is the
  pattern, `parse_rhs(&Token::Arrow, …)`, and `under_patterns` for the
  pattern's lazy selectors; until 2026-11 it was a reader of its own
  that knew no `where`, so the keyword — a block closer in the
  alternatives' loop — ended the case and the enclosing equation took
  the block.

  The three users of a right-hand side with fall-through reduce to one
  shape, `MatchRow { patterns, rhs, where_binds }`, and one lowering,
  `lower_match_rows(params, rows, exhausted)`: over variables holding
  the matched values, each row re-matches its patterns
  (`pg_match_var`), runs its guards (`guard_chain_expr` for a `Raw`
  chain, `pg_plain_guards` for a `Plain` one) and jumps on failure to a
  lazily let-bound JOIN POINT (`pg_join`, `ast::JOIN_POINT_PREFIX`)
  holding the rows after it. The row's `where` group is a `let` INSIDE
  the pattern match and AROUND the whole guard chain (`wrap_where` →
  `let_in`, which also puts a strict binding's `seq` before the first
  guard). That placement is the scoping rule and the evaluation rule at
  once: the bindings see the pattern's variables, every guard and body
  sees the bindings, a binding is a thunk created once per match and
  forced by whichever guard reads it first, and the join point — bound
  outside the match — is the next alternative, to which the bindings do
  not exist (§3.17.3 (c)). Top-level clause groups with a pattern guard
  (`desugar_pattern_guard_clauses`) and local equations
  (`lower_local_equations`) reach it through `collapse_match_rows`;
  case alternatives through `desugar_case_alts`.

  What `desugar_case_alts` keeps as a `CaseBranch` is exactly what
  codegen's match compiler can express: a body (its `where` group a
  `let` around it) or a `Plain` chain with no `where` group. A
  `CaseBranch` has no place for bindings that scope over SEVERAL guard
  conditions, and writing them into each guard would evaluate them once
  per guard; so from the first alternative with a `Raw` chain, or with a
  guard chain under a non-empty `where` group, the alternatives become
  one catch-all branch over the scrutinee (`__pgs_N`) holding the
  lowered rows. Nothing after the parser knows an alternative's `where`
  group: the checker, demand analysis, the WHNF mirrors and the emitter
  see `let`, `if`, `case` and a join point, the shapes pattern guards
  already produced.

  The coverage check must judge the rows the program wrote, and after
  this lowering the checker holds a row of variables in their place. So
  the variables carry the rows: the parameters of a top-level group's
  collapsed clause and the pattern of a case's catch-all branch are
  `Pattern::Lowered { binder, written }` — the fresh variable, and the
  column of patterns the lowered rows wrote at that position
  (`written_columns`). To everything that matches, types or compiles a
  pattern the node is the variable (`for_each_var` names the binder
  only, `check_pattern` gives `TPattern::Var`, the typed tree never
  holds it); the walks that rewrite patterns before the checker reads
  them rewrite `written` with the rest (module resolution names its
  constructors and groups its infix chains, `lower_record_patterns`
  makes its record patterns positional); and the one reader of
  `written` is the coverage check (`coverage::written_rows`, §6). Until
  2026-12 the collapsed row was plain variables, and a group with a
  pattern guard was complete to the checker whatever it left out. A
  local function's collapsed equation (`lower_local_equations`: the
  equations from the first guarded one that is not the last) is written
  the same way, so no lowering ahead of the checker hides a pattern a
  function definition wrote.
  A top-level function clause is the one right-hand side that is NOT
  lowered when it has plain guards and a `where` group: `Clause` carries
  `where_binds` to the emitter, which opens the group before the guards
  (`where_binds_stmts`).

- **A written `;` is the layout `;`.** §10.3 only adds tokens, so a `;`
  in the source separates the items of the block it stands in.
  `Parser::at_separator` answers yes for a line-start mark at an
  implicit block's column and for `Token::Semicolon` under any context
  — inside braces the written `;` is the only separator there is — and
  `skip_separators`, the first thing the block loop does, consumes
  either. The `;` goes to the INNERMOST block, which is GHC's
  reading and surprises in one-line code (`case x of { 1 -> do a; _ ->
  b }`): `skip_separators` records each written `;` an inner block took
  (`Parser::block_semicolons`), and a syntax error later on that line
  gets a note naming it (`inner_semicolon_note`).

- **`\` is a symbol character.** An operator lexeme is the maximal run
  of `is_operator_char` (Haskell 2010 §2.2's `symbol`, backslash
  included), and a reserved operator is a run spelled exactly like it:
  the one operator arm of `lexer::lex_with_pragmas` maps the run `\` to
  `Token::Backslash` the way it maps `->` to `Token::Arrow`. So `\\`,
  `/\`, `$\` are `Token::Operator`, `M.\\` is a `QualOperator`
  (`lex_qualifier_tail` shares the predicate; `\` alone is in
  `is_reserved_op`), `--\` is no comment (`is_line_comment_start`), and
  `\x`, `\(`, `\_` start lambdas only because their next character is no
  symbol. A lambda backslash glued to a symbol (`\~p`, `$\x`) is GHC's
  parse error too; `glued_backslash_note` names the operator the run
  became. A leading `@` is still cut out of a run before the operator
  arm (HASKDIFF). The emitter needs nothing: `names::operator_word` has
  a word for the character (`bslash`), so `\\` is
  `_usr_bslash__bslash_` under the same injective scheme as every
  operator.

- **A declaration has one grammar, wherever it stands.** Haskell 2010
  §4.4.3 gives every declaration group the same `decl → gendecl |
  (funlhs | pat) rhs`, and `parser.rs` has one reader for its head,
  `parse_decl_head`, called by the top level (`parse_binding_decl`), by
  `where` and `let` groups (`parse_local_decls`, the one loop behind
  `parse_where` and `parse_let_binds`), and by class and instance bodies.
  It returns a `DeclHead`: the names of a signature (`vars ::`, a `var`
  an identifier or a parenthesised operator), a `FunLhs` (the function
  being defined and its parameter patterns, from any of `var apat…`,
  `pat varop pat`, `( funlhs ) apat…`), or the pattern of a pattern
  binding. The operands of an infix head are read by the pattern parser
  itself (`parse_pattern`), so a head's operands are whatever a pattern
  is and the one operator the pattern parser leaves is the name being
  defined — GHC's `isFunLhs` decides the same way. What follows the head
  is `parse_rhs` (`= e` or guards, then `where`) for every group — and
  for a case alternative, below. Until
  2026-11 there were five hand-written head parsers, each a subset: the
  top level read `ident op atom`, class and instance bodies additionally
  a parenthesised left operand, `where` and `let` groups a name and
  atoms (no operator at all, so a local `(<+>) :: T` line fell out of
  the block and was at one time read as a TOP-LEVEL declaration), and a
  pattern binding existed as a tuple in `let` and `where` only.

  Three things about a head are not syntax and are decided later.
  (1) An operand that is an infix-constructor pattern without
  parentheses (`x : xs +++ ys`) is an operand only if the constructor
  binds tighter than the operator being defined — a question of that
  operator's fixity, which may be declared below the definition or
  belong to another module's class. The parser records such operands
  (`Clause::operand_cons`, `LocalDef::operand_cons`, an
  `ast::HeadOperand` each) and `Rename::check_head_operands` applies
  GHC's `checkPrecMatch` once the fixity is known. (2) A local group's
  fixity declarations are attached to the group's bindings when the
  group closes (`close_local_group` → `attach_local_fixities`, next to
  the signatures; `LocalDef::fixity`), and module resolution reads them
  from there (below). (3) A top-level pattern binding lowers to value
  bindings — a scrutinee `__pat_N` holding the MATCH (`case e of pat ->
  (v1, …, vn)`, with the "Non-exhaustive patterns in pat" alternative
  for a pattern that can fail) and one selector per variable — and the
  scrutinee needs a type signature like every top-level binding; it is
  the tuple of the variables' signatures, which `parse_module` writes
  when the file is read (`top_pattern_signatures`). Checking the match
  against that signature is what types the pattern and the right-hand
  side from the variables' declared types. A local pattern binding
  keeps the older lowering (`pattern_binding_defs`: the scrutinee holds
  the right-hand side, each selector re-matches the pattern), which
  needs no signature because local bindings are inferred. Both are lazy
  by construction: nothing matches until a selector is demanded.

- **Strictness annotations are three mechanisms, each in one place.**
  A program says when a value is evaluated with a lazy pattern `~p`, a
  bang pattern `!p` (and the strict binding `let !x = e`), or a strict
  constructor field `!T`.

  *The lexer decides what a `!` or `~` is* (`lexer::prefix_occurrence`,
  GHC's operator-whitespace rule): a PREFIX occurrence — not preceded by
  a closing token, directly followed by an opening one — is
  `Token::Bang` / `Token::Tilde`, every other occurrence the operator
  `Operator("!")` / `Operator("~")` as before. The parser never looks at
  spacing: the pattern grammar takes the two tokens as atom prefixes
  (`parse_pattern_atom_inner`), a data declaration takes `Bang` in front
  of a field type (`strictness_flag`; a GADT signature's arrows collect
  the flags through `Parser::gadt_strict`), and an expression that meets
  either reports GHC's "Bang pattern in expression context"
  (`annotation_in_expression`).

  *A lazy pattern exists only inside the parser.* `Pattern::Lazy` is
  built by the pattern parser and removed by the construct that binds
  the pattern, through one function, `take_lazy_patterns`: the node
  becomes a fresh variable (`ast::LAZY_PATTERN_PREFIX`) and the
  variables of `p` become lazy selectors over it (`pattern_selectors` —
  the same `case v of p -> x` bindings a local pattern binding's
  variables are, and Haskell 2010 §3.17.3's own definition of `~p`).
  Each construct puts that group in the scope its pattern variables
  have: an equation and a case alternative prepend it to their `where`
  group (`under_patterns`; the `where` group scopes over guards and
  bodies, and a `where` binding of the same name shadows the pattern's
  variable, whose selector is dropped), a lambda wraps the body in a
  `let`, a `<-` statement, a generator and a pattern guard are followed
  by a `let`, and a pattern binding adds the selectors to its own
  group. Because the position is a plain
  variable afterwards, nothing downstream has a lazy-pattern case and
  nothing can get it wrong: a variable forces nothing, cannot fail, and
  is irrefutable to the exhaustiveness check, the do-bind `MonadFail`
  decision, the entry-force rule and the clause-column forcing. (A lazy
  pattern that binds no variable keeps one binding nothing demands, so
  the type checker still sees the match.)

  *A bang pattern is a pattern node all the way down*
  (`ast::Pattern::Bang`, `tir::TPattern::Bang`), because its evaluation
  has a POSITION in the left-to-right, top-to-bottom match that no
  rewrite into guards or `seq` preserves (`f !x 0 = 1; f x n = 2` must
  evaluate `x` although the first equation then fails on its second
  column). It answers the one forcing predicate, `forces_scrutinee`,
  with yes, so every decision built on that predicate — the demand row,
  the entry force and its site-forced upgrade, `match_scrutinee`,
  `field_path`, the `case` scrutinee's entry force — treats `!x` like a
  constructor pattern; `pattern_cannot_fail` and the exhaustiveness
  check look through it. The match emitter adds one thing
  (`push_bang_cond`): when the inner pattern does not force by itself
  (`!x`, `!_`), the bang contributes the forced scrutinee as a conjunct
  of the clause condition, at its position. Unlike a tuple's or
  record's force conjunct its value may be any value — `false` and
  `nil` are `False`, `Nothing` and `[]` — so it is emitted as
  `(__force(p) or true)` (`Cond::Force::truthy`). A strict BINDING is
  not a pattern matter: `LocalDef::strict` marks it, and the one place a
  binding group meets its scope (`ast::Expr::let_in`, used by the
  parser's `let_in` and by `desugar.rs` for a do-`let`) wraps the scope
  in `seq` per strict binding — GHC's translation; an equation that
  keeps its guards as guards gets the `seq` in its body or its first
  guard's condition (`force_strict_where`). `let !p = e` with a
  non-variable pattern adds a strict binding that performs the match
  (`local_pattern_binding`).

  *A record construct is the positional form of its constructor*
  (`typechecker/records.rs`). A field is a component of a CONSTRUCTOR:
  `data S = A { v :: Int } | B { w :: Int, v :: Int }` has `v` at
  position 0 of `A` and position 1 of `B`. The checker keeps one table,
  `con_record_fields` (constructor → its field names in declaration
  order; a newtype's record constructor included), read through
  `field_position(con, field)`, and the four record constructs are the
  Report's translations over it (§3.15, §3.17.2):
  - *Construction* `C { f = e }` → `C e1 … ek` (`record_construction`,
    called for `Expr::RecordCon` in `infer.rs`; every field has to be
    given). A constructor declared WITHOUT field names has one such
    form, `C {}`, and §3.15.2 gives it the same reading: `C` applied
    to all its components, each one not mentioned undefined
    (`fieldless_construction`: the saturated application to `error
    "Missing field in record construction"` thunks —
    `ast::MISSING_FIELD_FAILURE`, GHC's text — with GHC's
    -Wmissing-fields warning; a strict component, read from
    `con_strict_fields`, is GHC's "does not have the required strict
    field(s)"). It is a value of the constructor's type; it was the
    bare constructor, a function, for any arity above zero.
  - *Pattern* `C { f = p }` → `C p1 … pk`, `_` for every field not
    named, so `C {}` is `C _ … _` for any constructor
    (`record_pattern`). The parser reads the form as one alternative of
    the atomic pattern (`parse_record_pattern`; `Pattern::Record` keeps
    labels as written, a pun `C { f }` is `f = f`), resolution binds the
    labels, and `lower_record_patterns` rewrites the whole program's
    patterns in place right after pass 1 (`ast::Module::
    for_each_pattern_mut` is the enumeration of where a pattern stands)
    — BEFORE anything reads a pattern, so exhaustiveness, inference, the
    match compiler, demand and codegen see constructor patterns only. A
    record pattern that has no positional form (unknown constructor, a
    label that is no field of it) is left in place and reported by
    `check_pattern`, which calls the same function and so gets the
    clause's context and span; the coverage check counts it as a
    catch-all. The one earlier reader, `desugar.rs`'s irrefutability
    test for do-binds (it runs before the checker), asks the constructor
    and the field patterns, which needs no positions.
  - *Selector*: `define_selectors` classifies every field. A field at
    one position in EVERY constructor of its type is read by index
    (`TModule::record_accessors`, codegen's inline fast path — the only
    record knowledge left after the checker). Any other field — a
    different position per constructor, or missing from one — gets an
    ordinary function `f (C1 _ … y … _) = y; …; f _ = error "No match in
    record selector f"`, synthesized as AST clauses and checked by
    `check_function` at the selector's registered type.
  - *Update* `e { f = v }` (`record_update`): for a `data` type with one
    constructor, `TExprKind::RecordUpdate` (codegen copies the table and
    overwrites slots; a `LuaDict` record by key), typed as the match it
    stands for — two instantiations of the constructor, kept fields
    equal in both — so the type may change where only updated fields
    mention a variable. For every other type (several constructors, or a
    newtype, which has no table) the translation itself: `let v = … in
    case e of { C1 x1 … xk -> C1 x1 … v … xk; …; _ -> error
    "Non-exhaustive patterns in record update" }` over the constructors
    that have every updated field, inferred as that expression.
  Before 2026-11 there was a second table, one slot index per field
  NAME (last constructor wins), behind the selectors and the update:
  `v (A 1)` read slot 3 of a two-slot table, and an update copied
  `1..number of field names of the type` slots, dropping a component of
  a tagged value.

  *A strict field is written into the TIR as the report defines it.*
  `strict_fields.rs` runs as the last step of type checking, over user
  code and every derived instance, and rewrites each expression
  occurrence of a strict constructor (`TConstructor::strict`) — a
  saturated or partial application spine, the bare constructor, a
  record update of a strict field — into `seq`s over let-bound
  arguments around the raw constructor application (§4.2.1's ``P x = x
  `seq` P' x``; a partial application becomes a lambda over the missing
  fields, with the given arguments let-bound outside it). From there on
  the program contains only lazy constructors and ordinary `seq`s. This
  is deliberately not a codegen property: the backend's analyses treat
  a constructor application as a value that is cheap to build and
  already in WHNF (`is_cheap`, `expr_yields_whnf`, the folder's
  known-constructor matches, the inliner), and each of them would have
  needed the exception; the demand analysis reads the `seq` instead and
  evaluates a cheap argument in place. Not yet used: that a field READ
  from a strict constructor is evaluated — a match still reads it
  through `__force`.

- **"Declared twice" is decided in the parser, per source file.** Stages 3
  and 4 merge the Prelude, every import and the user's file into ONE
  declaration list. Stage 3 gives every module's declarations canonical
  names of their own, so two modules never meet in that list; but the
  checks that one module declares a name once are easiest where the
  file is read. `parser.rs` therefore keeps
  two logs while it reads one file: the declaration table
  (`Parser::declared`, checked once by `check_declarations` at the end of
  `parse_module`: one declaration per name and namespace, and equations of
  a function grouped only when adjacent — `push_decl`; the signature
  namespace holds plain, `intrinsic` and `export` signatures alike,
  because `export f :: T` is parsed into an `ExportSig` plus the
  `TypeSig` the typechecker reads, of which it keeps one per name), and
  the pattern
  binder log (`Parser::pattern_binders`, checked by `check_linear` at
  every construct that binds a list of patterns: each variable once). The
  typechecker's own duplicate checks (constructors, a field in two types,
  a method in two classes, data/newtype/synonym names) work on the merged
  list; with canonical names they can only fire for two declarations of
  one module.

### The prelude / `local_start` trick

The prelude (`lib/Prelude.mll`, embedded via `include_str!`) is parsed and
**prepended** to the user's declarations, so the whole program — prelude +
imports + user code — is type-checked as one `Module`. But we still need to
know which declarations are the user's own, e.g. to decide what `main`/exports
belong to this file. That's what `own_count` / `local_start` carry: everything
at index `>= local_start` in `module.decls` is the user's own source. This is
threaded into the checker via `check_module_with_local_start`.

---

## 2. The two IRs

**AST (`ast.rs`)** — the parse tree. Untyped. Do-notation and list
comprehensions exist here only briefly: list comprehensions are desugared
*in the parser*; do-notation is desugared in stage 5.

**Source positions — the position invariant.** *Every expression the
program wrote can say where it begins, and so can every pattern that can
refuse a type.* A position is a `Span` (line and column of the first
token), and it lives in the tree as a transparent wrapper:
`Expr::Spanned(Span, Box<Expr>)` and `Pattern::Spanned(Span, Box<Pattern>)`.

- *Who marks.* The parser, at one place per kind: `parse_expr_atom_dotted`
  marks every expression ATOM (a name, a literal, a parenthesised,
  bracketed or record form, every form that begins with a keyword — `\`,
  `if`, `case`, `let`, `do` — and each field selection built over an
  atom); `parse_pattern_atom`, `parse_pattern_operand` and
  `parse_pattern_inner` mark a pattern through `Pattern::at`, which marks
  a constructor, literal, tuple, list, record or infix pattern and leaves
  a variable or wildcard bare — those match at every type, so no type
  error originates at one, and the many readers that ask "is this a plain
  variable?" (a `do` bind, a lambda parameter, a binding's head) see the
  node itself. `(p)`, `x@p` and `!p` are located by the `p` inside.
- *What needs no marker.* A compound expression begins where its first
  token does: `Expr::start` descends through `App`, `InfixApp`,
  `Ascription`, `RecordUpdate` and `OpChain` to the leftmost atom. So the
  nodes fixity grouping builds (`fixity::group`) are located for free.
- *What is not a node.* An operator is a name: its position is
  `ChainOp::span` before grouping and `InfixApp::op_at` after (for a
  constructor or local operator, which becomes an application, a marker on
  the application's head, with the application itself marked at its left
  operand — `fixity::Op::apply`). A prefix minus is marked at its `-`
  (`Chain::negate`). The operands of a pattern chain travel with their
  start positions (`PatChain::starts`), since a variable operand has none.
  A local binding knows where its equation begins and where its signature
  line stands (`LocalDef::span`, `sig_span`).
- *Synthesised nodes.* A lowering either wraps source expressions and
  patterns, which keep their markers (a guard chain's `if`/`case` spine, a
  pattern binding's selectors, a comprehension's `concatMap`), or marks
  what it builds with the position of the construct it stands for: a
  `do` block's continuation lambda at the next statement, a pattern bind's
  `case` at the pattern, a `do`-`let` at its first binding, a list
  literal's cons cell at its element, a record update's new-value variable
  at the value. A node that stands for nothing of the program's (a join
  point, a match-failure `error`) has no position and is located by what
  encloses it.
- *Who reads.* The type checker alone (below: `error_span`, `arising_at`).
  It takes the markers off without a recursion level (`enter_marked`) and
  builds the typed tree without them, so nothing after it — and no
  generated code — can depend on a position. A pass that inspects an AST
  SHAPE before the checker looks under the markers with the one accessor,
  `Expr::unspanned` / `Pattern::unspanned` (`desugar::flatten_callee_lambda`,
  `is_bind_chain`, `infer_generator`, the parser's `pg_join`, the modules
  pass's `operand_is_call_free`); a rewriter reaches the inside through
  `map_subexprs` like any other child.

**TIR — Typed Intermediate Representation (`tir.rs`)** — "like the AST but
every expression carries its resolved type." This is the central data
structure for the back half of the compiler. Key types:

- `TModule` — the typed program.
- `TExpr` (`tir.rs`) — an expression **plus its resolved `Ty`**. This
  invariant — *every `TExpr` has a concrete-after-substitution type* — is
  what makes monomorphization and type-directed codegen (e.g. type-specialized
  `show`) possible.
- `TExprKind` (`tir.rs`) — the actual expression shapes.
- `TFunction` / `TClause` / `TGuard` — functions are multi-clause with guards.
- `TPattern` — patterns for case/clause matching.

The type checker produces TIR; the monomorphizer, constant folder, demand
analysis, and codegen all consume and (except codegen) rewrite it.

---

## 3. Type system core (`typechecker/`, `types.rs`)

This is a Hindley–Milner inferencer in the Algorithm-W tradition, extended
with typeclasses, type families, GADTs, and kinds.

The checker is a directory, `mllc/src/typechecker/`, split by concern:
`mod.rs` (the `Checker` itself: instantiate/generalize/unify, the module
passes), `infer.rs` (expression/pattern inference), `coverage.rs` (which
values a match leaves out, and how they are written: §6),
`solve.rs` (typeclass constraint solving), `derive.rs` (`deriving`
implementations), `kind.rs` (kind inference/checking), `records.rs`
(what a field label means in construction, patterns, selectors and
update), `prelude.rs` (registration of the builtin classes, instances
and primitive schemes), `ffi.rs` (validation of export and FFI import
signatures and of every use of a polymorphic import, against the
boundary form `mllc/src/boundary.rs` computes — the description codegen
converts by; see the FFI entry under code generation), and `usage.rs`
(linear-usage checking for `%1` arrows).

### Representation (`types.rs`)
- `Ty` (`types.rs`) — types: variables, constructors, applications, etc.
- `TyVar` — unification variables.
- `Scheme` (`types.rs`) — a polymorphic type: `forall` quantified vars +
  body, and — for a LOCAL binding only — its class context
  (`Scheme::context`; a top-level function's context is in
  `Checker::fn_contexts`, a method's in its class). Produced by
  generalization, consumed by instantiation. `Scheme::binder` says what
  kind of binder the name has (`Binder`: global, lambda-bound, or
  `let`-bound and how closed), which is what the generalization of a
  local group asks of the names it mentions (below).
- `Subst` (`types.rs`) — substitution map from `TyVar` → `Ty`. The
  workhorse; `apply_subst` is applied throughout.
- `TyConstraint` — a class constraint like `Show a`.
- `Kind` (`types.rs`) — `Type` / `Symbol` / `Arrow` / `Promoted` (the kind
  of a promoted data type) / `Var` (a kind variable during inference), for
  kind checking.
- `TyFamilies` (`types.rs`) — the closed families in `Ty` form: each
  family's equations, its arity, and which pairs of equations are
  compatible.

### The three HM primitives
- `instantiate` (`instantiate_with_map` in `typechecker/mod.rs`) — replaces a scheme's quantified vars
  with fresh unification vars when a polymorphic value is *used*.
- `generalize` (`typechecker/mod.rs`) — quantifies over free vars not bound in
  the environment when a binding is *defined* (let-generalization).
- **Unification** — solves `Ty ~ Ty` into the `Subst`, with the **occurs
  check** to reject infinite types. (Search `unify` in `typechecker/mod.rs`.)
  A `Ty::Forall` (a higher-rank parameter's type) unifies only with an
  alpha-equivalent `Forall` — both binders renamed to one fresh rigid
  constant, bodies unified, the constant captured by nothing — and with
  nothing else, a flexible variable included (`unify_inner` in
  `types.rs`; that is GHC's no-impredicative-instantiation rule). The
  only place a polymorphic ARGUMENT is accepted is the App rule
  (`infer_app` in `infer.rs`): the parameter's quantifier is skolemized,
  the argument checked against the rigid body, and the skolem may escape
  neither into the result type nor into the type of any binding of the
  environment. `f $ x` is typed by the same rule as `f x`; a lambda met
  by a rank-3 parameter type is checked against it (`check_lambda`), so
  its binder is bound at the quantified type as a scheme, exactly as a
  function clause's pattern is under a rank-2 signature; and a scheme
  whose type is itself quantified is instantiated at the occurrence
  (`instantiate_with_map`).

The mental model: inference walks expressions producing types and accumulating
a `Subst`; `instantiate` opens schemes at use sites, `generalize` closes them
at definition sites, `unify` reconciles. At the end the final substitution is
applied so every `TExpr.ty` is fully resolved.

### Type families: one reduction engine, and a typed tree in normal form
Closed families are reduced by one engine in `types.rs`
(`reduce_type_families`, an iterative, fuel-bounded normalizer), used
when a written type is lowered (`try_reduce_type_family`), inside
unification (`unify_tf` normalizes both sides) and by the monomorphizer.
- *Matching* (`tf_match`). Every monotype is a pattern, as in GHC: a
  function type matches a function type of the same multiplicity (`a ->
  b` and `a %1 -> b` are two patterns; a multiplicity variable, `a %m ->
  b`, matches either and is bound in the same map as the type variables,
  `tf_match_mult`), a wildcard is a variable under a parser-made name
  (`Parser::family_wildcards`), a repeated variable matches equal types,
  and an application `f a` matches whatever `as_type_app` reads as one —
  which is every type GHC reads as one: a constructor application, a
  list, an action, a tuple (`Ty::tuple_con` applied to all components
  but the last) and a function type (`Ty::arrow_con`). Those two
  constructors exist for this purpose only; `Ty::app` turns a saturated
  application of one back into the tuple or function type, so a result
  `f b` at `f := (,) Int` is `(Int, b)`. An equation is lowered as one
  type (`build_ty_families`), so that a multiplicity variable is one
  variable across its patterns and its result.
- *One step* (`tf_step`). Equations are tried in order; the first that
  matches fires only if the arguments are apart from every earlier
  equation it is not *compatible* with (`tf_compatible`, computed per
  pair when the family is registered: the left-hand sides do not unify,
  or unify to equal right-hand sides — GHC's `compatibleBranches`).
  The three outcomes other than a reduct are what a diagnostic says
  (`family_stuck_note`). An application with more arguments than the
  family's arity (`TyFamilies::arity`, the header's parameter count)
  reduces on that many and applies the reduct to the rest.
- *The declaration* (`check_family_equations`, pass 2b) rejects what the
  matcher could never honour, as GHC does: a pattern count that is not
  the arity, a family application or a `forall` in a pattern, a result
  variable (type or multiplicity) no pattern binds. `check_instance`
  rejects a family application in an instance head before the head is
  lowered.
- *Normal form.* Unification reduces as it goes but stores the types it
  was given, and a substitution builds a reducible application out of a
  stuck one (`a := Int` into `Fn a`). Everything after the checker reads
  types structurally — a function value has one Lua parameter per arrow
  of its type — so `TClause::normalize_types` is applied wherever a
  clause's types have just been substituted: the checker's final
  substitution in `check_function`, and each body substitution of the
  monomorphizer (`generate_specialization`, `widening_copy`, the
  dictionary-form copy). An instance method's declared type is the class
  signature reduced at the instance. What stays unreduced after that
  waits on a type variable.
- *Equalities that wait.* Unifying a stuck application with a type
  that is not the same application decides nothing: `F a ~ Bool` holds
  or fails once `a` is known. `types::unify_deferring` — the checker's
  unifier, `Checker::unify` — hands such a pair back instead of refusing
  it and goes on as if it held; so does a variable against a type that
  mentions it only inside family applications (`a ~ F a` is no occurs
  failure). Two applications of one family are not unified argument by
  argument either (a family is not injective; the unifier used to bind
  `F α ~ F t ⟹ α := t`, which accepted programs GHC calls ambiguous).
  The pairs are the checker's second kind of wanted, `wanted_eqs`
  (`WantedEq`: the two types, where the equality arose — the place the
  caller of the unification names, `unify_at`: an application names its
  argument; else where the innermost expression being checked begins,
  `expr_at` — and the GADT givens in force there), kept beside the
  wanted class constraints and by the
  same discipline — raised where they arise, rolled back with a failed
  expression or clause (`pending_mark` / `rollback_pending`; the list is
  a shared snapshot because, unlike a class wanted, an equality is
  rewritten in place), judged at the function boundary. What an
  equality has that a class constraint has not is that deciding it can
  BIND variables, so it cannot wait for the boundary:
  `settle_equalities` runs after every unification, applies the new
  substitution to each equality that mentions a variable it binds and
  unifies the two sides again. The equality then holds (its bindings
  join the substitution the unification returns, and the pass repeats
  until nothing more is bound), still waits — possibly as smaller
  equalities — or is false. A false equality of the unification under
  way fails that unification, blamed like any mismatch; one that had
  been waiting is recorded as failed and reported where it arose, since
  the unification that solved its last variable is not what is wrong.
  An equality with no variable left for inference to solve is false at
  once (`F a ~ Bool` at a rigid `a`), which is the mismatch the unifier
  reported before there was anything to wait for. This rests on the
  invariant of the substitution-threading checker that every binding is
  made by a unification (`Checker::unify`, `unify_refining`) and is in
  the substitution that call returns. A constructor pattern's refining
  match defers the same way, the pair read over the original types and
  under the match's own givens; an equality deferred inside a clause or
  a case alternative carries the refinements in force
  (`Checker::eq_givens`), so a variable solved to a rigid index after
  the alternative still reads as the type the match proved it to be.
  At a let/where generalization a variable a waiting equality mentions
  is not quantified (`equality_bound_vars`; GHC keeps such a variable of
  a local binding monomorphic too), and it is not defaulted (GHC
  defaults a variable only when every constraint on it is a class
  constraint on the variable itself). `check_function` settles the
  equalities once more against the merged substitution of the clauses,
  before the defaults, and `discharge_wanted_equalities` reports what is
  left — once per equality, at its first place in the source — before
  the class constraints are judged, which are then not judged at all
  (GHC reports no unsolved class constraint beside an unsolved
  equality). `unify_tf`, the unifier without a place to keep an
  equality (`Subst::merge`), still refuses one.

### Kinds: one solution for the program, walked in dependency order (`typechecker/kind.rs`)
`infer_declared_kinds` (before pass 1) gives every data type, newtype,
alias and family a provisional kind of fresh kind variables, walks all
their bodies against ONE substitution and defaults what is left to
`Type`. One substitution is what lets a parameter its own declaration
leaves open take the kind another declaration uses it at (`data P a = P`
with `data Q = Q (P Maybe)`); GHC2021 accepts such programs through kind
polymorphism, mata-ll by giving the parameter the one kind the program
uses. The walk is in dependency order (`dependency_groups`: Tarjan's
algorithm over "mentions the declared type", `declared_type_refs`;
mutually dependent declarations form a group and are walked together),
which matters only where two declarations disagree: the first-solved
kind is kept and the checking walk of pass 2b reports the other use, so
a type's own body decides its kind before a declaration that uses it —
the error is at the user, where GHC puts it, whichever stands first in
the module. `infer_class_kinds` (pass 1b) is the same for classes,
superclasses first. The parameters nothing constrained are remembered
(`defaulted_kind_params`, `defaulted_class_kinds`): a kind error at one
— a signature or an instance head using it at another kind — is a
program GHC2021 accepts, and the diagnostic says so
(`defaulted_kind_note`).

A type VARIABLE has the kind its uses give it, within its scope
(`KindCtx::vars`: a fresh kind variable at the first use, `Type` by
default when nothing decides). A `forall` is a scope, not a use: the
binder's variable starts from a kind variable of its own, the body is
walked, and the enclosing binding of the name — an outer `forall`'s, the
class variable's, a data parameter's — is back in force behind it
(`infer_type_kind`, the `Type::Forall` arm). So `forall f a. Functor f
=> f a -> f a` gives `f : Type -> Type`, and `forall f. (forall f. f ->
f) -> f Int` has two variables `f` of two kinds. (Until 2026-12 the
binder unified its variable with `Type` — the rule of the one binder
the language was designed around, the scope variable of `forall s. … ->
LuaIO s a` — and every higher-kinded `forall` was a kind error.)

A signature's CONTEXT is read by one function, `ast::Type::
signature_context`: a signature is `[forall vars.] [context =>] type`,
either part written or not, and the function peels quantifiers,
parentheses and position markers to the context(s) of that prefix. A
function's signature (`fn_contexts`), a local binding's (which may
carry none: `LocalSigConstrained`), a class method's own context, a
GADT constructor's and an export's all call it; the first two looked
at the top of the type only, so `sh :: forall a. Show a => a -> String`
lost its context. `freshen_sig_type_mapped` reports the renaming of a
quantified variable with that of the implicit ones, since the context
is written over the same names.

### Module checking is multi-pass (`check_module`, `typechecker/mod.rs`)
Order matters because later passes depend on earlier registrations:
1. **Pass 1** — type aliases, data types, newtypes. Directly after it
   `lower_record_patterns` rewrites every record pattern of the program
   to its positional constructor pattern (see "A record construct is
   the positional form of its constructor" above), which is why
   `check_module` takes the module mutably.
2. **Pass 2** — typeclass declarations + type families.
3. **Pass 3** — type signatures + FFI info (`LuaPure`/`LuaIO`/`LuaTry` etc.).
4. **Pass 4a** — `deriving` clauses (must run before 4b so derived instances
   exist when explicit instances are checked). A derived instance is
   registered with its obligations (`DerivedObligation`: the superclass
   requirement, and for Show/Eq/Ord/a Bounded product the class at every
   field type), which are not decided here — a derived instance may lean
   on an instance declared anywhere in the module.
5. **Pass 4b** — explicit instance declarations (+ orphan detection).
   Every instance head is registered first (`preregister_instance`, over
   all instance decls); then the derived obligations are checked
   (`check_derived_obligations`), and then each written instance
   (`check_instance`): head shape, duplicates, orphans, and the
   superclass requirement — H2010 §4.3.2, each superclass constraint at
   the instance head entailed by the instance's context together with
   the instances in scope (`entailed_under_givens`), so a witness
   declared later in the module, a derived one (pass 4a) or a structural
   one (never registered — mono synthesizes it) all count. The
   superclass rule is one function for both origins
   (`check_superclasses`, `InstanceOrigin::Written`/`Derived`); a derived
   instance's field requirement is the same entailment under the
   derived context, per `DerivedDemand` (constructor, field type, the
   type the class is needed at). `check_derived_obligations` first
   INFERS the derived contexts (`infer_derived_contexts`): every derived
   instance with demands starts with the empty context, and each is
   recomputed from the residual of its demands and of its superclasses
   at its head (`derived_residual`, the `entail_step` recursion) until
   none changes — GHC's fixpoint, which is what makes mutually recursive
   derives and fields with written instances come out with GHC's
   context. A residual at a type variable applied to arguments (`Show
   (f a)`) built from distinct type variables alone stays in the context
   as it is (`InstanceInfo::applied`, GHC's `validDerivPred`); any other
   such residual is reported as a missing instance.

   An instance context is two lists: `context` (`Class var`) and
   `applied` (class at a head variable applied to arguments). The solver
   demands an applied constraint at the type a use makes of it
   (`instance_context_demands`: `Show (Maybe Int)` at `T Maybe Int`) and
   entails one only from a given at exactly that type
   (`entailed_under_givens`). A written context is admitted under the
   Paterson conditions (`convert_instance_context`), which is what keeps
   that reduction finite. In the monomorphizer each applied constraint
   is one dictionary parameter of the instance's dictionary form, after
   the `context` ones (both lists superclass-closed): `compose_instance_dict`
   builds its argument at the substituted type, and inside a body it is
   found by its TYPE, not by a variable name — `cur_dict_by_arg`, the
   table a function's compound constraints (`GEncode (Rep a)`) already
   used, read through `dict_param_for_arg` by method uses
   (`dict_method_use`) and by dictionary construction (`build_dict_expr`)
   alike. A constraint at an applied variable or at a type constructor
   (`Size [a]`, `Size (Pair a b)`) matches its own type only — under
   `Size [a] =>` the polymorphic recursion `grow (n - 1) [x]` owes `Size
   [[a]]`, the list instance over the parameter, not the parameter;
   the looser `arg_matches` remains for type-family arguments. A class
   method's own constraints travel the same way (`method_dict_args`,
   parallel to `method_dict_constraints`): a dictionary-routed use
   builds each at the argument under the use's binding of the
   signature's variables (`dict_method_use`), and an instance's
   dictionary form keys its parameter by a variable name when the
   argument at the instance is a bare variable and by type otherwise
   (`generate_dictform`). A method whose function at a concrete-head
   instance is monomorphic although it has constraints of its own (`eqm
   :: Eq a => a -> a -> Bool` at `instance C Int`) gets a dictionary
   form that takes the dictionaries and ignores them (`ensure_dictform`),
   since every reader applies the field to them.
   `build_body_dict_args` builds a callee's compound constraints at the
   use's types (it used to hand over the enclosing body's first
   dictionary of the class).
6. **Pass 5** — synthesize FFI functions from sigs that have no body.
7. **Pass 6** — collect exports + check function definitions (the actual
   inference over bodies).

### Local declaration groups (`typechecker/groups.rs`, `infer.rs`, `typechecker/localspec.rs`)

A `where` group (`check_clause_rhs`) and a `let` / do-`let` group
(`infer_let_group`) are checked by one procedure; the two callers differ
only in how one binding's equations are checked (`check_where_binding`
with its per-binding error recovery, `infer_local_equation`).

1. **Registration** (`open_local_group`). Every NAME of the group (a
   function of several equations is one binding, `local_slots`) enters
   the environment before any body is inferred: a binding with a
   signature at its declared scheme — its own variables quantified, its
   context in `Scheme::context` (`read_local_sig`, `local_sig_scheme`) —
   and one without at a fresh monomorphic type. A shadowed outer scheme
   is kept aside: generalization is over the OUTER environment.
2. **Dependency analysis** (`groups::Groups::of`). The free variables of
   each binding (`free_vars`, an explicit work list over the AST with a
   counted set of binders in force) give the "uses" relation among the
   group's names, and `kind::dependency_groups` — the Tarjan walk the
   top level uses for its type declarations — gives its strongly
   connected components in dependency order. It is run twice, as GHC
   does: the components of the full relation (`Groups::outer`) are the
   units of the closedness question; inside one, the relation WITHOUT the
   uses of bindings that have a signature gives the units that are
   inferred together (`Groups::units`), so a binding with a signature is
   a unit of its own and polymorphic for the rest of its cycle (Haskell
   2010 §4.5.2). Top-level value bindings need none of this: each has a
   signature.
3. **Per unit**, in dependency order: `enter_local_unit` decides, once
   per outer component, whether the component may be generalized —
   GHC's `isClosedBndrGroup` under MonoLocalBinds (which GADTs and
   TypeFamilies imply): every free variable outside the component must
   be `Binder::Global`, a closed `let` binder, or a `let` binder with a
   closed type; a `Binder::Lambda` (a parameter, a pattern or `<-`
   variable — set where those enter the environment: `check_pattern`,
   the lambda and bind rules, `Scheme::lambda`) makes it open. The
   bindings of the unit are then checked, in source order, and
   `close_local_unit` generalizes them: not at all for an open
   component; under the monomorphism restriction (a unit with an
   equation that takes no arguments) over the variables no pending
   constraint needs anything of (`constraint_bound_vars`); otherwise
   WITH the constraints — `local_constraints` reduces each pending
   wanted that mentions a candidate variable through the instances, the
   residuals of the form `C a` become the schemes' contexts, and a
   variable with a residual of any other form (a stuck `Show (f a)`), or
   of a wanted raised under the givens of a pattern match INSIDE the
   binding (a wanted that carries exactly the givens in force where the
   group stands, `GroupState::region`, was raised outside any match of
   the group's own, and those givens are about the enclosing
   definition's types), or of a waiting equality, stays monomorphic. `reduce_wanted_over` then takes the
   absorbed constraints out of `Checker::wanted`. The new schemes carry
   their `Binder::Let { closed, type_closed }` (`let_binder`, GHC's
   `mk_tct_info`) for the groups that mention them later.
4. The typed bindings are emitted in SOURCE order whatever order they
   were typed in: the dependency order is an order of typing, and the
   generated code — which binding is evaluated when, which are thunks —
   is the same as before the analysis existed.
5. **The types of the typed tree do not depend on the order of typing
   either** (`settle_local_generality`, at the end of `check_function`).
   Typed as one group, a binding the group's own code used had the type
   of that use: the use unified with the binding's monomorphic type and
   only what was still open at the end of the group was quantified.
   Typed in dependency order the binding is generalized first and the
   sibling's use is an instance (`let { y = error "boom"; z = y + 1 }`:
   `y :: forall a. a`, used at `Int`). The checker notes every
   instantiation of a variable a local scheme quantifies without a
   constraint (`note_local_instance`: the variable, the use's type for
   it, whether the use stands in the binding's own group —
   `Checker::open_groups`), and where all of a variable's uses agree
   and one of them is in the group, the variable is bound to that type
   in the definition's final substitution, after the defaults — the
   binding has the type it had, a call inside it is to the specialized
   callee and not to a copy at a type variable, and a function with
   such a binding is as inlinable as it was. A variable the uses
   disagree on stays quantified, and so does one that only the group's
   scope uses (it always was). The image may not mention a variable
   another local scheme still quantifies — the iteration settles those
   first where it can — nor a rigid variable other than the
   definition's own signature variables.

A use of a local binding instantiates its scheme and owes the scheme's
context at the instantiation (`emit_scheme_context`, beside
`emit_use_constraints` for top-level names).

**A signature's body** is inferred and then held against the signature
with the signature's own variables rigid (`check_local_sig`). The class
constraints the body raised (`Checker::wanted` from the mark the caller
took) are solved as far as they are about those variables: each is
reduced through the givens and the instances (`residual_leaves`), a
leaf at a signature variable is provided by the context — the skolem is
registered with the context's classes, which `entail_step` reads, and
the context's constraints at compound types are `ctx_givens` for the
duration — or is the missing-context error, and a leaf elsewhere goes
back to `wanted` for the enclosing definition. (Holding EVERY constraint
that mentioned a signature variable against the signature was Q138:
`Applicative (ST s)` under `go :: Int -> ST s Int` asks nothing of
`s`.) The variables an enclosing signature binds with a written
`forall`, those of an instance head, and the class variable in a
default method (the instance's type there, `Checker::class_scoped`), are
`Checker::scoped_tyvars` while the definition is checked — each with
its rigid skolem — and a
local signature or a type ascription that names one means that skolem
(`scoped_subst`), which is then not one of the signature's own
variables (`LocalSig::own_vars`). A local signature's own written
`forall` is pushed the same way around the inference of its binding's
body (`LocalSig::scoped`), with the signature's flexible variable — it
becomes rigid only when the body is held against the signature — so a
nested group must not quantify it (`scoped_flexible_vars`).

**Class-polymorphic local bindings do not leave the checker.** A typed
binding whose scheme has a context carries it (`TLocalDef::scheme`, a
`tir::LocalScheme`: the binding's type and its constrained variables),
and `specialize_locals` (`localspec.rs`), run at the end of
`check_function` after the usage check, replaces each such binding by
one copy per type it is used at — the local counterpart of the
monomorphizer's specializations, done here because a local binding has
no dictionary form and no name outside its definition. One traversal,
with a stack of the groups being rewritten (`Frame`) and of the binders
in force (`scope`, so a parameter or an inner binding hides an outer
one): a use of a class-polymorphic binding — a `Var`, an `OpFunc`, or
the operator of an `InfixApp`, whose type is read back from the
operands and the result — is matched against the
binding's type with the use's own variables rigid (`unify_deferring`
against a skolemized copy of the use type), the images of the
constrained variables are the use's key, and the use is rewritten to
the copy of that key, which is made on first demand — the binding's
equations with the key substituted, then scanned like any other code,
so the copy's own uses (its recursion, a sibling, a binding of an
enclosing group, a nested group inside it) take their copies in turn.
The originals are never scanned: a class-polymorphic binding's body is
only ever compiled as a copy. When a group's work list is empty the
copies stand where the binding stood, in order of first use; a binding
with one key keeps its name (the tree is then what it was when local
bindings were monomorphic in constrained variables), one with several
has its copies named `name·1`, `name·2`, …, and one with none is
dropped. A key may mention a type variable of the enclosing
definition's signature — the copy is then ordinary code of that
definition, specialized with it or reading its dictionaries. What
cannot be served is reported there: more than 17 keys for one binding
(polymorphic recursion), and a key that mentions a skolem no pattern
around the binding's group mentions (`Frame::skolem_mark` over
`LocalSpec::skolems`) — a hidden type whose class evidence is the
dictionary of a constructor matched INSIDE the group's scope, where the
copy, standing at the group, cannot reach it; a group under the match
(the `where` of an equation whose pattern unpacks the value) is served,
its copies being code of the alternative like any other. Both errors
are in HASKDIFF.

### Where an error is reported (`error_span`, `blame`)

Inference returns `Result<_, DiagnosticKind>`; the position travels beside
it, in `Checker::error_span`: *the position of the innermost expression or
pattern whose check failed*. `blame(at)` records a position only while none
is recorded, and an error passes the node it arose at first, so the deepest
node wins without any bookkeeping:

- `infer_expr` and `check_expr_typed` blame the expression they were given
  (`Expr::start`), `check_pattern` the marked pattern;
- a rule that knows which of its parts is at fault blames that part before
  it returns the error: an application its argument (`infer_app`; the
  function's type was an arrow, so the mismatch is between parameter and
  argument), an `if` and a guard their condition, a `case` the
  alternative's body, a bind chain the statement that is no action of the
  block's monad, a record update the new value, a let group the binding
  whose definition disagrees with its uses or its signature. These use
  `Expr::fault`, which looks inside parentheses: `(n)` is never what is
  wrong, `n` is;
- whoever turns the error into a diagnostic takes the position
  (`error_at(fallback)`). That is `Checker::recover`, at the innermost
  expression (next section); `check_function` with the clause head as
  the fallback only for what is about the equation itself (its arity, a
  parameter pattern).

### One mistake, one report (`recover`, the marker)

`infer_expr` and `check_expr_typed` do not fail inside the check of a
definition: an error that reaches the wrapper of the expression it arose
in is reported there (`recover`: at `error_span`, in the binding being
checked) and the expression then stands for a value of the MARKER type —
a fresh variable, which unifies with whatever the surrounding expression
wants. Inference goes on, so:

- *a mistake is reported once.* Nothing that merely consumes a failed
  expression fails in turn. A `where`/`let` binding with a mistake inside
  (or a signature that could not be read) gets the marker SCHEME `forall
  a. a` (`marker_scheme`), so two uses at two types do not contradict
  each other either. The same words at the same position are said once
  (a lazy pattern's selectors each match the pattern again).
- *independent mistakes are all reported.* Two wrong sub-expressions, one
  mistake in each binding of a group, in each statement, in each equation.
- *what depended on the lost knowledge is not judged.* The class
  constraints raised inside the failed expression are dropped with it,
  and the remaining constraints of the EQUATION are not reported
  (`check_function`): the failed expression might have solved them. GHC
  draws this line wider — an insoluble equality anywhere in the module
  suppresses every unsolved-class report — and narrower in one respect:
  it goes on with the type it has for a failed application (`y = x <>
  "a"` at `x :: Int` leaves `y :: Int`) and so reports a later misuse of
  `y`, which the marker does not.
- `discharge_wanted_constraints` reports an unsolved constraint (class
  and type) once per definition, at its first use in the source
  (`already_reported`); constraints that differ are each reported, as
  GHC reports them.

The rule that separates consequence from independence: a report is a
consequence when it could not have been made had the failed expression
or binding typed as anything at all — a use of it, a class constraint of
its equation; everything else is independent.

### What a diagnostic names and where it stands (`types::DisplayNames`, `audit.rs`)

A diagnostic speaks the program's language. Three mechanisms keep that:

- **One respelling**, applied by `Diagnostic`'s `Display` to the message,
  the context line and every note (`DisplayNames::spell`): canonical
  `Module.name` spellings and resolution's placeholders as written; a
  generated definition (`ast::minted`) as the source name it stands for —
  by the checker's table for instance methods, whose generated part is a
  printed type (`Checker::generated_names`), by the name's stem
  otherwise; a generated TYPE by the same table — the metadata marker
  types of `deriving (Generic)`, which a printed representation contains
  (`D1 (MetaData "T") (C1 (MetaCons "C") …)`; `register_meta_type`
  registers each marker with the spelling that says what it stands for);
  a respelled local binder, a wired-in reference, a field
  selection as the name inside; and the type variables the compiler
  numbered (`types::VAR_MARK`: `a°7246`, `_i°700`) under names chosen
  once for the whole diagnostic (`VarNames`: the signature's name where
  the variable is a copy of a signature's, the next free letter
  otherwise). Types are printed by one printer that parenthesises by the
  grammar's three levels (`Ty::write_at`; `kind::show_ast_type` for a
  type as written), pinned by a print-and-parse round trip
  (`kind::printer_tests`).
- **Descriptions where there is no name.** A binder the compiler invented
  (`__pat_3`, `__pga_1`, `__pgj_7`, `__tup_2`) has no spelling to give
  back; the emitter says what it is: `typechecker::def_context` ("the
  pattern binding at 3:1", "the instance method 'k' of 'K (Maybe a)'",
  "the default method …, at the instance …" — from `Checker::def_origins`,
  shared with the monomorphizer), `local_binding_frame` (the context
  stack `ctx_stack`: where-binding, let-binding, do-block let-binding, a
  pattern binding of one of those, the match of a lazy pattern — never a
  kind of binding the program does not contain), `usage::shown_binder`.
- **The audit** (`audit.rs`). `compile_impl` passes every diagnostic of
  every compile — errors and warnings — through `audit::check`, which in
  a debug build panics on a text that shows a generated name
  (`audit::generated_names`: the `·` of a minted name, the `°` of a
  numbered variable, the reserved `__` namespace, `<wired-in …>`,
  `<field …>`, `<scope error …>`). The whole test suite and both fuzzers
  are its input. A lexer error is exempt (it quotes the file's own
  characters). `MLL_DIAGNOSTIC_LOG=<file>` appends every diagnostic with
  the stage that emitted it and whether it carries a position — the
  census the position rule is counted with.

**Positions.** Every declaration says where it stands (`Decl::span`: the
name a signature, `data`, `newtype`, `type`, `type family` or `class`
introduces, the class name of an instance head, the module name of an
import; constructors, method signatures, family equations and
constraints carry their own) and every type atom is marked where the
parser reads it (`Type::Spanned`, the twin of `Expr::Spanned`;
`Type::start`; shape readers look under markers with `Type::unspanned` /
`Type::bare`; a marker inside an alias's body is not followed while the
alias is expanded). The checker keeps the declaration being processed
(`decl_at`, set by `set_decl_position` in EVERY declaration loop, with
the file) and the type being read (`type_at`), and `push_error_ctx`
reports there; a kind error names the offending type (`push_error_part`).
Checks that run after the loops go back to the signature
(`at_signature_of`). The typed tree keeps where an expression begins
(`TExpr::span`), which the linear-usage check (the use that is one too
many), the monomorphizer (`cur_span` follows the node being processed;
a default-method copy stays pinned to its instance, `default_sites`) and
the FFI use check (`spec_sites`: the use that asked for the copy) report
at. Lexer and parser errors name the file and show the line (`in_root`);
an import error is a diagnostic at the import (`ModuleLoader::
import_error`) or, when it is about one item of the import's list, at
the item (`check_import_items`); an export-list error or warning stands
at its item in the file of the module that wrote the list
(`ExportList`); a syntax error of an imported module is one in that
module's file. Without a position remain: the "no `main` and no
`export`" warning (a property of the whole module) and a
Prelude-redefinition report for a class method or record field.

Three typing rules exist so that the node found inconsistent is the one
GHC names. A lambda against a known function type is CHECKED
(`check_lambda`: binders at the parameter types, body against the rest) —
inferred first, a pattern parameter that does not fit would only show as
a mismatch of the finished lambda. `concatMap (\x -> rest) source`, which
is what a comprehension's generator lowers to, is typed source first
(`infer_generator`), so the qualifiers are checked in source order. And
the continuation of a `do` statement is blamed at the statement after it.
What remains different from GHC is the direction of checking: GHC checks
an argument against the parameter type and descends into it (`not (negate
n)` is reported at `n`); mata-ll infers the argument and reports the
argument. Pinned, position by position against GHC, in
`compile_errors.rs` ("F13").

### Other checker responsibilities
- **Coverage checking** (`typechecker/coverage.rs`; `report_coverage` is
  the entry) — rejects a match that leaves a constructor out and warns
  about literal columns without a catch-all (see §6 for the algorithm).
- **A case in the typed tree is total.** This is the invariant every
  stage after the checker relies on, and `lower_match_failures`
  (`typechecker/infer.rs`, run at the end of `check_function`) is the
  one place that establishes it: a `Case` either is PROVEN to match
  every value of its scrutinee's type and to yield a result for it, or
  its last alternative is `_ -> error "Non-exhaustive patterns in case"`
  (`TCaseBranch::match_failure`, the text `ast::CASE_FAILURE`), GHC's
  error for the construct. The failure is ordinary tree — a call of
  `error` — so nothing downstream has a new shape to agree on: the WHNF
  and cheapness mirrors see a call that can raise and keep the case
  suspended, the folder neither hoists nor deletes it, `try`/`catch`
  catch it, and every emitter of a case (value position in `expr.rs`,
  statement position and an action's terminal through
  `pattern_match_block_tails`, an inlined or specialized copy) emits it
  as the branch it is. No emitter knows that a case can fail and none
  may assume it cannot. Before the lowering existed the value-position
  emitter, which builds its own `if` chain, closed it without an `else`
  — the fall-off statement lives in `pattern_match_block_tails`, which
  only the statement-position paths go through — and a case over
  literals evaluated to Lua's nil for a value it did not list.

  The proof is the coverage matrix in its third posture
  (`case_is_proven_total`, `Posture::Prove`; §6): literals cover only
  themselves, nothing about a GADT's index is taken on trust, and an
  alternative whose guards may all fail contributes no row (one with a
  guard that is literally `otherwise` or `True` does). It errs to "not
  proven" only, so a case that is total for a reason the matrix does
  not see (guards that cover every value between them, a nested
  constructor a GADT index rules out) carries a failing alternative
  that is never reached. `check_case` marks an unproven case with a
  last alternative that has no right-hand side
  (`TCaseBranch::fall_off`), a state that exists only inside the
  checker; `lower_match_failures` turns the marker into the failing
  alternative after `check_function_usage`, the one reader that needs
  the case as written: a `%1` scrutinee is consumed by the case, and the
  `_` of the failing alternative would read as discarding it (the usage
  check skips the marker).

  One family of analyses reads the failing alternative apart
  (`TCaseBranch::is_match_failure`, by shape): a JOIN over the
  alternatives. Demand analysis intersects what the alternatives force
  (`demand.rs`, the boolean and the structured walk); the failure
  forces nothing and returns nothing, and counted as a party it would
  make every accumulator of a function whose body is such a case lazy.
  It is left out, which is the latitude the entry force of a function
  without a matching equation already takes
  (`first_clause_forces_on_every_path`): a call that fails to match and
  is given an erroring argument may raise either error.

  The other constructs keep their own failure: a function's equations
  the fall-off statement of the match compiler (`non_exhaustive_stmt`,
  §6), a lambda's pattern and a pattern binding the alternative the
  parser writes (`ast::LAMBDA_FAILURE`, "Non-exhaustive patterns in
  <pattern>"), a do-bind `fail`.
- **The case without alternatives** (`case v of {}`) is checked as
  written (`check_case`: a scrutinee, no branch, any result type) and
  lowered by the same `lower_match_failures`: it gets the single
  alternative `!_ -> error "Non-exhaustive patterns in case"` — evaluate
  the scrutinee, then fail, which is the Core GHC compiles an EmptyCase
  to — so the typed tree that later stages read never holds a `Case`
  without branches. Every checked body leaves through `check_function`
  (functions, instance methods, class defaults, selectors), so this is
  the one place. Its
  coverage is decided from the scrutinee's type — no row, so the one
  refinement that knows nothing is what is uncovered, written with the
  scrutinee split by the constructors of its TYPE
  (`empty_case_witnesses`, GHC's `CaseSplitTopLevel`): covered exactly
  when no constructor of the type's own declaration can return that type
  (`type_cons` has an entry, with no constructors, for `data Void`;
  `gadt_reachable` filters a GADT's by index). A scrutinee whose type is still a unification variable where
  the case stands is recorded (`Checker::empty_cases`) and judged at the
  end of `check_function` under the binding's final substitution, next
  to the wanted constraints. The derives of a type without constructors
  use the same clause (`derive.rs::empty_type_clause`: `show`, `fmap`);
  its `==`/`compare` are `_ _ = True` / `_ _ = EQ` with `derived_strict`
  off for every method of the instance, since GHC's evaluate no operand.
- **Typeclass handling** (`typechecker/solve.rs`) — resolves which instance
  satisfies each constraint; this feeds monomorphization. Every class
  method carries its class's constraint on the class variable and the
  method signature's own context (`method_constraints`:
  `register_builtin_class` in `prelude.rs` lists both per builtin
  method — `traverse`'s `Traversable t` and `Applicative f` —
  `register_class` synthesizes the class's and keeps the source
  signature's through `class_method_own_context`, which rejects at the
  declaration what GHC rejects there: an unknown class, a variable the
  type does not mention. A source method's constraints also keep their
  structured argument, `method_constraint_args`, parallel to
  `method_constraints` and read through `method_context_args`: the
  argument is one of the method's variables, the class variable
  (`eqm :: Eq a => …`) or a compound type (`Show (f b)`), and only the
  first has a variable name to be keyed by — the same pairing
  `fn_contexts` keeps for a function's context. `check_instance`
  declares each of them for the method's function at the instance with
  the class variable replaced by the instance's type (`Eq [a]` at
  `instance C [a]`), so it is a given of the body like a signature's),
  and `emit_use_constraints` turns each use into a
  *wanted* at the instantiated type, tagged with the position it arose at
  (`arising_at`, the innermost `Expr::Spanned` / `Pattern::Spanned` marker
  being checked: the variable or operator being instantiated, a literal,
  a negation's `-`, a literal pattern), which is where a failure is
  reported — GHC's "arising from a use of '+'" position; the binding's
  span is the fallback for a constraint that arose at no marked node. A builtin class also states GHC's
  `MINIMAL` formula (`ClassInfo::minimal`, beside its method list) and
  its default methods as mata-ll source snippets
  (`register_builtin_default`, parsed once by
  `install_builtin_defaults` into the same `default_methods` a source
  class fills); a source class gets GHC's no-pragma rule (every method
  without a default is required), the Prelude's own source classes
  their pragma from `prelude_source_class_minimal`. `check_instance`
  fills each omitted method from the defaults (the `Ord` snippets are
  base's bodies call for call — `<`, `>`, `>=`, `max`, `min` over `<=`,
  `<=` over `compare` — because which method a default calls, on which
  operand order, is observable at an instance that is no total order) and warns
  (`warn_missing_methods`) for every minimal group the instance leaves
  empty — GHC's `-Wmissing-methods`, at the declaration. At the end of `check_function`,
  `discharge_wanted_constraints` (`infer.rs`) judges the leftovers in one
  place: a wanted with no instance is "No instance"; one mentioning a
  variable the binding's FINAL type does not determine (the `determined`
  set — the only place that decision is made, after every clause's
  unification) is "Ambiguous type", after `compute_numeric_defaults` has
  applied Haskell 2010 defaulting; one on a signature variable the
  declared context does not provide is the missing-context rejection
  (an instance method's declared context is the instance's context
  followed by the class method's own constraints — `check_instance`
  declares both under the method's minted name, so the body's givens
  and the dictionary convention come from one list). The monad
  hierarchy takes exactly these paths. A let/where unit under the
  monomorphism restriction keeps monomorphic the variables its pending
  wanteds still need once reduced through the instances
  (`constraint_bound_vars`: `Monad (ST s)` needs nothing of `s`); a unit
  of function bindings moves the constraints that come down to `C a` at
  a variable it quantifies into the bindings' schemes
  (`local_constraints`). Either way a wanted over a variable the unit
  generalized is replaced by its residual (`reduce_wanted_over`), so no
  decided constraint reaches the boundary as an undetermined one (see
  "Local declaration groups" below). Instance resolution itself is one recursion,
  `entail_step`: what satisfying `class ty` at this node reduces to
  (satisfied, failed, deferred, stuck, or demands on the arguments —
  through a registered instance's context, or the structural rule for
  Eq/Ord/Show/Hashable over lists, tuples and Maybe). `has_instance`
  (refutation only: is there a part that can never have an instance),
  `entailed_under_givens` (an instance declaration's superclass check: a
  deferred variable is satisfied only by the instance's context or a
  superclass of a context class, since nothing discharges it later),
  `collect_required_var_constraints`, `stuck_leaves` and
  `context_failure_note` are all thin walks over it. `Stuck` is the
  answer for a constraint no instance decides and none ever will at
  that type: its argument is a type-family application that does not
  reduce (`Show (F a)`) or a type variable applied to arguments (`Show
  (f a)`); instance resolution goes by the head type constructor and
  neither has one. Such a constraint is GHC's unsolved wanted — neither
  satisfied nor refuted — and only a given at exactly that type provides
  it: a compound constraint the enclosing signature declares
  (`FnContext::at_dict`, compared in family-normal form, a superclass
  counting: `given_provides`), an instance context's constraint at an
  applied variable. The givens at compound types of the definition being
  checked are `Checker::ctx_givens`, and `entail_step` looks a
  constraint up there FIRST, whatever its shape — GHC's order, givens
  before instances — so `total :: Size (Pair a b) => …` solves its
  body's `Size (Pair a b)` by the given and is never reduced through
  the `Pair` instance to a `Size a` nobody promised, and `Size [Pair a
  b]` reduces through the list instance and stops at the given. Because
  the lookup sits in `entail_step`, every walk over it (solved?,
  residual variables, stuck leaves, the let-generalization's bound
  variables, defaulting) sees the same givens. They are spelled as the
  wanteds are at the time: over the signature skolems while the clauses
  are checked, over the demoted variables at the discharge
  (`check_function` sets both and clears them). The match is syntactic:
  a given is no evidence for what an instance would reduce it to, and a
  diagnostic about such a constraint names the context that does not
  cover it (`given_context_note`, GHC's "from the context: …"). A given
  no instance can ever provide (`Num Bool =>`; `Eq Blob` for a method
  constrained on the class variable at `instance C Blob`) makes the
  definition one nothing can use — every use owes the constraint — so
  its checked body is replaced by a failure: the monomorphizer compiles
  a class use at a ground type from the type's instance, and there is
  none. `discharge_wanted_constraints` demands one for every
  stuck leaf of every wanted and reports the rest as "No instance for
  'Show (F a)'", with the reason the application does not reduce
  (`types::family_stuck_note`: no equation matches and none can; which
  equation applies depends on a named variable; it matches an equation
  an earlier one could still claim); `entailed_under_givens` does the
  same for a derived instance's field types. No consumer may drop a
  stuck constraint as satisfied — that is how a `show` at `F a` once
  reached the monomorphizer with nothing to resolve to. The wanted
  exists because a use owes the callee's whole declared context at the
  type it instantiates it at, compound constraints included
  (`emit_use_constraints`), and the context is recorded with the scheme
  it belongs to from the start: `preregister_signatures` registers a
  constrained signature over freshened variables with its context in
  that spelling (`FnContext::at_use`, `context_at_use`), as
  `check_function` does again when it checks the body, so a use that
  comes before the definition is charged like one that comes after. The
  last of the walks is the
  one explanation a "No instance" error carries for a compound type:
  it follows the first unsatisfied demand down to the type that has no
  instance, through an instance context ("there is an instance '(Ord k,
  Ord v) => Ord (HashMap k v)', but using it at 'HashMap Int E' needs
  'Ord E'") and through the structural rule alike ("'Ord [E]' needs
  'Ord E'"). `Diagnostic::hint` holds no per-class claim about which
  shapes have instances — the fixed Ord note it once had ("no Ord
  instance for tuples, lists, or Maybe") outlived the structural Ord it
  denied. `Eq`/`Ord` of the map type — and its `Show`, `Semigroup`,
  `Monoid`, `Functor`, `Foldable` and `Traversable` — are not builtin
  registrations but `instance (…) => … (HashMap k v)` declarations in
  Prelude.mll over `hmSize`/`hmToList`/`hmValues` (containers'
  definitions; the enumerator is the ascending entry list; the runtime's
  type-erased `show_HashMap` is gone), so resolution, specialization, dictionary
  composition and these notes treat them like any instance with a
  context; inside their dictionary form the key type is a variable and
  `hmToList` is the handle-dispatched enumerator (`hm_op_use`, below).
- **Function clauses and GADT refinement** (`check_function` /
  `check_clause` in `infer.rs`). A signature's variables are freshened
  (`freshen_sig_type_mapped`) and every clause is checked against the
  SKOLEMIZED signature (`skolemize_sig_body_vars`): the clause's
  substitution starts as the skolemization, so its patterns and its body
  both see rigid variables and neither can narrow one (`f :: a -> Int`
  rejects `f x = x` and `f (Just _) = 1` alike). A constructor pattern
  is matched with `unify_refining` (`types.rs`): a skolem inside an
  INDEX of the scrutinee type (`G a` against `GI :: G Int`) is not a
  mismatch but a GIVEN of the branch (`SkolemMap`, `a ~ Int`), which the
  owner of the branch — a clause, a case alternative — applies to its
  view of the environment (`TypeEnv::refined`) and its expected result
  type, then forgets; a skolem at the HEAD of the scrutinee type (the
  whole type is `a`) goes to the plain unifier and is the rigid mismatch
  GHC reports. The refinement therefore never enters a clause's
  substitution: `Subst::merge` over the clauses agrees on every
  signature variable (all bind the one skolem), the function's final
  type is its declared type whichever clause refines, and a clause's
  wanteds are judged at the types its body saw (`Show Int` solved by
  the instance in the refining clause, `Show a` by the context in the
  other). The skolems are demoted back to the flexible variables once
  all clauses are checked (`demote_skolems`), so generalization, the
  dictionary convention and the monomorphizer see ordinary variables.
- **What a pattern match gives** (`check_pattern`, `in_region`,
  `judge_under`). A match on a constructor gives the alternative it
  guards two things, GHC's givens of the implication: the equalities
  `unify_refining` returned, and the constructor's context
  (`ConInfo::context`: every constraint as (class, type) over the
  constructor's variables — on an existential variable or on one that
  reaches the result type, bare or compound) at the types of the match.
  `check_pattern` appends the class givens to `Checker::pat_givens`; the
  owner of the alternative (a clause's right-hand side, a case
  alternative, the body of a local equation or where-function) takes
  them and runs the alternative inside `in_region`, which extends
  `eq_givens` and `class_givens` and builds the one shared snapshot
  `Checker::region` (`Givens`). Every class constraint raised there
  (`want`) carries the snapshot (`Wanted::givens`), exactly as a
  deferred equality carries the refinements: the wanted stands inside
  the match, whenever its type is finally known. The patterns of a
  constructor's own fields are checked under its givens too
  (`with_givens`), so a literal pattern's `Eq`/`Num` under `MkQ :: (Eq
  a, Num a) => a -> Q a` is solved by the context. At the function
  boundary `judge_under` prepares each wanted: the final substitution
  is applied to its type and to its givens, the equalities are closed
  over each other, the wanted's type is read through them (a variable
  solved to a refined index AFTER the alternative reads as the image),
  and the class givens become `Checker::local_givens` — the matched
  constructors' contexts, plus, for every refined rigid variable, what
  is known of the variable at its image (the classes
  `existential_skolems` records for it: under `a ~ (b, b)` the
  signature's `Show a` is `Show (b, b)`, and its `Show [a]` — a given
  of `ctx_givens` — is `Show [(b, b)]`; GHC rewrites the givens through
  the equality). `entail_step` looks a constraint up in `local_givens`
  before any instance, syntactically, at a bare variable as at any type
  — so every walk over it agrees, and a given is never taken apart. A
  variable of the constructor's own type that the match leaves in a
  refinement's image is minted as a rigid skolem
  (`SkolemOrigin::Refinement`, with the classes the context states for
  it), unless a type outside the pattern was unified with it; it is in
  `pattern_skolems`, so it cannot escape the alternative. In a let/where
  group the variables of a pending wanted's class givens are as
  monomorphic as the wanted's own (`constraint_bound_vars`): quantifying
  the parameter type of `h Ev = pure 1` would cut the given off from
  the use that connects it to the result. Two things reach the passes
  after the checker. The pattern node records what its match gives
  (`tir::MatchGivens`: the type of each context variable at the match,
  and the equalities). And once the final substitution is applied,
  `TClause::read_through_match_eqs` reads every type inside an
  alternative through the alternative's equalities, while the refined
  variables are still the skolems the equalities name: the checker
  types an alternative in the refined environment, so this changes only
  the types inference connected to the index after the alternative was
  left — but those must change, because everything downstream reads a
  method's instance off the type its use carries.
- **Derived `Show` and constructor fixity.** A `Constructor` carries
  how it was declared (`declared_infix`: `a :+: b`, ``Int `Tag` String``)
  and its declared fixity (`fixity`, filled in by `Rename::constructor`
  from `ModuleLoader::fixities` — the table chains are grouped by, under
  the constructor's canonical name, so it is the defining module's
  wherever the type is shown). `derive.rs::show_form` turns the two into
  the form §11.4 prescribes: infix with both operands at `prec + 1`, or
  prefix with a symbolic name in parentheses. The derived `showsPrec`
  is the runtime string rule (`__mll_shows_prec d (show x) s`) for every
  constructor that rule can read — one shown as a capitalised name — and
  for a type with operator constructors a `case` on the constructor in
  front of it: `if d > p then "(" <> show x <> ")" <> s else show x <>
  s`, `p` the constructor's precedence (10 for a symbolic one shown
  prefix). A type without operator constructors gets the code it always
  got.
- **Deriving** (`typechecker/derive.rs`) — auto-generates `Show`/`Eq`/etc.
  A derived instance is registered like a written one: with GHC's derived
  context (inferred in pass 4b by `infer_derived_contexts` from the
  instance's `DerivedDemand`s — what the class at each field type
  reduces to through the instances, nothing for a phantom parameter),
  recorded on the `InstanceInfo` and as each method function's
  `fn_contexts` entry,
  so the solver reads it through `instance_context_demands` and the
  monomorphizer builds the instance's dictionary form from it exactly as
  for `instance Show a => Show (Box a)`. Builtin instances registered
  without a context (`context: None`) keep the structural rule (every
  type argument needs the class). Deriving registers the instance and
  its `DerivedObligation` (see pass 4a/4b above); the check runs after
  every instance of the module exists.
  `derive_functor` generates GHC's fmap by field shape
  (`functor_map_value`): a tuple by a `case`, a function by `\b -> map
  (g (comap b))` with the direction flag `contra` flipped for the
  argument, a type constructor by the class method `fmap` at that
  constructor — resolved by the monomorphizer like any other method use,
  so a field `f a` over a parameter goes through the dictionary the
  inferred context (`Functor f`) provides. Only the bare parameter in a
  backwards position is refused. A newtype's deriving clause runs the
  same generators over a synthetic one-constructor shape
  (`process_deriving`) and drops their `derived_strict` claims: a
  newtype constructor match forces nothing. `Eq` and `Ord` are the
  exception to "same generators": GHC derives those two for a newtype by
  coercing the wrapped instance (in every language mode), so
  `derive_eq`/`derive_ord` ask `newtype_field` first and build each method
  as the wrapped type's own (`newtype_method`: `m (N a) (N b) = m a b`,
  `N (m a b)` for `max`/`min`). The derived `showsPrec` makes
  no strictness claim either — the runtime precedence rule
  (`__mll_shows_prec`) reads the precedence only where it could write a
  parenthesis, and its demand row says so.

  **Shape of the derived `Eq`/`Ord` (O10/M15).** Every derived method is
  linear in the constructor count, and the cross-constructor decision is
  one read of the constructor's declaration index. The index is the TIR
  primitive `SpecKind::ConTag { type_name }` (`derive.rs::con_tag_expr`,
  type `Int`, one argument forced to WHNF), which codegen lowers in O(1)
  from the representation it chose in `data_constructor_stmts`
  (`module.rs::con_tag_ast`, the mirror of that choice, arm for arm): an
  integer-tagged enumeration's value IS its index; a tagged sum keeps it
  in slot 1 of the value table; a `LuaDict` string enumeration's value is
  its tag string, mapped back through a per-type table
  `{ ["tag"] = index, … }` that `module_stmts` emits (in a `__mll_fn`
  slot) only for the types some surviving body reads the index of
  (`con_tag_types`, `luadict_tag_index_types`). A single-constructor
  type has no tag and the derives never build a `ConTag` for one
  (`con_tag_ast` reports an internal error if asked). The forms:

  - *Enumeration of n ≥ 2 constructors*: `==` is `conTag a == conTag b`;
    `compare` is `if conTag a < conTag b then LT else if conTag a ==
    conTag b then EQ else GT`; `<`, `<=`, `>`, `>=` are the Int operator on
    the two indices; `max`/`min` are GHC's defaults with `x <= y` spelled
    as the index comparison. Constant size whatever n is.
  - *Type with fields (or one constructor)*: `==` and `compare` are one
    clause per constructor for the same-constructor pairs (fields left to
    right, each field through its type's own `==`/`compare`, resolved by
    the monomorphizer), then one fall-through: `_ _ = False` for `==`,
    `if conTag a < conTag b then LT else GT` for `compare` (EQ is
    impossible there: the same-constructor clauses already matched).
    `/=` is the class default `not (a == b)`. Before this, `compare` was
    one clause per constructor PAIR — n² clauses, which LuaJIT's
    control-structure span refused from 66 constructors — and an
    enumeration's relational operators were four more such tables.

  **Which methods a derived `Ord` has (U2).** The methods beside
  `compare` are GHC's (`GHC.Tc.Deriv.Generate.gen_Ord_binds`), because
  the methods of the FIELD instances a derived method calls, and the
  operand order it calls them with, are observable wherever a field's
  instance is not a lawful total order (a `Number` NaN, a written
  instance whose methods disagree):

  - *one to three constructors* (`few` in `derive_ord`): `<` is generated
    like `compare` — one clause per constructor, `case compare a_i b_i of
    { LT -> True; EQ -> …; GT -> False }` for every field but the last,
    the last field's own `<`, `False` for a constructor without fields,
    and `conTag a < conTag b` as the fall-through — and `a <= b = not (b
    < a)`, `a > b = b < a`, `a >= b = not (a < b)`;
  - *four or more constructors, and none*: only `compare` is generated;
    the other four are the class defaults, written out (`a <= b = case
    compare a b of { GT -> False; _ -> True }`, `a >= b = b <= a`, `a > b
    = not (a <= b)`, `a < b = not (b <= a)`);
  - `max` and `min` are never generated by GHC: the defaults `if a <= b
    then b else a` / `if a <= b then a else b` over the instance's `<=`.

  Each of these bodies names the class method at the type (`<`, `<=`,
  `compare` on `_a`/`_b`), not the generated function, so the specialized
  path resolves it to the function's specialization and the dictionary
  form reads the instance's own composed dictionary. An enumeration keeps
  the index comparisons: it has no field instance to call.

  The compiler-owned shapes follow the same two rules, since base's
  instances for them are these: `Maybe` and the tuples are derived
  instances of at most three constructors, the list defines `compare`
  alone. On the specialized path `structural_ord_impl` generates
  `compare` per shape (`ListCmp`/`MaybeCmp`/`TupleCmp`), `<` for Maybe
  and tuples (`MaybeLt` over the runtime's `__mll_maybe_lt`, `TupleLt`:
  the element comparators for all but the last element, then the last
  element's `<`), and the remaining methods as `OrdFromLt { op, lt }`
  (Maybe, tuples: `not (lt b a)`, `lt b a`, `not (lt a b)`, and `max`/`min`
  selecting by `lt b a`) or `OrdFromCmp { op, cmp }` (lists: the defaults,
  each a test for GT of `cmp a b`, or of `cmp b a` for `<` and `>=`). The
  dictionary path builds the same functions over element dictionaries
  (`structural_dict`: `structural_cmp_dictform`, `structural_lt_dictform`,
  and `derived_default_dictform` with the operand order of each rule). An
  element no instance reaches takes the type-erased `__mll_cmp`/`__mll_lt`.
  `Either` and `Ordering` are Prelude `data` types and take the derive.
  The cases `ord_method_calls` (a component type whose methods report
  each call), `ord_partial_order_nan` and `ord_partial_order_shapes` pin
  all of it against GHC, at the types themselves, through dictionaries
  and through existentials.

  `derived_strict` stays true for every method of a `data` type that has
  constructors: each body forces both operands on every path (the
  same-constructor clauses of `==`, `compare` and `<` match constructor
  patterns on both positions, the index read forces its operand, and
  every other body ends in the instance's own `<`, `<=` or `compare` on
  both operands), so the demand analysis pins the all-strict row as
  before. The consumers
  that know the primitive: `demand.rs` (the argument is demanded to WHNF,
  both walkers), `thunks.rs::expr_yields_whnf` (an index read is a Lua
  integer, never a thunk), `dce.rs` (no function reference), and
  `module.rs`/`expr.rs` for emission; the shape test
  `derived_ord_eq_are_linear_in_the_constructor_count` pins the linear
  size.

---

## 4. Monomorphization (`mono.rs`)

The primary mechanism for compiling polymorphism and typeclasses to plain Lua.

Idea: walk the TIR, collect every **concrete** type instantiation of each
polymorphic function actually used, and emit one specialized copy per unique
instantiation with a **mangled name** (`count·IntTInt`: `ast::minted`, a
spelling no source name has), rewriting call sites to point at the
specialization. After this pass, typeclass methods are gone — they've become
ordinary monomorphic functions (`eq_Integer`, …), which is exactly why
constant folding (§7) can then recognize them.

- A `Demand` (poorly-named collision with §5 — here it means "a specialization
  request": function name + concrete type args) drives the worklist.
- **Dictionary-passing fallback:** pure monomorphization can't handle
  *polymorphic recursion* (a function that calls itself at a different type
  ad infinitum → unbounded specializations). For those cases the compiler
  falls back to passing typeclass dictionaries at runtime. So the model is
  "monomorphize by default, dictionary-pass when specialization wouldn't
  terminate." The guard is a per-function cap (`SPEC_LIMIT`, 17: the
  number of copies kept, which every check and every message that states
  the cap reads), so a
  function keeps up to 17 specializations and the 18th distinct
  instantiation trips it (`trip_spec_cap`). The trip purges every copy of
  that function — by recorded name, never by prefix — and switches it to
  the form that serves any number of instantiations: a constrained
  function becomes dictionary-passing (`dict_passing_fns`; `run`'s
  worklist rewrites its body and every call site), a constraint-free one,
  which has no dictionary form, keeps its generic copy and is shared like
  a prelude builtin (`arity_only_fns`). Call sites rewritten to a purged
  copy of a constraint-free function are redirected to the generic copy
  afterwards (`purged_specs`); a purged copy of a constrained function
  keeps its name — the copy itself where it was already emitted, else a
  stub of its type that calls the dictionary form with the dictionaries
  for that type (`dict_stub`, `ground_forms`) — because a reference to
  the bare dictionary-passing function is right only at a call site the
  rewrite reaches, and the references made before the trip sit anywhere:
  a first-class use, the element function a structural thread
  (`SpecKind::ListEq` & co.) carries by name. The same stub is what a
  dictionary-passing method resolves to at a concrete type after the
  trip (`specialize_instance_fn`). The
  one use neither shared form can serve is an arity-widening one. A
  function value of type `T` is one Lua function of as many parameters
  as the GROUND type `T` has arrows, wherever it was made; a body
  compiled with a type variable unknown counts no arrow that variable
  hides — it emits one parameter per arrow of the declared type, calls a
  function it was handed with the arguments the type it can see calls
  for, and builds its own lambdas at the arrows it can see. So two
  instantiations may share a body only if they agree on the arrows of
  every variable in an ARROW-EXPOSED position of the declared type
  (`exposes_arrow`): the result of an arrow at any depth — the function's
  own result (`apply (\x y -> …) 1 2`: more arguments than the shared
  copy has parameters), the result of a function it is handed (`two ::
  (a -> b) -> a -> [b]` at `b := Int -> Int` calls a two-parameter
  function with one argument) or returns (`konst :: a -> [b -> a]`) —
  and an argument of a data type that puts its parameter in such a place
  (`tycon_arrow_params`: `data Fn a b = Fn (a -> b)` exposes `b`; the
  least fixpoint over the constructors' field types; a type variable in
  head position, `f a`, exposes every argument, since `f` may be such a
  type). An arrow's argument, a list element, a tuple component and an
  action's result carry the value as it is. The declared type is the
  whole interface between the copy and its users, so a variable exposed
  nowhere in it can be a function type without either side noticing. A
  use that binds an exposed, unconstrained variable to a function type
  (`arity_widening`; no class has an instance at a function type, so a
  constrained variable is never bound to one) keeps a copy keyed by its
  arrow shape (`arity_shape`, `widening_copy`): an ordinary
  specialization of a shared function, a dictionary-passing copy of a
  dictionary-passing one (`widened_dict_callee` — a call site inside a
  dictionary-form body, a stub and a reverted call site take it as the
  main walk does), the copy at the shape for an instance method that is
  shared past its cap (`shared_method_at`). One copy per shape bounds
  them; more than 17 shapes of one function (a polymorphic recursion
  that uses itself at a function type one arrow longer at every level)
  is a compile error, the one case with nothing to fall back to.
  A TYPE-FAMILY APPLICATION hides arrows as a variable does — `Fn a`
  shows none and is `Int -> Int` at `a := Int` — with one difference:
  the arrows are a function of the whole image, not of its shape (`Fn
  Int` and `Fn Bool` are images of one shape). So a use that turns an
  arrow-exposed family application the function depends on into a
  function type (`family_widening`) takes the copy at the use's TYPE
  (`arity_shape` returns the canonicalized use type), compiled with the
  application reduced. Which applications count is `family_templates`:
  those in an arrow-exposed position of the declared type, of the type
  of anything the body calls or hands to code that may call it (the
  function part of an application, an operator's operands, the
  instantiated type of a referenced function that is not one of the
  body's binders) and of every lambda the body builds. A value the body
  only moves — a pattern variable, a constructor argument — needs no
  copy. The declared-type matcher behind all of this
  (`collect_subst_with`) binds nothing through a family application of
  the pattern: what stands opposite it at a use is the reduct, whose
  parts are not the pattern variables' images. Copies per type are
  counted like copies per shape, and two uses have none: a polymorphic
  recursion whose application is a function type at every level runs
  into the shape limit, and a dictionary-passing function has copies
  over its own variables only (`push_family_arrow_error`). Both are
  compile errors, documented in HASKDIFF. A class METHOD whose result
  is such an application is reconciled instead: the instance's method
  has the arity of its reduced type, the reader of a dictionary calls
  it at the arity the class signature shows, and a dictionary holds the
  method behind an adapter of that arity (`family_arity_adapter` for a
  static dictionary: a function whose declared type is the unreduced
  signature at the instance, returning the implementation applied to
  its arguments; `generate_dictform` emits the same around an
  instance's dictionary form, the dictionaries passed through). What no
  adapter reconciles — such an application in another exposed position
  of a method signature, the result of a function the method is handed
  — is refused where the dictionary is decided
  (`check_dict_method_arrows`).
  A DICTIONARY cannot be copied per use — the body that reads a method
  from it does not know which instance it holds — so the same rule is
  kept from the other side: a dictionary carries each method once per
  arrow shape the program reads it at (`method_shapes`). A
  dictionary-routed use that binds one of the method's own variables to
  a function type in an exposed position of the class signature
  (`method_shape`: `b` in `fmap :: (a -> b) -> f a -> f b`, `a` in
  `pure :: a -> f a`) reads the field of that shape — the signature with
  each such variable replaced by the spine of its binding, `(a -> _s0 ->
  _s1) -> f a -> f (_s0 -> _s1)` — and every dictionary of the class has
  the field: a static table holds the instance method specialized at the
  shape (`shape_impl`; the plain implementation where the instance's own
  type hides the variable, as `IO` does; a function of the shape's type
  around a runtime definition such as the list's `map`, whose call
  codegen adapts with `adapt_runtime_args`), a composed dictionary the
  instance's dictionary form compiled at the shape
  (`add_shape_dictform`, `generate_dictform`). The reading body is itself
  compiled at one shape of its own variables, so the shape of each of
  its method uses is static, and a call into compiled code goes through
  no adapter. A new shape is
  part of the dictionary phase's state, the phase runs until none is
  added, and a composed dictionary built earlier takes its instance's
  final method list when the phase ends (`SpecKind::DictCtor::head`,
  `fill_dict_demands`). The shapes of one method are capped like a
  function's copies, with the same diagnostic. The dictionary convention: one
  parameter per constraint of
  the **superclass closure** of the declared context (`superclass_closure`
  in `mono.rs`; `Ord a` gives an `Ord` and an `Eq` dictionary, in that
  order), each dictionary one class's method table. The typechecker
  discharges a superclass demand by entailment (`class_satisfies`), which
  leaves no runtime evidence, so the closure is what makes `x == y` under
  `Ord a` read a dictionary. The same closure gives a context instance's
  dictionary form its parameters and a constructor with a context its
  hidden dictionary fields (`ExCtor`: one per constraint of the closure,
  whether the constraint is about an existential variable or one that
  reaches the result type); `TFunction::dict_params` is the call
  convention every DictCall site agrees with. An application of such a
  constructor is packed with the dictionaries (`ex_pack_dicts`: the
  constructor's variables are bound from the argument types AND the
  result type — `Ev :: Ev Maybe` has no argument — and a constructor
  without fields is its own saturated application). A match on it gets
  hidden trailing binders for those fields (`ex_rewrite_pattern`), each
  recorded as the evidence for its constraint at the types of THAT
  match, which the checker stored on the node (`tir::MatchGivens::vars`:
  the skolem minted for an existential variable, the scrutinee's type
  for a result-type variable). The node is the only binding: every
  existential skolem is named after its constructor's variable, so a
  nested existential pattern over a same-named variable (`B (A y) p q`,
  both over `a`) is not distinguishable by name. The evidence in scope
  is `Monomorphizer::match_ev` — of the body being walked only:
  `mono_function` sets it aside, because a copy is generated from inside
  the walk of the use that first needs it. `match_dict_for` finds a
  dictionary by class and type, for a type no instance can be read off
  — a rigid type, or a type variable of a body compiled once for every
  type (the shared form of a constraint-free function past the cap:
  `pure` under a match on `Ev :: Applicative f => Ev f` reads the
  binder). At a closed type the instance is used; in a coherent program
  it is the same dictionary (a closed type WITHOUT an instance, which
  only a constructor nothing can apply states, reads the binder too).
  A call of a constrained function whose constraints only
  such dictionaries answer takes dictionary passing
  (`match_dict_call_wanted`). The equalities of a match whose image is
  not a closed type are in `match_ev` as well (`MatchEv::Eq`): a
  constraint the checker solved from a given rewritten through `a ~ (b,
  b)` has no evidence at `(b, b)`, and is dispatched at the type read
  back through the equality (`dispatch_type`, `fold_match_eqs`) — the
  instance at `(Int, Int)` in a copy where `a` is that type, the
  dictionary parameter or captured dictionary for `a` elsewhere. The
  use's node takes that type and its operands are cast to it
  (`use_type_under_match_eqs`, `cast_under_match_eqs`; GHC casts the
  argument along the coercion), so a body no evidence reaches reads
  like any other shared body. The fold happens only where the type as
  written decides nothing: `Show (b, b)` from a `Show b` the
  constructor captured is the tuple's structural dictionary over the
  binder. Two equalities are not folded through: one whose image holds
  a function type (no class has an instance at one, and the fold would
  hide arrows the calling convention counts), and one whose left side
  occurs in its own image, which a copy of a function at the rigid
  variable of one of its own patterns produces (`ev x` under `P x y` is
  a use at `P`'s `b`; the copy for it substitutes that `b` for the
  index, and the pattern's `b` in the copy is another match's). Such a
  copy exists because a use at a rigid type is not a polymorphic use:
  it is specialized at that type, where a flexible variable in its
  place was served by the enclosing copy. The dictionary rewrite passes revisit the extended patterns
  and read the same node, so both passes see one mapping. Method
  dispatch is ONE
  decision for both passes, `dispatch_method` (see `MethodUse`): the
  main walk and the dictionary rewrite call it from every arm where a
  method can appear — a named use, an infix operator (the operator's own
  instantiated type, so either operand may carry the class variable), a
  first-class operator or section (`OpFunc`), prefix negation
  (`Negate`, the `negate` method at `t -> t`) and an overloaded literal
  (`fromInteger`/`fromRational` at `Integer -> t` / `Number -> t`; at
  `Number` the integer literal is converted right there into the
  `TLiteral::Number` GHC's `fromInteger` at Double denotes — see "A
  Number is a double" below). A
  binding that needs no evidence (`needs_evidence`: concrete, or a head
  whose instance demands nothing of the variable parts) resolves through
  `resolve_at_type`; a binding over type variables or existential
  skolems is routed through evidence when `dict_evidence_for` — the
  side-effect-free twin of `build_dict_expr`'s decision tree — finds
  every dictionary it needs in the body's `DictEnv` or the captured
  existential binders; otherwise it is deferred to the rewrite (inside
  the main walk of a dictionary-form body) or takes the type-erased best
  effort (the retained generic copy). The container shapes' Eq, Ord,
  Show and Hashable dictionaries are synthesized per shape
  (`structural_dict`), and a method with constraints of its own
  (`method_dict_constraints`: `traverse`'s `Applicative f`, a source
  class's `describeWith :: Show b => …`) has dictionary parameters for
  them in its dictionary form, after the instance context's, applied at
  every dictionary-routed use (`dict_method_use`); a ground type whose
  head instance has a context and such a method is composed rather than
  tabled (`head_method_needs_context`), and the method's function at
  the instance carries the same constraints in `fn_constraints`, so
  past the specialization cap it is rewritten dictionary-passing like
  any constrained function. A HashMap `hm*`
  operation takes the same decision through `hm_op_use`: at a concrete
  structural key type it becomes a wrapper threading the generated key
  encoder (`structural_key_enc`, Hashable's `__hashKey` at that type)
  and, for the writes, the structural compare the runtime stamps on the
  map handle; at a key type that needs evidence it becomes the
  operation's dictionary form (`hm_dictform`) applied to the key's
  Hashable dictionary, whose encoder decides the store flavor at run
  time (`__mll_hmd_*` in runtime.lua: the scalar encoder means the
  scalar store, `Hashable Number`'s own `__mll_key_number` the scalar
  store under the Number flavor); the enumerators read the key order
  off the handle and need no evidence. At key type `Number` the writes
  and the key-returning enumerators (`hm_number_op`) take the wrapper
  calling the Number family `__mll_hmn_*`: the writes stamp the handle
  (`nk`), the enumerators hand keys back as doubles (Lua 5.3+ stores an
  integral float key as an integer), lookup/member stay the scalar
  functions. At run time a map is a diff+reroot handle (runtime.lua,
  "HashMap runtime"): one mutable store per version family, the newest
  version owning it and every older version a diff chain that reading it
  replays onto the store (rerooting). The one invariant every operation
  on a version obeys is the ORDERING RULE: everything that can run user
  code — forcing the handle, forcing the key and the value, encoding the
  key (a structural encoder forces every component of the key) — happens
  before the operation fetches the version's store (`m.t` or
  `__mll_hm_reroot`), and nothing that can force a thunk stands between
  the fetch and the index, because a forced thunk may read another
  version of the same family and that read reroots the store already in
  hand (`hmLookup (2, hmSize m2) m1` found m2's entry when the key was
  encoded after the fetch — H1). The forcing enumerators (show, the FFI
  marshallers) obey it by snapshotting the store (`__mll_hm_snapshot`)
  before forcing any value.

- **A Number is a double.** `Number` is an IEEE double on every host and
  never carries Lua's integer subtype (that subtype is `Int`'s): a
  Number that holds a Lua integer does int64 arithmetic that wraps at
  2^63, has no sign of zero, compares exactly where GHC rounds, and shows
  integer-style through the erased `show`. One invariant, kept at every
  producer:
  - an integer-syntax literal at `Number` becomes `TLiteral::Number`
    in `literal_use` (the nearest double: `n as f64`, a `BigInteger`
    through Rust's correctly rounded parser), so `fold.rs` folds
    arithmetic, comparison and negation at Number in f64 (`-0` is
    `-0.0`) and `literal_ast` spells it as a Lua float
    (`lua_number_literal`); the folder's own `Lit` arm normalizes any
    Integer literal still typed Number — the second line of the same
    defense (the `Int` counterpart: a `BigInteger` literal at `Int` —
    a numeral past i64 — becomes the machine integer GHC's
    `fromInteger` denotes, modulo 2^64, in `literal_use` through
    `integer_literal_as_int`, the one `wrap_decimal_to_i64` the pattern
    path uses, with the folder's `Lit` arm as its second line; left as
    digits it was hoisted into the Integer pool and an Int was a table);
    a literal PATTERN at Number is spelled as the rounded
    float by `collect_pattern_conditions` (and `__mll_lit_eq` compares a
    float scrutinee against the rounded literal);
  - the runtime: `fromInteger_Number` (the dictionary-routed literal
    `dict.fromInteger(5)`, `fromIntegral`) returns `x * 1.0` for a
    machine number (`* 1.0`, not `+ 0.0`: the sum would lose a `-0.0`),
    `__int_to_double` for a bignum — GHC's `integerToDouble`, correctly
    rounded (nearest, ties to even, ±Infinity past the range): up to
    three 2^24 limbs a Horner walk in doubles rounds exactly once (the
    top two limbs are an exact 48-bit integer, the scaling by 2^24 is
    exact, the last `+ limb` is the one rounding); from four limbs up the
    walk would round twice and lose the low limbs that decide a tie, so
    the wide path rounds the top four limbs (73 bits or more) ONCE —
    `hi + lo`, hi the top two limbs scaled by 2^48 (a float literal, so
    a 64-bit-integer host cannot wrap the product), lo the next two —
    and then decides whether the lower limbs can change that result:
    they add less than one unit of the rounded integer's lowest bit
    while its rounding midpoints are integers, so only an exact tie that
    went to even BELOW the midpoint moves, by one ulp, when some lower
    limb is nonzero. `delta = (hi - acc) + lo` is V - acc exactly
    (Sterbenz, then an integer sum below 2^53), and "half an ulp below"
    is `acc + 2*delta` landing exactly one ulp up. The result is scaled
    by the lower limbs' width with exact power-of-two multiplications
    (no `//`, bitwise ops or `pow`, so LuaJIT and PUC agree; a value
    past 2^1024 overflows to Infinity as IEEE says). A doubles-only
    host's `__int_to_machine` IS that conversion (its `Int` is a
    double); `read` at `Number` converts integer syntax through it too
    and applies the sign afterwards (`"-0"` → `-0.0`);
  - the FFI boundary: `decode_desc` gives a `Number` leaf the
    `num` descriptor (checked and normalized by `__mll_ffi_decode`, and
    written back into a validation-only record/tuple so the host's table
    holds the double); a BARE `Number` result is `(call) * 1.0` inline
    wherever the compiled code holds the host value (`ffi_result_inline`:
    pure/IO calls in either spelling and `Const` reads) — one multiply, no
    decoder call on the `sqrt` path — and the `num` descriptor where a
    runtime helper makes the call (see the FFI bullet under Codegen).
    The arg direction needs nothing (a Number leaving is a double);
  - the HashMap Number flavor above (keys enumerate as doubles);
  - lib/JSON.mll: `JNum` is a double, integer syntax and Ints beyond 2^53
    travel as `JInt`.
  Checkable two ways: `compile_with_whnf_refutation` rebinds
  `show_Number` to `__show_Number_checked`, which raises on the integer
  subtype at the point a Number is shown (every corpus case runs under
  it), and the backend fuzzer's `Number` vocabulary compares against a
  strict IEEE reference with GHC's `show` layout.
- **An Int has no sign of zero.** GHC's `Int` is an integer with one
  zero. On Lua 5.3+ so is mata-ll's (the integer subtype); on a
  doubles-only host (LuaJIT) an `Int` is a double, and `negate 0`,
  `0 * (-5)`, the floor division of 0 by a negative and `math.ceil(-0.5)`
  compute -0.0 — in the runtime's `negate_Int`/`div_Int` and in the
  inline arithmetic codegen emits for Int alike. The producers stay as
  they are (Int is the performance escape hatch; `negate`, `*`, `div` are
  hot and partly inlined), because every Int OPERATION is blind to the
  sign: `==`, `<`, `+`, `%`, table indexing (Lua stores -0.0 under the
  key 0) all treat the two zeros as one value. The sign is visible only
  where the value leaves Int, and each such observer canonicalizes
  through `__mll_int_to_number(x) = x + 0.0` (IEEE: the sum of
  opposite-signed zeros is +0 under round-to-nearest; every other double
  is unchanged; LuaJIT's trace compiler does not fold `x + 0.0` away, for
  exactly this reason; on Lua 5.3+ the same expression is `int2Double`):
  - text: `__mll_show_integer` (behind `show_Int`, `showsPrec_Int`, every
    derived and structural show at Int, Data.Map's key show) formats the
    canonical double with `%.0f`; the erased `show`'s number branch calls
    `__mll_show_integer` for every number it cannot prove a Double, so a
    whole double on LuaJIT prints as an Int there (a `-0.0` Number that
    reaches the erased path prints as `0`, the documented erased-show
    limit). `__mll_shows_prec` and `__mll_show_arg` parenthesize on the
    string's leading `-`, so `(-0)` cannot arise once the string is `0`;
  - the Number conversions: `fromIntegral`/`fromInteger . toInteger` and
    `toEnum` at Int -> Number lift through the Integer box
    (`fromInteger_Integer` maps every zero to the one `__int_zero`, and
    `__int_to_double` of it is +0.0), and the JSON library's `intToNum`
    IS `__mll_int_to_number` (its old `tonumber` binding handed the sign
    through, so `toJSON (negate 0 :: Int)` encoded as `-0`);
  - `read`: `__mll_read_item_int` applies the sign as `0 - v`, so
    `read "-0" :: Int` is +0 and `read . show` is the identity;
  - map keys: `__mll_key_scalar` encodes a doubles-only -0.0 as the key
    `0` by hand, and the scalar store's Lua table indexes -0.0 as 0;
  - `string.format("%d")` (the Integer renderer's groups, JSON's integral
    double path) prints `0` for -0.0 on both hosts.
  Not canonicalized: an Int crossing the FFI boundary to the host (an
  argument, an exported function's result, a LuaDict field) is the Lua
  number as it is; the host can print `-0` with `tostring` (CAVEATS, "Int
  overflow wraps silently"). On Lua 5.3+ nothing changes: an Int is never
  a -0.0 there, and a float-subtype Int zero formatted as `"0"` either
  way. Pinned by the GHC-goldened `int_sign_of_zero` (identical lines on
  both hosts) and the self-asserting `int_sign_of_zero_boundary`.
- **A rounding to Int yields an Int.** GHC's `floor`/`ceiling`/
  `truncate`/`round :: Double -> Int` are `fromInteger . (… :: Integer)`:
  the exact integer, narrowed modulo 2^64 like every Integer -> Int
  conversion, and 0 for NaN and the infinities (decodeFloat's mantissa
  times 2^972 is a multiple of 2^64). Lua's `math.floor`/`math.ceil`
  return that integer only while it fits a 64-bit integer and the FLOAT
  otherwise, so the Prelude's `floor :: Number -> LuaPure "math.floor"
  Int` was a type lie for NaN, ±inf and |x| >= 2^63 — it showed
  `Infinity` or a 301-digit numeral, and `round`'s `fromIntegral n` sent
  `fromInteger_Integer`'s limb loop around forever (`n % B` of a
  non-finite number is NaN, never 0). The Prelude's `floor`/`ceiling`
  (and LMath's `floor`/`ceil`, the same declarations, and JSON's
  `numFloor`) are the runtime's `__mll_floor`/`__mll_ceil`: the native
  call plus two comparisons on the fast path (a fitting result lies in
  [-2^63, 2^63), the very test Lua applies before returning an integer),
  and otherwise the wrap — 0 for a non-finite result, else
  `math.fmod(r, 2^64)` moved into [-2^63, 2^63) by one addition or
  subtraction of 2^64, then `math.tointeger`. Exact without `//`, bit
  operations or a bignum: a double of magnitude >= 2^63 is a multiple of
  its ulp (>= 2^11), C's fmod is exact for every pair of doubles, and a
  multiple of 2^11 below 2^64 in magnitude has at most 53 significant
  bits — so the result is the representative of r modulo 2^64 in Int's
  range, GHC's `integerToInt`. On a doubles-only host that double IS
  GHC's exact Int (the same 53-bit argument), so LuaJIT prints GHC's
  digits; arithmetic on it past 2^53 is the host's documented limit.
  `truncate` is still `if x >= 0 then floor x else ceiling x`, and
  `round` computes its fractional part as `x - floor_Number x` in
  doubles (the floored double, re-floated at the FFI boundary), never
  from the wrapped Int: exact for every x outside (-0.5, 0) by Sterbenz,
  and inside it rounding can only reach 0.5 from above, where the tie
  rule at n = -1 picks the same 0. `fromInteger_Integer` rejects a
  non-integral or non-finite argument with an internal error instead of
  looping — a second line of defense that only an FFI declaration typing
  a float-returning host function `Int` can reach now. Pinned by the
  GHC-goldened `round_to_int_nonfinite` (identical lines on both hosts)
  and `round_to_int_wrap` (Int arithmetic on the wrapped values, Lua
  5.3+); the backend fuzzer's roundings take operands past 2^63 and the
  quotients `1 / 0`, `(-1) / 0`, `0 / 0` against a bit-level reference.
- **First-class operators** (`opfunc_value`): a first-class `(op)` is
  the value of whatever `op` denotes, decided once in the monomorphizer
  (the main walk and the dictionary rewrite call it from their `OpFunc`
  arms). The resolver binds an operator-position name like a prefix
  reference, so `op` names one entity: a local binder or an ordinary
  function — a user operator, a Prelude source operator (`^`, `$!`,
  `=<<`, `<$`), a backtick name — is the name's own use, a `Var` at the
  instantiated type walked on like the prefix spelling (specialization,
  arity-widening copies, dictionary passing, the cap); a class method is
  dispatched like an infix use; and only a spelling codegen lowers as a
  first-class value itself (`names::first_class_op_lowered`: `++`, `!!`,
  `:`, `$`, `.`, `>>=`, `>>`, the integer division wrappers, and the
  Lua-native operators `names::native_binary_op` spells) keeps the
  `OpFunc` node, after a method of that spelling has resolved natively
  (`+` at Int, IO's `>>=`) or been deferred. Codegen's `op_func_ast` emits
  exactly those lowerings — each a codegen-emitted function returning
  WHNF, so a higher-order consumer's single unwrap of its result is sound
  (`(++)` forces the suffix it hands the runtime, which returns it
  unchanged for an empty prefix) — and `builtin_op_lambda` refuses any
  spelling outside the native table: the old fallback emitted the
  spelling as a Lua operator, which made `(^)` Lua's float power and a
  user operator a Lua syntax error.
- **Dictionary construction** (`build_dict_expr`) is one decision tree
  per demanded (class, type), the type taken in family-normal form: the
  body's parameter for a constrained variable, the captured binder for
  an existential skolem, the body's parameter for a compound constraint
  it declares (`Show (f a)`, `Show (F a)`: `dict_param_for_arg`) — and
  for such a type with no parameter, an applied variable or a family
  application that does not reduce, no dictionary: that body is the
  retained generic copy of a function whose uses are all served by
  copies where the type is known, exactly as for a bare variable (the
  checker admits a class at such a type only under a declared
  constraint) — and
  otherwise `decide_dict` — the instance's dictionary form closed over
  the dictionaries its context demands (`compose_instance_dict`, a
  `SpecKind::DictCtor`) for a type over the body's variables or hidden
  types AND for a concrete type whose instance method is itself
  dictionary-passing, the synthesized shape dictionary for a container
  over such elements (`structural_dict`), and a static table of resolved
  method implementations (`build_concrete_dict`, a `SpecKind::Dict`) for
  everything else. A CONCRETE type's dictionary needs no evidence from
  the demanding scope, so it is not decided at the site: the site holds a
  `SpecKind::DictDemand` placeholder and `run`'s dictionary phase decides
  every demand in one step (`materialize_dicts`), after the body and
  call-site rewrites of the pass. The phase is a fixpoint: rewriting a
  body can flag further dictionary-passing functions (a sibling
  constrained call), and deciding a dictionary can trip an instance
  method's cap (resolving `showsPrec` at the 18th `Box T` purges the
  method's copies and switches it to dictionary passing); a pass that
  flags or trips anything is followed by another, which rewrites the
  new bodies, re-runs the call-site pass, and decides every demand
  again, and the pass that changes nothing is the last — its decisions
  are the ones put in (`fill_dict_demands`). Deciding a table at the site
  froze specialization names that a later trip purged (T13: the purge
  rewrite renamed them to the dictionary form, and every call through
  the table was off by one argument); now no table is ever renamed.
  A dictionary FIELD holds a function for a method with arguments
  (every implementation is emitted as a Lua function) and the method's
  VALUE for a nullary one — a CAF slot, a thunk until forced
  (`SpecKind::DictCtor` builds the field by `method_field_arity`:
  the class signature's arrow spine plus the method's own dictionary
  parameters). A method has one field under its own name and one per
  arrow shape it is read at (`method_shapes`, above), named by the
  shape and built by the same rule from the signature at that shape.
  Every dictionary read (`DictAccess`/`DictMethod`)
  carries that verdict as `nullary`, and the backend's WHNF and
  cheapness judgments (`is_cheap_with`, `expr_yields_whnf`) treat a
  nullary read like a variable read — forced where WHNF is required,
  passed raw where it is not — and a function-valued read as WHNF.
  A dictionary form's evidence table (`ensure_dictform`) names each
  context constraint after the variable as the method's BODY spells it
  (the checker's `a2114`, a default method's `_inst196`), not as the
  instance head does — the table is read by name, and with the head's
  names a two-variable context (`Show (Pair a b)`) read `b`'s dictionary
  as `a`'s.
- Type substitution into specialized bodies is what makes the copies concrete.

If you ever see runtime `nil` where a method should be, suspect a missing
specialization or a call site the rewrite didn't reach — start in `mono.rs`.

### The order of generated definitions

The module `run` returns lists the program's own functions first, in the
order the checker gave them (source order, an imported module's before
the importing one's), and after them every definition the pass generated
(`generated`), in the order its generation FINISHED. What that order is:

- The main walk takes the instance methods first, then the functions, each
  list in order; inside a definition, a clause's body before its `where`
  bindings, an expression's parts left to right. A copy is generated at
  its first demand (`specialize_at`), and pushed once its own body has
  been walked — so a copy its body demands precedes it.
- The dictionary phase follows: the dictionary-passing bodies are
  rewritten in the order of their names (`dict_fns.sort()`), which is
  where dictionary forms and shape copies are generated; the call-site
  pass runs over the functions in list order; the ground dictionaries are
  decided in first-demand order (`dict_demands`). The copies regenerated
  at a cap trip come in the order of their names (`trip_spec_cap`).

Every step is a walk of the typed program or of a sorted list: no
`HashMap`/`HashSet` is iterated on a path whose order reaches the module
(each place that would have is sorted, and says so), and nothing of type
inference's own state — the numbering of its variables, the order it
solved constraints in — takes part. So the emitted text is a function of
the program text, the same in every process; `emission_order.rs` compiles
in five processes and compares.

It is not a function of each definition alone. The order follows first
demand, so swapping two use sites swaps the copies they demand, and a
definition added elsewhere — a dead one too, since dead code is removed
after this pass — moves a generated definition it is the first to demand.
Both permute the emitted definitions and change none (measured over the
test corpus with two dead definitions added to every file: of 838
programs, 98 came out permuted, 13 differed in the source positions
their messages carry, none in anything else). What the order can and
cannot do to a program is §8's subject ("The order of the emitted
definitions"). Three numberings in the emitted text follow the same
order and move with it: a definition's `__mll_fn` slot (its position in
the module), a lifted thunk body's `__mll_tkf` index (emission order),
and the binder of a dictionary a constructor captured (`__exd<k>_<i>`,
numbered by `ex_binder_counter` across the module so that no two
binders meet when one body is inlined into another). A generated NAME
(`count·IntTInt`) is a function of what it names — base and type — and
never reaches the Lua; the one exception to "of what it names" is the
`·_2` disambiguator `mangle_name` appends when two types' suffixes
collide, which goes to the later-generated one.

---

## 5. Demand / strictness analysis (`demand.rs`)

mata-ll is **non-strict by default**: codegen represents unforced values as
thunks. That's correct but allocates. Demand analysis recovers performance by
finding parameters that are *always forced on every path* through a function
body — those can be passed eagerly (no thunk) and forced at entry.

- Produces per-function strictness info (`DemandInfo`): the boolean
  `strict_params` rows plus structured per-field/per-element demand rows
  codegen uses for let/where bindings.
- **Cross-function, greatest fixed point:** if callee `g` is strict in
  argument `j`, then `f(... g(x) ...)` makes `f` strict in `x`. The analysis
  seeds *optimistically* (every parameter strict) and shrinks rounds until the
  rows are consistent (`analyze`). The greatest fixed point — rather than the
  least — is what lets self- and mutually-recursive parameters (notably tail
  accumulators) be recognized as strict.
- **A row applies to a call only when the call saturates it.** A row says
  what the callee forces when it *runs*; a partial application builds a
  closure and runs nothing, so `f x = seq (g x) 1` is lazy in `x` for a
  two-parameter `g` (GHC prints 1 for `f undefined`). One predicate
  (`call_saturates`: supplied arguments ≥ row length) gates every row
  consumer — the boolean rows (`demand_strict_args`), the structured rows
  (`apply_callee_row`) and the captured-demand sets of where-local
  functions — for prefix, specialized and dictionary-passing calls alike;
  an over-saturated call still applies the row to its own positions. The
  cost is precision on a partial application the body saturates later
  (`case g x of k -> k 1`): that argument stays a thunk.
- Runs late, inside codegen, so it sees final monomorphized code.

This is an optimization: getting it *wrong in the conservative direction*
(marking too few params strict) only costs speed, not correctness. Marking a
param strict that is *not* always forced would change semantics — that's the
direction to be careful about when editing.

The rows feed the per-parameter calling convention
(`codegen/analysis.rs`, `analyze_param_conventions`): one row per function,
computed once and read by BOTH the parameter binding and every call site,
so the two ends cannot drift. A position is forced on every path when the
demand row says so, or when the function's FIRST clause forces it on every
call — its pattern scrutinizes the column and no column to its left can
fail (`first_clause_forces_on_every_path`; a clause matches left to right
and is abandoned at the first failing column, so `f (x : _) (y : _) = …;
f _ _ = 0` forces column 1 only after column 0 matched, and `f []
undefined` is 0 as in GHC). Every other scrutinized column is forced inside
the clause conditions by the match emitter (`pattern.rs`,
`match_scrutinee`), once at the chain split when sound
(`later_clause_force_col`). A where-local function group applies the same
predicate.

The clause condition is built once, by `collect_pattern_conditions`, for
every match emitter (the clause chain, the guarded block, the
value-position `case`), and a pattern contributes its force to it whether
or not it tests anything: a tag, a literal, a `Just` or a cons test reads
the forced scrutinee, and a tuple, a single-constructor record or a
LuaDict record that tests nothing beneath it contributes the forced
scrutinee itself as an always-true conjunct (`Cond::Force`,
`push_force_cond` — its value is the table the pattern destructures), at
the pattern's left-to-right position. A bang pattern over a variable or
wildcard (`!x`, `!_`) contributes the same kind of conjunct
(`push_bang_cond`), spelled `(__force(p) or true)` because the value it
forces may be `false` or `nil`. The `and` chain alone therefore
reproduces GHC's match order: `(_, _)` under a `Just` diverges on ⊥, and a
tuple column left of a failing column is forced before that column is
tried. An integer literal pattern's test is Haskell 2010 §3.17.2's
`scrutinee == fromInteger k`, decided by the pattern's checked type
(`TPattern::LitPat` carries it; the checker wants `Eq` and `Num` of it):
the monomorphizer's pattern walk (`literal_pattern_use`) leaves a pattern
at `Int`, `Integer` or `Number` alone, and codegen spells those as a
native `==` against the literal's exact 64-bit or double value
(`lua_int_literal`, `wrap_decimal_to_i64` for GHC's wrap of an
out-of-range literal at `Int`) or the bignum compare against the interned
`__mll_biglit` entry; at a type whose `==` is a function it rewrites the
pattern to `TPattern::LitEq`, the type's `==` (dispatched exactly like a
guard's, `dispatch_method`) over the literal converted by the type's
`fromInteger` (`literal_use`) — a module-level constant per (literal,
type) at a ground type, the dictionaries' methods in a dictionary-passing
body (the rewrite's revisit of the patterns decides what the main walk
deferred, through `cur_dict_env`), and the captured dictionaries of a
constructor pattern for a literal in one of its own fields (which codegen
reads off the matched value, `pattern_dict_paths`, since the clause binds
nothing while its match is tested). A pattern whose type codegen cannot
name — a local binding left polymorphic — keeps the runtime's
type-directed `__mll_lit_eq`. A trailing force of a pattern that binds a variable is left to the
binding statement that follows the condition (`clause_condition`), and a
scrutinee already in WHNF (entry-forced, chain-split rebind, a forced
`case` scrutinee) is a bare name there and contributes no force.

---

## 6. Exhaustiveness & pattern matching

Pattern checking returns typed patterns (`check_pattern`,
`typechecker/infer.rs`); coverage lives in `typechecker/coverage.rs`.
Nested/overlapping constructor patterns (e.g. red-black-tree-style
`Branch R (Branch R a x b) y c`) are the stress case.

Two procedures share the work, over one reading of a pattern
(`Matcher::head`: the alternative it asks for and its fields' patterns,
or nothing for a catch-all) and one table of what a value can be
(`Matcher::alternatives`: a type's constructors in DECLARATION order —
`type_cons`, or `ConInfo::variant_index` for the types the Prelude
builds in; never the order of the constructor table, a hash map —
without those `gadt_reachable` rules out for the value's type). A
field's type is its declared type under the type of the value it is a
field of (`field_types`), so an index reaches nested patterns: a `Maybe
(G Int)` asks for no `Just (GB _)`.

**Whether a match leaves a value out** is the coverage matrix's answer
(`Matcher::missing`, matrix-based usefulness checking — see
references): the first column is specialized by each alternative of its
type, an alternative no row names is missing when the catch-all rows
leave something of the other columns out, and the search stops at the
first value found. It answers one of three questions, chosen by its
`Posture`, which differ only in what a row is taken to cover where that
cannot be decided, each erring to the side the answer is used for.
`Reject`: may the match be refused? A leftover value is a compile
error, so a literal pattern reads as a catch-all and a matched
constructor of an index-refined GADT covers everything it heads
(`trusted`). `Warn`: which values of a literal column does nothing
match? A literal covers itself; a leftover is the "literal patterns …
have no catch-all" warning. `Prove`: is the match proven total? Nothing
is trusted; an empty answer is the proof that lets a `case` go without
a failing alternative (§3, "A case in the typed tree is total").

**What a diagnostic lists** has to be GHC's list — which missing
patterns, and in what order —, and that follows from GHC's method
("Lower Your Guards", see references) and from no other, so the list is
computed by it once the matrix has found a match incomplete. The values
not yet matched are a LIST of refinements (`Refinement`, GHC's ∇): for
each value in play, the constructor it was matched to and its fields'
values (`solution`), or the alternatives it was found not to be
(`refuted`). A row is the sequence of constructor tests its patterns
make, left to right and outside in (`Matcher::tests`). Each test splits
every refinement reaching it into the part that fails — uncovered, with
the refutation added (`refute`) — and the part that passes on to the
next test (`matched`); what the row leaves is the failures of its first
test, then of its second, and so on (`uncovered_by_row`), and the next
row starts from that list. A refinement that can hold no value is
dropped where it arises. What is left is written out as GHC writes it.
`inhabiting_patterns` (GHC's `generateInhabitingPatterns`) turns each
leftover refinement into patterns, at most one more than a diagnostic
shows over the whole list (`WITNESS_CAP`, GHC's four, then `...`): a
value known not to be some constructors becomes one pattern per
constructor it can still be, a value nothing is known of stays `_`, a
value known only not to be some literals stays a variable. `render` is
GHC's `pprUncovered`: prefix constructors over arguments in argument
form, a constructor declared infix (`ConInfo::infix`) between its
operands, tuples, lists by how far their spine is known (`[_, _]`,
`(_:_)`), several scrutinees as a sequence of arguments, and `p where p
is not one of {…}` for the variables — the literals in the order GHC's
set keeps them (`refute`). A rejected match that has a literal lists
the `Warn` answer, which is GHC's complete list. The texts are pinned
against GHC's, pattern by pattern, in `compile_errors.rs` ("W88"); a
diagnostic is one line, so the patterns GHC puts below each other are
joined by `, `.

The list of refinements can grow with every row where the matrix
shares work between rows (GHC's checker gives up exactness past thirty
refinements for that reason), which is why it decides nothing here and
runs within a budget (`REFINEMENT_BUDGET`): a match that outgrows it is
reported with the values the matrix found (`Matcher::shapes`), written
by the same `render`.

The rejecting and the warning question are asked of the rows the
program WROTE (`written_rows`): a row the parser's match lowering
collapsed (`Pattern::Lowered`, §1) is replaced by the rows it stands
for. Guards are no part of a row in these two postures — every row
covers what its patterns match (CAVEATS.md) —, while the proof leaves
out an alternative whose guards may all fail and takes a lowered
variable for the catch-all it is. `check_function` asks for a
function's equations (top-level functions, instance methods, class
defaults, selectors), `check_case` for a case's alternatives, and
`local_function_coverage` for the functions of a local binding group —
called by the two places that infer one, `check_clause_in` for a
`where` group and `infer_let_group` for every `let` (a let-expression,
a do-`let`, a guard's or comprehension's `let`, the `let` an
equation's or alternative's own `where` block is lowered to), so a
local function is checked at any depth and in whatever it is nested. A
local function is the run of adjacent `LocalDef`s of one name with
parameter patterns; its rows are those equations' patterns through
`written_rows`. The top-level check reads the columns' types off the
declared signature; a local function need not have one, so the check
runs when the whole group has been inferred and takes the function's
type as inference has it by then — its signature, or its
pre-registered variable under the group's substitution — the knowledge
`check_case` has of a scrutinee. That is enough by construction: a
column that holds a constructor pattern was unified with the
constructor's result type (a GADT index included), and a column of
variables matches every value whatever its type, so a function
polymorphic in a column is judged without that type; a type argument
still open reads as any type. The diagnostic stands at the first
equation and its context line is the binding's frame
(`local_binding_frame`: "the where-binding 'go' (definition of 'f')").

A function's equations are not under that invariant. Their fall-off is
the match compiler's: `pattern_match_block_tails` ends every clause
chain it cannot see to be complete (`clauses_cover_all_constructors`)
in a raise of GHC's text `Non-exhaustive patterns in function <name>`
(`ast::function_failure`) without a position — `error_` inside a local
function group, named after the group; Lua's `error(…, 0)` for a
top-level function, named after its source name (`CodeGen::failure_name`),
which keeps the runtime's `error_` out of programs that do not use it;
the runtime subset is chosen without reading the names in these texts
(`runtime::without_failure_names`) — and the
dead-branch pass of `opt.rs`
drops it behind an unconditional `else`. A `case` in statement position
goes through the same emitter and keeps that statement too; with the
failing alternative in front of it, it is unreachable there.

---

## 7. Constant folding (`fold.rs`)
Post-mono TIR→TIR pass. Folds compile-time-known arithmetic, comparisons,
boolean logic, string concatenation, and literal negation. Recognizes both
built-in operators and the now-resolved monomorphic typeclass methods. Pure
peephole-style reduction; safe to extend with more recognized patterns.
A fold at a `Number`-typed node is double arithmetic: the `Lit` arm turns
any integer literal typed Number into the `TLiteral::Number` it denotes
before the operator folds see it (see "A Number is a double" in §4). A
fold at an `Int`-typed node is two's-complement 64-bit arithmetic: the
`Lit` arm narrows a `BigInteger` literal typed Int to its value modulo
2^64 (`integer_literal_as_int`), and `+`, `-`, `*` and prefix negation
wrap (`fold_int_int`, `is_int`) — the arithmetic the Lua 5.3+ runtime
performs, so folding changes no value there. At any other type a bare
integer literal is a deferred overloaded literal whose instance is not
known, and an overflowing fold declines (an `Integer` promotes). `div`
and `mod` decline on a zero divisor and on `minBound div -1`, where the
runtime raises.

---

## 7a. Expression splitting (`split.rs`)

Post-fold, pre-DCE TIR→TIR pass. A Lua host refuses a chunk at LOAD time
when one expression nests past its parser's recursion budget
(`LUAI_MAXCCALLS` = 200 on PUC, reported as `C stack overflow`;
`LJ_MAX_XLEVEL` = 200 on LuaJIT, `chunk has too many syntax levels`) or
when one function needs more register slots than a frame holds
(`LJ_MAX_SLOTS` = 250, `function or expression too complex`; `MAXREGS` =
255 on PUC). Codegen emits a function body as one expression tree
wherever the source is one, so this pass bounds the tree first.

**Cost model.** `cost(e)` estimates, per TIR node, the syntax levels and
the register slots the emitter will spend on `e` — an upper bound over the
emission shapes, in the units `codegen/nesting.rs` measures (the per-
construct costs were measured on Lua 5.5 and LuaJIT; the table is in that
file's header). The rules worth knowing: a call argument costs
`ARG_LEVELS` (4: the argument, plus the three levels of a `__thunk(
function() return … end)` suspension it may get) and a pending call holds
two slots (callee and frame link) plus one per argument already built; a
native operator's right operand costs `OPERAND_LEVELS` (3: operand, its
grouping paren, a `__force`) and one slot, its left operand one level —
the same for a resolved primitive method applied to two operands
(`semigroup_String s t`, `ord_lt__Int a b`), which `try_primitive_method_app`
inlines to the operator; a
`++` or cons tail is a suspended closure (three levels, slots reset); `.`
nests its inner side as an invoked closure (4); `if`/`case`/`let` in value
position are invoked closures around statements (6 to a branch); a bind
chain's right spine is a statement sequence (free) and its left operand a
runner closure (4); a list literal of eight or more elements is flat
(`codegen::flat_list_literal`, the emitter's own judgment); a lambda, a
thunk or an invoked closure starts a fresh slot frame (`Cost::framed`).

**Budgets.** `LEVEL_BUDGET` = 96 levels for one extracted sub-expression;
96 leaves the hosts' 200 room for the fixed wrapping codegen adds around
a body (up to ~30 levels: chunk statement, function body, thunk or action
closure, pattern-match dispatch closure and condition nesting) and, on
PUC, for the host's own call depth at load time (one level per frame);
the corpus's deepest emitted function reaches 104. The slot budget is per
clause (`Cx::for_clause`): the frame's 232 slots less the clause's own
binders (parameters, where-bindings, every `let` and pattern binder of
the body — an upper bound on the locals codegen declares in that Lua
function), capped at the spill limit (190) and never below `TEMP_BUDGET`
= 48 — so a CAF or a small function keeps nearly the whole frame for its
expressions, and one at the emitter's local limit (180 plain locals plus
the spill table and parameters) keeps the 48 that fit under 250. Both sit
above anything hand-written — an ordinary corpus program emits at most
~50 levels and ~45 expression slots — so a program within budget is
emitted byte-identically.

**Mechanism.** `flatten_expr` rebuilds a body bottom-up; at every hoist
point (`hoist`: call and operator arguments, `if` conditions, `case`
scrutinees, tuple fields, record-update values) a child over budget that
`is_extractable` is replaced by a `Var` and pushed as a `__splitN` binding
of the nearest scope. The scope's bindings wrap its body in one `Let`,
which codegen lowers to sibling `local` statements (or an IIFE whose
bindings are siblings), so a chain of any length becomes a sequence of
bindings each within budget, every one referring to the previous by name.
Extractable: pure first-order values (never IO/LuaIO/ST — effect structure
codegen pattern-matches), plus compositions whose final result is one (a
closure; building it evaluates nothing).

**Laziness and order, per construct.** The pass never decides eagerness
itself: codegen's `let` emitters do (`strict_binding_ok`,
`exact_demanded_bindings`), and they emit a binding eagerly only where
that is unobservable — its body cannot bottom and runs no user code
(`is_cheap_to_force`: concrete operands, non-trapping native operators,
constructors) or the body provably forces it first — and as a memoizing
thunk otherwise, forced exactly where its single reference is. Hence:
- `&&`/`||`: a cut chunk of the right operand is a thunk the Lua `and`/
  `or` reaches only when the left side did not decide, or an eager
  conjunction of provably total comparisons over WHNF values, which
  computes the same booleans and observes nothing; an operand that can
  raise or that is a call makes its chunk a thunk (pinned by
  `deep_bool_chain`'s raising operand past the deciding one).
- `++`: the right operand is a thunk the runtime append reaches when the
  left list is exhausted; a chunk of a chain ending in `undefined` is
  never forced under `take` (`deep_append_chain`).
- `$`: `f $ x` is `f x`; a cut argument is a thunk unless `f`'s row is
  strict there, exactly as `arg_ast` treats a plain application.
- `.`: a cut sub-composition is a let-bound closure, called like any
  local function value; composition is lazy in both sides, so nothing
  runs at the let (`const 7 . … ` applied to `undefined` returns 7).
- `if`/`case` ladders: a branch is a conditional position that binds
  nothing (an `if` arm, a guard) or binds pattern variables (a `case`
  branch); `hoist_branch` floats the bindings cut inside it to the
  enclosing scope unless they `mention` a bound name (a thunk allocated
  on a path that never forces it is unobservable; an eager one is total)
  and then extracts the branch itself when it is still over budget. A
  binding kept inside a branch would be parsed inside every outer arm,
  so floating is what flattens a ladder.
- `>>` (action monads only, the only InfixApp `>>` to reach codegen — see
  `mono::is_action_monad`): a left spine past the budget is rotated to
  the right (`rotate_then_chain`), which the bind-chain emitter writes as
  a statement sequence; both associations run the same actions in the
  same order.
- Binder boundaries: lambda bodies, `let` bindings and bodies and
  where-bindings start fresh scopes — a thunk floated out of a lambda
  would be shared across its calls (full laziness, which GHC applies only
  under `-O`).

**The check.** `codegen/nesting.rs` measures the finished Lua tree with
the hosts' rules (statements, right operands, call arguments, parens,
negations, table items and index keys open a level; a function literal
opens a new slot frame holding its parameters and locals) and
`stamp_violations` — the test harness's compile of every corpus program —
fails on a tree over `MAX_LEVELS` (150), `MAX_SLOTS` (240) or
`MAX_LOCALS` (199). What the pass cannot flatten is a chain of nested
binders (a non-IO do-block of 64 statements, a 193-deep `case` chain on
the previous pattern's variable); CAVEATS lists the measured limits. A
parameter list or an argument list of any width is bounded by the frame
budget pass instead (`codegen/frame.rs`, see "Host limits" under
Codegen).

---

## 8. Codegen (`codegen/`)
TIR → Lua source. The code generator is a module directory,
`mllc/src/codegen/`. Emission is AST-based: the generators build a
`lua::Stmt`/`lua::Expr` tree (`codegen/lua.rs`) and print it once at the
end — no generator writes output text directly. The submodules by
concern: `mod.rs` (the `CodeGen` state struct and plumbing), `module.rs`
(module body layout: constructors, forward declarations, exports),
`function.rs` (functions, clauses, where-binding groups), `pattern.rs`
(pattern-match compilation), `expr.rs` (the main expression walk),
`thunks.rs`/`strictness.rs` (eager-vs-thunk decisions), `action.rs`
(IO/ST bind chains), `fuse.rs` (list-pipeline fusion), `inline.rs`,
`analysis.rs` (whole-program call-site and inlining analyses), `ffi.rs`,
`names.rs`, `util.rs`, `opt.rs` and `annot.rs` (the optimization passes
over the finished statement list and the stamps they act through),
`thunklift.rs`, `tailloop.rs`, `ioloop.rs`, `hoist.rs`, `frame.rs` and
`upvalues.rs` (opt passes 0 and 5 to 9: closure-free thunk lifting,
self-tail-call loops, IO/ST self-recursion loops, loop-invariant
closure hoisting, the frame budget, the upvalue budget), `nesting.rs`
(the hosts' syntax-level and register budgets, measured over the
finished tree), and `runtime.rs` + `runtime.lua` +
`runtime_integer.lua` (the runtime prelude, emitted as an on-demand
subset of the definitions the program references). Generated
output is deterministic (guarded by the `codegen_is_deterministic`
test, and across processes by `emission_order.rs`).

**The order of the emitted definitions.** `module_stmts` emits the
constructors (data definitions in order), the newtype constructors, the
record accessors, the instance methods, then the functions in the
module's order — the program's own, then the generated ones in the
order §4 describes — with `main` last, then the entry point and the
export table. Every one of these is an assignment to a slot of the one
`__mll_fn` table (numbered in that same order before any body is
emitted), so the order costs no Lua local and no definition is a
forward-declared `local`. The order cannot make a program fail to
load or change what it does: a slot is read at load only by a value
binding emitted eagerly, and such a binding evaluates no reference to
another definition (`expr_evaluates_global_ref`; anything that would
is a thunk, forced at first use, after the whole chunk has run) — it
may apply constructors, and those are assigned before every instance
method and function. Every other read of a slot is inside a function
or thunk body, which runs after the chunk has assigned them all.

Responsibilities beyond the obvious translation:
- **Laziness:** emits thunks for non-strict values; uses `demand_info` to skip
  thunking strict params and `analyze_call_sites` to skip redundant `__force`
  calls on values already known concrete. The concreteness set
  (`concrete_vars`, consulted by the `Var` emission) is keyed by Lua name,
  and a claim is a property of ONE binding: every binder is introduced
  through `bind_local_name` (mod.rs), which withdraws any claim a
  same-named enclosing binder left, and the binding site inserts its own
  claim exactly where its source proves WHNF (a convention row, a strict
  `let`/`where` value, a WHNF-yielding bound action, a fused loop local);
  the scope snapshots (`ScopeSnapshot`, `VarsSnapshot` in function.rs)
  restore the set at every scope exit.
- **List-pipeline fusion** (`fuse.rs`, from the App arm of the expression
  walk): `foldl'`/`sum`/`length` over `map`/`filter`/`take` chains and
  `enumFromTo_Int` ranges emit one loop with no intermediate list (the
  module header carries the grammar, the emitted shape and the soundness
  argument). Every consumer, stage and source is recognized by its SOURCE
  identity through `CodeGen::fn_origin` (mod.rs): a mono specialization
  resolves to the function it was generated from (`TFunction::spec_origin`),
  and a class method's implementation at an instance (`foldl'·[]`) to the
  method through `ast::minted_parts`, the one reading of a generated name.
  No pass matches a generated spelling — those are the checker's and
  mono's to change, and a hand-copied `foldl'_[a]` kept the `foldl'`
  consumer dead from 2026-09-03 to 2026-11-03 while the fusion tests
  checked values only (Q44; the shape is pinned now). Which instance a
  method use was dispatched to is read off the argument types (an instance
  is decided by its head type), never off the name.
- **Module-level definitions and local binders:** every module-level
  definition — function, value, constructor function, instance method,
  record accessor — has one definition target, a slot of the `__mll_fn`
  table allocated by `module_stmts` before any body is emitted
  (`fn_table`). The definition is written there (`fn_target`,
  `var_decl_stmt`) and a reference reads it from there (`lua_ref`), from
  a definition emitted earlier, from one emitted later and from the
  definition's own body alike; no definition is a Lua global or a
  module-scope `local`. TIR keeps source spellings for local binders, so
  a local and a module-level definition of one spelling are told apart
  by SCOPE: `local_vars` holds the binders in scope at the point of
  emission, `lua_ref` and `is_local_shadowed` consult it first, and
  every scope exit restores it — nothing a definition's body binds is in
  the set once `function_stmts` returns (`ScopeSnapshot::restore` on
  every exit). Which arm emits a value binding is decided by the shape
  of its right-hand side alone (an action with nothing to evaluate
  before its first effect, emitted as its closure — `is_closure_value`;
  cheap and reading no other definition outside a lambda, built at
  load; otherwise a thunk, an IIFE inside the thunk when it has a
  `where` block — an action that must be evaluated first among them)
  and `slot_always_whnf` mirrors exactly those arms. Whether the value
  mentions its own name is not asked: a self-referential value is a
  thunk whose body reads its own slot, the one-element case of values
  that refer to each other, and a read of itself from inside its own
  evaluation is the ⊥ GHC reports as `<<loop>>`. Until 2026-11 a
  separate arm wrote a value that "referenced its own name" to a bare
  global and compared spellings to decide; a body that merely bound a
  local of that name took it too (Q83). `util::expr_references_name`,
  which that arm used, compares spellings without regard to scope and
  so over-approximates; for its remaining callers (the inline-candidate
  tests, `strict_binding_safe`, the forced-first anchor) `true` is the
  cautious answer.
- **Where groups:** a clause's `where` group (`where_binds_stmts`) is
  emitted exactly once, by the emitter that has just bound the clause's
  pattern variables — `clause_intro_stmts` (pattern.rs) for every
  destructuring or multi-clause clause, the all-simple single-clause arm
  of `function_stmts` (its parameters are the pattern variables) and the
  value arms (a CAF or IO action has no patterns). No arm that goes on to
  `pattern_match_block` emits the group itself: the group's values and
  functions read the pattern variables, and a copy emitted before they
  are locals reads globals.
- **Constructor tracking:** record/ADT layout for construction and field access.
- **Type-specialized operations:** e.g. `show` for lists/tuples is emitted per
  element type, using the `Ty` carried on each `TExpr`.
- **`read`:** the five builtin `Read` instances (`__mll_read_int`,
  `read_Integer`, `__mll_read_number`, `__mll_read_bool`,
  `__mll_read_string`, runtime.lua after the Integer library) are one
  reader: `__mll_read_run` is GHC.Read's `parens` plus readEither's
  leftover check around an item, the three numeric items share
  `__mll_read_signed` (readNumber's `-` lexeme) and
  `__mll_read_lex_number` (Text.Read.Lex's lexNumber: radix prefixes,
  fraction and exponent with its left-biased choices), Int and Integer
  share the digit fold (native below 2^53, else
  `__int_from_digits` and, at Int, `__int_to_machine`'s wrap), Number
  converts integral syntax through `__int_to_double` and a decimal with
  a fraction or exponent through `__mll_read_decimal`
  (numberToRangedRational's placement rule, then the host's correctly
  rounded decimal converter on canonical text), and the String item is
  lexString with lexLitChar's escapes (`__mll_read_escape`, the inverse
  of show's control-name table). Every failure is `error("Prelude.read:
  no parse", 0)`.
- **FFI:** `LuaPure`/`LuaIO` bindings become direct Lua calls; method-call FFI
  (`":write"`) becomes `handle:write(...)`.
  **A host result has one path, shared by every call form** (SPEC "FFI
  results: one rule for every call form"). The typechecker records with
  each import the declared result count of ONE call (`HostFn::tuple` in
  tir.rs, computed by `HostFn::declared` over the payload
  `boundary::call_payload` gives: the
  result under its `IO`, the `a` of a guarded form's `Either String a`,
  the element of an iterator's list) — `Some(n)` for a top-level n-tuple,
  which is Lua's multiple return values. It is taken from the declaration
  because a declared type variable instantiated at a tuple (a fold's
  threaded state) is one opaque value. The six host-call `SpecKind`s
  (`Host`, `Io`, `Try`, `Pcall`, `IoPcall`, `Iter`) all carry that
  `HostFn`; there is no separate tuple-returning kind. In codegen,
  `ffi_result(form, tuple, root)` (codegen/ffi.rs) is the only place a
  result's shape is decided: take n values or one, then the decode
  descriptor of the payload's boundary form (`decode_desc`; `None` for a
  scalar or opaque value). The decision has two renderings and no third:
  - inline, where the compiled code holds the host value
    (`ffi_result_inline`, as an expression `ffi_result_ast` or an action
    closure `ffi_result_action_ast`): `LuaPure` and `LuaIO` in value and
    run position, in the function and the `:method` spelling
    (`ffi_host_call`), and `Const` reads. A tuple is `local _r0, _r1 =
    call` and a table constructor; a bare `Number` is `(call) * 1.0`;
    structure is `__mll_ffi_decode(desc, call, root)`; a bare scalar is
    the truncated `(call)` with nothing around it (the hot path — pinned
    by `ffi_wrapper_keeps_truncating_paren` and
    `ffi_method_form_takes_the_shared_result_path`);
  - as the leading `n, desc, root` arguments (`ffi_result_args`) of the
    runtime helper that makes the call — `__mll_try`, `__mll_pcall`,
    `__mll_iter`, `__mll_wrap_callback_in` — each of which hands them,
    with the call's values, to `__mll_ffi_ret`, the runtime's one result
    function (pack the first n values or take the first, then
    `__mll_ffi_decode`).
  A new call form asks `ffi_result` and picks a rendering; it has no
  decode logic of its own. The method spelling skipping the decoder, a
  method-spelled tuple result emitting `:find(…)` with no receiver, and
  the guarded wrappers keeping one return value were three arms that had
  each re-derived this decision and missed a case.
  **What crosses how is decided once, in `boundary.rs`.** A type's
  *boundary form* (`boundary::Form`) is the one description of it at the
  Lua boundary: a scalar, `()`, a raw value (`LuaUserData`, a `LuaDict`
  string enum), the threaded state, a list (with `packed` when its
  element can be `nil` for the host), a tuple, a `Maybe`, a map, a
  record, `Any`, and for a
  recursive named type a `Knot` whose body refers back to it with
  `Back`. `Cx::form(ty, dir)` computes it or returns the `Reject` (the
  culprit sub-type, the direction, and a `Why`); the position functions
  around it (`import_arg`, `import_result`, `export_arg`,
  `export_result`) decide what a direct argument IS — a callback, an
  optional parameter, a value — on the declared type with the newtypes
  at its top peeled (`Cx::peel`), and hand back an `ArgForm` or a
  `Fault`. A newtype is its field's form under its own name; `nil_form`
  says which types can be `nil` on the host side (`()`, `Maybe`, `Any`,
  the state, a newtype over one). The named types come from one table,
  `BoundaryTypes` (each newtype's field, each `LuaDict` record's keys
  and field types, the string enums), built once by the typechecker
  (`Checker::boundary_types`, before the first boundary signature is
  read) and carried on `TModule::boundary`.
  Three parties ask that one function and nothing else inspects a type
  for the boundary:
  - the DECLARATION check (typechecker/ffi.rs: `validate_export_types`,
    `validate_ffi_import_types`) reports each `Fault` as the diagnostic
    — binder, position, type, direction, and a `note:` chosen by the
    `Why` (`export_ffi_note`);
  - the USE check (`check_boundary_uses`, run in `compile_impl` after
    DCE, like mono's reachability-deferred diagnoses) walks every host
    call that survived and asks again with the import's declared
    positions instantiated at the call's monomorphized types
    (`ImportSig::arg_at_use` / `result_at_use`): an import's callback
    may mention type variables other than the state, each use picks
    their types, and a use at a type without a form is rejected here;
  - CODEGEN (codegen/ffi.rs) asks a third time and renders the `Form`
    as descriptor text: `marshal_desc` (outward, read by
    `__mll_arg_marshal`) and `decode_desc` / `decode_child` (inward,
    read by `__mll_ffi_decode`) are two printings of one structure, so
    the directions cannot descend into different containers. A missing
    form at this stage is `boundary_ice`, an internal error.
  The declaration travels with the call: every host-call `SpecKind`
  carries `HostFn::sig`, an `Rc<boundary::ImportSig>` (declared argument
  types, the declared payload of one call, the state variable, the
  deferred variables), and an `OutgoingCallback` node carries the same
  `sig` and its argument index. The form of a position at a use is the
  DECLARED position under the substitution read off the use's type
  (`ImportSig::instantiation`, which leaves the state out) — which is
  what keeps the threaded state `Kind::State` (no descriptor on any of
  its four edges; it is forced and otherwise untouched) whatever type a
  use instantiates it at, and what makes the host's arity the
  declaration's. An explicit quantifier on an import is peeled where the
  signature is collected (`collect_signatures`), so the generated
  wrapper sees its arrows.
  **Recursive types.** A descriptor that contains itself cannot be
  written inline, so a `Knot` is registered once per direction in the
  module's descriptor table (`CodeGen::ffi_knots`; the index is reserved
  before the body is rendered) and emitted as `__mll_fd[N] = {…}`
  between the prelude and the body (`ffi_desc_defs`, next to the biglit
  table and part of the prelude scan input). Every occurrence — outside
  and inside the type — is `{k="ref",i=N}`; the runtime resolves it when
  a value is converted. The decoder's `ref` arm is also where a cyclic
  HOST table is caught: it keeps the tables the current decode is inside
  of (`path`, allocated on the first recursive record) and raises when
  it meets one again.
  **Host names.** `HostName::parse` (codegen/ffi.rs) is the one reading
  of a declared host name — a path, `:method` (a method of argument 0),
  `path:method` — and both spellings of a call go through it: the call
  the compiled code makes itself (`ffi_call_ast`) and the callee handed
  to a runtime helper (`host_callee_ast`, used by `runtime_host_call_ast`
  for `__mll_pcall` and `__mll_iter`: a method is `__recv.m` with
  `__recv` bound once and passed first).
  **`nil` has one convention, decided by the declared type** (SPEC "`nil`
  at the FFI boundary: one convention"). Inside mata-ll `nil` is the
  empty list, `Nothing` and `()` at once, so nothing at the boundary may
  decide on `x == nil`; the type's descriptor decides. The runtime's two
  halves follow the form's flags:
  - `__mll_arg_marshal` (outward: import arguments, optional arguments,
    export results/values/action results, the result of a mata-ll
    callback, the arguments of a host callback) hands EVERY nested value
    to the descriptor of its position — list element, tuple slot, record
    field, `Maybe` payload, map value — whether or not the value is
    `nil`-represented, so only the `maybe` and `any` arms (and a
    descriptor-less `()`) ever produce a `nil`. A list descriptor with
    `h=true` (`packed`) writes the array's length into `n`, so a `nil`
    element keeps its place at the end too. The `maybe`/`just` and
    `hashmap` arms have nothing to refuse: a `Maybe` payload or a map
    value whose host form can be `nil` is not a form `Cx::form` gives in
    the outward direction (`Why::NilPayload`, `Why::NilMapValue`, asked
    with `nil_form` of the slot's type right after the slot's own
    form), so the signature — or, for a variable an import leaves to
    its uses, the use (`check_boundary_uses`) — is a compile error and
    no descriptor of such a type is rendered. Inward the same types
    have their form: `__mll_ffi_decode` is a function of the host
    value, a host table has no `nil` entry and a host `nil` is
    `Nothing`. A tuple slot and a record field are not asked: the
    decoder reads slot i of the declared arity and the declared key, so
    an absent one is that position's `nil` value and nothing else.
  - `__mll_ffi_decode` (inward) reads a host `nil` as `Nothing`/`AnyNull`
    at those types, as `[]` at a list, and refuses it at a map, a tuple,
    a checkable record and a checked scalar. A list with `h=true` takes
    its length from the array's `n` field, or its largest integer key
    when it has none. Every other list must be a sequence: `#` gives a
    border, each element read is tested against `nil`, and one
    allocation-free pass over the keys looks for an integer key past the
    border; either finding is `__mll_ffi_hole`, which names the first
    hole by a walk from index 1 — the same index on LuaJIT and PUC Lua,
    which disagree about `#` of such a table.
  There is no untyped conversion left: an export result or callback
  result without a descriptor (a scalar, a `()`, an opaque value) is
  forced and returned as it is, so a host object handed back is the
  host's object. Pinned by `cases/ffi_boundary_forms` and
  `cases/ffi_nil_convention` (both hosts),
  `ffi_export_recursive_and_newtype_forms`,
  `ffi_export_empty_list_is_an_array_in_every_position` and the
  `compile_errors` tests named `ffi_*`.
- **IO:** an action is a value. An action-typed expression in a value
  position compiles to an action value — a zero-argument Lua function, or
  a thunk that evaluates to one — and performs nothing; a runner
  (`__mll_run`, `__mll_run_tail`) performs it by calling the closure, and
  every run performs again. The protocol is stated once, at `__mll_run`
  in `runtime.lua`: the RESULT of performing may carry one pending
  `__mll_pure` box (a terminal `pure e` whose payload a runner must not
  force or call), the consuming runner `__mll_run` is the one place a box
  is opened, and the emitter takes the consumed-or-forwarded decision in
  one function (`action_run_ast`: a bind's right-hand side and the left
  operand of `>>=` consume, a `return`-position terminal forwards).
  **Evaluating is not performing, and it is not nothing.** Evaluating an
  action expression to WHNF (`seq`, `$!`, a bang pattern, a strict field)
  runs the computation that selects the action — an `if`, a `case`, a
  pattern match, a call — and none of its effects, as in GHC. Whether an
  expression has anything to evaluate is one predicate,
  `action_eval_total`: a bind chain, `pure e`, a host call, a fully
  applied ST/IORef intrinsic and a `let` over one of those are values
  already; everything else is evaluated. It decides every emission:
  - A single-clause IO function is two Lua functions: the PERFORMER,
    whose body runs the clause (evaluation and effects in one flat body)
    and which only a saturated call in run position reaches — the direct
    call and Lua's tail calls of the hot path — and the action BUILDER in
    the function's own slot, which every other use reaches (a
    value-position call, a first-class reference, a partial application,
    a dictionary entry). When the body has nothing to evaluate the
    builder is a closure around the performer call (a DEFERRING builder,
    `deferring_actions` — the least fixed point over the module, so
    `main = run 10` defers when `run` does); a call of it is total and
    is emitted wherever a constructor application would be
    (`is_builder_call`). Otherwise the builder is the clause emitted a
    second time in value mode (`evaluating_builder_block`): the selection
    runs when the function is applied and each chain it reaches is the
    closure handed back, so the selection runs once however often the
    action is performed.
  - A nullary action (`main`, a CAF) with nothing to evaluate is its
    closure; otherwise it is a value binding like any other — a thunk of
    its action value (`is_closure_value`), a guarded one included
    (`desugar_guarded_value`).
  - An ST function, a multi-clause or guarded IO function and a local
    function BUILD their action when called: the match and the selecting
    `if`/`case` run at the call, each selected chain is a closure. (A
    single-clause ST function with nothing to evaluate returns one
    closure over its whole clause, where group included.)
  - A `let`/`where`-bound action is a lazy binding of its action value
    (`action_binding_ast`): built on the spot when total, a memoizing
    thunk of the value otherwise.
  - A bind chain in value position, and a `let` over one, is ONE closure
    emitted in run mode (`bind_chain_block(e, true)`): the bindings live
    inside the closure, with the statements that read them.
  **Two rows per action-returning function.** The demand rows
  (`strict_params`) say what is forced when the function RUNS; for a
  function that returns an action, `eval_params` (and the local twin
  `local_eval_params`) say what merely EVALUATING a call forces
  (`demand.rs` `evaluated_vars_in`). A performer's parameters and the one
  call `action_run_ast` emits in run position (`run_call`) go by the run
  row; a function that builds its action forces at entry only what the
  evaluation row proves, and every other call of it — bound, passed,
  stored, `seq`ed — passes its arguments by the evaluation row
  (`call_site_strict_row`; a runtime action builder such as `readIORef`
  has none, and takes its arguments lazily). The where and `let` groups
  follow the same split: a binding is eagerized by what the statements
  of a chain force only where that chain is performed (`clause_demanded`
  / `demanded_map` with `run_pos`). A parameter the run row proves forced
  and the evaluation row does not is left lazy by the function that
  builds the action and forced in place at the start of each action
  closure the function returns (`register_run_entry_forces`, read by
  `bind_chain_block`) — the entry force of a performer, at the point
  where the run begins — and read bare from there.
  A self-recursive IO/ST function with pattern dispatch becomes one
  action closure running a `while true` loop (`ioloop.rs`); its loop
  state is locals of that closure, initialised from the builder's
  arguments on every call, so each run of the action — a second run, a
  retry after a raise, a run nested inside its own — starts whole.
  **Scope of a bind.** `p <- e` binds `p` in the statements after it:
  `bind_chain_block` emits the right-hand side before it declares the
  binder, so a name in `e` is the one the enclosing scope gave it. A
  do-`let` declares its group first — its binders are in scope in their
  own right-hand sides.
  `main` is skipped when the module is loaded via `require` (library
  use).
- **Calling convention:** a function value of type `T` is a Lua function
  of `count_arrows(T)` parameters, applied to all of them in one call —
  `T` being the value's ground type, whoever looks at it. Compiled code
  meets the convention at every call site because every body knows the
  arrows of the types it handles: monomorphization gives each
  instantiation its own copy, and the bodies it shares — a function
  past the specialization cap, a dictionary-passing function, a method
  read from a dictionary — are shared only between instantiations that
  agree on the arrows of every type variable the body can observe (§4:
  the arrow-shape copies and the per-shape dictionary fields). Two
  kinds of polymorphic value are compiled once and used at types chosen
  where no copy can be made, and are outside that guarantee: a local
  binding left polymorphic, and a function over an existential's or a
  higher-rank parameter's hidden type that carries no class (HASKDIFF.md,
  "Function-typed type variables"). A definition with fewer
  patterns than arrows and a function-valued body declares the missing
  parameters as padding (`_etaN`) and applies each clause or guard result
  to them (`eta_call_ast`); the padding is an argument of the match
  emitter that reaches the result emission alone — never the clause's
  where group, a nested `case` in its body, or a where-local group, which
  is padded by its own arrow count. The runtime's definitions
  have no mata-ll body and exist once: their parameter lists fix their
  arity (`known_callee_arity` splits a call that over-applies one), and a
  function they are handed is called with the arguments of its declared
  parameter type (`intrinsics::RUNTIME_CALLBACKS`). Where an
  instantiation gives that function more parameters (`modifyIORef` on an
  `IORef (Int -> Int)`), the code generator wraps it in a currying
  adapter (`__mll_curry1`/`2`/`_n`) at every place it reaches the
  runtime (`adapt_runtime_args`).
- **ST arrays:** the array intrinsics (`intrinsics::ST_INTRINSICS`) are
  emitted in three forms — a first-class action closure
  (`__mll_ma_read(arr, i)`; its arguments are passed lazily, since
  building the action reads none of them), a fused direct call in
  run-once position (`__mll_st_write(arr, i, x)`), and for a bind-chain
  read the slot load itself (`local x = arr[i + 1]`, action.rs
  `try_inline_st_read`). None
  of them tests a bound. The bounds check is the array table's: the
  runtime's constructors attach one metatable whose `__index` and
  `__newindex` raise GHC's `Ix{Int}.index` error, Lua consults those
  only for a key the table does not hold, and an array's key set is
  fixed at construction (slots `1..n`, each a number or its suspension)
  — so every form, and any form added later, is checked by indexing the
  table, and an access in range runs what it ran on a bare table. An
  emitter that indexes an array must therefore index it plainly: a
  `rawget`/`rawset` would go around the check (the
  `st_array_bounds_are_the_tables_for_every_access_form` shape test
  holds the runtime to that and the goldened `st_array_bounds` case to
  reaching every form). The runtime notes on `__mll_st_oob` carry the
  invariant and the measurements behind the design.
- **Host limits:** Lua caps a function's locals at 200 (parameters
  included), a frame's registers at 250 (LuaJIT) or 255 (PUC), and a
  function's upvalues at 60 (LuaJIT) or 255 (PUC). The emitter budgets
  locals as it declares them (`declare_local_parts`, `LOCAL_LIMIT`): a
  function's parameters are its first locals (`bind_params`, counted at
  every parameter-binding site — top-level and where-group functions,
  lambdas, the guarded-case dispatch closure), and past 180 a binding
  becomes a slot of a per-function `_v` spill table; a value-position
  `case` closure budgets each arm's pattern binders the same way, the
  count returning to the closure's entry state after every arm (an arm's
  binders end with its block, and an arm that spills declares its own
  table inside the arm). A parameter list cannot spill, so the frame
  budget pass (`frame.rs`, pass 8, after the loop conversions that
  rewrite parameters by name and before the upvalue budget) rewrites any
  function of more than `PARAM_BUDGET` (= `LOCAL_LIMIT`) parameters to
  take them as varargs — `function(...) local _va1 = {...}`, every
  mention of parameter k in the body replaced by `_va1[k]` under Lua's
  scoping (an inner binder of the same name shadows it) — and any call
  of more than `ARG_BUDGET` (57 = `MAX_SLOTS` − the local limit's frame
  − callee and link) arguments to pass them through
  `__unpack({a1, …, aN}, 1, N)`: the table constructor evaluates the
  arguments in the call's order and flushes every fifty, the explicit
  bounds keep nil arguments in place, and every emitted argument is
  single-valued (the paren pass keeps the truncating paren around an
  unknown callee in last position), so the callee sees the same N
  values. `module.rs` emits a positional constructor past the budget
  directly as the vararg builder `function(...) return {tag, ...} end`
  (`{...}` for a single-constructor type); callers are unchanged under
  the N-ary convention, and a partial application's closure over the
  remaining positions is routed like any function. A parameter the pass
  must route but that opaque text mentions (a `Raw` fragment, a rendered
  index suffix) is a compile error naming the function, not an
  unloadable chunk. `nesting.rs` measures the finished tree against all
  three host budgets — `MAX_LEVELS` (150), `MAX_SLOTS` (240) and
  `MAX_LOCALS` (199, the host's refusal line, parameters counted) — in
  the test harness's compile of every corpus program. Upvalues are
  budgeted by the last Lua-level pass (`upvalues.rs`, pass 9,
  `UPVALUE_BUDGET` = 50) over the finished tree, where every earlier
  pass has fixed the capture sets: it counts per function the distinct
  enclosing locals it captures — chunk locals and runtime helpers
  included, nested functions' captures passed through — and routes the
  captures of a function over the budget through a table of the
  declaring scope, replacing each routed variable by its slot at every
  reference so the cell stays shared. The table local is budgeted
  against the host's 200 (`LUA_MAX_LOCALS`) — the pass runs last, so
  the emitter's margin is its to spend — and a function it cannot bring
  under the budget is a compile error, not an unloadable chunk.
- **Names:** `names::sanitize_name` is the one mapping from mata-ll names
  to Lua names, and it is injective: a runtime entity has its fixed Lua
  name; an identifier keeps its spelling with `'` as `_prime`, moved by
  trailing underscores off Lua's reserved words, the standard globals and
  the runtime's names (`end` -> `end_`, `end_` -> `end__`); `_x` is
  `_usr_x`; an operator is `_usr` plus one word per character; anything
  else (a canonical `M.f`, a generated name, a name containing `_prime`)
  is escaped whole under `__usr_`. Tables keyed by Lua name are therefore
  keyed by the mata-ll name. `names::reserved_binder` checks the emitted
  tree for a local declared under a reserved name (an internal error).
- **The printer owns Lua's lexical rules** (`lua.rs`). The tree carries
  grouping explicitly (`Paren` nodes placed by the builders, shed only by
  the paren pass in opt.rs, never added or dropped by the printer), but
  two adjacent tokens can still fuse into a different token when
  rendered, and no builder can see what its neighbour prints. The
  printer therefore checks the rendered text at the two places where
  this happens and inserts the one separator that keeps the tokens
  apart: a `Neg` whose operand renders with a leading `-` (a negative
  literal token such as an inlined `-5`, a nested `Neg`, Raw text) is
  printed `- -5`, since `--` opens a comment and the rest of the line is
  lost (O8: `y - (--5)` did not load); a statement whose rendering
  begins with `(` (an IIFE, a Raw line) is printed with a leading `;`,
  since Lua 5.2+ reads `f()\n(g)(x)` as one call chain (Q81). The other
  juxtapositions the grammar makes hazardous are impossible by
  construction: every binary operator prints with a space on both sides
  (`x - -5`, `s .. 1` are legal, `x--5`, `s..1` are not); a string
  literal is always quoted (`lua_quoted_string`), so no long bracket is
  ever written and `[[` cannot arise from an index whose key is a
  string; an index key is an expression, and no Lua expression begins
  with `[` or `=`; a label is its own line. A negated literal normally
  never reaches the printer: the folder reduces `Negate(Lit)` before
  codegen (`fold::negate_literal`), and the inliner applies the same rule
  at a `Negate` whose operand became a literal through substitution
  (`subst_texpr`) — the optimization; the printer's rule is the
  invariant.

---

## 9. Modules (`modules.rs`)
Each `.mll` file is a module. `import Data.Tree` → `Data/Tree.mll`, searched in
the source dir + configured lib paths. Imported modules are parsed and their
declarations merged into the current module before type checking, so the whole
program is checked together (see the prelude/`local_start` note in §1).

The type checker and everything after it work on that ONE flat declaration
list and resolve names by plain string lookup. What keeps two modules' `helper`
apart is done entirely in `modules.rs`, before the merge
(`ModuleLoader::resolve_module`, one call per module, cached):

- **Entities and canonical names.** Every name a top-level declaration
  introduces is an entity with one canonical name, fixed by its defining
  module alone (`canon`): functions, types, data constructors, record
  fields, classes and class methods alike. There are three namespaces —
  values (functions, fields, methods), types and classes, constructors —
  and a constructor, field or method belongs to its type or class
  (`Entity::parent`), which is what `T(..)` in an import or export list
  selects. The canonical name is `Module.name` for an imported module — a
  spelling no source identifier can have — and the bare name for the entry
  module and the Prelude. An entry-module declaration whose bare name the
  Prelude already has in its namespace (or, for a value, the runtime
  library: `PreludeScope::claimed`) is `Main.name` instead (`Main.Bool`,
  `Main.True`, `Main.concatMap`); `main` is always bare. A program without
  imports therefore has exactly the names it is written with, except for
  such clashes.
- **Scopes.** A module's scope maps the bare names it may write to entities,
  one table per namespace: its own declarations; then what each unqualified
  import edge makes visible (the imported module's export *surface*,
  filtered by the edge's import list or `hiding`: `hidden_by_forms`); then
  the Prelude (`PreludeScope`: the Prelude source plus the checker's
  builtin environment, narrowed by explicit `import Prelude` forms; `:`,
  `[]` and tuples are syntax, always in scope). Own wins over imported,
  imported over Prelude; two different imported entities under one name
  are ambiguous. An alias has a table of its own: what each import
  declared `as` that alias admits of its module's surface — everything,
  or what the declaration's item list says (`ImportForm::admits`). An
  import declaration is `qualified` or not, has an alias or not, and has
  an item list or not, independently (`Decl::Import`); the unqualified
  ones feed the bare scope, the aliased ones their alias's table, an
  unqualified one with an alias both.
- **Lists are checked item by item.** The parser keeps every item of an
  export list and of an import list with its position (`ast::ListItem`:
  name, optional qualifier, value or type-with-`Members`; `ExportItem`
  adds `module X`). The namespace an item is looked up in follows from
  its spelling, as in Haskell: a capitalized name or a `:`-operator is a
  type or class, anything else a value. *Import lists*
  (`check_import_items`, phase 3, for every import declaration of every
  edge and for the `import Prelude` forms against `prelude_surface`): a
  value item must be in the surface's value table, a type item in its
  type table (a constructor of that spelling gets the "by itself"
  report), each listed member must be a surface entity whose parent is
  the type, and `T(..)` with no such entity is the dodgy-import warning.
  In a `hiding` list every report is a warning. All errors of one
  module's imports are collected and returned together
  (`ResolveError::Import`), sorted by position; resolution of that
  module stops there, as GHC's does. *Export lists* (phase 8,
  `ExportList`): each item is resolved in the module's scope — through
  the alias table for a qualified name, else own, imported, Prelude —
  and adds entities to the surface. `T(..)` adds the members that are
  in scope in any way (bare or under an alias), `T(A, f)` looks its
  members up among those and tells "not in scope" from "belongs to
  another type" by a bare lookup. `module X` adds, per import edge with
  a declaration whose qualifier is X (its alias, or the module's name
  when it has none), the entities such a declaration admits that are
  also visible unqualified — Haskell 2010's "in scope both as `e` and
  as `X.e`" — plus the module's own declarations when X is its name,
  plus the Prelude's when X qualifies the (implicit or explicit) Prelude
  import. `ExportList::add` applies GHC's rules for a name exported
  more than once: another entity is the "Conflicting exports" error, the
  same entity a duplicate-export warning unless neither item names it
  alone and not both name it explicitly. Errors are returned as
  `ResolveError::Export` → `CompileError::Export`, in the file of the
  module whose list it is; a module that fails this way is not handed
  to its importers. Without an export list the surface is the module's
  own declarations plus what its unqualified imports make visible.
  The bare scope is the UNION of what the unqualified imports bring, as
  in Haskell, with one exception that exists because of that last
  sentence: a name the module leaves out on a direct import of the
  module that declares it (`import A hiding (f)`, `import A (g)`) does
  not come back through an import of a module WITHOUT an export list
  that merely passes `f` on (`visible_through`, `direct_hidden`) — under
  GHC such a module would not export `f` at all. A module that names the
  entity in its export list re-exports it, and its import brings the
  name into scope whatever the other import says (`Edge::listed`):
  `import Data.Foldable (toList)` beside `import Data.List` leaves
  Data.List's `find` usable although Data.Foldable declares it.
- **What a GHC-named library module exports (`ghc_exports.rs`,
  `ghc_exports.tsv`).** The modules of `lib/` that carry a GHC module's
  name export what that GHC module exports, for everything mata-ll can
  express. The table is generated from the installed GHC (`ghci :browse`;
  its header names the versions and columns): one row per entity, marked
  `present`, `present:<deviation>` with the mata-ll type, or
  `omitted:<reason>`. It has two readers. `check_import_items` asks
  `ghc_exports::omission_note` when an import item names nothing, so an
  import of a name GHC's module exports and mata-ll's omits carries the
  reason as a `note:`. The audit test
  (`mll-tests/tests/run_mll/ghc_exports.rs`) reads the rows through
  `ghc_exports::rows`: it compiles an import of every present entity and
  a use at its type, checks every omitted one is absent and explained,
  and checks through `library_export_names` (the parsed export list of
  the embedded module) that no module exports a name GHC's does not. To
  add a function GHC's module has: write it in the module, add it to the
  export list, and change its row from `omitted:…` to `present` — the
  audit fails until all three agree.
- **What a GHC-named class and type have (`ghc_classes.tsv`,
  `ghc_instances.tsv`).** Two more tables, written by the same generator
  (`mll-tests/regenerate-ghc-tables.py`, from `ghci :info`; `--check`
  exits 1 when a table would change) and read through
  `ghc_exports::class_rows` / `instance_rows`: every method, superclass
  and minimal definition of the classes mata-ll has under a GHC class's
  name, and every instance GHC gives those classes at the types mata-ll
  has. What GHC says is generated; the status column (`present`,
  `present:<why>` with the mata-ll type or context, `omitted:<reason>`,
  `extra:<why>` for a method only mata-ll has) is written by hand and
  carried over by a regeneration. The audit (second half of
  `run_mll/ghc_exports.rs`) reads the compiler's own class registry
  (`ghc_exports::library_class`: a fresh checker's `class_info` for a
  builtin class, the parsed Prelude for a source class) and holds it to
  the class table — method set, superclasses, each present method
  definable in an instance and usable at its type, each minimal
  definition complete without a warning and warned about when withheld —
  and compiles one function per instance row that needs the instance
  under exactly the row's context (an omitted row must be rejected for
  want of the instance). `Checker::notes_for` asks
  `ghc_exports::instance_omission_note` for a `NoInstance` diagnostic, so
  an instance GHC has and mata-ll omits says why. To add a method: give
  the class the method and its default (`register_builtin_class` /
  `register_builtin_default` in `typechecker/prelude.rs`, or the source
  class in `lib/Prelude.mll`) and set its row to `present`; to add an
  instance: declare it in the library and set its row.
- **The Foldable and Traversable classes are GHC's
  (`typechecker/prelude.rs`).** The seventeen Foldable methods and the
  four Traversable ones are registered with base's defaults as source
  text, each over the method base's default calls; `foldMap` and `foldr`
  (and `traverse`/`sequenceA`) default through each other, which is what
  makes either a complete definition (`check_instance` warns when an
  instance gives neither). The monoids base's defaults fold in are
  Prelude newtypes (`FoldEndo`, `FoldMax`, `FoldMin`, `FoldSum`,
  `FoldProduct`, `FoldAny`, `FoldAll`) — erased by `newtype_erase`, and
  their constructor functions dropped by `dce` when no kept function
  names one first-class (`TModule::dropped_newtypes`: still a newtype
  constructor to codegen, but no function is emitted). The built-in
  instances keep direct definitions, so that making a function a method
  costs a list or Maybe program nothing: the list instance in
  `lib/Prelude.mll` defines every method directly (GHC.List's
  definitions: no list view of the list is built first, as the former
  Foldable-generic functions built one), and `Maybe` and `Either e`
  define each method at their one element with the equation its default
  computes there. The Foldable-generic functions that are NOT methods
  (`any`, `all`, `or`, `and`, `find`) are base's definitions over the
  structure's `foldMap`, so a user instance drives them; at a list they
  reach a direct loop through ONE mechanism, class dispatch on the
  monoid: `Monoid` has the extra method `list_foldMap :: (b -> a) -> [b]
  -> a` (the twin of `Applicative`'s `list_traverse`), the list
  instance's `foldMap` is `list_foldMap`, its default is `mconcat (map f
  xs)`, and the Bool monoids and First define it as an early-stopping
  walk. Specialization resolves `foldMap` at `[]` and then `list_foldMap`
  at the monoid, so `any p xs` is a loop calling `p`; in the dictionary
  world the same two reads go through the two dictionaries. `fuse.rs`
  recognizes `foldl'`, `sum` and `length` as consumers only at a
  list-typed argument, since another instance's `sum` may be its own.
- **Dead-code elimination is scope-aware (`dce.rs`).** The reachability
  walk carries the stack of local binders in scope (`Scope`: pattern
  variables, lambda parameters, `let`/`where` names) and reads a `Var`,
  an operator or an `OpFunc` spelled like one of them as that local. It
  used to read every name as a top-level reference, so a clause that
  bound `all` in a pattern kept the Prelude's `all` — a generic copy
  nothing calls — and everything that copy references in the output. A
  binder form the walk does not model (the variables of a pattern
  binding in a `let`) leaves the name unbound for the walk, which only
  over-collects.
- **A method with a context of its own at a decided instance
  (`mono.rs`, `method_use` / `open_own_constraints`).** `elem`, `sum`,
  `maximum`, `foldMap`, `traverse`, `mapM`, `stimes` carry a constraint
  beyond the class's (`Eq a`, `Num a`, `Monoid m`, `Applicative f`,
  `Integral b`). When the class variable is decided (a list) but the
  method's own constrained variable is not — `elem x xs` at a list of an
  existential's hidden type, `traverse g xs` in a body polymorphic in
  its applicative — a specialized copy of the instance's implementation
  would have nothing to dispatch `==` or `liftA2` on. Such a use goes
  through the instance's dictionary, whose entry takes the method's own
  dictionaries as leading arguments (`dict_method_use`), or is deferred
  to the dictionary rewrite of the enclosing body. Three neighbours of
  the same rule: `constraints_need_evidence` (a constrained variable
  bound to a type that still has variables is live only if its instance
  needs evidence — `Monoid (FoldEndo b)` and `Monoid [a]` do not, so a
  default that folds in such a monoid is specialized, not passed a
  dictionary); `decide_dict` / `build_concrete_dict` (a dictionary at a
  type with variables whose head's instance asks nothing of its
  arguments is the static one, with its entries resolved at the arrow
  shape of that type — the generic copy of an endomorphism monoid's
  `<>` composed two-parameter functions as one-parameter ones); and the
  dictionary form of an instance method keeps two name tables, one for
  the instance head's variables and one for the method signature's, since
  the two may be spelled alike (`instance (Semigroup a, Semigroup b) =>
  Semigroup (a, b)` under `stimes :: Integral b => b -> a -> a`).
- **A tuple is its constructor applied to its components.** `(,)`,
  `(,,)`, … are type constructors (`Ty::tuple_con`, kinds registered in
  `init_kinds` up to the 15-tuple; the parser reads the bare form in
  type position). `unify` meets `f a` with `(x, y)` as `f := (,) x`, `a
  := y`; `InstHead::of` gives the constructor, bare or partially
  applied, the head of the tuple type; `collect_subst_with` in mono
  binds the same way. That is the type at which `Functor ((,) a)` and
  its kin are declared in the Prelude and found. Likewise `instance C
  (IO a)` (base's `Semigroup`/`Monoid` of an action): `Ty::IO` is
  looked up at the head `IO` in `solve.rs` when the registered instance
  is at the applied type.
- **Names the compiler defines that GHC's Prelude does not export
  (`PreludeScope::homed`).** `toList`, `fold`, `foldMap'` and `foldr'`
  are methods of the builtin Foldable class, which lives in the
  Prelude's environment; GHC exports them from Data.Foldable only.
  `ghc_exports::method_home` derives the home module from the export
  table (a method a non-Prelude module exports and the Prelude rows do
  not), `prelude_scope` records it, and `modules.rs` leaves such a name
  out of what any `import Prelude` form brings: it is in scope in its
  home module and wherever an import brings it. A bare use elsewhere is
  "Unbound variable" with a note naming the module (`not_in_prelude`).
- **`TypeEnv` shares its entries.** A scope is a copy of its enclosing
  environment; names and entries are `Rc`, so the copy costs a table of
  pointers rather than a clone of every Prelude scheme (the Prelude grew
  by the instance declarations above, and the copy was the checker's
  largest single cost). `apply_subst` and `refined` rewrite only the
  entries the reverse indexes or the skolem test reach.
- **Binding happens once, in the resolver.** `Rename` rewrites the module's
  own declarations: declared names become canonical, and every reference not
  shadowed by a local binder is replaced by the canonical name of the entity
  the scope gives it. A reference that denotes nothing in scope (hidden,
  ambiguous, an alias that does not offer the name, the entry module's name
  seen from an imported module) is replaced by a placeholder spelling
  (`<scope error N>`), and `ast::Resolution::scope_errors` maps the
  placeholder to the error; the type checker reports it when it meets the
  placeholder, where the statement's location is known. Because a module's
  rewritten region depends on nothing an importer does, it is merged verbatim
  into every importer, once per origin (`origin_spans`).
- **Fixity is a property of an entity, and chains are grouped here.**
  The parser does not know how `a + b * c` nests: that depends on which
  declarations `+` and `*` denote, and a local binder, the module's own
  operator, an imported one and the Prelude's can share a spelling. So
  `parser.rs` returns every infix expression as a flat chain
  (`Expr::OpChain`: operands, operators and prefix minuses in source
  order; `Expr::Section`; `Pattern::OpChain` for the constructor
  operators of a pattern; `Type::OpChain` for the operators of a type:
  `:`-operators and names in backticks, ``a `Either` b``, which
  `parse_type_op` reads through `backtick_type_operator`).
  A `-` is read only there, as a chain operand's prefix minus
  (`parse_chain_operand`): Haskell has no negative literal, so `-N` is
  never an argument atom — `f -1` is `f - 1`, `x -3` is `x - 3`, and a
  continuation line that starts with `- 3` continues the chain above
  it rather than passing `(-3)` as one more argument.
  `ModuleLoader::fixities` maps canonical names to fixities: seeded with
  the Prelude's declarations (`fixity::prelude`, read from the Prelude
  source — there is no operator table in Rust), then extended by each
  module's own `infix…` declarations under the canonical names of the
  operators that module declares (`resolve_module`, phase 2; a
  declaration with no such operator is an error). `Rename` groups a
  chain at the moment it binds the chain's operators (`Rename::operator`
  → `fixity::group`): the fixity looked up is that of the canonical
  name just produced, and for a name in the local binder set the one
  its own `where`/`let` group declares (`infixl 9` without a
  declaration). The local binder set is a `modules::Scope`: the names,
  plus the fixity of each name whose group carries a fixity declaration
  for it (`Scope::bind_group` reads `LocalDef::fixity`); a binder
  entering the scope shadows the name's outer meaning, fixity included.
  An application of a local operator with a SYMBOLIC name is written
  into the grouped tree as the plain application `(op) a b` of the
  variable (`fixity::Op::apply`), not as an `InfixApp`: every later
  stage reads an `InfixApp` with a symbolic name as an operator of the
  module scope or the Prelude (its spelling selects native arithmetic,
  strictness rows, the top-level definition of that name), while a
  variable reference is resolved by scope in every stage — so a local
  `<+>` or a local `+` shadows the outer one everywhere by construction.
  A CONSTRUCTOR operator — `:+:`, a backticked `Node`; `Rename::op_ref`
  binds an operator-position name in the constructor namespace when its
  name part is spelled like a constructor — is written into the grouped
  tree as the application `App(App(Con c, a), b)` as well
  (`fixity::Op::constructor`), and `(:+:)` as a value as `Con c`: a
  constructor operator is a constructor whose name is symbolic or which
  is written infix, so its uses are the node every later stage already
  reads as construction (saturation, partial application, strict fields
  in `strict_fields.rs`, the WHNF claim, newtype erasure). No stage
  after resolution has an infix form of constructor application to
  classify, and none classifies a constructor by the shape of its name;
  the list's `:` alone stays `InfixApp`/`OpFunc`, the operator those
  stages know natively. `fixity::group` is generic over what a chain is
  a chain of (`fixity::Chain`: `Expr`, `Pattern`, `Type`), so the three
  kinds of chain share the grouping and its conflict diagnostics: a
  pattern chain's nodes are `Pattern::Constructor`, a type chain's type
  applications (of the type the operator names in scope, under that
  type's fixity; of the variable, under the default fixity, when the
  operator is a type variable in backticks — `fixity::is_type_variable`;
  the head is marked with the operator's position, where an unknown
  type is reported). The pattern parser (`parse_pattern_inner`) takes the
  constructor operators (`conop_here`) into the chain and leaves every
  other operator to its caller — at a declaration head that operator is
  the one being defined (`parse_lhs_inner`), and each constructor
  operator of an unparenthesised operand is checked against its fixity
  (`ast::HeadOperand`, `Rename::check_head_operands`). A negative
  literal is one pattern operand (GHC resolves the fixity of a
  pattern's constructor operators only).
  A chain with an operator bound to a scope-error placeholder is replaced
  by that placeholder, so no grouping is chosen for a name that denotes
  nothing. `fixity.rs` holds the grouping itself (Haskell 2010 §10.6,
  including prefix minus and the section-operand rule) and its
  diagnostics; a section is rewritten to its lambda here, with an
  operand that is work let-bound around the lambda so it is evaluated
  once however often the section is applied (`Rename::section`); they surface as `CompileError::Parse` for the entry
  module and as an import error naming the module otherwise. The Prelude
  source and the checker's builtin default-method snippets are not
  modules `resolve_module` sees; `modules::group_baseline` runs the same
  `Rename` over them with empty tables. After stage 3 no chain node
  exists (the checker's arms for them are `unreachable!`).
- **Names bound through their owner, and instances.** Two kinds of
  reference are not looked up in the module's scope: the methods an
  instance declaration defines are the methods of its class
  (`ModuleLoader::class_methods`, `Rename::method_of`), and the field
  labels of a record construction `C { f = e }` and of a record pattern
  `C { f = p }` are the fields of `C` (`ModuleLoader::con_fields`,
  `Rename::field_of` — one function for both; a qualified label `M.f`
  names the field the module's scope binds `M.f` to); a record update's
  labels are fields in scope. The label of a field selection `r.f` /
  `(.f)` is written by the parser as a reserved spelling
  (`ast::field_selection`) and bound to a field in scope — unqualified,
  else through the one alias offering a field `f` — past any local binder
  of that spelling (`Rename::field_selection`); a qualified reference
  `M.f` is a different token altogether (one lexeme, see the lexer
  invariant above) and resolves through the alias tables. Instances have no names: every instance of
  the program is in force everywhere, and two modules' private classes
  `Pretty` are two classes, each with its own `instance Pretty Int`. The
  constructor of an unsettled `newtype N = <type>` is settled here too
  (resolution phase 4): the head of the right-hand side when it names no
  type in scope and takes one argument (`newtype Rad = MkRad Number`),
  otherwise the type's own name. A reference that binds to the Prelude's
  `True` or `False` becomes the Boolean literal (`Rename::boolean`); the
  parser writes both as ordinary constructors, so a program's own `True`
  (after `import Prelude hiding (Bool(..))`) is a constructor of its own
  type.
- **References the compiler writes (`ast::WiredIn`).** A desugaring is
  spelled with Prelude functions: a list comprehension with `concatMap`, a
  range with an `enumFrom…` method, a partial match with `error`, a guard
  comma with `&&`, a `do` block with `>>=`. Such a reference is not one the
  program wrote, and nothing the program declares may change what it means.
  `WiredIn` lists these entities, and two rules in `Rename` keep them apart
  from the program's names. (1) Everything the parser builds refers to them
  by a reserved spelling (`WiredIn::reference`, `<wired-in concatMap>`: no
  source name can look like that); `Rename::v` binds it to the entity's
  canonical name — the bare Prelude name — without looking at the module's
  scope, so the module's own or imported `concatMap`, and an
  `import Prelude hiding (concatMap)`, do not matter. (2) The type checker
  and everything after it tell a local variable from a top-level name by
  spelling, and a local wins; so `Rename::local` gives every local binder
  that is spelled like a wired-in entity a reserved spelling of its own
  (`__local_error`), at the binding site and at every use. After stage 3
  the bare name of a wired-in entity is never a local variable, which is
  also what lets a later stage write the name directly: `desugar.rs`
  (stage 5) writes `>>=` and `error` that way. `Resolution::display_names`
  maps the binder spellings back, so diagnostics show `error`. A new
  desugaring that needs another Prelude function adds a `WiredIn` variant;
  a plain `Expr::Var("name")` in a desugaring would be an ordinary
  reference again, bound in the user's scope. The fresh BINDERS desugaring
  introduces (`__lamN`, `__tup_N`, `__wtup_N`, `__pat_N`, `__pv`, `__compN`,
  `__sec`, `__pgK_N`, `__tconN`) are a separate matter: they live in the `__` namespace, which
  the lexer refuses in source.
- **Names the compiler owns (`PreludeScope::claimed`, `ast::minted`).**
  Later stages also recognize the runtime library's functions (`map`,
  `not`, `hashmap_insert`, `show_Int`) and the builtin instances'
  implementations (`eq_Int`, `fmap_Maybe`) by spelling: instance
  resolution writes `show_Int` in place of `show` at `Int`, and
  `fold.rs`, `demand.rs` and the emitter key tables on these names.
  `Checker::claimed_names` lists them, and resolution keeps every program
  entity off them the way it keeps locals off wired-in names: an
  entry-module declaration of such a name — a function, a record field, a
  class method — gets the qualified canonical name (`Main.show_Int`,
  `canon`), a local binder the `__local_` spelling. A name in operator
  position — `` a `f` b ``, `(f)` — is bound by `Rename::op_ref` through
  the same value resolution (`v`) as a prefix reference, so a backtick
  operator is respelled with its binder: after resolution an `InfixApp`
  whose operator is spelled `div`, `mod`, `quot`, `rem` or `seq` is the
  builtin, which is what lets the emitter's `InfixApp` arm, `fold.rs`
  and `demand.rs` key their lowerings and rules on those spellings
  without a shadow check (`seq` is claimed through
  `names::RUNTIME_RENAMES`, the four others as the method
  implementations of the builtin `Integral Int` instance). Everything the
  compiler generates per program — instance methods (`show·Color`),
  derived helpers, specializations and dictionary forms (`count·IntTInt`,
  `show·Color·dictform` via `Monomorphizer::mangle_name`), Generic
  metadata — is named with `ast::MINT` (`·`), a character the lexer
  accepts in no identifier or operator, so no source name can equal one;
  `ast::shown` prints it as `_` in messages.
- **Canonical names downstream.** The checker refers to the bundled library
  by canonical name where it has built-in knowledge of it
  (`Checker::json_fn`, `library_type`, `library_class`, `library_con`,
  `library_value`: `JSON.jField`, `Data.Generics.K1`, `JSON.ToJSON`,
  `Data.Generics.L1`, `JSON.toJSON`); which derivable class a `deriving`
  entry denotes is decided on the canonical name (`Checker::derivable`),
  so a program's own class `Show` or `ToJSON` is never taken for the
  Prelude's or the library's. Diagnostics are rendered through
  `types::DisplayNames`, which spells canonical names the way their module
  wrote them (`Resolution::display_names`; a type, class or constructor
  whose spelling another of its namespace shares keeps its qualified
  form). Everything the program shows at run time uses the source
  spelling (`Resolution::source_names`): the Lua host key of an `export`,
  derived `show` for constructors and fields, a JSON tag or key, a
  LuaDict key or enum string, Generic `datatypeName`/`conName`/`selName`
  (`Checker::con_tag`, `Checker::field_key`, `TConstructor::tag`,
  `TRecordField::key`), JSON error contexts and FFI decode errors. Emitted
  Lua refers to functions and constructors by slot and integer tag, a
  dictionary's fields by the methods' source names (one class per
  dictionary, `CodeGen::dict_field`); canonical names reach it only in
  the spelling of a dictionary parameter (`__dict`, the constraint's
  position, `_` and the class's canonical name — `__dict1_Show` —
  through `sanitize_name`; one function of the monomorphizer,
  `dict_param_name`, mints every such name).

---

## 10. Algorithms & references

The hard parts are standard, documented algorithms — this list is the reading
list for fixing them solo:

- **Hindley–Milner inference (Algorithm W), let-generalization, occurs check**
  — Damas & Milner, *Principal type-schemes for functional programs* (1982);
  Mark P. Jones, *Typing Haskell in Haskell* (1999) — closest match to the
  instantiate/generalize/unify structure here.
- **Typeclasses via dictionary passing** — Wadler & Blott, *How to make ad-hoc
  polymorphism less ad hoc* (1989). The dictionary-passing fallback in `mono.rs`
  follows this; the default path specializes instead.
- **Monomorphization / specialization** — as in MLton and Rust; specialize each
  polymorphic function per concrete instantiation.
- **Pattern-match coverage** — Maranget, *Warnings for pattern matching*
  (2007), for the matrix that decides; Graf, Peyton Jones & Scott,
  *Lower Your Guards: A Compositional Pattern-Match Coverage Checker*
  (ICFP 2020), the algorithm of GHC's `GHC.HsToCore.Pmc`, for the list a
  diagnostic names.
- **Strictness / demand analysis & lazy evaluation** — Peyton Jones, *The
  Implementation of Functional Programming Languages* (1987), esp. the chapters
  on graph reduction and strictness analysis.
- **Constant folding / peephole** — any standard compiler text (Appel, *Modern
  Compiler Implementation*).

---

## 11. Debugging entry points (cheat sheet)
- Wrong/odd **type error** → `typechecker/infer.rs`, find the relevant
  `infer_*` and check what `unify` (`typechecker/mod.rs`) is being asked to
  reconcile.
- **`nil` at runtime where a value/method expected** → `mono.rs` (missing
  specialization or unreached call-site rewrite).
- **Wrong strictness / unexpected eager-or-lazy behavior** → `demand.rs`, then
  how `codegen/thunks.rs` and `codegen/strictness.rs` consume `demand_info`.
- **Bad Lua output** → `codegen/` (start in `expr.rs` for expressions,
  `module.rs` for module layout); isolate by compiling a minimal `.mll` and
  reading the emitted Lua.
- **Import not found / wrong merge** → `modules.rs`.
- Reproduce any of these against the test suite in `mll-tests/tests/run_mll/`
  (1900+ tests; most compile and run an `.mll`). The `ghc_oracle_*` subset
  additionally diffs runtime output byte-exactly against pinned GHC goldens
  (`mll-tests/tests/ghc-golden/`, regenerated by
  `mll-tests/regenerate-ghc-goldens.sh`; known divergences are enumerated in
  `mll-tests/tests/ghc-golden/DIVERGENCES.md`). The `ghc_oracle_prog_*`
  tests are the differential program corpus (`mll-tests/tests/programs/`,
  whole programs, no exclusions — see its README); a failure there is a
  compatibility defect to fix on the compiler side.
