//! Lua code generation: turns a typed, monomorphized TIR module into a single
//! self-contained Lua source file.
//!
//! `generate` is the crate-facing entry point and the only public item.
//! Emission is AST-based: the generators build a `lua::Stmt`/`lua::Expr`
//! tree (lua.rs) and the tree is printed once at the end — no generator
//! writes output text directly, so statement well-formedness and grouping
//! are carried by structure, not re-proven per emission site. The pipeline:
//!
//! 1. `crate::demand::analyze` computes per-function parameter strictness and
//!    result demand; the result seeds `CodeGen::demand_info`.
//! 2. `module_stmts` (module.rs) registers data types, runs the
//!    whole-program call-site and inlining analyses (analysis.rs), and builds
//!    the program body as one statement list: constructors, functions,
//!    exports. `generate` prints it via `lua::Block::render`.
//! 3. `ondemand_prelude` (runtime.rs) scans the printed body and prepends only
//!    the runtime-prelude definitions it transitively references.
//! 4. When source embedding is requested, `embed::embed_block` places the
//!    embedded source block above everything else.
//!
//! The errors this pass can produce are the expression-depth diagnostic
//! (see `expr_ast` in expr.rs) and the upvalue budget's (upvalues.rs: a
//! closure the host could not load); everything else was rejected by
//! earlier passes.
//!
//! This file holds the `CodeGen` state struct and its basic plumbing: name
//! resolution (`lua_ref`), local declaration and the `_v` spill table for
//! Lua's 200-local limit (`declare_local_parts` / `LocalDecl`), and
//! sub-generator management (`new_sub` / `absorb_sub_error`).
//!
//! Child modules:
//! - lua.rs — the Lua AST the generators build, and its printer
//! - module.rs — module body layout: data-type registration, constructors,
//!   forward declarations, exports (`module_stmts`)
//! - function.rs — top-level functions, clauses, where-binding groups
//!   (`function_stmts`, `where_binds_stmts`)
//! - pattern.rs — pattern-match compilation (`pattern_match_block`)
//! - expr.rs — the main expression walk (`expr_ast` / `expr_ast_inner`)
//! - thunks.rs — eager-vs-thunk decisions for arguments, callees, forcing
//! - strictness.rs — cheapness and demand predicates behind those decisions
//! - action.rs — IO/ST actions: bind chains (`bind_chain_block`), pure
//!   boxes, the two runners (`action_run_ast`)
//! - inline.rs — call-site inlining: TIR-level substitution of an inline
//!   candidate's body, then the ordinary emitter
//! - analysis.rs — whole-program call-site and inline-candidate analyses
//! - ffi.rs — FFI marshalling and type-directed boundary decoding
//! - names.rs — Lua identifier, keyword and string-literal helpers
//! - opt.rs — the optimization pipeline over the finished statement list
//!   (peepholes, paren normalization, forced-tail collapse, …)
//! - annot.rs — the operational stamp lattice over the emitted tree, the
//!   one analysis that derives stamps, and the rewrite engine that owns them
//!   (opt.rs's passes act through it)
//! - tailloop.rs — opt pass 5: self-tail-call → `while true` loop
//! - ioloop.rs — opt pass 6: IO/ST self-recursion → loop, folding the
//!   two-level dispatch/closure shape into one driver
//! - hoist.rs — opt pass 7: loop-invariant closure hoisting (the FNEW
//!   JIT-killer backstop)
//! - frame.rs — opt pass 8: the frame budget (a function never names more
//!   parameters than the host holds as locals — the rest arrive as
//!   varargs in a table — and a call never passes more arguments in
//!   registers than a frame at the local limit has)
//! - upvalues.rs — opt pass 9: the upvalue budget (a function literal
//!   never captures more enclosing locals than LuaJIT's parser allows)
//! - nesting.rs — the host parser's syntax-level and register budgets,
//!   measured over the finished tree (the test-build check behind the
//!   split pass's TIR-level bound)
//! - util.rs — type- and TIR-shape helpers shared across the module
//! - runtime.rs — the runtime prelude and its on-demand chunk selection

use crate::demand::DemandInfo;
use crate::embed::{self, EmbedMode};
use crate::tir::*;

mod action;
mod analysis;
mod annot;
mod expr;
mod ffi;
mod frame;
mod function;
mod fuse;
mod hoist;
mod inline;
mod ioloop;
mod lua;
mod module;
mod names;
mod nesting;
mod opt;
mod pattern;
mod runtime;
mod strictness;
mod tailloop;
mod thunklift;
mod thunks;
mod upvalues;
mod util;

pub(crate) use names::is_lua_keyword;
pub(crate) use names::wrap_decimal_to_i64;
pub(crate) use names::runtime_spellings;
// For the builtin-instance definition test in lib.rs: the names the
// runtime prelude binds and the operators a dictionary entry gets a value
// for (`SpecKind::Dict`).
#[cfg(test)]
pub(crate) use runtime::bound_names as runtime_bound_names;
// The split pass's cost model reads the operator set codegen lowers to a
// Lua operator (every other operator is a call), and the resolved
// primitive methods (`ord_lt__Int`, `semigroup_String`, …) whose
// two-argument application inlines to one (`try_primitive_method_app`).
pub(crate) use names::is_builtin_op;
pub(crate) use names::primitive_method_lua_op;

/// The elements of a list literal codegen emits FLAT (`try_cons_app`: a
/// `local _l` built by one `__mll_cons` statement per element inside an
/// invoked closure) — the same judgment the emitter makes, for the split
/// pass's cost model: such a spine nests nothing per element, where a
/// cons chain of any other shape nests a suspended tail per cell.
pub(crate) fn flat_list_literal(e: &crate::tir::TExpr) -> Option<Vec<&crate::tir::TExpr>> {
    CodeGen::collect_list_literal(e)
}
pub(crate) use names::first_class_op_lowered;

/// Public for the strictness-contract check in mll-tests (G5): the harness
/// probes runtime functions in emitted Lua by the names codegen actually
/// gives them (`bsLength` → `__mll_bs[1]`, `error` → `error_`, …), taken
/// from the compiler's own mapping instead of a hand-kept copy. Not API.
#[doc(hidden)]
pub use names::sanitize_name;

/// The CONTEXT-FREE floor of `is_cheap_to_force`: cheap-to-force with no
/// variable counted as provably WHNF. This is exactly the set of argument
/// expressions `arg_ast` evaluates in place at EVERY call site regardless
/// of context, which is what demand analysis' `arg_emitted_eagerly` mirror
/// must match — its hand-kept copy drifted twice (it admitted `^`, a
/// Prelude call, and non-constructor `$` applications; both over-claimed
/// eagerness for shapes `arg_ast` thunks). Exposed like `is_cheap` above so
/// the demand pass derives the predicate instead of mirroring it (G5).
pub(crate) fn is_cheap_context_free(e: &crate::tir::TExpr) -> bool {
    CodeGen::is_cheap_with(e, &|_| false, &|_| false)
}
use runtime::ondemand_prelude;

/// A freshly declared local's assignment target: a real `local name`
/// declaration under Lua's per-function local limit, or a `_v[N]` slot in
/// the spill table over it (the slot exists implicitly; assignment is plain).
/// See `CodeGen::declare_local_parts`.
enum LocalDecl {
    Fresh(String),
    Slot(String),
}

impl LocalDecl {
    /// The statement that binds `rhs` to this declaration.
    fn stmt(self, rhs: lua::Expr) -> lua::Stmt {
        match self {
            LocalDecl::Fresh(n) => lua::Stmt::Local(vec![n], Some(rhs)),
            LocalDecl::Slot(lv) => lua::Stmt::Assign(lv, rhs),
        }
    }
}

