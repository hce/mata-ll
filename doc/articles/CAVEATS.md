# Caveats

## Out-of-bounds errors surface as cryptic Lua messages

Lua does not perform bounds checking on string access — `string.byte(s, i)`
returns `nil` when `i` is out of range rather than raising an error. This means
that an out-of-bounds read in mata-ll (e.g. calling `getU16LE` at the last byte
of a ByteString, or `strByte` past the end of a String) will not produce a
clear "index out of bounds" message. Instead, the `nil` propagates until it
hits an arithmetic operation, resulting in errors like:

    attempt to perform arithmetic on local 'hi' (a nil value)

Adding bounds checks to the ByteString and String primitives would fix the
messages but degrade performance for all callers, so this is left as-is. When
you see `attempt to perform arithmetic on … (a nil value)` in compiled output,
suspect an out-of-bounds access in the source.

`STArray` is the exception: its accesses ARE bounds-checked, as GHC's are. An
array of size `n` has the indices `0 .. n-1`, and `readSTArray`,
`writeSTArray` or `modifySTArray` at any other index raises GHC's own error,
which `catch` and `try` receive like any `error` message:

    Ix{Int}.index: Index (5) out of range ((0,2))

The check lives in the array table's metatable, which Lua consults only for a
key the table does not hold, so an access in range runs as it did on an
unchecked table and there is no unchecked variant. An array cannot be grown
by writing past its end — that used to store into the underlying Lua table
and leave a hole; allocate the size you need with `newSTArray`, or build the
new array with `newSTArrayFromList`.

## Tail calls run in constant stack; non-tail recursion does not

Recursive calls in *tail position* compile to Lua's native proper tail calls,
so self-recursive loops (direct or through `if`/`case`/`let`) and mutual
recursion run in constant stack no matter how deep. A call is in tail position
when its result is returned directly.

A recursive call whose result is used further is *not* a tail call and still
grows the stack:

    length []     = 0
    length (_:xs) = 1 + length xs      -- `1 + …` consumes the call: not a tail call

Such non-tail recursion (and a deeply nested recursive data traversal) will hit
Lua's stack limit on deep input:

    stack overflow

Refactor to an accumulator in tail position, or use an iterative list
operation. Suspending the accumulator with a lazy `$`
(`loop (n-1) $ acc+n`) keeps the call in tail position but builds a thunk
chain that overflows when finally forced — pass the accumulator directly
(`loop (n-1) (acc+n)`) so demand analysis can keep it strict.

## Lua's structural limits bound the size of one generated function

The emitted module is one Lua chunk, and Lua hosts cap what one function
may contain: Lua 5.x allows 200 local variables per function — its
parameters included — and LuaJIT caps the distance a control-structure
jump may span (a function whose `if … elseif … end` chain compiles to
more than 65 535 bytecode instructions fails to load with `control
structure too long`). The compiler stays under the first everywhere: it
packs top-level names into a table instead of module-level locals, so a
program may define any number of functions and constructors; it counts a
function's parameters with its locals and spills the bindings past 180
into a per-function table (`_v`); a function, lambda, constructor or
partial application of more than 180 parameters takes them as varargs and
reads each from a table by position (`function(...) local _va1 = {...}`;
a constructor of that many fields is `function(...) return {tag, ...}
end`); and a call of more than 57 arguments — about what a frame at the
local limit has registers for — passes them through `table.unpack` of a
table, with the argument count stated so nil arguments keep their
positions. A record of 300 fields — constructed, projected, updated,
compared and shown, matched by a clause or a `case` arm binding every
field, partially applied, and a 300-parameter function and lambda — loads
and runs on both hosts (the test corpus pins 210 and 300). The second
limit is met only by a single generated function with a very long clause
chain, and the largest such functions are the derived instance methods
of a type with many constructors:

- A derived `Ord`/`Eq` is linear in the constructor count: `compare` of a
  type with fields (and `<`, which is generated for a type of up to three
  constructors) is one clause per constructor plus one
  constructor-index comparison, and every derived method of an
  enumeration is a single index comparison (constant size). They never
  hit the limit. (Earlier releases emitted the derived `compare` — and an
  enumeration's four relational operators — as one clause per
  constructor PAIR; LuaJIT refused the `compare` of a 66-constructor
  type.)
