# DESIGN

Design notes for mata-ll. This document describes what *is* and how it is
achieved, as opposed to SPEC.md which describes what *should be*.


## Compilation pipeline

The compiler is split into two Rust crates: `mllc` (the library) and
`mll` (the CLI). A third crate, `mllc-wasm`, exposes `compile_mll()`
for the browser playground. The pipeline is:

    Source (.mll)
        → Lexer          tokens
        → Parser          AST
        → Import resolver merged AST (prelude + imports + user module)
        → Desugarer       AST with do-notation eliminated
        → Type checker    Typed IR (TIR)
        → Monomorphizer   specialized TIR
        → Code generator  Lua source
        → .lua output

Between the monomorphizer and the code generator sit five smaller
TIR→TIR passes: verification (`verify.rs`, post-mono invariant checks),
constant folding (`fold.rs`), newtype constructor erasure
(`newtype_erase.rs`, a saturated `N e` becomes `e`), expression
splitting (`split.rs`, hoists deep nesting into `let`s so the emitted
Lua stays within Lua's own parser limits), and dead-code elimination
(`dce.rs`).

Each stage is a separate module (`lexer.rs`, `parser.rs`, `modules.rs`,
`desugar.rs`, the `typechecker/` directory, `mono.rs`, and the
`codegen/` directory). The prelude (`lib/Prelude.mll`) is embedded at
compile time via `include_str!` and prepended to every module before
desugaring.


## Lexer

The lexer is layout-sensitive. It emits an `Indent(n)` token at the
start of each line, `n` the line's indentation. The
parser uses these to determine where declarations begin and where
continuation lines belong. Blank lines and comment-only lines are
skipped.

Identifiers starting with a lowercase letter produce `Ident` tokens;
those starting with uppercase produce `UpperIdent`. Operators are
sequences of the characters `! # $ % & * + . / < = > ? @ \ ^ | - ~ :`,
except that `->`, `=>`, `::`, `<-`, `=`, `|`, `..`, `\` are recognized as
distinct tokens, as are `@`, and `!` and `~` in prefix position. Block comments `{- ... -}` nest.


## Parser

The parser is a hand-written recursive-descent parser. It does not
group infix expressions: an operator's fixity belongs to the
declaration the operator denotes — a local binder, the module's own
operator, an imported one or the Prelude's may share a spelling — and
names are bound to declarations only by import resolution. The parser
therefore returns each infix expression as a flat chain of operands
and operators, and import resolution groups it by precedence climbing
(`fixity.rs`) once every operator in it is bound, under the fixity
table it keeps per canonical name (a declaration governs its whole
module, not just the text below it). While climbing, the operator
whose right-hand side is being grouped is carried into the recursion
so same-precedence neighbors can be checked: a chain is rejected when
either operator is non-associative or their associativities disagree —
the GHC precedence-parsing rule.
Backtick notation (`` `foo` ``) turns any function into an infix
operator.

Layout-sensitivity is handled by the layout context the parser keeps:
the column of the implicit block whose items it is reading. A line
indented past that column continues the current item, a line at the
column starts the next item, and a line left of it closes the block
(Haskell 2010 §10.3; COMPILER.md has the mechanism). This gives
Haskell-like layout without explicit braces.

Record construction and record update use the same cross-line
continuation rule as application arguments: the `{ … }` brace may open
on a following line, provided that line is indented strictly past the
enclosing layout block's column. Chained updates may also break the
line between braces, matching GHC's postfix grammar.

The parser produces an AST with these main node kinds:

- **Declarations**: type signatures, function definitions, data/newtype
  definitions, class/instance declarations, export signatures, type
  families, imports, fixity declarations.
- **Expressions**: variables, constructors, literals, application,
  lambdas, infix application (a flat operator chain until import
  resolution groups it), sections, negation, if/then/else, case,
  let/in, do blocks, type ascriptions, record construction and update,
  tuples.
- **Patterns**: variable, wildcard, constructor, record, literal, tuple,
  as-pattern, bang pattern, lazy pattern, infix constructor chain.
- **Types**: concrete, variable, application, arrow, list, IO,
  ScopedLuaIO, Forall, LuaPure, LuaIO (FFI), LuaIterator, LuaTry,
  LuaCatch, LuaIOCatch, tuple, constrained, promoted constructor.

GADTs are detected by a `where` keyword after the type name in a data
declaration. Each GADT constructor carries its full type signature
rather than a field list.


## Desugaring

A single pass over the AST that eliminates do-notation:

    do { x <- e; rest }     →  e >>= \x -> rest
    do { e; rest }           →  e >>= \_ -> rest
    do { p <- e; rest }      →  e >>= \v -> case v of { p -> rest; _ -> fail "…" }
    do { let x = e; rest }   →  let x = e in rest
    do { e }                 →  e

(the `fail` alternative only for a pattern `p` that can fail to match).

Guards and where clauses are preserved as-is for the type checker.


## Type system

### Hindley-Milner with extensions

The type checker uses Robinson unification at its core. Unification
variables carry a unique `u32` ID (a variable written in a signature has
the ID `u32::MAX` and is told apart by its name); a rigid (skolem)
variable is a node of its own, `Ty::Skolem`, and unifies only with
itself. Type schemes (`Scheme`) quantify
over a list of type variables.

Top-level definitions require explicit type signatures. The checker
operates in synthesis mode (infer and unify) for most sub-expressions,
with the top-level signature providing the starting type that flows
inward.

### Kind system

A small, fixed kind system:

- `Type` — the kind of ordinary types
- `Symbol` — the kind of type-level strings (used in FFI)
- `Arrow(k1, k2)` — the kind of type constructors
- `Promoted(name)` — the kind a data type promotes to under DataKinds

No kind polymorphism; promoted data types have real kinds (DataKinds —
see SPEC). Only parameterless, non-GADT, non-existential data types
promote, which keeps promotion monomorphic. The checker validates
kinds for data definitions, type families, and type applications.

### Typeclasses

The built-in classes are `Functor`, `Applicative`, `Monad`,
`Foldable`, `Traversable`, `Enum`, `Bounded`, `Show`, `Read`, `Eq`,
`Ord`, `Hashable`, and the numeric hierarchy `Num`, `Fractional`,
`Real`, and `Integral`. Each class is registered with its methods and a
set of built-in instances for primitive types. (`Semigroup`, `Monoid`
and `MonadFail` are ordinary source classes in the bundled Prelude, not
compiler built-ins.) User-defined classes and instances are also supported.

Instance resolution maps `(class_name, type_name)` to an `InstanceInfo`
containing the mangled method names (e.g., `eq_Int`, `show_String`,
`ord_lt__Number`). Superclass constraints are tracked.

The numeric classes plug into this same machinery without a new code
path. Their operator methods (`+`, `-`, `*`, `/`, `div`, `mod`, `quot`,
`rem`) are registered in the `Int`/`Number` instances as mapping to
*themselves* — the instance method for `+` at `Int` is literally
`+`. The monomorphizer already leaves a class method whose resolved
implementation equals the operator as an ordinary `InfixApp` (the trick
that keeps IO's `>>=` inline), so at a concrete numeric type `+`/`-`/`*`
stay bare Lua operators and `div`/`mod`/`quot`/`rem` stay on their
strict runtime cores — byte-identical to before the classes existed,
with no dictionary. A *user* numeric type instead names real instance
functions, which the monomorphizer dispatches to as a call. A numeric
literal is `fromInteger`/`fromRational` applied to the raw literal; at
`Int`/`Number` that conversion is the identity and is erased in
codegen, while a user `Num` type materialises the instance's
`fromInteger` call around the literal. Unconstrained numeric variables
are resolved by GHC-style defaulting (`Integer`, then `Number`) during
constraint discharge.

Orphan instances (where neither the class nor the type is defined in
the current module) are rejected — in the MAIN module only. Imported
modules, the stdlib included, may declare instances for types they do
not define (the `JSON` module carries `ToJSON`/`FromJSON` for `Int`,
`[a]`, …): mata-ll compiles the whole program together, so there is no
cross-build incoherence for the rule to guard against in library code.

Deriving is supported for `Show`, `Eq`, `Ord`, `Enum`, `Bounded`,
`Functor`, `Generic`, `ToJSON`, `FromJSON`, and `LuaDict`.

### GADTs

GADT constructors carry their full return type. Pattern matching on a
GADT constructor introduces local type equalities via unification.
The refinement is purely compile-time; runtime representation is
identical to standard ADTs.

### Rank-2 types

`forall s.` quantification is supported, with two motivating patterns:

1. Exported functions receiving a Lua callback, typed
   `(A -> LuaIO s R)` (scope safety for Lua callbacks, same mechanism
   as Haskell's ST monad).
2. `runST :: (forall s. ST s a) -> a` (scope safety for mutable
   state).

Rank-2 function arguments also work in general — a parameter of type
`(forall a. a -> a)` may be instantiated at several types within the
body — though the scope-sealing patterns above are the cases the
language is designed around.

### Type families

Both intrinsic and user-defined type families are supported. The
intrinsic ones (`LuaPure`, `LuaIO`) reduce during type checking:

    LuaPure "name" a  →  a
    LuaIO "name" a    →  IO a

User-defined type families use closed, equation-based matching. A
family may be declared with header parameters and no equations — its
arity (and kind) comes from the header — and the compiler can extend
such a family itself: `deriving (Generic)` adds one `Rep T = <rep>`
equation per derive to the equation-less `Rep` family that
`Data.Generics` declares.

A stuck family application participates in inference rather than
blocking it: instance checking defers a constraint whose head is an
unreduced family application (treated like a bare variable — reduce if
concrete, satisfiable otherwise), and an equality between a stuck
application and another type is a wanted that waits until the
application's argument is known (COMPILER.md, "Equalities that wait").
`to (from x)` type-checks that way: `to`'s argument type `Rep α` and
the `Rep a` that `from x` produced are equal once the context fixes
`α` — the result type, a signature, an annotation — and the same
application once `α := a`. A family is not injective, so nothing is
concluded from `Rep α ~ Rep a` itself: where no context fixes `α` the
program is ambiguous, as in GHC. A `GC (Rep a)` constraint rides a
polymorphic signature until monomorphization fixes `a`.

### Generics

`deriving (Generic)` gives a concrete type a structural representation.
The compiler contributes only synthesis; everything downstream is
ordinary library code (`Data.Generics`):

- **Representation types**: a sum of products built from `U1` (empty
  product), `K1 c` (field leaf), `L1`/`R1` of `a :+: b` (constructor
  choice), `Prod` of `a :*: b` (fields), wrapped in the metadata
  carriers `D1 d f` / `C1 c f` / `S1 s f`. All of kind `Type` — mata-ll
  drops GHC's phantom index, and three distinct wrappers replace GHC's
  single tagged `M1 i c f` so each layer dispatches on its own head
  under head-keyed instance resolution.
- **Derive synthesis** (`derive_generic`): one `Rep T` family equation;
  `from`/`to` conversion functions as TIR; and per-datatype /
  constructor / field MARKER types (`__Meta_D·T`, `__Meta_C·T·Con`,
  `__Meta_S·T·Con·i` — nullary, kind `Type`, never inhabited; a
  diagnostic spells them `(MetaData "T")`, `(MetaCons "Con")`,
  `(MetaSel "Con" i)`) carrying
  baked-string `Datatype`/`Constructor`/`Selector` instances
  (`datatypeName`, `datatypeConCount`, `conName`, `conArity`,
  `conIsRecord`, `selName`). Marker-keyed instances are how per-name
  metadata reflection works under head-keyed dispatch; the reflected
  names are the effective external names (`as` renames applied).
- **Resolution**: mata-ll's constraint core is single-variable
  (`Class var`), so a generic function's `GC (Rep a)` constraint is
  never solved as a compound given — it defers until monomorphization
  specialises the function at a concrete `a`, reduces `Rep a`, and
  resolves the instance chain. Class-variable binding blanks
  non-injective family applications in a method's declared type, so
  `from :: a -> Rep a` binds `a` from the argument, never from inside
  `Rep a`.
- **Producers navigate by proxy**: a generic consumer walks a rep value
  it already has; a generic producer (a decoder) must pick instances
  before any value exists. `Data.Generics` exports `gProxy :: a` (a
  bottom that is never forced — the metadata methods ignore their
  argument) and the `p*` re-typers (`pD1`, `pC1`, `pS1`, `pK1`,
  `pSumL`, `pSumR`, `pProdL`, `pProdR`) that retype a proxy for each
  representation layer without matching on it.

The `JSON` module's `genericToJSON`/`genericFromJSON` are the worked
proof: byte-exact against the derived native codecs — wire format and
error messages — pinned by the generic_json* integration tests. The
derives themselves keep their specialised native generators for speed.

### Linear types (multiplicity)

`Ty::Arrow` carries a `Mult` (`One`, `Many`, a flexible inference `Var`,
or a rigid signature variable `Rigid`) as a third field. `Mult`'s
`PartialEq`/`Hash` are deliberately identity-blind — any `Mult` equals
any other — so a `%1` arrow and a plain arrow are the *same* type for
every existing map key, cache and comparison; only the unifier (which
handles the slot explicitly) and the usage checker ever read it.
Multiplicity variables have their own id namespace and their own slot in
`Subst`, so minting them never perturbs type-variable numbering.
Unification of multiplicity is invariant (`One` ≠ `Many`, as in GHC's
`LinearTypes`); arrows the inference engine invents — the expected arrow
at an application, a lambda's own arrows — get fresh multiplicity
variables, which is how a lambda checked against a `%1` parameter learns
its binder's restriction.

Enforcement is *not* threaded through unification. It is a separate usage
pass (`typechecker/usage.rs`) that runs at the end of `check_function`
over the fully-substituted typed IR, counting 0/1/ω uses per variable
(sequential add, branch-join max) and scaling by context. The discipline
is *exactly-once* (GHC's linear semantics), so the pass keeps the usage
count separate from the per-binder policy and enforces a lower bound too:
a tracked binder absent from its scope's usage at a check point is a
leak, and a binder consumed in only some branches of an alternative group
leaks on the skipped path. Aliases (pattern binders of a match on a `%1`
value, `<-` binders, `let`/`where` bindings) inherit the obligation. The
module comment in `usage.rs` states the enforced fragment and every
boundary precisely.

**Design decision: no scalar exemption (strict GHC parity).** An earlier
phase relaxed scalar aliases to *at-least-once* — usable repeatedly, on
the reasoning that the runtime memoizes the thunk so duplicating a scalar
is operationally harmless. That relaxation was dropped: a scalar derived
from a `%1` value is now tracked exactly-once like every other alias. The
relaxation had stopped tracking a scalar once it flowed into unrestricted
position, which opened an accept-direction hole (a pending consumption
parked in a never-forced scalar thunk could be counted as consumed). The
project's north star is strict GHC parity wherever feasible — an
almost-but-not-quite-Haskell semantics is a worse trap than a plainly
missing feature — and GHC has no `Movable`-style scalar rule in its type
system, so parity plus soundness won over the operationally-sound-but-
non-GHC relaxation. The cost, accepted deliberately, is that the harmless
scalar-duplication idiom (`go + go where go = useOnce t`) now rejects.
Only `()`-typed derived results stay exempt (the run-for-effect idiom).

Everything erases after type checking — the backend ignores the `Mult`
field entirely and the emitted Lua is byte-identical with or without
annotations (regression-tested). Dictionaries are never linear:
dictionary-passing is introduced by the monomorphizer after this pass,
and class-method arrows default to `Many`.

### Error handling

Type errors are accumulated per definition and reported together: a
file with errors in several definitions reports one error for each of
them in a single run. Within a single definition, inference stops at
the first mismatch, so only that one is reported for the definition;
the class constraints a definition leaves unsolved are each reported
(`3 + 4` as an `IO` statement gives three "No instance" errors).
Error kinds include unification mismatches, occurs-check failures,
unbound variables/constructors, arity mismatches, non-exhaustive
patterns, and signature mismatches.


## Monomorphization

### Strategy

The monomorphizer walks the typed IR, collecting concrete type
instantiations. For each unique `(function_name, concrete_type)` pair
it generates a specialized copy with a mangled name (e.g.,
`count·IntTInt`; the `·` is a character no source name can contain). Call sites are rewritten to use the
specialized name.

Typeclass method calls (e.g., `show`, `==`) are resolved to their
concrete instance functions during this pass.

### Polymorphic recursion fallback

When a function calls itself at progressively different types (e.g.,
`showDeep :: Show a => Deep a -> String` calling itself at
`Deep (Box a)`), monomorphization would diverge. The monomorphizer
counts specializations per function. A function keeps up to 17; the
18th distinct instantiation switches that function to
dictionary-passing: typeclass methods are looked up from a Lua table
parameter passed at each call site. Existing specializations for that
function are discarded, and each of their names stays a function of
that copy's type which calls the dictionary-passing form.

The same guard covers INSTANCE METHODS, which generic code trips
legitimately (a rep-combinator instance is specialised once per
constructor or field across every `deriving (Generic)` type in the
program). An instance method past the guard is purged to
dictionary-passing exactly like a top-level function; a dictionary for
a parameterized instance is COMPOSED from the instance's
dictionary-form methods closed over the sub-dictionaries its context
demands, built recursively (`compose_instance_dict`). Details that make this
sound:

- The dictionary phase runs to a FIXPOINT: rewriting one body can
  discover further dictionary-passing functions (a sibling constrained
  call marks its callee; composing a dictionary can trip a fresh cap),
  each needing its own body rewrite and another call-site pass.
  Functions generated during the phase get the same treatment before
  emission.
- A dictionary-passing body is re-monomorphized from its pristine
  polymorphic copy under an `in_dictform` flag that suppresses the
  arbitrary-specialization fallback — otherwise a still-polymorphic
  call inside a SHARED body gets welded to one type's specialization
  (one constructor's baked metadata serving every type).
- Inside a dictionary-passing body, a call to ANY constrained
  polymorphic function at a still-polymorphic type passes dictionaries
  (not just self-recursion): the callee's constraints are bound against
  the call's argument types and each dictionary is either the enclosing
  parameter or a freshly composed one.
- Value arguments of dictionary-passing calls take the ordinary lazy
  call protocol — the callee may never demand one (a decoder's type
  proxy), and evaluating a possibly-⊥ argument eagerly would raise
  where GHC would not.
- A function value is one Lua function with a parameter per arrow of its
  ground type, so a shared body — a dictionary-passing function, the
  generic copy of a constraint-free one, a method read from a
  dictionary — serves only instantiations that agree on the arrows of
  every type variable it can observe. A use that binds such a variable
  to a function type (`fmap (\x y -> …) xs`: `b := c -> d`) takes a copy
  of the body compiled for that arrow shape, one per shape rather than
  per type, and a dictionary holds each method once per arrow shape the
  program reads it at; the reading body knows the shape of its use
  statically, so compiled code is called without an adapter
  (COMPILER.md §4).

This gives zero-overhead dispatch for the common shallow cases and
bounded, correct-at-any-scale overhead past the guard.


## Code generation

The code generator is a module directory, `mllc/src/codegen/`, split
by concern: `mod.rs` (the `CodeGen` state struct, name resolution,
local declaration), `lua.rs` (a small Lua AST and its printer),
`module.rs` (module body layout: data-type registration, constructors,
forward declarations, exports), `function.rs` (top-level functions,
clauses, where-binding groups), `pattern.rs` (pattern-match
compilation), `expr.rs` (the main expression walk), `thunks.rs` and
`strictness.rs` (eager-vs-thunk decisions), `action.rs` (IO/ST bind
chains), `fuse.rs` (list-pipeline fusion), `inline.rs`, `analysis.rs`
(whole-program call-site and inlining analyses), `ffi.rs`, `names.rs`,
`util.rs`, `opt.rs` with `annot.rs`, `thunklift.rs`, `tailloop.rs`,
`ioloop.rs`, `hoist.rs`, `frame.rs` and `upvalues.rs` (the optimization
passes over the finished Lua tree, below), `nesting.rs` (the hosts'
nesting and register budgets, measured in test builds), and
`runtime.rs` plus `runtime.lua` and `runtime_integer.lua` (the runtime
prelude).

Emission is AST-based: the generators build a `lua::Stmt`/`lua::Expr`
tree and the tree is printed once at the end. No generator writes
output text directly, so statement well-formedness and grouping are
carried by structure rather than re-proven at each emission site.

Before printing, an optimization pipeline (`opt.rs`) runs over the
finished statement list: paren normalization (grouping parens are
explicit nodes placed defensively by emission sites; the pass drops
one exactly where the enclosing position proves it redundant, keeping
`return f(x)` a proper tail call while preserving the
paren-as-truncation semantics around possibly multi-returning
callees), dead-branch cleanup (the `otherwise` arm becomes `else`,
complementary two-arm chains collapse to if/else, statements after a
diverging statement are dropped), IIFE flattening (value- and
return-position `case`/`let` closures splice into the enclosing
block, budgeted against Lua's 200-local limit), and a
force-of-known-WHNF safety net (`__force(x)` of a single-assignment
local whose one value is WHNF by construction rewrites to `x`).
`Raw` nodes are opaque to every pass. After the loop passes
(self-tail-call and IO self-loop conversion, loop-invariant closure
hoisting) the upvalue budget runs last (`upvalues.rs`): LuaJIT allows
a function 60 upvalues, so a function literal capturing more than 50
enclosing locals — runtime helpers and pass-through captures of nested
literals included — has enough of them routed through a table of the
declaring scope, each routed variable replaced by its slot at its
declaration and every reference so it stays one shared cell. The
pipeline runs before printing, so the on-demand prelude scan sees the
optimized body and shrinks with it.

Generated output is deterministic: compiling the same source twice
produces byte-identical Lua. The last source of non-determinism
(specialization resolution order in the monomorphizer's
dictionary-passing fallback) was removed, and the property is guarded
by the `codegen_is_deterministic` test.

### Lua runtime preamble

Every generated `.lua` file begins with a preamble defining the
runtime support functions. Its source is `codegen/runtime.lua`,
embedded into the compiler via `include_str!` and emitted *on demand*:
the generator scans the printed program body and prepends only the
prelude definitions it transitively references. The full prelude
includes thunk infrastructure, list primitives, `show`/`eq`/`ord`
instances for primitives, list operations (`map`, `filter`, `take`,
`zipWith`), HashMap operations, ByteString operations, STArray
operations, bitwise operations, and FFI helpers.

### ADT representation

Multi-constructor types use Lua tables with an integer tag at index 1
and fields at subsequent indices:

    data A = A String | B Int Int

    A "hello"  →  {1, "hello"}
    B 17 23    →  {2, 17, 23}

A single-constructor `data` type has no tag; its value is the table of
its fields:

    data Box = Box Int          Box 5      →  {5}
    data Pair = Pair Int Int    Pair 1 2   →  {1, 2}

A newtype is not represented at all — the value *is* the field. A
saturated `Radians x` is `x` (newtype erasure), and the unapplied
constructor is the identity:

    newtype Radians = Radians Number
    →  function(_v) return __force(_v) end

Pure enums (all constructors zero-arity) are plain Lua integers:

    data Color = Red | Green | Blue
    →  Red is 1, Green is 2, Blue is 3

### Record backing store

Records are backed by plain Lua tables with integer keys matching
constructor field order. These tables are created and consumed
exclusively by mata-ll generated code; plain Lua does not interact
with them directly.

Record field accessors are generated as simple index functions:

    local function perName(_r) return _r[1] end

#### Record update

Record update syntax (`foo { x = 3 }`) produces a new table that shares
all fields with the original except the updated ones. This is a
**shallow copy**: iterate the table slots and patch the changed fields.

A shallow copy is correct because:

- Field values are either Lua primitives or references to other mata-ll
  values (tables or thunks). These are all safe to share by reference.
- A deep clone would be wrong: it would force thunks prematurely or
  duplicate shared structure, breaking both laziness and identity
  semantics.
- The tables are exclusively managed by mata-ll, so there is no risk of
  external mutation violating the immutability invariant.

Cost is O(n) where n is the total number of fields in the record,
since all slots are copied regardless of how many are updated. This
is acceptable for typical record sizes.

### Maybe representation

`Nothing` is Lua `nil`. `Just x` is a one-element table `{x}` tagged
with a metatable (`__just_mt`), so `Just Nothing` and `Just []` — whose
payloads are themselves `nil` — stay distinct from `Nothing`. Pattern
matching tests `== nil` / `~= nil`.

### List representation

Lists are cons cells: two-element Lua tables `{head, tail}` where
`nil` is the empty list. Lazy tails use `__mll_lazy_cons(head, thunk)`
which sets a `__lazy` flag; `__mll_tail` forces the thunk on first
access and clears the flag.

The runtime provides `map`, `filter`, `take`, and `zipWith` as Lua
functions that produce lazy cons cells, enabling infinite lists and
fusion-like behavior.

### Tuple representation

Plain Lua tables with integer indices: `{e1, e2, e3}`. No tag; the
type system distinguishes tuples from ADTs.

### Closures and partial application

Functions with multiple parameters compile to multi-argument Lua
functions. When fully applied, the call is a direct multi-argument
call. Partial application generates a closure:

    add :: Int -> Int -> Int
    add a b = a + b
    inc = add 1

    →  local function add(a, b) return a + b end
       local function inc(a) return add(1, a) end

A closure captures its applied arguments the way GHC's partial
application does: an argument that is work — not a literal, a variable,
a constructor or native operator over such (`arg_suspends`) — is bound
once, when the closure is built, as a memoizing suspension, and the
body reads it through `__force` where the callee is strict in it and
passes it raw where it is lazy (`captured_arg_ast`, the one place the
rule lives). `map (add (slow n)) xs` computes `slow n` once:

    (function()
        local _pc0 = __thunk(function() return slow(n) end)
        return function(_pa0) return add(__force(_pc0), _pa0) end
    end)()

The same rule serves a `$` whose result is still a function and a
composition's sides: a side that is free to rebuild (a name, an
operator, a lambda, a partial application over work-free arguments) is
emitted inside the composition's closure, any other is bound once as a
suspension the closure forces per call — so `(.)` stays lazy in both
sides. Nothing is evaluated before the closure is applied: a partial
application of a strict callee to a bottom is a function value until
it is called. Sections take the same path through their desugaring: an
operator section over an operand that is work is its lambda under a
`let` binding the operand (`(< maximum xs)` is `let __op = maximum xs
in \__sec -> __sec < __op`, GHC's own desugaring, in `modules.rs`); a
section over a literal or variable stays the bare lambda every emitter
and analysis reads. A point-free definition over a partial application
(`inc = add (slow 10)`) is padded to its arity and emitted as the
saturated call `add (slow 10) _eta0`, which evaluates the operand per
call (the deviation is documented in HASKDIFF.md).

### Pattern matching

Pattern matching compiles to nested if/elseif chains. Constructor
tags are checked at index 1; fields are extracted from subsequent
indices. Each clause becomes a branch. Guards are interleaved as
additional conditions within branches. A function's equations that
match nothing fall through to `error("Non-exhaustive patterns in
function <name>", 0)` (GHC's text, `ast::function_failure`), which
the match compiler puts behind every clause chain it cannot see to be
complete. A `case` needs no such statement: the type checker has
written the alternative that fails, `_ -> error "Non-exhaustive
patterns in case"`, into every case it could not prove total
(COMPILER.md, "Other checker responsibilities").

### Forward declarations

All top-level functions, constructors and instance methods are slots of
one table, `__mll_fn`, declared before any definition (a Lua function
holds at most 200 locals, the chunk included), which enables mutual
recursion without ordering constraints. References to them are marked
concrete and skip `__force`.

### Exports

Exported functions appear in the module's return table. Each export is
a wrapper that decodes its arguments by their declared types, wraps a
Lua callback argument (`__mll_wrap_callback_in`) and marshals the
result by its declared type (`__mll_arg_marshal` over the type's
descriptor; `__mll_to_lua` for a type without one), so that the
boundary between mata-ll and plain Lua is clean.

### Standalone mode

When the module has a `main :: IO ()` declaration, the compiler
appends an entry-point stub at the end of the generated Lua file:

    local __mll_arg1 = ...
    if __mll_arg1 == nil or (arg ~= nil and __mll_arg1 == arg[1]) then
        __mll_run(__mll_fn[N]())
    end

so the file runs `main` when executed directly but stays inert when
loaded via `require`. The discriminator: a standalone interpreter
(`lua prog.lua x y`) fills both the chunk's varargs and the global
`arg` table from the same command line, so the first vararg equals
`arg[1]` (and is nil when there are no arguments); `require "prog"`
instead passes the module name as the first vararg, which does not
match `arg[1]`. `main` is not an exported function; the stub reaches
it through its function-table slot. The CLI can also execute the result directly via the embedded
`mlua` runtime (`--run` flag).


## Evaluation strategy

### Non-strict evaluation

Function arguments and let/where bindings are wrapped in memoizing
thunks by default. A thunk is a two-element Lua table with a
metatable: `{thunk_fn, forced_flag}`. Forcing a thunk calls the
function, replaces it with the result, and sets the flag:

    local __thunk_mt = {}
    local function __thunk(f)
        return setmetatable({f, false}, __thunk_mt)
    end
    local function __force(x)
        if getmetatable(x) == __thunk_mt then
            if x[2] then return x[1] end
            local val = x[1]()
            x[1] = val
            x[2] = true
            return val
        end
        return x
    end

(The runtime's `__force` has one more case: a thunk built by
`__mll_tk1` … `__mll_tk4` carries up to four captured values beside a
shared function, so suspending an expression over them allocates no
closure.)

### Cheapness analysis

The code generator decides whether to thunk or eagerly evaluate each
expression. Cheap expressions skip thunk allocation:

- Literals, variable references, constructor applications
- Arithmetic on cheap operands
- Tuple construction of cheap elements
- Applications of known top-level functions to cheap arguments

Expensive expressions (calls to unknown functions, calls to parameters,
complex nested expressions) are wrapped in `__thunk`.

### Demand analysis

A separate pass (`demand.rs`) determines which function parameters are
forced on every code path through the body. A parameter is strict if
it is forced in *all* clauses and all branches within each clause.

Pattern matching forces its scrutinee. Case scrutinees and if
conditions are always strict. The analysis intersects strictness
across clauses: a parameter is strict overall only if strict in every
clause.

Strict parameters can be passed eagerly at call sites (avoiding thunk
allocation) and forced at function entry rather than at each use site.

Strictness propagates across calls: a call of a function with a known
row demands the arguments in its strict positions. A row describes what
the callee forces when it *runs*, so it applies only to a call that
saturates it — one supplying at least as many arguments as the row has
positions. A partial application builds a closure and forces nothing:
`f x = seq (g x) 1` is lazy in `x` for a two-parameter `g`, exactly as
in GHC, where `f undefined` is 1. The same gate governs the structured
rows and the captured-demand sets of where-local functions.

A multi-clause function's first clause pins a second kind of entry
force: it is tried on every call, so a column its pattern scrutinizes
is forced on every path — but only up to its first column that can
fail. Clauses match their columns left to right and are abandoned at
the first failing column, so a column to the right of one that can
fail (a cons, a literal, a `Just`) is reached only when that column
matched: `f (x : _) (y : _) = x + y; f _ _ = 0` forces its first
argument on every call and its second only after the first matched —
`f [] undefined` is 0. Such a column is forced inside the clause
condition, in column order, exactly as a column only a later clause
scrutinizes is. A column to the left that cannot fail — a variable, a
tuple, a single-constructor record, a newtype — is either matched or
diverged on, never failed, so the entry force behind it stands.

Inside a clause condition every pattern that forces its scrutinee forces
it at its own left-to-right position, whether or not it tests or binds
anything. A tag, literal, `Just` or cons test reads the forced scrutinee;
a tuple, a single-constructor record or a LuaDict record that tests
nothing beneath it contributes the forced scrutinee itself as an
always-true conjunct (its value is the table the pattern destructures),
so the `and` chain alone reproduces GHC's match order: `g (Just (_, _))`
diverges on `Just ⊥`, `(_, (_, _))` on `(1, ⊥)`, and a tuple column left
of a failing column is forced before that column is tried, while a
column failing to the left still short-circuits every force to its
right. A trailing force of a pattern that binds a variable is left to
the binding statement that runs next. Newtype patterns are erased before
codegen and `let`/`where` pattern bindings are lazy, so neither forces.

### Concrete variable tracking

The code generator maintains a set of names known to hold non-thunk
values (`concrete_vars`). References to concrete variables skip the
`__force()` call entirely. The set is seeded with all runtime
primitives and forward-declared function names, and grows as
assignments to known-concrete values are encountered.

A claim is a property of one binding, never of a name: every binder —
a `local`, a spill slot, a Lua function parameter, a loop temporary —
is introduced through one helper (`bind_local_name`), which registers
the name as a local and withdraws any claim a same-named enclosing
binder made; the binding site then states its own claim exactly where
its source proves a value (a convention row, a strict `let`/`where`
value, a bound action that yields WHNF, a fused loop's accumulator). An
inner binder named like a concrete outer one — a clause pattern
variable under a strict parameter, a record matched with its own field
names, a comprehension generator named like a top-level function — is
therefore read forced, and a concrete inner binder over a lazy outer
name is read bare, exactly as a fresh name would be. Scope snapshots
restore the set at every scope exit, so a claim never outlives its
binding either.

A strict position passes a bare variable raw — thunk-or-value, no
`__force` at the site — on the contract that the callee forces the
position on every path (the entry force behind a strict parameter's
claim, a runtime body held to its strictness mask). That shortcut is
for a callee that forces, and only for that: an operand the emitted
code reads itself — the inline ST read indexes the array and adds to
the index — is delivered in WHNF by the emitter (`site_forced_arg_ast`:
raw where the emission already proves it, under one `__force`
otherwise). A non-concrete local in such a position is forced in place
once (`arr = __force(arr)`) and claimed concrete for the rest of its
bind chain; the claim is withdrawn when the chain closes.

### Call-site analysis

A whole-program pass before code generation examines every call site
to determine:

- Which parameters are always passed cheap (non-thunk) arguments
- Which parameters are ever called as functions (enabling a different
  optimization path)

When all callers pass concrete values for a given parameter, the
function entry can skip forcing that parameter entirely.

### Inlining

Small, pure, non-recursive functions with a single clause and no
guards are identified as inline candidates. At call sites, their
bodies are substituted with parameters replaced. This eliminates
function-call overhead for trivial helpers. One gate (`inline_plan`)
decides whether a call inlines, for the emitter and for the WHNF
mirror alike: an inlined call yields WHNF exactly when the substituted
body does, so an inlined index function's arithmetic is read without a
force.

### Bind chain flattening

Monadic bind chains (desugared from do-notation into nested
`>>=`/lambda sequences) are flattened into sequential local
assignments:

    do { x <- action1; y <- action2 x; return y }

Instead of generating nested function calls, the code generator
unrolls these into:

    local x = action1()
    local y = action2(x)
    return y

This avoids the overhead of intermediate closures and IIFEs for
sequential IO/ST operations.

### Operator translation

Haskell operators map to Lua:

    <>    →  ..        (at String)
    &&    →  and
    ||    →  or
    /=    →  ~=        (at the scalar types)
    div   →  __mll_div (floor division, raising on a zero divisor)
    mod   →  __mll_mod


## FFI

### Type families

FFI bindings use type families that the compiler consumes during code
generation and then erases:

- `LuaPure "name" a` — pure call, reduces to `a`. Compiles to a
  direct Lua function call.
- `LuaIO "name" a` — effectful call, reduces to `IO a`. Compiles to
  a thunk-wrapped Lua call forced in monadic context.
- `LuaIterator "name" a` — wraps a Lua iterator factory into a lazy
  mata-ll list via `__mll_iter`.
- `LuaTry "name" (Either String a)` — wraps a Lua function that returns
  `(val, err)` into `IO (Either String a)` via `__mll_try` (a nil value
  counts as a failure). Like the pcall forms below, the result *must* be
  written as `Either String a`; the parser rejects other shapes.
- `LuaCatch "name" (Either String a)` — pure call run under `pcall`,
  reduces to `Either String a`. A raised Lua `error(...)` is captured
  as `Left msg` (via `tostring`), a normal return as `Right a`, with
  the success payload FFI-decoded via `__mll_pcall`. The result *must*
  be written as `Either String a`; the parser rejects other shapes.
- `LuaIOCatch "name" (Either String a)` — the effectful counterpart of
  `LuaCatch`, reducing to `IO (Either String a)`. Same `pcall` capture,
  deferred as an IO action. Use this instead of `LuaTry` when the Lua
  function signals failure by *raising* rather than by the `(nil, err)`
  convention.

Every form receives what the host hands back by one rule (SPEC "FFI
results: one rule for every call form"): the declared result of one call
— under its `IO`, inside its `Either String _`, one element of an
iterator's list — is a top-level tuple taken from the call's return
values by arity, or one value, decoded by its type. The typechecker
records the count with the import (`HostFn`), codegen decides the rest
in `ffi_result`, and the runtime helpers end in `__mll_ffi_ret`.

`Maybe` arguments in FFI signatures translate to optional Lua
parameters: `Nothing` omits the argument, relying on Lua's `nil`
default.

`nil` has one meaning at the boundary, decided by the declared type
(SPEC "`nil` at the FFI boundary: one convention"). Inside mata-ll the
empty list, `Nothing` and `()` are all represented by `nil`; on the host
side only `Nothing`, `()` and `AnyNull` are, and an empty list is the
empty array `{}` in every position — a `HashMap` value included, whose
key therefore stays present. No part of the marshaller decides on
`x == nil`: each nested value goes to the descriptor of its position's
type (`ffi_nil_form` in codegen/ffi.rs states which types have a `nil`
host form, and the list decoder reads holes for exactly those element
types).

### LuaIO s (scoped monad)

The parser disambiguates `LuaIO "name" a` (FFI type family, string
literal first argument) from `LuaIO s a` (scoped monad, type variable
first argument). These are distinct AST nodes internally.

A Lua callback is an argument of an exported function, typed
`(A -> LuaIO s R)`. The `forall s.` on the enclosing function
seals the scope, preventing the callback from escaping. This is the
same mechanism as Haskell's ST monad.

### Export boundary

Exported functions marshal return values by their declared type
(forcing thunks, converting cons lists to Lua arrays) and wrap incoming
Lua callbacks with `__mll_wrap_callback_in` (marshalling the arguments
before forwarding, decoding the result). This ensures the FFI boundary
is clean in both directions.


## Module system

Each `.mll` file is a module. Import syntax:

    import Data.Tree                    -- import all
    import Data.Tree (depth, Tree(..))  -- selective
    import qualified Data.Tree as T     -- qualified

`Data.Tree` maps to `Data/Tree.mll` on disk. The module loader
searches the source directory first, then added library paths. Loaded
modules are cached.

The prelude is auto-imported by the compiler (prepended to the AST
before desugaring). Additional standard library modules live in `lib/`:

    ByteString, Control.Monad, Data.Foldable, Data.Generics,
    Data.IORef, Data.List, Data.Map, Data.Maybe, Data.Set,
    Data.Traversable, JSON, LBit, LIO, LIOLinear, LMath, LOS, LString,
    Regex


## ST monad and STArray

`ST s a` is the pure mutable-state monad with the same runtime as IO.
The distinction is purely at the type level: `runST :: (forall s. ST s a) -> a`
uses rank-2 quantification to prevent mutable state from escaping.

`STArray s` is a mutable integer array backed by a Lua table. All
operations (`newSTArray`, `readSTArray`, `writeSTArray`,
`modifySTArray`, `stArrayLength`, `newSTArrayFromList`,
`stArrayToList`) carry the scope tag `s` and run in `ST s`. Indices
are 0-based externally, converted to 1-based internally for Lua.

At runtime, `runST` is `__mll_run_st` (run the action and force its
result to WHNF), and the
array operations are plain Lua table manipulations. The scope safety
is enforced entirely by the type checker.

Bounds are checked by the table, not by the access. Every array table
carries one shared metatable whose `__index` and `__newindex` raise
GHC's index error (`Ix{Int}.index: Index (i) out of range ((0,n-1))`).
Lua consults those metamethods only for a key the table does not hold,
and an array's key set is fixed at construction: the constructors fill
the slots `1..n` before attaching the metatable, an element is an `Int`
(a number or its suspension, never `nil`), and a store to an absent key
raises instead of storing. So "key absent" is exactly "index out of
range" — negative indices included — while an access in range runs the
same instructions as on a bare table: the interpreters look at the
metatable only after a raw miss, and a LuaJIT trace of a load that found
a number is the bare typed load. That matters because the hot read is
spelled inline at its bind site (`local x = arr[i + 1]`), where a
per-site test (the loaded value against `nil`, or its type against
`"number"`) measured 3 to 14 percent on the tracker canary. It also
means no access form can skip the check: the inline read, the runtime
helpers and the first-class action closures all index the same table.

Every array also records the size it was made with under the string key
`n`. The error message takes its bounds from it (`(0, n - 1)`, also for
a negative size, which makes an empty array that keeps its bounds), and
the runtime helpers use it to tell an array from the suspension of one:
a thunk table has integer keys only and no `__index`, so `arr.n == nil`
holds for exactly the thunk, and the helpers force their array operand
through that test rather than through `__force` — whose `getmetatable`
PUC Lua answers by searching the metatable for `__metatable`, a cost
arrays did not have while they had no metatable.


## HashMap

HashMap is a compiler built-in backed by plain Lua tables (using Lua's
native hash-table implementation). It is not a user-defined ADT.
Operations (`hashmap_insert`, `hashmap_delete`, `hashmap_lookup`,
`hashmap_keys`, `hashmap_values`, `hashmap_member`, `hashmap_fromList`)
are provided in the runtime preamble. A map is persistent without
copying: a version family shares one mutable store, the newest version
owns it, and an older version is a chain of diffs that reading it
replays onto the store (COMPILER.md, the HashMap paragraph under
Monomorphization).


## ByteString

ByteString is backed by Lua strings with explicit byte semantics. All
operations are implemented as a Lua table of functions (`__mll_bs`)
indexed by operation number. Indices are 0-based externally, converted
to 1-based for Lua's string library internally. Operations include
construction, deconstruction, querying, transforms (map, foldl, xor,
zipWith), and binary encoding (little-endian 8/16/32-bit reads and
writes).