/// Tracks constructor info for code generation.
/// Interned big-integer literals: the distinct decimal strings (each with its
/// optional leading `-`) in first-occurrence order, deduped by `index`. Every
/// occurrence — whether at top level or buried in a hot function body — is
/// hoisted to one `__mll_biglit[N]` CAF, so the decimal->bignum parse runs once
/// at module load rather than on every evaluation of the literal expression.
/// Sound because an Integer value is immutable (every runtime op returns a
/// fresh table), so all uses can share the single parsed instance.
#[derive(Default)]
struct BigLitPool {
    order: Vec<String>,
    index: std::collections::HashMap<String, usize>,
}

#[derive(Clone)]
struct CodeGen {
    /// Current `expr_ast` recursion depth, bounded by
    /// `crate::MAX_NESTING_DEPTH`. Upstream passes (the parser's and the
    /// typechecker's own depth guards) already bound the structural depth of
    /// what reaches codegen, so this is the last-line backstop: if it ever
    /// fires, `depth_error` carries a clean diagnostic out of `generate`
    /// instead of the walk overflowing the native stack.
    expr_depth: usize,
    /// Set once when the depth guard fires; surfaced by `generate`.
    depth_error: Option<String>,
    /// An emitter-agreement violation (a module-level prediction and the
    /// actual emission decision disagree — `slot_always_whnf`,
    /// `direct_perform_fns` — or two definitions meeting in one slot of
    /// the function table): earlier-emitted references already encoded
    /// the WRONG belief (a dropped force, a dropped runner), so the
    /// compile must fail — in RELEASE builds too, where these used to be
    /// debug_asserts that silently let the wrong code through (F11).
    /// First violation wins; carried out of `generate` as a clean error.
    internal_error: Option<String>,
    /// (con_name, type_name, variant_index, total, is_enum)
    constructors: Vec<(String, String, usize, usize, bool)>,
    /// Newtype constructor names (a forcing identity at runtime; saturated
    /// applications are erased before codegen — see newtype_erase.rs)
    newtypes: Vec<String>,
    /// Newtype TYPE names, for the result-WHNF type gate
    /// (`ty_app_result_whnf`): a function whose result type is a newtype
    /// may return the wrapped value's raw thunk (a bare pattern variable).
    newtype_types: Vec<String>,
    /// Variables known to hold concrete values (not thunks), skip __force
    concrete_vars: std::collections::HashSet<String>,
    /// While the fields of a constructor pattern are being tested: the
    /// field path of every variable the pattern binds, by binder name. A
    /// condition emitted for a field — a `LitEq`'s `==` through a
    /// dictionary the SAME pattern captures (`g (Box 0)` with `Box`
    /// existential over `(Num a, Eq a)`) — runs before the clause binds
    /// anything, so a dictionary read through such a binder (`DictMethod`
    /// on the binder) reads the matched value's field directly. Scoped to
    /// the walk of that pattern's fields (`walk_ctor_fields`).
    pattern_dict_paths: std::collections::HashMap<String, lua::Expr>,
    /// The locals a bind chain has forced IN PLACE (`x = __force(x)`, the
    /// write-back an emitter-read operand of an inline ST read takes —
    /// see `forced_local_in_place`) and claimed concrete for the rest of
    /// that chain. A stack: `bind_chain_block` marks its length on entry
    /// and withdraws the claims pushed past the mark when the chain
    /// closes, so a claim never outlives the block whose statements prove
    /// it (an `else` chain's write-back says nothing after the `if`).
    chain_forced_locals: Vec<String>,
    /// Whole-program call-site analysis: for each function, which param
    /// positions are always passed cheap (non-thunk) arguments at every call site.
    /// If true, the param never needs __force at entry.
    params_always_cheap: std::collections::HashMap<String, Vec<bool>>,
    /// Per-parameter calling convention (see `analysis::ParamConv`): the one
    /// decision both the parameter binding in function_stmts and every call
    /// -site argument emission read, including the SITE-FORCED upgrade that
    /// moves a strict parameter's entry `__force` to its (all visible,
    /// all covering) call sites.
    param_conv: std::collections::HashMap<String, Vec<analysis::ParamConv>>,
    /// Small pure functions eligible for inlining at call sites.
    /// Maps function name to (param_names, body, per-param occurrence counts).
    /// The counts are count_name_occurrences over the body: a parameter that
    /// would re-emit its argument more than once (or under a lambda) only
    /// admits trivial arguments at the call site — substituting anything
    /// else there would duplicate work GHC's inliner never duplicates
    /// (see the inline gate in expr.rs).
    inline_fns: std::collections::HashMap<String, (Vec<String>, TExpr, Vec<usize>)>,
    /// Names that are top-level or prelude definitions (not local params/binds).
    /// Used to distinguish known-safe function calls from potentially expensive
    /// calls to unknown function parameters in non-strict contexts.
    top_level_names: std::collections::HashSet<String>,
    /// Record field accessors: maps accessor name to 1-based field index.
    /// Used to inline field access as direct table indexing.
    record_accessors: std::collections::HashMap<String, usize>,
    /// LuaDict constructors: constructor name -> its field names in declaration
    /// order. A value of such a constructor is a Lua table keyed by these names
    /// rather than a positional array (used by pattern matching to bind fields).
    luadict_con_fields: std::collections::HashMap<String, Vec<String>>,
    /// LuaDict field accessors: sanitized accessor name -> the raw field name
    /// used as the Lua table key. Presence here means "index by key, not index".
    luadict_field_key: std::collections::HashMap<String, String>,
    /// The named types as the FFI boundary reads them (boundary.rs) — the
    /// table the typechecker validated every boundary signature against,
    /// taken from the module: the form of each crossing value is computed
    /// from it by the function that accepted the signature.
    boundary: std::rc::Rc<crate::boundary::BoundaryTypes>,
    /// The module's FFI descriptor table: the descriptors of RECURSIVE
    /// types, as (key, Lua text), in index order (see `marshal_desc` /
    /// `decode_desc` in ffi.rs). Interior mutability for the reason
    /// `big_lits` has it: the renderers are `&self`.
    ffi_knots: std::cell::RefCell<Vec<(String, String)>>,
    /// LuaDict *enum* constructors (an all-nullary sum type deriving LuaDict):
    /// TIR constructor name -> the Lua string tag it becomes at runtime (the
    /// `as "tag"` rename when present, the constructor name otherwise). Presence
    /// here means "this nullary constructor is a string, not a positional
    /// integer" — construction emits the string and pattern matching compares
    /// against it. Ordering stays declaration-order: the derived Enum
    /// pattern-matches on the constructor, and the derived Eq/Ord read the
    /// declaration index through the type's string-to-index table
    /// (`luadict_tag_index_types`, `con_tag_ast`), never the string.
    luadict_enum_tag: std::collections::HashMap<String, String>,
    /// The LuaDict string enums whose constructor index some body reads
    /// (`SpecKind::ConTag` — a derived Eq/Ord). Each gets a module-level
    /// `{ ["tag"] = index, … }` table (`data_constructor_stmts`), the one
    /// place a string tag maps back to its declaration position; a type
    /// nobody indexes gets none, so a module without such a use is
    /// unchanged. Decided by `module_stmts` from the whole module before
    /// any emission, like the slot table it names the table in.
    luadict_tag_index_types: std::collections::HashSet<String>,
    /// Function table: maps sanitized function names to __mll_fn[N] slots.
    /// Used to pack all forward-declared functions into a single table,
    /// avoiding Lua's 200-local-variable limit. The slot is the ONE place a
    /// module-level definition is stored (`fn_target`, `var_decl_stmt`) and
    /// the one thing a reference to it reads (`lua_ref`), whatever the
    /// definition's body binds or mentions.
    fn_table: std::collections::HashMap<String, usize>,
    /// Locally-bound variable names (params, let-binds, pattern-binds) in
    /// scope at the point of emission. These shadow fn_table entries —
    /// lua_ref returns the bare name — for exactly as long as the binder's
    /// lexical scope lasts: TIR keeps source spellings, so a local binder
    /// and a module-level definition of one spelling are told apart by
    /// scope alone, and every scope exit restores this set (ScopeSnapshot,
    /// VarsSnapshot). Nothing in it survives the end of a module-level
    /// definition's emission (`function_stmts`).
    local_vars: std::collections::HashSet<String>,
    /// Count of `local` declarations in the current function scope.
    /// Used to detect when we're approaching Lua's 200-local limit.
    local_count: usize,
    /// When local_count exceeds the threshold, new locals go into the
    /// current function scope's spill table. Maps sanitized local name to
    /// its full spill lvalue (e.g. `_v[3]`, `_v2[1]`): entries from
    /// ENCLOSING function scopes stay resolvable (Lua upvalues) while each
    /// function scope spills into its own table (see `FnSpillScope`).
    var_slots: std::collections::HashMap<String, String>,
    /// Next available index in the current scope's spill table (1-based).
    var_slots_next: usize,
    /// Whether the current scope's `local <spill_table> = {}` has been emitted.
    var_table_emitted: bool,
    /// Name of the current function scope's spill table: `_v` in a
    /// top-level function, `_v2`/`_v3`/… inside nested Lua functions —
    /// depth-unique so an inner declaration never shadows an enclosing
    /// table its body still references.
    spill_table: String,
    /// Nesting depth of emitted Lua function scopes (0 = top level);
    /// drives the `spill_table` naming.
    spill_depth: usize,
    /// Demand analysis: per-function parameter strictness.
    demand_info: DemandInfo,
    /// Strictness rows for where-bound local functions currently in scope
    /// (see demand::local_fn_strict_params), keyed by source name and
    /// consulted BEFORE `demand_info.strict_params` at call sites — a local
    /// `go` shadows a same-named top-level function. Entries are installed
    /// by where_binds_stmts when a clause's where scope opens and restored at
    /// clause-scope exit (function_stmts / pattern_match_block*), so a row
    /// never outlives its lexical scope or leaks into a sibling clause.
    local_strict_params: std::collections::HashMap<String, Vec<bool>>,
    /// The EVALUATION rows of the action-returning local functions among
    /// `local_strict_params` (see `DemandInfo::eval_params`, the
    /// module-level twin): what evaluating a call forces, where the
    /// strict row says what performing its action forces as well.
    /// Installed and restored with `local_strict_params`.
    local_eval_params: std::collections::HashMap<String, Vec<bool>>,
    /// The call expression (its address, parens stripped) that
    /// `action_run_ast` is about to emit in RUN position: the one call
    /// whose arguments may be passed by the callee's run row. Every other
    /// call of an action-returning function only evaluates the action, and
    /// takes the evaluation row (`call_site_strict_row`). Taken by the call
    /// emitter that matches it, so it never outlives its node.
    run_call: Option<usize>,
    /// The module-level action definitions whose evaluation is DEFERRED
    /// whole into the performance: a nullary IO value or a
    /// performer / action-builder pair whose body has nothing to evaluate
    /// before its first effect (`action_eval_is_total` — a bind chain, a
    /// `pure`, a call that is itself deferring). The name's slot holds a
    /// closure that only performs, so reading or calling it is total and
    /// yields WHNF. Every other action definition evaluates when its
    /// value is demanded — the selecting `if`/`case`, the call it
    /// forwards to — and is NOT here. Filled by `module_stmts` before any
    /// body is emitted.
    deferring_actions: std::collections::HashSet<String>,
    /// The action closures the function being emitted returns, by the
    /// address of the expression each is emitted from, with the parameter
    /// variables that closure forces in place when it starts to run
    /// (`register_run_entry_forces`). Set for the emission of a function
    /// that builds its action when called, read by `bind_chain_block`,
    /// empty everywhere else — a performer forces at entry instead.
    run_entry_forces: std::collections::HashMap<usize, Vec<String>>,
    /// Structured twin of `local_strict_params`: the demand rows of the
    /// where-bound local functions currently in scope (see
    /// demand::local_fn_rows), threaded into demanded_map /
    /// demanded_map_guards so a binding whose value is demanded THROUGH a
    /// call to a where-local counts as demanded. Installed by
    /// where_binds_stmts (via clause_local_rows, which shadows every
    /// where-bound name first) and restored at the same scope exits as
    /// `local_strict_params`, so a row never leaks across clauses.
    local_demand_rows: std::collections::HashMap<String, crate::demand::LocalRows>,
    /// Where-bound inline candidates currently in scope, keyed by source
    /// name: parameter names and body of a single-definition, simple-
    /// parameter, cheap, non-recursive local function whose body
    /// references nothing but its parameters and module-level names (no
    /// sibling bindings, no enclosing locals — relocating such a body
    /// would need scope tracking its consumer does not have). Consulted
    /// by the fused-pipeline inliner ONLY (`try_fused_list_pipeline`);
    /// ordinary call sites keep going through `inline_fns`. Installed by
    /// where_binds_stmts alongside `local_strict_params` and restored at
    /// the same scope exits.
    local_inline_fns: std::collections::HashMap<String, (Vec<String>, crate::tir::TExpr)>,
    /// The demand the program provably places on the CURRENT function's
    /// result (see `Rows::result_demand`): deep for functions in the
    /// whole-program deep-result set, plain WHNF otherwise. Seeds the
    /// demanded-binding computation for result-position expressions; any
    /// emission whose result is NOT the current function's result (lambdas,
    /// first-class action closures, value-position lets) must reset it to
    /// `Head` around the nested generation.
    cur_result_demand: crate::demand::Demand,
    /// The LOCAL function group (a where- or let-bound function) whose
    /// clause matrix is being emitted, if any, and the top-level function
    /// it is emitted in (`fn_fall_off`, set by `function_stmts`), each as
    /// the program names it. A match fall-off raises GHC's text for a
    /// function none of whose equations accepts its arguments
    /// (`ast::function_failure`: "Non-exhaustive patterns in function
    /// go"), catchable and without a position: of the innermost local
    /// group, else of the top-level function. A top-level function's
    /// patterns are checked for coverage at compile time, but its guards
    /// are not and its literal patterns only warn, so its fall-off is as
    /// live as a local function's.
    local_fn_fall_off: Option<String>,
    fn_fall_off: Option<String>,
    /// The module's DIRECT-PERFORM functions — source name → saturating
    /// argument count — computed by `module_stmts` from
    /// `direct_perform_arity` BEFORE any function body is emitted, so a
    /// body may consult it for callees defined later in the file. A
    /// direct-perform function is one with a Lua function whose body IS
    /// the action — the performer of the single-clause simple-pattern IO
    /// arm (see splits_performer), or the nullary IO-value arm's own slot —
    /// so calling it performs and returns a result in the runners' range,
    /// on which the forwarding runner is the identity. A saturated call to
    /// ANY name in this map in action-run position — the function itself
    /// or another one (mutual recursion) — calls that Lua function
    /// directly, and a forwarding one returns bare (`return performer(...)`,
    /// Lua's tail-call form) instead of riding the forwarding runner's
    /// argument position; see action_run_ast / direct_perform_callee.
    /// Everything else keeps the runner: multi-clause and ST emissions and
    /// action builders build actions their caller's runner performs.
    /// function_stmts debug_asserts its own emission decision against this
    /// map (the `slot_always_whnf` pattern), so the two cannot drift.
    direct_perform_fns: std::collections::HashMap<String, usize>,
    /// Source name → the `__mll_fn` slot of its PERFORMER, for every
    /// function emitted as a performer / action-builder pair
    /// (`splits_performer`), allocated by `module_stmts` past the
    /// name slots before any body is emitted. The name's own slot holds
    /// the action builder; the performer is reached only by
    /// `perform_call_ast`. Duplicate definitions of one name share the
    /// slot, like they share the name's.
    performer_slots: std::collections::HashMap<String, usize>,
    /// The module's compiled functions — source name → the number of VALUE
    /// parameters their emitted Lua function takes (`emitted_value_arity`),
    /// filled by `module_stmts` before any body is emitted so a call site may
    /// consult a callee defined later in the file. That arity is fixed by the
    /// DECLARED type, while a call site derives its argument count from the
    /// type at the USE: the two differ exactly when an instantiation turns a
    /// result type variable into a function, and the surplus arguments would
    /// be silently dropped by Lua. `known_callee_arity` reads this map (and
    /// the runtime prelude's own parameter counts) to split such a call.
    /// A name with two definitions of DIFFERENT arity is absent, as is a
    /// dictionary-taking one (its call sites are DictCalls, saturated by the
    /// dictionary lowering itself).
    fixed_arity: std::collections::HashMap<String, usize>,
    /// Every source name the module defines a function for, whatever its
    /// arity: a definition here shadows the runtime prelude function of the
    /// same name (codegen emits it after the runtime block), so the prelude's
    /// parameter count must not be applied to it.
    module_fn_names: std::collections::HashSet<String>,
    /// Mangled specialization name -> the name mono generated it from
    /// (`sum·LInt` -> `sum`, `foldl'·[]·IntTIntT…` -> `foldl'·[]`), read
    /// off TFunction::spec_origin. `fn_origin` resolves through it so
    /// passes that key on a Prelude function's identity never parse
    /// mangled spellings.
    spec_origins: std::collections::HashMap<String, String>,
    /// Emitted parameter counts of where-local functions in scope — the
    /// local analog of `fixed_arity`, kept by ScopeSnapshot exactly like
    /// `local_strict_params` (see function.rs). A19 made where-fns
    /// generalizable, so a local can be used at MORE arrows than its one
    /// emitted closure has parameters; known_callee_arity consults this so
    /// such calls split.
    local_fn_arity: std::collections::HashMap<String, usize>,
    /// Names defined more than once in the merged module whose definitions
    /// classify differently (see the seeding in module_stmts): never in
    /// `direct_perform_fns`, and exempt from function_stmts' agreement
    /// assert — which definition wins the slot is an emission-order fact
    /// the prediction does not model.
    direct_perform_conflicts: std::collections::HashSet<String>,
    /// Source embedding in `EmbedMode::Var`: the emitted file starts with a
    /// `local __SOURCE_CODE = …` binding (see embed.rs), and the module's
    /// return table must export it — even when there are no other exports.
    embed_var_export: bool,
    /// The module's `TModule::source_names`: canonical name -> the name a
    /// declaration has in its own source, for names shown at runtime.
    source_names: std::collections::HashMap<String, String>,
    /// TEST-ONLY WHNF claim refutation (`compile_with_whnf_refutation` in
    /// lib.rs): when set, every emission that ACTS on a `*_is_whnf` /
    /// `pure_value_bare_is_safe` claim — skipping a `__force`, reading a
    /// `concrete_vars` name bare, letting a pure value escape unboxed —
    /// wraps the value in the matching runtime checker (`__assert_whnf`,
    /// `__assert_purebare`), and `generate` rebinds `__force` to its checked
    /// twin so a thunk body returning a raw thunk is caught at the force.
    /// The claims are hand-kept mirrors of the emission arms; this turns
    /// every corpus run into a mechanical refutation of all of them at once.
    /// Aggressive drift used to surface only as a downstream miscompile
    /// ("attempt to perform arithmetic on a table value") — or not at all.
    /// Production compiles never set this and emit none of it.
    whnf_assert: bool,
    /// Hoisted big-integer literals (see `BigLitPool`). Interior mutability
    /// because `collect_pattern_conditions` interns while holding `&self`;
    /// behind an `Rc` so `new_sub`'s clone SHARES the module's one pool —
    /// there is exactly one emitted `__mll_biglit` table, and every interned
    /// index must resolve in it (a sub-generator once carried its own pool,
    /// so a guard's `__mll_biglit[N]` indexed the wrong table — nil or a
    /// colliding literal).
    big_lits: std::rc::Rc<std::cell::RefCell<BigLitPool>>,
}