- A derived `Show`, and a derived `Enum`'s `fromEnum`, `toEnum`, `succ`
  and `pred`, are one clause per constructor. Measured on this build: an
  enumeration of 4000 constructors deriving `Eq`, `Ord`, `Show`, `Enum`
  and `Bounded` loads and runs on LuaJIT (and Lua 5.5); at 8000 the
  derived `show` is the first function LuaJIT refuses. A sum type whose
  constructors each carry one `Int` field and derive `Eq`, `Ord` and
  `Show` loads at 1400 constructors on LuaJIT and is refused at 1450 (the
  structural `==`'s clause chain is the first to exceed the span; each
  field adds to a clause's length, so the figure falls with more fields).
  Lua 5.5 has no comparable span limit and loads every size tried.

A type with more constructors than that needs a hand-written instance
(or a representation where the index does the work: `fromEnum`). The
limit is the host's per-function bytecode span; splitting one function
across several is not something the compiler does for a derived method.

### Expression nesting is bounded by the compiler; binder nesting is not

Both hosts also refuse a chunk whose syntax nests past their parser's
recursion budget — 200 levels, PUC Lua's `C stack overflow` and LuaJIT's
`chunk has too many syntax levels` — and a function whose expressions
need more register slots than a frame holds (250 on LuaJIT, `function or
expression too complex`). The compiler keeps every emitted function under
both (`mllc/src/split.rs`): a sub-expression that would cost the host
more than 96 levels, or more register slots than the function's own
locals leave free (never fewer than 48), is cut into a `let` binding, whatever
construct it is — a `++`, `&&`, `||`, `<>` or arithmetic chain, a `.` or
`$` chain, an `if … else if …` ladder, a `case` nested in a fall-through
branch, a `>>` chain, nested calls — and the cut keeps the laziness and
the short-circuit order of the original (the binding is a thunk unless
evaluating it early is unobservable). Chains of a thousand operands of
each shape load and run on both hosts. The per-construct costs behind
the budget were measured on Lua 5.5 and LuaJIT and are tabulated in
`mllc/src/codegen/nesting.rs`; the emitted module nests at most ~150
levels, which leaves a host that `require`s it from inside its own call
stack about 45 nested frames on PUC Lua (where each frame costs one of
the 200) — a module loaded from a handler a few frames deep is fine.

What the compiler cannot flatten is a chain of nested BINDERS, because
each binder's scope is a Lua function literal around everything after
it, and a function literal is parsed inside the expression that holds it:

- A `do` block in a monad other than `IO`/`ST` — `Maybe`, `Either`, a
  user monad — desugars to one lambda per `<-` statement, each nested in
  the previous one's body (`m >>= \x -> (m' >>= \y -> …)`), three
  parser levels per statement. Measured on this build: 63 statements
  load on both hosts; 64 is refused by Lua 5.5 (LuaJIT at 65).
  `IO` and `ST` do-blocks are emitted as a flat statement sequence and
  have no such limit (the corpus runs one of 200 statements). Split a
  long non-IO do-block into helper functions.
- A list comprehension desugars the same way, one `concatMap` lambda
  per generator, each nested in the previous one's body. Measured on
  this build: 64 generators in one comprehension load on both hosts; 65
  are refused by both.
- A `case` whose fall-through branch is another `case` on a variable the
  first one bound (`case xs of (y:ys) -> case ys of (z:zs) -> …`) nests
  one `if` per level; 192 levels load, 193 are refused by Lua 5.5. (A
  `case` chain whose inner scrutinees do not use the outer pattern
  variables is cut like any ladder.)

A parameter list of any length is not one of these: past 180 parameters
the function takes varargs (see above). The one shape the compiler
refuses rather than rewrites is a parameter of such a function that a
host-level fragment the compiler cannot rewrite mentions — an exported
(FFI) function of more than 180 parameters one of which is a callback;
the error names the function and the parameter.

## Non-exhaustive patterns are rejected at compile time (mostly)

When a case expression or the equations of a function don't cover all
constructors, the compiler rejects the match with a hard error naming
what is missing:

    Type error: Non-exhaustive patterns in 'name': missing patterns for Blue

Every function definition is under the check, whatever binds it: a
top-level function, an instance method, a class default method, and a
LOCAL function of a `where` group, a `let` or a do-block `let`, at any
depth of nesting, with a type signature or without one. A local
function's error stands at its first equation and names the binding and
the definition it belongs to:

    Type error: Non-exhaustive patterns in 'go': missing patterns for []
      at 4:5, in the where-binding 'go' (definition of 'total')

(Up to version 0.1.8 a local function's equations were not checked and
failed at run time for a value they left out. Complete such a function
with the equation the error names — `go [] = error "…"` where the value
cannot arrive —, as one would to silence GHC's warning.)

The check is GHC's `-Wincomplete-patterns`, made an error: every argument
column of a function's equations participates, tuples are checked
component-wise, constructor arguments are checked recursively, and
`True`/`False` count as the two constructors of `Bool` (GHC merely warns
in all of these positions; mata-ll rejects). It judges the match the
program wrote: equations and alternatives with pattern guards, `let`
guards or a `where` block under their guards are rows of the match like
any other.

The list of missing patterns is the one GHC prints for the match, in GHC's
order and spelling: a type's constructors in the order of its declaration,
at most four patterns and then `...`; a list as `[_, _]` when its end is
known and as `(_:_)` when it is not; a constructor declared infix between
its fields (`_ :+: _`, and `_ Pair _` for ``Int `Pair` Int``); the
patterns of several arguments one after the other, each in the form of an
argument (`(Just _) (Right _)`, `(True, (Just _))`); and `p where p is not
one of {0}` for a value that is none of the literals the match lists. GHC
puts the patterns below each other; here they follow each other,
separated by `, `. The same source gives the same list on every run.
(HASKDIFF.md, "Incomplete matches", has what differs from GHC's list.)

A case without alternatives (`case v of {}`) is the same check with
nothing matched: it compiles exactly when the scrutinee's type has no
constructor that could build a value of it (`data Void`, a GADT index no
constructor returns), and at any other type it is rejected, naming the
constructors — or `_` for a type that is not a data type (a number, a
string, a function, a type variable).

Gaps the checker deliberately does NOT reject — they compile to a match
that fails at run time for the values it leaves out:

  - guards that may all fail. An equation or alternative counts as
    covering whatever its PATTERNS match, whether it has boolean guards,
    pattern guards, `let` guards or none: a guard chain with no
    always-true fallback (`f n | n < 0 = …` with no `otherwise`) is your
    stated intent. So `f (Just x) | x > 0 = x` is rejected for `Nothing`
    and for nothing else, where GHC's warning also lists `Just _`;
  - matches decided by numeric or string literals (`f 0 = …;
    f 1 = …`) — an infinite domain can never be proven covered, and a hard
    error would reject legal Haskell. The compiler warns instead ("literal
    patterns in 'f' have no catch-all: nothing matches p where p is not
    one of {0, 1}"). A match that is rejected for a constructor lists the
    values its literals leave out along with it, as GHC does (`f (Just 1)
    = …`: "missing patterns for Nothing, Just p where p is not one of
    {1}");
  - coverage that depends on GADT index refinement in nested patterns or
    across linked columns (`vzip VNil VNil = …`) — matched constructors of
    an index-refined type are trusted; only missing constructors
    (filtered by the index of the value they would build) are still
    reported;
  - a lambda over a pattern (`\(Just x) -> x`) and a pattern binding
    (`let Just k = m`): the match fails at run time, when it is made (for
    the binding: when one of its variables is first used). These are
    GHC's `-Wincomplete-uni-patterns`.

What the failure is depends on the construct, as in GHC.

A `case` raises `Non-exhaustive patterns in case` — GHC's text without the
source span GHC puts in front — for a value none of its alternatives
takes: an alternative's pattern did not match, or its guards all failed
and no later alternative matched. It is an error like one raised by
`error`: `try` and `catch` hand a handler exactly that text, and it is
raised when the case's VALUE is demanded, not where the case stands (`let
v = case x of 1 -> 10` costs nothing until `v` is used). The compiler
writes this failure into every case it cannot prove complete, wherever the
case ends up in the generated code. For a case over number or string
literals without a catch-all it also warns ("literal patterns … have no
catch-all"), because that is the one gap a catch-all alternative always
closes; a case whose guards may all fail gets no warning.

A function without a matching equation — no pattern matches, or the
guards of the equations that match all fail — raises GHC's text for it,

    Non-exhaustive patterns in function <name>

with the function's name as the program wrote it (a local function's, an
instance's method, an operator bare: `in function +++`), whatever kind of
definition it is; a guarded value binding none of whose guards holds
raises the same text, and a pattern binding with guards `Non-exhaustive
guards in pattern binding`. The message does not include the `.mll`
source location GHC puts in front. A lambda whose pattern does not match
its argument raises `Non-exhaustive patterns in lambda`.

One thing a program can observe differs from GHC without optimization: a
function that is strict in an argument on every path that returns
evaluates that argument when it is called, also on a call whose match then
fails. `go acc n = case n of 0 -> acc; 1 -> go (acc + 1) 0`, called as `go
undefined 5`, raises `undefined`'s error where unoptimized GHC raises the
match failure. Both are errors of the same call; which one is reported is
the freedom GHC's own strictness analysis takes when it optimizes.

## Int overflow wraps silently

`Int` values are Lua integers (64-bit signed on Lua 5.3+, floats on Lua 5.2
and earlier — 5.3 is where Lua gained the integer subtype). Overflow wraps
silently — there is no checked arithmetic
at runtime. If you need to detect overflow, check the bounds manually.
The integer subtype is `Int`'s alone: a `Number` is a double on every
host (an integer-syntax literal at `Number` is the double it denotes,
and every host→Number boundary — an FFI result, a JSON number, a map key
read back — converts), so `Number` arithmetic never wraps.
On LuaJIT, integers are represented as doubles, so precision is lost beyond
2^53. `minBound :: Int` itself is a double (-2^63 is a power of two), and
the compiler spells it so every host reads it exactly — a constant-folded
`-9223372036854775807 - 1`, the literal `-9223372036854775808` (or
`9223372036854775808`, which GHC's `fromInteger` wraps to `minBound`; the
compiler wraps an out-of-range literal at `Int` the same way, modulo 2^64,
so `18446744073709551617 :: Int` is `1` on every host) and the literal
pattern `-9223372036854775808` compare correctly on LuaJIT; `minBound +
1`, `maxBound` and a runtime `fromInteger`/`fromIntegral` of an `Integer`
past 2^53 (which rounds there instead of wrapping) are where the 2^53
limit shows (`floor`/`ceiling`/`truncate`/`round` of a `Number` at or
beyond 2^63 do wrap, to GHC's exact `Int` — the wrapped value is a
multiple of 2^11, which a double holds). An `Int` range is
GHC.Enum's `Int` instance on every host (`eftInt` stops on equality
before it increments, `efdtInt` against `y - delta`, `[x ..]` ends at
`maxBound`), so a range that reaches a bound terminates on LuaJIT too —
but with the bounds themselves rounded: `[maxBound - 2 .. maxBound]` is
the one element `2^63` there (GHC: three), and a stepped range whose two
leading elements round to the same double is a zero-step range, infinite
when it does not exceed its limit, as GHC's rule says of a zero step.

A doubles-only host also has two spellings of the `Int` zero: `negate 0`,
`0 * (-5)`, ``0 `div` (-5)``, `ceiling (-0.5)` and `truncate (-0.5)`
compute IEEE's -0.0 there (Lua 5.3+ computes the integer 0). It is the
`Int` 0 — `==`, `compare`, arithmetic and table indexing cannot tell the
two apart, and neither can a program: `show` prints `0` (GHC's `Int` has
one zero), `fromIntegral`/`toEnum` at `Number` give `0.0` (so `1 /
fromIntegral x` is `Infinity`), `read . show` is the identity, the JSON
library encodes `0`, a `Data.Map`/`HashMap` key reads back as `0`. The one
place the spelling survives is the FFI boundary: an `Int` argument or
result handed to the host is the Lua number as it is, so a host-side
`tostring` or `..` of such a value prints `-0` on LuaJIT (the host's
`string.format("%d", x)` prints `0`, and a host table indexes it as 0).

A second consequence of LuaJIT's doubles-only representation: the
LAST-RESORT type-erased `show` — the runtime dispatch used only when the
compiler cannot resolve a type at all (a genuinely polymorphic position
that neither specialization nor dictionary passing reached) — cannot tell
`1 :: Int` from `1.0 :: Double` there, because the two are the same Lua
value and LuaJIT has no `math.type`. It prints the whole double
integer-style: `1`, not `1.0`. Every type-directed path — `show` at a
known type, derived instances, containers with known element types, i.e.
everything realistic code reaches — is exact on every interpreter, and on
Lua 5.3+ even the erased path splits correctly on the native integer
subtype. This is the host's number representation, not recoverable by
dispatch; carrying a type tag would mean boxing scalars on LuaJIT, the
representation change the Integer design already rejected.

`div` and `mod` follow Haskell's floor semantics and raise a "divide by
zero" error on a zero divisor, on every host (the text is ``divide by zero:
`div` has no result when the divisor is 0``, naming the operation). On
Lua 5.3+ they
use native integer floor division (`//`) and are exact over the full 64-bit
range. On LuaJIT / Lua 5.1–5.2 there is no integer type at all — every
number, including the literal you wrote, is already a double — so `div`
results beyond 2^53 are approximate there. That is the host's number
representation, not something the division operator can recover; if you
need exact 62-bit quotients, run on a Lua 5.3+ host (the embedded runner
is Lua 5.4).