impl CodeGen {
    fn new() -> Self {
        CodeGen {
            expr_depth: 0,
            depth_error: None,
            internal_error: None,
            constructors: Vec::new(), newtypes: Vec::new(), newtype_types: Vec::new(),
            concrete_vars: std::collections::HashSet::new(),
            pattern_dict_paths: std::collections::HashMap::new(),
            chain_forced_locals: Vec::new(),
            params_always_cheap: std::collections::HashMap::new(),
            param_conv: std::collections::HashMap::new(),
            inline_fns: std::collections::HashMap::new(),
            top_level_names: std::collections::HashSet::new(),
            record_accessors: std::collections::HashMap::new(),
            luadict_con_fields: std::collections::HashMap::new(),
            luadict_field_key: std::collections::HashMap::new(),
            boundary: Default::default(),
            ffi_knots: std::cell::RefCell::new(Vec::new()),
            luadict_enum_tag: std::collections::HashMap::new(),
            luadict_tag_index_types: std::collections::HashSet::new(),
            fn_table: std::collections::HashMap::new(),
            local_vars: std::collections::HashSet::new(),
            local_count: 0,
            var_slots: std::collections::HashMap::new(),
            var_slots_next: 0,
            var_table_emitted: false,
            spill_table: "_v".to_string(),
            spill_depth: 0,
            demand_info: DemandInfo {
                strict_params: std::collections::HashMap::new(),
                eval_params: std::collections::HashMap::new(),
                rows: crate::demand::Rows::default(),
            },
            local_strict_params: std::collections::HashMap::new(),
            local_eval_params: std::collections::HashMap::new(),
            run_call: None,
            run_entry_forces: std::collections::HashMap::new(),
            deferring_actions: std::collections::HashSet::new(),
            local_demand_rows: std::collections::HashMap::new(),
            local_inline_fns: std::collections::HashMap::new(),
            cur_result_demand: crate::demand::Demand::Head,
            local_fn_fall_off: None,
            fn_fall_off: None,
            direct_perform_fns: std::collections::HashMap::new(),
            performer_slots: std::collections::HashMap::new(),
            fixed_arity: std::collections::HashMap::new(),
            module_fn_names: std::collections::HashSet::new(),
            spec_origins: std::collections::HashMap::new(),
            local_fn_arity: std::collections::HashMap::new(),
            direct_perform_conflicts: std::collections::HashSet::new(),
            embed_var_export: false,
            source_names: std::collections::HashMap::new(),
            whnf_assert: false,
            big_lits: std::rc::Rc::new(std::cell::RefCell::new(BigLitPool::default())),
        }
    }

    /// Intern a big-integer literal (decimal string, optional leading `-`) and
    /// return the Lua expression that reads its hoisted CAF slot. First
    /// occurrence assigns the next 1-based index; repeats reuse it.
    fn big_lit_ref(&self, s: &str) -> lua::Expr {
        let mut pool = self.big_lits.borrow_mut();
        let n = match pool.index.get(s) {
            Some(&i) => i,
            None => {
                pool.order.push(s.to_string());
                let i = pool.order.len();
                pool.index.insert(s.to_string(), i);
                i
            }
        };
        lua::Expr::lit(format!("{}[{n}]", lua::BIGLIT_TABLE))
    }

    /// The `local __mll_biglit = { ... }` table defining every hoisted literal,
    /// or empty when the program has none. Emitted after the runtime prelude
    /// (it calls `__int_from_decimal`) and before the body (which indexes it).
    fn big_lit_defs(&self) -> String {
        let pool = self.big_lits.borrow();
        if pool.order.is_empty() {
            return String::new();
        }
        let mut s = format!("local {} = {{\n", lua::BIGLIT_TABLE);
        for lit in &pool.order {
            // `lit` is digits with an optional leading sign — safe to embed
            // directly, exactly as the pre-hoisting inline form did.
            s.push_str(&format!("  __int_from_decimal(\"{lit}\"),\n"));
        }
        s.push_str("}\n");
        s
    }