`quot`/`rem` (Integral) truncate toward zero, so their remainder takes the
dividend's sign, while `div`/`mod` floor and their remainder takes the
divisor's sign — matching GHC exactly (e.g. `(-17) \`quot\` 5 == -3` but
`(-17) \`div\` 5 == -4`). They share the same zero-divisor error and the same
host precision limits as `div`/`mod`.

## `fromRational` takes a `Number`, and `Real` has no `toRational`

mata-ll has no `Rational` type. A decimal literal is a `Number` (an IEEE-754
double) at the source level, so the `Fractional` method `fromRational` takes a
`Number` argument rather than GHC's `Rational` — this is the numeric tower's
one signature deviation, made because introducing an exact `Rational` (with its
own `Int`-pair arithmetic and `Show`/`Eq`) would be disproportionate to its
value in a Lua-hosted language whose fractional type is already a double. For
the same reason the `Real` class carries no `toRational` method; it exists only
as the `(Num a, Ord a) =>` superclass marker that `Integral` sits above.
`Integral`'s `toInteger` and `Num`'s `fromInteger` are both present with
their GHC signatures, and so is `fromIntegral :: (Integral a, Num b) => a
-> b` (GHC's `fromInteger . toInteger`): `Integer` is a real
arbitrary-precision type — the default for unannotated integer literals —
and `Int`↔`Integer` conversions go through exactly this pair (see
HASKDIFF.md, "Integers").

## `Floating` and `RealFrac` are functions, not classes

The higher rungs of the numeric tower are not yet typeclasses. `pi`, `exp`,
`log`, `sqrt`, `sin`, `cos`, … exist as `Number`-typed functions (in `LMath`;
`sqrt` also in the Prelude). Rounding is in the Prelude with GHC's names and
semantics — `floor`, `ceiling`, `truncate` (toward zero) and `round` (half
to even) — but typed `Number -> Int` rather than GHC's `(RealFrac a,
Integral b) => a -> b` (`LMath.floor`/`LMath.ceil` remain, and `floor` is
the same primitive in both). The result is always an `Int`, as GHC's
`fromInteger . floor` at `Int`: for a finite `Number` the exact integer
reduced modulo 2^64 into `Int`'s range (`floor 1e19` is
-8446744073709551616, `floor 1e300` is 0, `floor 9223372036854775808.0`
is `minBound`), and 0 for NaN and the infinities — on every host, since a
wrapped value is a multiple of 2^11 and so exact as a double (only
arithmetic on it past 2^53 meets LuaJIT's limit). So you can compute with
these at `Number`, but you cannot yet write code generic over `Floating
a`/`RealFrac a`, nor give those classes a user instance. Generalising them
is deferred.

## Some literal type errors defer to the enclosing binding

Because integer literals are `Num a => a`, a mismatch
like `let x = 5 in putStrLn x` is reported as a deferred `No instance for
(Num String)` at the enclosing binding rather than a use-site "cannot unify
Integer with String" — the program is still rejected, but the message is the
instance error GHC also gives. (Numeric *literal patterns* are
`Num`-polymorphic like GHC's `(== fromInteger n)`, want `Eq` of the
scrutinee's type as GHC does, and compile to that comparison at the
pattern's type: a native `==` at `Int` and `Number`, the bignum compare
at `Integer`, the type's own `==` against a once-converted `fromInteger
n` at a user `Num` type, the dictionaries' methods in a
dictionary-passing body. Only a local binding left polymorphic — one
closure for every type it is used at — compares type-directed at
runtime, and can then only tell the host representations apart: `Int`,
`Number` and `Integer`, not a user type.)

## Numeric defaulting only applies to standard classes

An unconstrained numeric literal defaults `Integer` then `Number` — mata-ll
is defined as GHC with an implicit `default (Integer, Number)`, matching
standard GHC's `default (Integer, Double)` (`Number` = GHC's `Double`).
As in GHC, defaulting applies only when every
class constraining the variable is *standard* (a numeric class, `Eq`, `Ord`,
`Show`, `Read`, `Enum`, `Bounded`) and at least one is numeric. A literal
also constrained by a user class — e.g. `myClassMethod 5` where `5 ::
(MyClass a, Num a) => a` — is ambiguous and must be annotated
(`myClassMethod (5 :: Int)`), exactly as GHC requires. So is a variable
constrained by standard classes alone with no numeric one among them:
`print (succ 1)` prints `2` (the literal's `Num` lets `Integer` be chosen),
but `print maxBound` and `print (fromEnum (toEnum 65))` are ambiguous and
need an annotation (`maxBound :: Int`), as under GHC.

## Existential record fields have no selector and no record update

Unpacking an existential constructor skolemizes the hidden type variable
(it is rigid inside the match and cannot leave it — see SPEC.md), which
rules out two record conveniences on fields whose type mentions the hidden
variable:

    data Foo = forall a. Foo { getIt :: a, label :: String }

`getIt` exists as a field (construction and pattern matching work, and
`label` keeps its ordinary selector), but there is no `getIt` selector
function — `getIt :: Foo -> a` would hand the hidden type to any caller,
outside every match — and `f { getIt = … }` is rejected because the type
the new value would have to match was erased when the record was packed.
Pattern-match the constructor positionally, and rebuild with the
constructor instead of updating. GHC restricts both the same way.

One adjacent limit to know about: a polymorphic where-helper without a
class constraint (`where ident v = v`) may be applied to values unpacked
from two *different* existential boxes, as in GHC. A where- or
let-helper WITH a class constraint may not be used at a hidden type at
all: `where describe v = show v`, applied to a box's value, is rejected
("used at a type that is hidden inside a pattern match") — the helper
is compiled once per type it is used at, and the hidden type's `Show`
is the dictionary the matched constructor carries, which a binding
outside the match cannot reach (HASKDIFF.md, "Class-polymorphic local
bindings: one copy per type"). Make such a helper a top-level function
with a signature, or use the class method inside the match.

## `try (pure e)` does not catch an error inside `e`

`return` / `pure` are non-strict, exactly as in GHC: `return e` yields `e`
unforced, so a bottom in `e` does not raise until something demands the value.
This is the correct eagerness-contract behavior, but it has a consequence for
exception handling — a bottom returned inside `try` escapes the `try`:

    r <- try (pure (1 `div` 0))   -- r is Right <thunk>, NOT caught
    case r of
        Right v -> print v        -- the divide-by-zero raises HERE, uncaught
        Left _  -> ...

To catch an error in a *pure* value, force it to WHNF inside the tried action —
`seq` is the portable way (GHC would use `evaluate`):

    r <- try (1 `div` 0 `seq` pure ())   -- forced inside try: r is Left ...

IO effects inside `try` are still caught normally; only a lazily-returned pure
value needs the explicit force.

## `getLine`/`readLine` at end of input raise a string error, not a typed `isEOFError`

`getLine :: IO String` matches GHC (Prelude, no import, strips the trailing
newline), and at end of input it raises an error rather than returning a nil
or crashing — but mata-ll's error handling is string-based, so where GHC
throws an `IOException` satisfying `isEOFError`, mata-ll raises the string
`Prelude.getLine: end of input`. It is catchable with `try`/`catch` like any
other error; there is no `isEOFError` predicate, so a handler that must
distinguish EOF from other failures has to inspect the message. The caught
string is exactly that text, as is the argument of a caught `error` call.
(An error the generated code or the runtime raises itself — a zero
divisor — does carry Lua's chunk-position prefix, `[string "…"]:LINE: `,
in front; match such a message by its suffix. A failed match is not one
of these: `Non-exhaustive patterns in case` and `Non-exhaustive patterns
in function <name>` arrive as they are.) `LIO`'s `readLine :: IO String` has the identical EOF
guard with its own message, `LIO.readLine: end of input` — a string error
with no typed predicate, like `getLine`'s. `LIO.readStdin`,
the format-argument reader, is still the raw `io.read` binding: at end of
input (or, for the "n" format, an unparseable number) its Lua `nil` escapes
into the result.

## Lazy evaluation can cause space leaks

mata-ll uses non-strict evaluation by default. Unevaluated thunks accumulate
on the heap if not forced. The classic example is a left fold over a large
list:

    foldl (+) 0 [1..1000000]  -- builds a chain of 1M thunks

Use `seq` to force intermediate values, or prefer strict accumulator patterns —
a bang pattern on the accumulator (`go !acc (x : xs) = go (acc + x) xs`), a
strict binding (`let !y = f x`), or a strict constructor field (`data Stats =
Stats !Int !Int`) for state kept in a data structure, all with GHC's meaning.
Mind the spelling: `!` is the annotation only as a prefix (`f !x`, `P !Int`);
`a ! b` and `a!b` are the operator `!`.
`seq` works in every application form — prefix `seq a b`, backtick
``a `seq` b``, partial application, and as a first-class value (`foldr seq z`) —
all with the same semantics (force the first argument, yield the second). The
demand analysis pass eliminates many unnecessary thunks, but it cannot catch
every case.

## Unused arguments are not evaluated (non-strict semantics hold)

An argument in a position the callee does not force is left suspended, so a
diverging or erroring expression there does not crash — matching Haskell:

    g _ = 42
    main = print (g (error "boom"))   -- prints 42

The compiler still evaluates an argument eagerly (skipping the thunk) when that
is provably safe: the callee is proven to force it (demand analysis, plus the
strict FFI/ByteString/ST-array primitives), or the expression is provably total
(a literal, an already-forced variable, a constructor, non-trapping arithmetic
over such). See "The eagerness contract" in SPEC.md for the normative rule —
bottom is never evaluated eagerly. This keeps the hot-loop performance that the
earlier, unsound "evaluate any cheap-looking argument" heuristic bought, without
its `⊥`-leaking behavior. It holds through function composition
(`(g . h) (error "boom")` does not force the error when `g` is non-strict),
through list elements (`length [error "boom"]` is `1`; `map g [error "boom"]`
does not force the element — a cons head is suspended until it is consumed, at
every construction site including self-referential lists), and through *tuple
fields* (`fst (1, error "boom")` is `1`; `snd (error "boom", 2)` is `2` — a
tuple field is suspended until a value-consumer reads it, just like a cons
head). Data-constructor fields other than the cons head were always lazy.

## `let` bindings: functions, values, and pattern parameters

`let` and do-block `let` bind values AND functions, mutually recursively —
including self-referential lazy values:

    let f x = x + 1 in f 10                                         -- 11
    let fib = [1, 1] ++ zipWith (+) fib (drop 1 fib) in fib !! 11   -- 144

A binding may take PATTERN parameters (`let dist (a, b) = a + b`). A
local function is defined by one or more equations with guards, exactly
like a top-level one, in `let`, do-`let` and `where` alike: the
equations of one name follow each other directly, a guard chain that
runs out falls through to the NEXT equation, and only past the last
equation does a mismatch raise `Non-exhaustive patterns in function
<name>` at run time (GHC's partial-function semantics and text). Which
mismatches can get that far is the same as for a top-level function:
equations that leave a constructor out are a compile error
("Non-exhaustive patterns are rejected at compile time", above), and
what is left for run time is a number or string literal no equation
lists and a value whose guards all fail:

    let classify x | x > 10 = "big"
        classify 0 = "zero"
        classify _ = "other"
    in map classify [11, 0, 5]                     -- ["big","zero","other"]

An equation may carry its own `where` block (`step n | odd n = rest
where rest = …`), scoping over that equation's guards and body. A name
bound twice in one group — a repeated value binding, or equations of
one function separated by another binding — is a compile error
("Conflicting definitions for 'x'"), with both locations named, as in
GHC.

A group also takes PATTERN BINDINGS over any pattern (`let Just k = m`,
`(a, b) = pair`, `x : xs = list`, `a :+: b = e`) and operator definitions with their
own signature and fixity declaration (`infixl 6 <+>` / `(<+>) :: Int ->
Int -> Int` / `a <+> b = …`), scoped to the group. A pattern binding is
lazy: `let Just k = Nothing in 5` is `5`, and a use of `k` raises
`Non-exhaustive patterns in Just k`. A bang at its head makes a binding
strict (`let !x = e in b` evaluates `e` before `b`; `let !(Just k) = m`
performs the match there), in `let`, do-`let` and `where` — not at the
top level, where nothing would say when.

## Do-block `<-` binds any pattern

A monadic bind `pat <- action` accepts any pattern: a variable, `_`,
tuples (nested too), `()`, constructor patterns, list patterns, literals.
A FAILABLE pattern gets GHC's MonadFail semantics — a mismatch calls the
block's monad's `fail`: in IO it raises `user error (Pattern match
failure in 'do' block at <file>:<line>:<col>-<col>)`, catchable with
`try` like any other `error`; in the list monad it drops the element, in
Maybe it yields `Nothing`; in a monad without a `MonadFail` instance
(`Either`, `ST`, a user monad) the bind is a compile error:

    Just x <- lookupThing k       -- IO: raises if the lookup returns Nothing
    (a : rest) <- readValues      -- IO: raises on []
    () <- checkThing              -- irrefutable: no failure path, any monad

See HASKDIFF.md, "Do-bind failure is MonadFail".

## Lua errors from FFI calls are not wrapped

When a Lua function called via the FFI raises an error (e.g. `io.open` on a
missing file via a plain `LuaIO` binding), the raw Lua error propagates as a
runtime crash. To capture it instead:

- **`LuaCatch "name" (Either String a)`** / **`LuaIOCatch "name" (Either
  String a)`** — run the call under `pcall`, returning `Left msg` on a raised
  error and `Right a` on success. This is the right tool when the Lua function
  signals failure by *raising*.
- **`LuaTry "name" (Either String a)`** — for the `(nil, err)` return
  convention (`io.open` style), not raised errors.
- Wrapping a `LuaIO` call in **`try`** also catches errors as
  `IO (Either String a)`.

Under all three FFI forms the success payload `a` is received exactly as
a `LuaPure`/`LuaIO` result of type `a` is: a tuple payload is the call's
return values counted by arity (`LuaCatch "math.modf" (Either String
(Number, Number))`), structure is decoded by its type. A successful
result of the wrong shape — a missing tuple value, a `nil` where a
`Number` was declared — raises; `Left` is only the host function's own
failure. See the SPEC's "FFI results: one rule for every call form".

## The module-header export list does not export to Lua

`module M (addup) where` looks like it publishes `addup`, and inside
mata-ll it does: the list controls which of the module's names other
`.mll` files may import (anything omitted is private to the module).
But that is its entire job. It puts nothing in the compiled module's
Lua `return { … }` table — only `export` declarations do that:

    export addup :: Int -> Int -> Int
    addup a b = a + b

A module with a header export list but neither a `main` nor any
`export` therefore compiles, standalone, to a Lua file with no
runnable or callable code — dead-code elimination is rooted at `main`
and the exports, so every definition is removed. The compiler warns
when this happens rather than writing the empty shell silently. Such
library modules are meant to be *imported* by another `.mll` module
(the compilation root), not compiled on their own.

## FFI types must have a designed marshalling shape, or they are rejected

Anything that touches the Lua boundary — an `export`, and equally an FFI
IMPORT (`LuaPure`/`LuaIO`/`LuaTry`/`LuaIOCatch`, which calls INTO Lua) —
may only use types with DEFINED marshalling behavior: a shape the host
is meant to see, not an internal representation that happens to be a
table. See the SPEC's "Boundaries" section for the full allowed set. The
compiler rejects, at compile time, an argument or result (recursing
through tuples/lists/`Maybe`/records) that uses a type with no designed
FFI shape:

  - a plain user or prelude `data` type — whatever its constructors
    and fields, a single-constructor single-field one included, and
    including `Either` (outside a `LuaTry`/`LuaIOCatch`
    result), `Ordering`, and `ExitValue`. It would cross only as
    MATA-LL's internal `{tag, fields…}` table, which has no meaning to a
    Lua host, so it is rejected EVEN WHEN its fields would each marshal.
    To carry structured data, use a `LuaDict` record (a name-keyed
    table); for a dynamic scalar, use `Any`; or encode the value as a
    scalar or a list. A NEWTYPE over a marshallable type crosses
    transparently (the value IS its field, in every position and at
    every depth: a newtype over a list is a Lua array, over a function
    argument a callback), so it is accepted — this is
    what keeps `newtype FileHandle = FileHandle LuaUserData` and the
    whole `LIO` file API crossing;
  - a bare polymorphic type variable (`export id :: a -> a`) — Lua has
    no representation for a polymorphic value, so give it a concrete type
    (GHC's FFI rejects polymorphic foreign exports too). The designed
    exceptions are the variables of an import that takes a callback
    (the fold pattern): the threaded STATE, which round-trips opaquely
    and is checked separately, and a callback's other variables, which
    stand for the type each use picks — every use is then checked, and
    one at a type with no FFI shape is the compile error, reported at
    the use;
  - a class-constrained type (`export f :: Num a => a -> a`) — a
    typeclass dictionary cannot cross the boundary;
  - a region-scoped `ST`/`STArray` handle — it must not outlive
    its `runST` and has no Lua representation;
  - an `IORef` cell — it holds a mata-ll value, possibly an unevaluated
    thunk, which has no meaning to a Lua host; read the value with
    `readIORef` and pass that;
  - an `IO`/`LuaIO` action anywhere but as the RESULT of an export or
    of a callback — a Lua caller has no action to hand in, and a Lua
    host cannot run one handed out (an action as an import's argument,
    in a list, or as the payload of another action would reach the host
    as the closure mata-ll runs it by);
  - a `HashMap` whose key is not a scalar (or a newtype over one), and a
    type whose expansion never returns to itself (`data T a = T { next
    :: Maybe (T [a]) }`); a recursive `LuaDict` record or newtype whose
    recursion does return to the same type crosses at every depth;
  - a function (callback) anywhere but as a DIRECT top-level argument of
    the export — nested inside a tuple/list/`Maybe`/record, in result
    position, or as a callback's own argument (a
    callback-taking-a-callback). Only a top-level callback argument is
    fully marshalled by the code generator (arguments crossing out, its
    `LuaIO` result decoded back in); every other arrow position would be
    handed to Lua opaque and leak, so it is refused rather than
    silently miscompiled.

The error names the binder, the offending sub-type, the position
(argument N or the result), and the crossing direction. What is accepted
is converted by the description that accepted it: the typechecker and
the code generator ask one function what a type is at the boundary
(SPEC, "Boundaries"), so no accepted signature crosses in a form the
check did not see.

## A `Nothing`, `()` or `AnyNull` has no place of its own in a Lua table

On the host side `nil` is the form of exactly three values: `Nothing`,
`()` and `AnyNull`. Everything else is never `nil` — an empty list is
the empty array `{}` and an empty `HashMap` the empty table `{}`, in
every position, so a map entry whose value is `[]` keeps its key. But a
Lua table holds no `nil`, so one of those three needs a place that
exists without it:

- as a **list element** it has one: the array of a list whose elements
  can be `nil` carries its length in the field `n` (`[Just 1, Nothing]`
  reaches the host as `{1, n = 2}`), and an echoing host hands back the
  same list, trailing `Nothing` included. A host that walks such an
  array with `#` or `ipairs` stops at the first `nil`, as with any Lua
  array holding one; a host that builds one may set `n`, and without it
  the list ends at the array's largest index;