    fn is_newtype(&self, name: &str) -> bool {
        self.newtypes.iter().any(|n| n == name)
    }

    /// Whether TYPE `name` is a newtype (the type-side twin of `is_newtype`,
    /// which answers for constructor names).
    fn is_newtype_type(&self, name: &str) -> bool {
        self.newtype_types.iter().any(|n| n == name)
    }

    /// True when `name` (SOURCE spelling) is bound by an enclosing local
    /// binder — a parameter, pattern variable, or let/where binding. A local
    /// binding shadows every special-name and fast-path meaning of the name
    /// (`seq`/`div`/`pure`/`try`/`otherwise`/…, record accessors, inline
    /// candidates, primitive-method inlining): emission must then go through
    /// the ordinary variable path, exactly as `lua_ref` resolves references.
    /// TIR keeps source binder names, so shadowing is real at this stage
    /// (runtime_callback_row and direct_perform_callee_arity already
    /// gate on the same membership).
    fn is_local_shadowed(&self, name: &str) -> bool {
        self.local_vars.contains(&names::sanitize_name(name))
    }

    /// The SOURCE name a call-head Var denotes — the ONE way a pass asks
    /// "is this Var the Prelude's `foldl'`/`sum`/`map`". A mono
    /// specialization resolves to the function it was generated from
    /// (`spec_origins`): a source name, or the generated name of a class
    /// method's implementation at an instance (`foldl'·[]`), which reads
    /// as `ast::minted_parts` — its stem is the method's source name. No
    /// recognizer keeps a copy of a generated spelling: those are the
    /// checker's and the monomorphizer's to change, and they have changed
    /// twice under a hand-copied `foldl'_[a]` that never matched (Q44).
    /// Which INSTANCE a method use was dispatched to is a question for the
    /// argument types, not the spelling: an instance is decided by its
    /// head type, so a `foldl'` whose structure argument is a list is the
    /// list instance's, whatever the implementation's name.
    fn fn_origin<'a>(&'a self, name: &'a str) -> &'a str {
        let origin = self.spec_origins.get(name).map(String::as_str).unwrap_or(name);
        crate::ast::minted_parts(origin).0
    }

    /// True when a reference to sanitized name `sname` resolves to a runtime
    /// prelude function value: no local binding and no `__mll_fn` slot claims
    /// the name (so `lua_ref` returns the bare runtime name), and the prelude
    /// chunk binds it to a plain Lua function (`runtime::runtime_fn_name`).
    /// Such a reference can never be a thunk — the chunk has fully run before
    /// compiled code executes — so the Var emission arms skip its `__force`.
    fn runtime_fn_ref(&self, sname: &str) -> bool {
        !self.local_vars.contains(sname)
            && !self.fn_table.contains_key(sname)
            && runtime::runtime_fn_name(sname)
    }

    /// Resolve a sanitized name to its Lua reference.
    /// Forward-declared names use __mll_fn[N], others use the name directly.
    fn lua_ref(&self, lua_name: &str) -> String {
        if self.local_vars.contains(lua_name) {
            // Check if this local is in a spill table (overflow fallback)
            if let Some(lv) = self.var_slots.get(lua_name) {
                lv.clone()
            } else {
                lua_name.to_string()
            }
        } else if let Some(&slot) = self.fn_table.get(lua_name) {
            format!("__mll_fn[{}]", slot)
        } else {
            lua_name.to_string()
        }
    }

    /// The definition target for a top-level function: its `__mll_fn[N]`
    /// slot when forward-declared, a `local function` binding otherwise.
    fn fn_target(&self, lua_name: &str) -> lua::FnTarget {
        if let Some(&slot) = self.fn_table.get(lua_name) {
            lua::FnTarget::Slot(u32::try_from(slot).expect("fn_table slot fits u32"))
        } else {
            lua::FnTarget::LocalFn(lua_name.to_string())
        }
    }

    /// Bind `rhs` to a top-level name — its
    /// `__mll_fn[N]` slot when forward-declared, a fresh `local` otherwise.
    fn var_decl_stmt(&self, lua_name: &str, rhs: lua::Expr) -> lua::Stmt {
        if let Some(&slot) = self.fn_table.get(lua_name) {
            lua::Stmt::Assign(format!("__mll_fn[{}]", slot), rhs)
        } else {
            lua::Stmt::Local(vec![lua_name.to_string()], Some(rhs))
        }
    }

    /// The plain locals one emitted Lua function declares before further
    /// bindings spill into its `_v` table — PARAMETERS INCLUDED, since a
    /// parameter is a local of its function and the host's limit (200
    /// active locals, `MAXVARS` / `LJ_MAX_LOCVAR`) counts it as one. The
    /// twenty below the host's limit are the later passes' room: the spill
    /// table itself, a routing table of the upvalue budget, a hoisted
    /// closure's local, the loop conversions' copies. A parameter list is
    /// not spilled here — it cannot be, the list IS the parameters — but
    /// counted, so a function of many parameters spills its body locals
    /// correspondingly earlier; a list longer than this budget is taken as
    /// varargs by the frame budget (frame.rs, `PARAM_BUDGET`).
    const LOCAL_LIMIT: usize = 180;

    /// Introduce a binder named `name` in the current scope: the ONE place a
    /// Lua name becomes a local of the emission (`local_vars`, so references
    /// resolve to it rather than a same-named top-level or prelude function)
    /// — and the one place a concreteness claim is withdrawn.
    ///
    /// A binder's concreteness (`concrete_vars`: the name holds a WHNF value,
    /// so reads skip `__force`) is a property of THAT binding alone, never
    /// inherited by name: an inner binder named like a concrete outer one — a
    /// clause pattern variable under a site-forced parameter, a record
    /// matched with its own field names, a comprehension generator or lambda
    /// pattern named like a top-level function, a nested where-group's
    /// `_wargN` — holds whatever ITS source delivers, which is a lazy field or
    /// a raw argument far more often than a value. So every binder starts
    /// without a claim here, and the binding site inserts one again exactly
    /// where its own source proves WHNF: a concrete source variable
    /// (clause_intro_stmts), a parameter's convention row, a strict or
    /// exact-first-force `let`/`where` value, a WHNF-yielding bound action, a
    /// fused loop's accumulator. Without this reset the stale claim made
    /// `x == 7` compare a thunk table with 7 and `age + 1` raise "arithmetic
    /// on a table value" (2026-10 review, L5).
    ///
    /// Every declaration path goes through here: `declare_local_parts` for a
    /// counted `local`/spill slot (a value-position `case` arm's pattern
    /// binders among them), `bind_params` for a Lua function's parameter
    /// list (`_argN`, `_wargN`, `_etaN`, dictionary parameters, lambda
    /// parameters, the guarded-case closure's `_cg` — counted as the
    /// function's first locals), and the sites whose binder is not a
    /// counted local call it directly — the `__mll_fu_*` fused-loop locals,
    /// the fused IORef-modify lambda's parameter and the fused HashMap
    /// lookup's `Just` binder. A module-level definition is NOT a binder:
    /// its name is never in `local_vars`, and every reference to it resolves
    /// to its definition target (`lua_ref`).
    fn bind_local_name(&mut self, name: &str) {
        self.local_vars.insert(name.to_string());
        self.concrete_vars.remove(name);
    }

    /// Bind the parameters of the Lua function whose body is about to be
    /// emitted (its scope freshly entered: `local_count` reset). Each is a
    /// binder like any other (`bind_local_name`), and together they occupy
    /// the first `params.len()` of the function's locals, so the body's
    /// `local` declarations are budgeted against what remains of
    /// `LOCAL_LIMIT` — a function of 30 parameters and 175 bindings used to
    /// declare 205 plain locals and fail to load.
    fn bind_params(&mut self, params: &[String]) {
        for p in params {
            self.bind_local_name(p);
        }
        self.local_count += params.len();
    }

    /// Declare a local variable for a block-building emission path. Returns
    /// an optional statement that must precede the declaration (the one-time
    /// `local _v = {}` spill-table setup) and the declaration itself: a fresh
    /// `local name` under the limit, a `_v[N]` slot assignment over it.
    /// Binds the name (`bind_local_name`: registered in `local_vars`, its
    /// concreteness claim withdrawn) and records its slot in `var_slots` if
    /// tabled.
    fn declare_local_parts(&mut self, name: &str) -> (Option<lua::Stmt>, LocalDecl) {
        self.bind_local_name(name);
        self.local_count += 1;
        if self.local_count > Self::LOCAL_LIMIT {
            let pre = if !self.var_table_emitted {
                // The spill-table declaration (this itself is one local)
                self.var_table_emitted = true;
                Some(lua::Stmt::Local(vec![self.spill_table.clone()], Some(lua::Expr::Table(vec![]))))
            } else {
                None
            };
            self.var_slots_next += 1;
            let lv = format!("{}[{}]", self.spill_table, self.var_slots_next);
            self.var_slots.insert(name.to_string(), lv.clone());
            (pre, LocalDecl::Slot(lv))
        } else {
            (None, LocalDecl::Fresh(name.to_string()))
        }
    }

    /// Declare a local without a value (forward declaration for later
    /// assignment) in a block-building path. Returns the statements to place
    /// at the declaration point: the optional spill-table setup plus the
    /// `local name` line — or nothing beyond the setup for a `_v[N]` slot,
    /// which exists implicitly (nil).
    /// Only used when the variable needs to exist before its value is known
    /// (e.g., `local x; if ... then x = a else x = b end`).
    fn declare_local_fwd_stmts(&mut self, name: &str) -> Vec<lua::Stmt> {
        let (pre, decl) = self.declare_local_parts(name);
        let mut out = Vec::new();
        if let Some(s) = pre {
            out.push(s);
        }
        if let LocalDecl::Fresh(n) = decl {
            out.push(lua::Stmt::Local(vec![n], None));
        }
        out
    }

    /// Get the Lua lvalue for an already-declared local (for assignment after fwd decl).
    fn local_lvalue(&self, name: &str) -> String {
        if let Some(lv) = self.var_slots.get(name) {
            lv.clone()
        } else {
            name.to_string()
        }
    }

    /// Carry a sub-generator's depth-guard error (if any) into this
    /// generator, so `generate` sees it no matter where it fired.
    fn absorb_sub_error(&mut self, sub: &mut CodeGen) {
        if self.depth_error.is_none() {
            self.depth_error = sub.depth_error.take();
        }
    }

    /// Create a sub-CodeGen for guard conditions (see `guard_cond_ast` in
    /// pattern.rs): a TOTAL clone of this generator, so every lookup table
    /// and analysis result the enclosing scope has — spill state, inline
    /// candidates, demand rows, always-cheap params, direct-perform
    /// arities — applies inside the guard exactly as in the clause body,
    /// and a field added to CodeGen later is inherited by construction. The
    /// previous hand-maintained copy list silently dropped `big_lits` (a
    /// guard's `__mll_biglit[N]` indexed the wrong pool) and the analysis
    /// tables (guards never inlined or saw strictness). Scope-bookkeeping
    /// changes the sub makes (locals, concreteness) die with it; two
    /// deliberate departures from a plain clone:
    /// - `big_lits` sits behind an `Rc`, so the clone SHARES the module's
    ///   one literal pool — a guard's literal must intern in the pool the
    ///   emitted `__mll_biglit` table is built from.
    /// - `cur_result_demand` resets to `Head`: a guard condition is never
    ///   the current function's result (see the field's contract).
    fn new_sub(&self) -> CodeGen {
        let mut sub = self.clone();
        sub.cur_result_demand = crate::demand::Demand::Head;
        sub
    }


    fn constructor_info(&self, name: &str) -> Option<(usize, usize, bool)> {
        for (cn, _, idx, total, is_enum) in &self.constructors {
            if cn == name { return Some((*idx, *total, *is_enum)); }
        }
        None
    }
}

/// The rendered Lua module plus its section boundaries, computed at the one
/// place the final text is concatenated. `compile` republishes the offsets on
/// `CompileResult`; front-ends (the REPL's `/lua` in particular) must slice
/// with them instead of rediscovering the sections by scanning the text.
pub(crate) struct GeneratedLua {
    pub code: String,
    /// Byte offset into `code` where the compiled module body begins:
    /// everything before it is the embedded-source block (when enabled) and
    /// the on-demand runtime prelude; everything from it up to
    /// `entry_point_start` derives from the compiled module (hoisted
    /// big-integer literals, provenance header, declarations, functions).
    pub user_code_start: usize,
    /// Byte offset into `code` of the `-- Entry point` line (the section
    /// that runs `main`; the export table follows it). `None` when the
    /// module has no `main`.
    pub entry_point_start: Option<usize>,
}