- as a **map value** it has none, so the TYPE is rejected where its
  values go out to Lua: a signature that hands the host a `HashMap k
  (Maybe a)`, a `HashMap k ()` or a `HashMap k Any` (an import's
  argument, an export's result, what a mata-ll callback returns to the
  host, what an export passes to a host callback) is a compile error at
  the declaration, naming the map type and its value type. Coming in
  from the host the same type is accepted: a host table has no `nil`
  entry, so every value arrives as a `Just`;
- as a **`Maybe` payload** it has none, so `Maybe (Maybe a)`, `Maybe
  ()` and `Maybe Any` are rejected the same way where they go out
  (`Just Nothing` would be `Nothing`'s `nil`), and accepted coming in,
  where a host `nil` is `Nothing` and anything else `Just (Just x)`.

A tuple slot, a record field and a call's argument or result keep such
a value's place. Give the value a host form that is not `nil`: a list
of pairs or a list instead of a `Maybe` as a map value, a `LuaDict`
record with a `Maybe` field instead of a nested `Maybe`, one `Maybe`
level instead of two. No value is dropped silently in either direction,
and none is refused at run time: a signature that compiles converts
every value of its types. The SPEC's "`nil` at the
FFI boundary: one convention" has the full table.

## A host array with a hole is not a list

A host array received at a list type whose elements have no `nil` form
(`[Int]`, `[(String, [Int])]`, `[LuaUserData]`) must be a Lua sequence.
`{1, nil, 3}` is refused with an error naming the first hole's index —
on every host: LuaJIT and Lua 5.5 disagree about `#` of such a table,
and the decoder does not rely on it alone. Declare the element type as
a `Maybe` if an element may be absent. Reading an array costs one extra
pass over its keys for this check.

## A recursive host table must be finite

A recursive `LuaDict` record (a tree whose nodes hold a list of trees)
is converted at every depth in both directions. A host table that
contains ITSELF is not a value of such a type and is refused when it is
decoded (`the table contains itself`); the same table reached twice on
different branches is fine and is decoded twice (the two copies are
separate mata-ll values). In the other direction a mata-ll value that
is infinite — a cyclic record built with a lazy self-reference, like an
infinite list — cannot cross the strict boundary: marshalling it does
not terminate.

## Type families reduce, but non-injectively and with a termination bound

Closed type families reduce during type checking, including over type
variables (so `Vec (Plus n m) a`-style length arithmetic works — see
SPEC.md). Two consequences to be aware of:

- **A family is not injective.** From `F a ~ F b` the compiler will not
  conclude `a ~ b`: the equality waits until both arguments are known,
  and a program in which nothing else fixes them is rejected with a
  "Cannot unify" error naming the two family applications — annotate to
  pin the types. A function whose signature mentions a type variable
  only inside family applications (`idF :: F a -> F a`) can therefore
  never be called: no use determines `a`.
- **A non-terminating family is rejected, not run forever.** Reduction
  is bounded; a family whose equation reduces to itself
  (`Loop x = Loop x`) is reported as "type family '…' did not
  terminate" instead of hanging or overflowing the stack. A
  huge (but terminating) type-level computation could in principle hit
  the same bound — keep type-level arithmetic small.
- **A class at a family application goes into the signature.** `show y`
  with `y :: F a` needs `Show (F a) =>` in the enclosing function's
  context (GHC's rule too: "No instance for 'Show (F a)'"); the caller
  then provides it at its own type. A constructor's context can hold
  such a constraint; an instance context cannot (HASKDIFF, "Closed type
  families").
- **An equality with a family application needs the argument fixed
  somewhere.** `T True :: T Int` with `data T a = T (F a)` is fine in
  any order — the equality `F a ~ Bool` waits for `a`. Where nothing in
  the definition ever fixes it (`h 1 False` with `h :: a -> F a -> F a`:
  the literal's type is open, and a default is not picked through an
  equality) the error is "Cannot unify 'F a' with 'Bool'" with the
  reason; annotate the expression that decides the type.
- **A family application that is a function type at some types** cannot
  be called through in a polymorphic recursion, or in a function with a
  class context that is used at more than 17 types; that is a compile
  error that says so (HASKDIFF, same section).

## A promoted index must be pinned by a GADT, not a bare phantom

Promoted data types have real kinds (`data Nat` gives the kind `Nat`;
see SPEC.md), so a type-level index is checked to be exactly the right
kind — `Vec 'True Int` is a kind error because `'True :: Bool`, not
`Nat`. Because mata-ll has no kind-signature syntax, the *only* way to
give a type parameter a promoted kind is to pin it through a GADT
constructor's return type:

    -- OK: 'S / 'Z in the return types force  n : Nat
    data Vec n a where
        VNil  :: Vec 'Z a
        VCons :: a -> Vec n a -> Vec ('S n) a

A NON-GADT type parameter that no declaration indexes defaults to kind
`Type`, and a signature does not change that, so it cannot carry a
promoted tag there (GHC2021 accepts this: with `PolyKinds` the parameter
is kind-polymorphic; mata-ll has no kind polymorphism — a declaration
that indexes it, such as `type Warm = Tagged 'Red`, gives it the kind
for the whole program):

    data Tagged a = Tagged Int
    f :: Tagged 'Red -> Int   -- KIND ERROR: 'Red :: Color, param : Type

GHC rejects this too without a `data Tagged (a :: Color)` kind
signature; mata-ll has no such signature, so make `Tagged` a GADT that
pins the tag in its constructor's result type instead.

## Linear (`%1`) checking rejects conservatively, and trusts the FFI side

The linear-types usage checker (see SPEC.md) gives scalars no special
treatment (`Int`, `Number`, `Bool` and `String` derived from a `%1`
value are tracked exactly-once, in strict parity with GHC), and its
approximations mean some programs that are *actually* linear are
rejected. The ones you are most likely to hit:

- **Branching on a linear scalar with a wildcard.** A `case` over a
  tainted scalar whose default is `_` is rejected, even though forcing
  the scrutinee to compare the literals would consume it:

      case useOnce t of        -- rejected: the '_' looks like a drop
          0 -> "zero"
          _ -> "other"

  Bind the alternative to a variable and use it, which the checker can
  see is a consumption:

      case useOnce t of
          0 -> "zero"
          n -> show n          -- accepted: 'n' is used

- **Discarding a non-`()` result built from a linear value.** A `>>` or
  `_ <-` that drops a result whose type is not `()` is rejected, because
  the pending consumption may live inside that never-forced result. Make
  the action return `()`, or bind and use the result.
- **Record update over a record built from a linear value** is rejected
  outright — it discards the previous field values, which the checker
  cannot prove resource-free.

Conversely, the **Lua side of a `%1` FFI signature is trusted**. When you
declare a foreign binding as `%1`, mata-ll charges the argument once per
call and assumes the host consumes it exactly once; it cannot see across
the FFI boundary to check that. The `%1` is your assertion about the host
function, not a checked fact — this is deliberate, and the one place
linear checking is not enforced end-to-end.

mata-ll is also *more* permissive than GHC in four places, listed with
their examples in HASKDIFF.md ("Linear types match GHC's `LinearTypes`"):
an unannotated `let`/`where` binding that is never forced consumes
nothing (`let u = t in useOnce t` compiles); the Prelude's arithmetic,
comparison and append operators and `pure`/`return`/`id` count as one
use of an operand (`f x = x + 1` with `x` linear compiles); the
continuation of an `IO`, `LuaIO` or `ST` bind may consume a linear value
(`putStrLn "x" >> close h`); and a guard condition may consume one. The
first and the third cannot leak or double-use at run time. The other two
can, each in one shape, and both are known defects: an operator of a
user instance that ignores an operand (`_ == _ = True`) leaks it, and a
guard that consumes a value and then fails hands it to the next
equation, which consumes it again.