/// Generate the Lua module. `Err` carries the codegen depth-guard
/// diagnostic (see `CodeGen::expr_ast`) or the upvalue budget's
/// (upvalues.rs); everything else was rejected by earlier passes.
/// `opt_disable`: explicit optimization-pass skip list (comma-separated,
/// the `MLL_OPT_DISABLE` vocabulary); `None` reads the environment
/// variable — see `CompileOptions::disable_opt_passes`.
/// `whnf_assert`: TEST-ONLY WHNF claim refutation (see the `CodeGen` field) —
/// the emitted Lua carries the claim checkers and a `__force` rebound to its
/// checked twin. Production callers pass `false` and the output is unchanged.
pub(crate) fn generate(
    module: &TModule,
    embed_source: Option<(EmbedMode, &str)>,
    opt_disable: Option<&str>,
    whnf_assert: bool,
) -> Result<GeneratedLua, String> {
    // Pass-order witness (see TModule::passes_run): codegen consumes the
    // fully processed module — monomorphized, folded, newtype-erased, split, DCE'd.
    debug_assert_eq!(
        module.passes_run,
        ["mono", "fold", "newtype_erase", "split", "dce"],
        "codegen must run on the final TIR module"
    );
    let mut cg = CodeGen::new();
    cg.embed_var_export = matches!(embed_source, Some((EmbedMode::Var, _)));
    cg.source_names = module.source_names.clone();
    cg.whnf_assert = whnf_assert;
    cg.demand_info = crate::demand::analyze(module);
    // Build the program body first (as one Lua statement list, then printed)
    // so we can see which runtime-prelude functions it actually references,
    // then prepend only those (transitively).
    let mut stmts = cg.module_stmts(module);
    if let Some(msg) = cg.depth_error {
        return Err(msg);
    }
    if let Some(msg) = cg.internal_error {
        return Err(msg);
    }
    if let Some(name) = names::reserved_binder(&stmts) {
        return Err(format!(
            "internal compiler error: the generated code declares a local variable \
             '{name}', a name Lua or the runtime library owns; every reference to \
             that name in the variable's scope would be captured"
        ));
    }
    opt::run(&mut stmts, opt_disable)?;
    // Locate the entry-point marker AFTER the optimization passes: they may
    // splice top-level statements (so an index recorded at emission could
    // drift), but they treat `Stmt::Raw` as opaque and never synthesize or
    // rewrite one, so the exact statement module_stmts pushed is findable.
    // Matched at the statement level against the shared constant — this is
    // the emission side of the boundary, not a rendered-text scrape.
    let entry_idx = stmts
        .iter()
        .position(|s| matches!(s, lua::Stmt::Raw(t) if t == module::ENTRY_POINT_COMMENT));
    debug_assert_eq!(
        entry_idx.is_some(),
        module.has_main,
        "entry-point marker must be present exactly when the module has a main"
    );
    let mut body = String::new();
    let mut entry_in_body = None;
    for (i, s) in stmts.iter().enumerate() {
        if entry_idx == Some(i) {
            entry_in_body = Some(body.len());
        }
        s.render_line(0, &mut body);
    }
    // Hoisted big-integer literals (see BigLitPool): a `local __mll_biglit`
    // table calling `__int_from_decimal`, sitting between the prelude and the
    // body. The prelude scan is fed `big_lit_defs` too so `__int_from_decimal`
    // stays selected even when every inline occurrence was replaced by an index.
    let big_lit_defs = cg.big_lit_defs();
    // The FFI descriptors of recursive types (see `ffi_desc_defs`):
    // assignments into the prelude's `__mll_fd` table, on the prelude side
    // of the boundary like the biglit table, and part of the prelude scan
    // input like it.
    let ffi_desc_defs = cg.ffi_desc_defs();
    // WHNF refutation glue: rebinding the prelude-local `__force` AFTER the
    // prelude block retargets every caller at once — the prelude functions
    // close over the VARIABLE, not its value — so the checked twin's raw-thunk
    // check covers prelude-internal forces too, not just emitted ones. The
    // glue is part of the prelude scan input so `__force_checked` (and, when
    // the body itself never forces, `__force`) is selected into the subset.
    // The same rebind puts the Number subtype checker under the
    // type-directed `show_Number` (and its showsPrec, which calls through
    // the variable): a Number that reaches a print as Lua's integer subtype
    // refutes the "Number is a double" invariant at the site that shows it.
    let whnf_glue = if whnf_assert {
        "__force = __force_checked\nshow_Number = __show_Number_checked\n"
    } else {
        ""
    };
    let prelude = ondemand_prelude(&format!("{whnf_glue}{big_lit_defs}{ffi_desc_defs}{body}"))?;
    // The embedded-source block goes at the very top of the file: extraction
    // takes the earliest marker, so the genuine block must precede anything
    // user-derived, and placing it before the prelude also keeps the prelude
    // scan above from picking up names mentioned in the source text.
    let mut out = match embed_source {
        Some((mode, source)) => embed::embed_block(source, mode),
        None => String::new(),
    };
    out.push_str(&prelude);
    out.push('\n');
    out.push_str(whnf_glue);
    // The biglit table is lowered runtime support, not module body: the
    // published user_code_start contract (and the section-offset test) is
    // that user code begins at the provenance header, so the table sits on
    // the prelude side of the boundary.
    out.push_str(&big_lit_defs);
    out.push_str(&ffi_desc_defs);
    let user_code_start = out.len();
    let body_start = out.len();
    out.push_str(&body);
    Ok(GeneratedLua {
        code: out,
        user_code_start,
        entry_point_start: entry_in_body.map(|o| body_start + o),
    })
}

/// Test-only support behind `verify::check_stamps`: rebuild the module body,
/// run the optimization passes exactly as `generate` would, and return the
/// stamp-refutation violations (see `annot::Engine::refute`). Regenerates
/// rather than threading a flag through `generate` — the extra codegen run
/// only happens on the test entry.
pub(crate) fn stamp_violations(module: &TModule) -> Vec<String> {
    let mut cg = CodeGen::new();
    cg.demand_info = crate::demand::analyze(module);
    let mut stmts = cg.module_stmts(module);
    if cg.depth_error.is_some() {
        // `generate` reports this as its own diagnostic; nothing to refute.
        return Vec::new();
    }
    let mut violations = opt::run_refuted(&mut stmts);
    // The host parser's nesting budgets over the final tree (nesting.rs):
    // the split pass bounds them at the TIR level, and this is the check
    // that the emitted shapes stayed within what it assumed.
    violations.extend(nesting::violations(&stmts));
    violations
}

/// G5 mirror-contract tests: the pieces of the demand/codegen agreement
/// that are checkable without running Lua. (The behavioral half — bombing
/// every runtime body per the strictness masks — lives in mll-tests'
/// strictness_contract.rs.)
#[cfg(test)]
mod contract_tests {
    use super::*;
    use crate::types::Ty;

    fn e(kind: TExprKind) -> TExpr {
        TExpr::new(kind, Ty::Unit)
    }

    /// Every method codegen inlines as a Lua binary operator must be marked
    /// strict by demand analysis — an inlined `a < b` forces both operands
    /// at the call site, and a missing row hides them from the analysis
    /// (the hot-loop-counter regression). Candidates are generated from
    /// (op family x primitive type), not twin-listed.
    #[test]
    fn primitive_binop_methods_cover_the_operator_table() {
        let tys = ["Int", "Number", "String", "Bool", "ByteString", "Unit"];
        let mut candidates: Vec<String> = Vec::new();
        for t in tys {
            candidates.push(format!("eq_{t}"));
            candidates.push(format!("ne_{t}"));
            for op in ["lt", "gt", "le", "ge", "max", "min", "compare"] {
                candidates.push(format!("ord_{op}__{t}"));
            }
        }
        candidates.push("semigroup_String".to_string());
        for name in &candidates {
            if names::primitive_method_lua_op(name).is_some() {
                assert!(
                    crate::demand::PRIMITIVE_BINOP_METHODS.contains(&name.as_str()),
                    "codegen inlines '{name}' as a Lua operator, but demand \
                     analysis does not list it in PRIMITIVE_BINOP_METHODS — \
                     its operands are hidden from the analysis"
                );
            }
        }
        // The reverse: every demand-side entry is a real primitive method
        // (catches a typo that would silently claim strictness for nothing).
        for name in crate::demand::PRIMITIVE_BINOP_METHODS {
            assert!(
                candidates.iter().any(|c| c == name),
                "PRIMITIVE_BINOP_METHODS entry '{name}' is not a known \
                 primitive method name"
            );
        }
    }

    /// Every compiler table that names a runtime helper names one the
    /// prelude text binds. The strictness rows, the entry-forced table and
    /// the primitive methods (demand.rs), the intrinsics family
    /// (intrinsics.rs), the renames (names.rs) and the known-name seeds
    /// (module.rs) are all prose mirrors of runtime.lua; a helper renamed
    /// or removed in the runtime used to leave a stale row that claimed
    /// strictness for nothing, or a seed that marked a nil global
    /// concrete. `prelude_binds` reads the bindings off the runtime text.
    #[test]
    fn mirrored_runtime_names_are_bound_by_the_prelude() {
        let mut missing: Vec<String> = Vec::new();
        let mut check = |table: &str, source: &str, lua_name: &str| {
            if !runtime::prelude_binds(lua_name) {
                missing.push(format!("{table}: '{source}' -> '{lua_name}'"));
            }
        };
        for (name, _) in crate::demand::RUNTIME_PRELUDE_STRICTNESS {
            check("RUNTIME_PRELUDE_STRICTNESS", name, &sanitize_name(name));
        }
        for (name, _) in crate::demand::ENTRY_FORCED {
            check("ENTRY_FORCED", name, &sanitize_name(name));
        }
        for (name, _) in crate::demand::STRICT_BUILTINS {
            check("STRICT_BUILTINS", name, &sanitize_name(name));
        }
        for name in crate::demand::PRIMITIVE_BINOP_METHODS {
            check("PRIMITIVE_BINOP_METHODS", name, name);
        }
        for i in crate::intrinsics::ST_INTRINSICS {
            check("ST_INTRINSICS (closure)", i.source, i.closure);
            check("ST_INTRINSICS (fused)", i.source, i.fused);
        }
        // A rename whose source is a Prelude.mll definition (`print`, kept
        // off Lua's global of that name) is bound by the compiled Prelude,
        // not the runtime text; `main` renames to the entry point the
        // module emits.
        let prelude_mll_defines = |name: &str| {
            crate::stdlib::PRELUDE
                .lines()
                .any(|l| l.strip_prefix(name).is_some_and(|r| r.starts_with(" ::")))
        };
        for (source, target) in names::RUNTIME_RENAMES {
            if *source != "main" && !prelude_mll_defines(source) {
                check("RUNTIME_RENAMES", source, target);
            }
        }
        for name in module::RUNTIME_VALUE_SEEDS {
            check("RUNTIME_VALUE_SEEDS", name, name);
        }
        for name in module::builtin_source_seeds() {
            if !prelude_mll_defines(name) {
                check("builtin_source_seeds", name, &sanitize_name(name));
            }
        }
        assert!(
            missing.is_empty(),
            "runtime names mirrored by a compiler table but bound nowhere in the prelude:\n  {}",
            missing.join("\n  ")
        );
    }

    /// `intrinsics::RUNTIME_CALLBACKS` states, for every function-typed
    /// parameter of every name the Lua runtime implements, how many
    /// arguments the runtime passes that function — the facts the currying
    /// adapters (`adapt_runtime_args`) are emitted from. Derived here from
    /// the builtin signatures themselves, so a runtime higher-order function
    /// added without its row, a row whose arity disagrees with the declared
    /// parameter type, and a row for a parameter that no longer exists all
    /// fail. A name counts as runtime-implemented when the runtime text
    /// binds its Lua spelling and no Prelude.mll definition supplies it.
    #[test]
    fn runtime_callbacks_cover_every_function_parameter() {
        use std::collections::HashSet;
        let prelude_mll_defines = |name: &str| {
            crate::stdlib::PRELUDE
                .lines()
                .any(|l| l.strip_prefix(name).is_some_and(|r| r.starts_with(" ::")))
        };
        let mut problems: Vec<String> = Vec::new();
        let mut covered: HashSet<(String, usize)> = HashSet::new();
        let mut checked: HashSet<String> = HashSet::new();
        for (name, ty) in crate::typechecker::builtin_signatures() {
            if prelude_mll_defines(&name) || !runtime::prelude_binds(&sanitize_name(&name)) {
                continue;
            }
            checked.insert(name.clone());
            for (i, p) in CodeGen::arrow_params(&ty).into_iter().enumerate() {
                if !matches!(p, Ty::Arrow(..)) {
                    continue;
                }
                let declared = util::count_arrows(p);
                match crate::intrinsics::runtime_callback(&name, i) {
                    Some(row) if row.arity == declared => {
                        covered.insert((name.clone(), i));
                    }
                    Some(row) => problems.push(format!(
                        "'{name}' parameter {i} ({p}): the row says arity {}, the declared \
                         type passes {declared}",
                        row.arity
                    )),
                    None => problems.push(format!(
                        "'{name}' parameter {i} ({p}): no RUNTIME_CALLBACKS row"
                    )),
                }
            }
        }
        for row in crate::intrinsics::RUNTIME_CALLBACKS {
            if !covered.contains(&(row.source.to_string(), row.param)) {
                problems.push(format!(
                    "row ('{}', {}): no function-typed parameter of a runtime-implemented \
                     builtin matches it{}",
                    row.source,
                    row.param,
                    if checked.contains(row.source) { "" } else { " (the name is not one)" },
                ));
            }
            let (adapter, _) = crate::intrinsics::curry_adapter(row.arity);
            if !runtime::prelude_binds(adapter) {
                problems.push(format!("adapter '{adapter}' for arity {} is not in the runtime", row.arity));
            }
        }
        let (general, fixed) = crate::intrinsics::curry_adapter(usize::MAX);
        assert!(!fixed && runtime::prelude_binds(general), "the general adapter '{general}' is bound");
        assert!(
            problems.is_empty(),
            "intrinsics::RUNTIME_CALLBACKS disagrees with the builtin signatures:\n  {}",
            problems.join("\n  ")
        );
    }

    /// The context-free eager floor (what demand analysis'
    /// `arg_emitted_eagerly` now derives from) rejects the two shapes the
    /// hand-kept mirror wrongly admitted: `^` is a Prelude call and a
    /// non-constructor `$` application calls its left side — `arg_ast`
    /// thunks both, so claiming their demands would over-claim.
    #[test]
    fn eager_floor_rejects_application_shapes() {
        let lam = e(TExprKind::Lambda {
            params: vec![("x".into(), Ty::Unit)],
            body: Box::new(e(TExprKind::Var("x".into()))),
        });
        let lit = |n| e(TExprKind::Lit(TLiteral::Integer(n)));
        let dollar = e(TExprKind::InfixApp {
            op: "$".into(),
            lhs: Box::new(lam),
            rhs: Box::new(lit(3)),
        });
        assert!(!is_cheap_context_free(&dollar),
            "a non-constructor `$` application is thunked by arg_ast");
        let pow = e(TExprKind::InfixApp {
            op: "^".into(),
            lhs: Box::new(lit(2)),
            rhs: Box::new(lit(3)),
        });
        assert!(!is_cheap_context_free(&pow),
            "`^` is a Prelude function call, thunked by arg_ast");
        // Controls: what the floor DOES accept.
        let add = e(TExprKind::InfixApp {
            op: "+".into(),
            lhs: Box::new(lit(1)),
            rhs: Box::new(lit(2)),
        });
        assert!(is_cheap_context_free(&add));
        assert!(!is_cheap_context_free(&e(TExprKind::Var("x".into()))),
            "a bare variable may be a suspended bottom");
    }
}
