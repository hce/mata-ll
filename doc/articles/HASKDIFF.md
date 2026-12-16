# Important differences to Haskell to be aware of.

## Why GHC parity — and the criterion for deviations

mata-ll tracks GHC because the alternative is inventing a language.
Haskell's design decisions, debatable as some are, have been debugged
by three decades of use; every deviation mata-ll invents is a decision
the project must then own, defend, and document forever. So GHC parity
is the primary design goal — but "parity" is two properties, and they
are not equally binding:

**Soundness against GHC.** Any program mata-ll accepts and runs
produces what GHC produces. This half is non-negotiable. It is what
makes GHC usable as a differential oracle (the golden-test suite in
`mll-tests/`), and it keeps "correct" an objective, externally
checkable property rather than an opinion. Every silent deviation
shrinks the domain where GHC can adjudicate.

**Completeness against GHC.** Every valid Haskell program is accepted.
This half is negotiable, prioritized by how common the idiom is. A
rejection is loud — the user knows they are off the map, and nothing
wrong is ever computed. Where mata-ll declines to implement something,
the rejection should say so with a `note:`.

The resulting rule: **a deviation must be loud and documented; a
silent one is a defect.** One example on each side:

- String is opaque rather than `[Char]` (next section): `++` on a
  String is a compile-time type error. A completeness gap —
  acceptable, and kept deliberately.
- An integer type wrapping at 64 bits under the arbitrary-precision name
  `Integer` would be a soundness violation — a GHC-valid program accepted
  and computing a different value with no error. mata-ll closes the hole
  the way GHC does: `Integer` is a real arbitrary-precision bignum and the
  numeric default (implicit `default (Integer, Number)`, GHC's
  `(Integer, Double)`), while `Int` is the 64-bit wrapping machine word.
  Defaulted arithmetic therefore agrees with GHC, overflow included. See
  "Integers: arbitrary-precision `Integer`, machine-word `Int`" below.

The deliberate exception category is the FFI, where mata-ll is a Lua
guest rather than a Haskell twin — e.g. `LBit` carries Lua bit
semantics by design.

## Deep thunk chains crash sooner (fixed Lua stack)

Evaluation is call-by-need, as in GHC — the laziness and strictness
idioms behave identically, so this is not a section of differences (the
contract is in SPEC.md, the machinery in DESIGN.md). The one user-visible
difference is the failure mode of a space leak. A thunk is forced by
recursing on the Lua interpreter stack, which is fixed-size, so a leaked
deep thunk chain that GHC's growable RTS stack would force to completion
(slowly, at leaked-heap cost) instead dies here with a Lua `stack
overflow`. The depth that fits is the interpreter's: on Lua 5.4/5.5 a chain
of a few hundred thousand pending applications overflows (10^5 completes,
10^6 does not); LuaJIT's C stack is smaller and overflows an order of
magnitude sooner (a few times 10^4). The leak is the same bug in both
systems and takes the same fix — `foldl (+) 0 [1..n]` wants `foldl'`, a
value built lazily inside `return` wants `` x `seq` return x `` (GHC's
`return $!`), `last (scanl (+) 0 [1..n])` — the lazy accumulator GHC's
`scanl` also builds, one pending addition per element — wants a consumer
that forces the elements in order (`sum`, `mapM_ print`) — but Lua turns
it into a crash sooner rather than a slow completion. The Prelude's own folds do not leak: `length`, `sum`,
`product`, `maximum` and `minimum` at a list are strict left folds (the
list instance's `foldl'`), as in GHC, so they complete on lists of any length the
heap can hold, and the traversals GHC runs without a deep stack
(`mapM`, `elem`, `concat`, ...; see "Foldable and Traversable are
GHC's classes") do so here too.

The same fixed stack has a second face: a function that returns a
suspended argument (`foldr (\x r -> if p x then True else r)`, a `>>`
that returns its second action) forces it from inside its own frame, so
a chain of such returns nests one force per step where GHC enters the
thunk as a tail call. User code written that way overflows on a long
list; walk the list with a self tail call (`go (x:xs) = if p x then
True else go xs`) instead, as the Prelude does.

## A point-free definition of function type evaluates its operands per call

Every mata-ll function is one Lua function with one parameter per arrow
of its declared type (the N-ary convention, see DESIGN.md), so a
definition with fewer patterns than arrows is padded to its arity and
its body applied to the padding: `inc = add (slow 10)` is emitted as
`inc _eta0 = add (slow 10) _eta0`, the saturated call, and
`lookupIn = flip Map.lookup table where table = build …` as
`lookupIn _eta0 = …`, with the where group inside the padded function.
GHC keeps such a definition at its syntactic arity — its arity analysis
never eta-expands past an expression that is work, exactly so that the
work is not duplicated — so `inc` is a constant applicative form whose
`slow 10` is evaluated once ever, and `fx 3` in `fx x = add (slow x);
map (fx 3) xs` is one partial application whose `slow 3` is shared
across the elements. mata-ll evaluates the operand (and the where group)
at every call of the padded function. Results are the same; the cost
differs by the number of calls. The deviation is known and queued; the
sections and explicit partial applications inside a body share their
operands as GHC's do (`filter (< maximum xs) xs` computes `maximum xs`
once), and an explicit parameter removes it: `inc x = add (slow 10) x`
is the same per-call cost in both, and a let-bound partial application
(`let f = add (slow 10) in map f xs`) is shared in both.

## Strings and ByteStrings

Haskell has:

    type String = [Char]

Haskell discourages the use of String for most real world uses.
mata-ll doesn't use a type alias to [Char] but uses Lua's string type.
This is a good tradeoff as haskell discourages the use of String
anyway. By using Lua's string type internally, we can get speedups
compared to [Char] while also staying compatible with the Lua host
language.

Since mata-ll Strings are not lists, you cannot use the concatenate
operator (++); instead, use the Semigroup's (<>) operator, like so:

    "Hello" <> " " <> "world"

mata-ll also has a ByteString type. Only strict ByteStrings are
supported; haskell is slowly deprecating lazy ByteStrings anyway.
ByteString and String shares the same type in Lua, string. string in
Lua is a ByteString with no encoding awareness.

A proper Text type in mata-ll is planned for later.

## No Char type

There is no `Char` type or character literals (`'a'`). Characters are
represented as their integer code points. Use `strByte` to read a
character code from a string and `strChar` to convert a code back to a
single-character string.

## Integers: arbitrary-precision `Integer`, machine-word `Int`

mata-ll has GHC's two integer types. `Integer` is arbitrary precision and
is the default for unannotated numeric literals, so a defaulted
computation cannot silently overflow — exactly GHC's model. `Int` is the
machine word: it maps to the host's number type, and which host that is
decides how faithful the mapping is. On Lua 5.3+ (the embedded runner is
5.4) it is the native 64-bit signed integer and overflow wraps silently —
precisely GHC's `Int`. LuaJIT and Lua 5.1–5.2 have no integer type at
all: every number is a double, so on those hosts `Int` loses precision
past 2^53 and never wraps — a silent deviation from GHC, not just a
different speed. Annotate a value `:: Int` for the fast machine word when
the deployment host is Lua 5.3+ or the values provably stay below 2^53;
the full story (`div` beyond 2^53, the erased-`show` corner) is in
CAVEATS.md under "Int overflow wraps silently". `Integer` is exact on
every host. An integer literal and an integer literal pattern at `Int`
are the literal's 64-bit value, wrapped exactly as GHC's `fromInteger`
wraps an out-of-range literal (`9223372036854775808 :: Int` is `minBound`
and `f 9223372036854775808 = …` matches it, `18446744073709551617 :: Int`
is `1`, as in GHC, which warns) — both positions go through one wrap at
compile time, and a constant `Int` expression over such literals folds
with wrapping arithmetic (`negate minBound`, `maxBound + 1`), the
arithmetic the Lua 5.3+ runtime performs; on a doubles-only host that
value is exact when it is a double (`minBound` is, `1` is) and rounds
past 2^53 like every other `Int` there. On such a host
`fromInteger`/`fromIntegral` at `Int` narrows an
`Integer` past 2^53 to the nearest double — the same correctly rounded
value the `Number` target gets — rather than wrapping. An `Int` range
there is GHC's walk over those rounded bounds: it terminates whenever
GHC's does (`[maxBound - 2 .. maxBound]` is the one element 2^63, GHC's
three; `[x ..]` ends at the rounded `maxBound`), and a stepped range
whose two leading elements round to one double is a zero-step range,
infinite below its limit as GHC's rule says of a zero step. Its `Int`
arithmetic can also compute IEEE's -0.0 (`negate 0`, `0 * (-5)`,
`truncate (-0.5)`); that value is the `Int` 0 exactly as in GHC — it
shows as `0`, converts to `0.0`, reads back from a map as `0` — and only
a host that receives it across the FFI can see the sign (CAVEATS.md,
"Int overflow wraps silently"). `floor`, `ceiling`, `truncate` and `round`
of a `Number` are GHC's `fromInteger . floor` at `Int` on every host: the
exact integer modulo 2^64 for a finite argument (`floor 1e30` is
5076964154930102272, `ceiling 1e19` is -8446744073709551616, `floor
1e300` is 0), 0 for NaN and the infinities — a wrapped value is a
multiple of 2^11, so the doubles-only host holds GHC's exact `Int` there
too, and only arithmetic on it past 2^53 rounds.

Numeric defaulting is GHC's implicit `default (Integer, Number)` (`Number`
is GHC's `Double`), so an unannotated literal used only in integer
arithmetic becomes `Integer` and agrees with GHC bit for bit, overflow
included. An integer literal larger than `maxBound :: Int` is an ordinary
`Integer` literal (GHC needs no annotation for it either).

`Integer` arithmetic routes to bignum runtime helpers — portable
base-2^24 limbs, exact on both Lua 5.3+ (native i64) and LuaJIT (doubles),
with no boxing observable in the language. `Int` (and `Number`) arithmetic
at a concrete type inlines to bare Lua operators. `fromInteger :: Integer
-> a`, `toInteger :: Integral a => a -> Integer` and `fromIntegral ::
(Integral a, Num b) => a -> b` all exist, as in GHC.

`Number` maps to Lua's float type (double-precision IEEE 754) — on
every host, in every position. Lua 5.3+ has an integer subtype beside
it; that subtype is `Int`'s, and a `Number` value never carries it: an
integer-syntax literal at `Number` is lowered at compile time to the
double GHC's `fromInteger` at Double denotes (`9007199254740993 ::
Number` is `9.007199254740992e15`, `-0 :: Number` is `-0.0`, and constant
folding at `Number` is double arithmetic), `read` at `Number` reads
integer syntax as a double (`read "-0"` is `-0.0`, `read "0x10"` is
`16.0`), `fromInteger`/
`fromIntegral` at `Number` are GHC's `integerToDouble` — the nearest
double to the exact `Integer` at every magnitude, ties to even,
`Infinity` past the double's range (`fromInteger (2 ^ 80 + 2 ^ 27 + 1)`
is `1.2089258196146294e24` and `3 ^ 80` is `1.4780882941434593e38`, bit
for bit what GHC prints; the runtime rounds the top four limbs once and
lets a lower limb break an exact tie, rather than accumulating limb by
limb in doubles, which rounded twice from 2^72 up), every
host→Number FFI boundary converts (an FFI result, a record field, a JSON
number), and a `Number` map key reads back as the double it was stored
as. So `Number`
arithmetic agrees with GHC's Double bit for bit on both hosts (`(2 ::
Number) ^ 64` is `1.8446744073709552e19`, never a wrapped int64), and
the type-directed `show` prints `3.0` for `3 :: Number` everywhere.

JSON round-trips `Integer` exactly at any magnitude: encoding emits the
bare decimal digits aeson emits, and the parser keeps integer-syntax
digits without loss (`Json` carries a `JInt Integer` constructor for
integer syntax beyond the double's exact window, |n| > 2^53, on every
host; an `Int` beyond it encodes through `JInt` too, so its digits are
exact). A negative-zero numeral (`-0`, `-0.0`) decodes to `0.0`, as
aeson's `Scientific` has no negative zero. The one decode divergence:
aeson parses every number exactly (`Scientific`), so it also decodes
exponent syntax like `1e30` into an `Integer`; mata-ll's parser holds
float/exponent syntax as a host double, and `FromJSON Integer` rejects it
beyond the 64-bit range rather than decode the neighbouring value the
double rounded to. Spell big integers in digits.

## Numeric typeclasses: Num / Fractional / Real / Integral

The numeric hierarchy is present with GHC's signatures — `Num`
(`+ - *`, `negate`, `abs`, `signum`, `fromInteger`), `Fractional`
(`/`, `recip`, `fromRational`), `Real`, and `Integral` (`quot`, `rem`,
`div`, `mod`, `quotRem`, `divMod`, `toInteger`). `Int` and `Integer` are
`Num`/`Real`/`Integral`; `Number` is `Num`/`Real`/`Fractional`. You can
define `(+)` and the rest for your own types, and numeric literals are
polymorphic (`Num a => a` / `Fractional a => a`) with GHC defaulting
(`Integer`, then `Number`). Arithmetic at a concrete `Int`/`Number` type
inlines to bare Lua operators — the classes are erased, not
dictionary-dispatched; `Integer` arithmetic instead routes to bignum
runtime helpers.

The `(^)` operator (exponentiation by squaring over `Num`'s `*`, so it is
exact at `Integer`) fixes its exponent to `Int`: GHC's is
`(Num a, Integral b) => a -> b -> a`, mata-ll's is `Num a => a -> Int -> a`.
A negative exponent is an error, as in GHC. `(^^)` (a negative exponent is
the reciprocal) follows it: `Fractional a => a -> Int -> a`.

Deliberate deviations. Because mata-ll has no `Rational` type,
`fromRational` takes a `Number` argument rather than `Rational`, and
`Real` has no `toRational` method. `Floating` and `RealFrac` are not yet
classes (their operations exist as `Number`-typed functions). See CAVEATS.

## All top-level bindings require type signatures

Haskell infers types for top-level bindings. mata-ll requires explicit
type signatures on every top-level definition:

    double :: Int -> Int
    -- Haskell: the line below compiles fine without the signature above
    -- mata-ll: the line below does not compile without the signature above
    double x = x * 2

An `export` declaration is that signature for the name it exports to
Lua:

    export double :: Int -> Int
    double x = x * 2

Haskell's `foreign export` accompanies the name's own signature;
mata-ll's `export` replaces it. A plain `double :: Int -> Int` next to
the `export` line is a compile error ("Duplicate type signatures"),
even when both state the same type.

The variables of a top-level pattern binding are top-level bindings and
need their signatures too — `lo, hi :: Int` for `(lo, hi) = (1, 9)`;
GHC infers them. Pattern bindings in `let` and `where` groups need
none.

An instance body takes no type signatures (GHC accepts them under
`InstanceSigs`, which its default language enables): a method's type is
declared in its class.

## Local bindings are generalized as GHC does with MonoLocalBinds

A `let`, `where` or do-`let` group is a declaration group of Haskell
2010 §4.5: its bindings are checked in dependency order, a binding is
generalized before the bindings that use it are checked — wherever the
two stand in the group, so `let { h = (g 1, g True); g = \x -> x }` is
accepted — and a binding with a type signature is polymorphic for the
others even inside its own cycle. The monomorphism restriction is the
report's: a simple binding `x = e` or a pattern binding keeps the
variables a class constraint is on (`let n = 1`), a function binding is
generalized with its constraints. `let f x = x + 1` is `Num a => a ->
a` and serves at `Int` and `Number` in one expression, `where g x =
show x` at every `Show` type, `let k x = return x` at every monad.

WHICH groups are generalized is GHC's rule with `MonoLocalBinds` — the
extension `GADTs` and `TypeFamilies` switch on, and mata-ll has both
always on. It differs from Haskell 2010, and from GHC2021 without those
extensions, in one way: a local group without signatures is generalized
only when it is *closed* — when everything its right-hand sides mention
is a top-level name, a closed local binding, or a local binding whose
type is closed. A group that mentions a parameter of the enclosing
function, a variable a pattern or a `<-` binds, or a local binding
whose type is still open, keeps ONE type:

    f :: Int -> ((Int, Int), (Int, Bool))
    f x = (g 1, g True)        -- rejected, as GHC rejects it with GADTs on:
      where g y = (x, y)       -- g mentions x, so g is not generalized

    f x = (g 1, g True)
      where g :: b -> (Int, b) -- a signature generalizes whatever it mentions
            g y = (x, y)

A binding with a signature is always as polymorphic as its signature
says, and a group that mentions `n` with `n :: Int; n = x` is closed as
far as `n` goes (its type is). Give the helper a signature, or pass the
enclosing value as an argument, where a non-closed helper must serve at
two types. The same rule decides a helper under `runST`: `runST (go 0)`
with `go acc = …` mentioning a parameter of the enclosing function has
one `s` for the whole body and is rejected ("would escape"), as in GHC
with these extensions; `go :: Int -> ST s Int` is the remedy there too.

A local signature is a signature like any other. Its variables are
quantified where it stands — `where tag :: a -> String` under `f ::
Show a => a -> String` declares a NEW `a` — unless the enclosing
signature binds them with a written `forall`, or they are the variables
of the enclosing instance head, or the class variable in a default
method: those scope over the definition's body
(GHC's ScopedTypeVariables, in its default language), so under `f ::
forall a. …` a local `go :: a -> String`, and a type ascription `(y ::
a)`, are about the function's own `a`; a local signature's own written
`forall` scopes over that binding's body in the same way. Its context
is owed by each use and assumed by the body (`go :: Show b => b ->
String`).

### Class-polymorphic local bindings: one copy per type

A top-level function with a class constraint is compiled once per type
it is used at. So is a local binding: `where g x = show x` used at `Int`
and at `Bool` is two local functions in the generated code, and a
binding used at one type is the one function it always was. Two uses
have no finite set of copies and no dictionary to fall back on — a
local binding has no dictionary-passing form — and are compile errors
where GHC accepts them:

- *Polymorphic recursion in a local binding with a class context*: `go
  :: Show a => Int -> a -> String; go n x = … go (n - 1) [x]` under a
  `where` is "used at more than 17 distinct types". At the top level it
  compiles (with dictionary passing).
- *A use at a type hidden inside a pattern match, by a binding outside
  that match*: with `data Box = forall a. Show a => MkBox a`,

      f b = case b of MkBox x -> go x
        where go y = show y

  has `go` generalized to `Show c => c -> String` and used at the hidden
  type, whose `Show` is the dictionary the matched constructor carries;
  `go` stands outside the `case` and is "used at a type that is hidden
  inside a pattern match". A binding INSIDE the match is served — `f
  (MkBox x) = go x <> go [x] where go y = show y` compiles, the `where`
  of an equation being under the equation's patterns. Otherwise bind
  `go` at the top level, or use `show x` where the match is. (Before
  local bindings were generalized this program compiled and printed the
  hidden value through the type-erased `show`: a constructor as a
  tuple.)

And one group of bindings stays monomorphic where GHC generalizes: a
variable a class constraint is on that cannot be written `C a` — one
stuck on a type no instance decides yet (`Show (f a)`, an unreduced
family application), which GHC would put into the binding's context as
it stands — and a variable of a constraint the binding's body raised
under the givens of a GADT or existential match of its own (see "What a
GADT match gives"). Such a binding has the one type its uses give it.

A local signature whose patterns refine a GADT index is not yet checked
as a top-level one is: `ev :: E a -> a; ev (I k) = k; ev (B b) = b`
under a `where` is "Type signature for the local binding 'ev' doesn't
match" (the equations are inferred first and then held against the
signature). Bind it at the top level.

## A qualified import requires `as`

mata-ll reads every import declaration of Haskell 2010 §5.3 — `import
[qualified] Module [as M] [hiding] [(items)]`, and GHC's `import Module
qualified …` with `qualified` after the module name (ImportQualifiedPost,
part of its default language) — with one exception: `import qualified
Module` needs its alias (`import qualified Module as M`, used as
`M.foo`); in Haskell the `as` is optional and the module's own name
qualifies. The alias and the item list are independent of
`qualified` and of each other: `import qualified Data.Map as M (insert,
Map)` and `import qualified M as X hiding (f)` restrict what the alias
names, and `import Module as M` (with or without a list) brings the
names into scope both bare and as `M.name`.

One module may be imported through several forms at once, as in GHC:
`import Data.Map (Map)` next to `import qualified Data.Map as M`, or two
aliases of one module. All forms name the same declarations — the type
is one type, instances are declared once — and only the names a form
makes visible unqualified enter the importing module's scope; the rest
are reachable through an alias (`M.filter`) while a bare `filter` keeps
its Prelude meaning. Qualified constructors (`M.Just`, `M.Rect 1 2`, in
expressions and patterns), class methods and record fields resolve
through an alias too, as are qualified operators in every position
(`1 M.<+> 2`, `(M.<+> 1)`, `(1 M.<+>)`, `(M.<+>)`, `` x `M.plus` y ``,
`P..` for the Prelude's composition), with the fixity the defining module
declared. A qualified name is one lexeme, as in Haskell 2010 §2.4: `M.f`
is written without spaces, `Just.f` is the qualified name `Just.f` (not
`Just . f`), `[Monday..]` is the qualified operator `Monday..` (write
`[Monday ..]`), and an import alias may share its spelling with a data
constructor (`M.f` and `f M` are different tokens), all exactly GHC's
reading. An alias names what the modules imported under it export, as in
GHC; a plain `import A` does not put `A.f` in scope (Haskell 2010 does),
nor does a module's own name qualify its own declarations (`M.f` inside
module `M`): a qualified name must be written with the declared alias —
in an export list too, where `Q.f` names what the alias `Q` offers and
`M.f` is "Not in scope" with a note — and the alias is a single name
(`as M`; Haskell 2010's dotted `as Data.Map` is refused at the import).

`import Prelude hiding (lookup)`, `import Prelude (print, (+))` and
`import qualified Prelude as P` work as in Haskell 2010 §5.6.1: they
say which Prelude names the module sees, constructors, classes and
methods included (`import Prelude hiding (Bool(..))` lets a module
declare a `Bool` of its own, whose `True` is not the literal `if`
tests).

Import and export lists select a type's constructors and fields and a
class's methods as in Haskell 2010: `T(..)` names all of them, a type or
class written bare names it alone, a field or method may be named as a
value, a list `T(C, f)` names the constructors and fields it writes, and
a constructor cannot be imported by itself.

Every item of an export list and of an import list is checked as GHC
checks it, and reported at the item, all of them in one compile. An
export item names something in scope in the module that writes the
list ("Not in scope", "is not the parent of", "The export item 'module
X' is not imported", "Conflicting exports" — errors, as in GHC); an
import item names something the imported module exports ("module 'M'
does not export …" — an error in an import list, a warning in a
`hiding` list, as in GHC). GHC's warnings are warnings here, under
GHC's conditions: an entity exported twice, `T(..)` for a type with no
members in scope or exported without any, a `module X` entry that
exports nothing. Three things differ. The compile is staged
differently: mata-ll resolves a module's export list before it type
checks the module's body, so a module with a defective export list AND
a type error reports the export list first, where GHC reports the type
error first. An export item is checked in mata-ll's scope, whose
differences are the ones of the next section (a module's own
declaration wins over an imported one of its name where GHC calls the
export ambiguous; a module without an export list passes its imports
on, so `import M (f)` is accepted for an `f` that `M` merely imports).
And the entry module need not export `main` (GHC: "The IO action
'main' is not exported by module 'Main'"): a header export list never
decides what the Lua host sees.

## Every module has its own scope; four rules differ from GHC

A bare name means what the module that wrote it has in scope: the
module's own declaration, else what its imports make visible, else the
Prelude's. Two modules may define functions, types, constructors,
record fields, classes or class methods of the same name (at the same
or at different types) without affecting each other, the Prelude's own
code always uses the Prelude's definitions, and a name that two imports
both provide is an "Ambiguous occurrence" error where it is used — all
as in GHC. Instances are not names: every instance is in force
everywhere, and two modules' private classes `Pretty` are two classes
with an `instance Pretty Int` each. What a program shows at run time
(`show`, a JSON tag or key, a LuaDict key, Generic metadata) is the
name as its module wrote it. The differences:

- **A module's own definition wins without `hiding`.** A top-level
  declaration — a function, type, constructor, record field, class or
  class method — named like an imported or a Prelude one is what the
  module's own references mean. GHC accepts the declaration and reports
  each bare use as ambiguous until the other one is hidden. The entry
  module keeps two rejections: a function, field or method of a name the
  Prelude's own functions use (`map`, `error`, `elem`, …) and a function
  at exactly the Prelude's type are errors unless the module says
  `import Prelude hiding (name)` — with that line the program is plain
  Haskell and compiles.
- **An import shadows the Prelude only at the same type.** An
  unqualified import that provides a Prelude name at the same type
  shape (a library's own `sortBy`, an FFI re-declaration of `sqrt`)
  silently wins in the importing module. At a different type the import
  itself is rejected with the qualified form spelled out — `import
  Data.Map` unqualified, whose `null` and `lookup` are not the
  Prelude's. GHC accepts both imports and reports the use. A record
  field or class method has no signature of its own to compare and
  wins like a same-type import.
- **A module without an export list passes its imports on.** Its
  importers see the names it imports as well as its own. GHC exports
  the own declarations only. When such a passed-on name is one side of
  an ambiguity the error says so; an export list stops it.
- **A qualified Prelude name under a local of its spelling.** A
  qualified reference that resolves to a Prelude name cannot be written
  under a local binding of the same name: `f maybe = P.maybe …` (with
  `import qualified Prelude as P`) is rejected; rename the local.

A record field selection `r.f` (`OverloadedRecordDot`) names the field
`f` the module has in scope — unqualified, else through the one alias
that offers a field `f` — and a local variable `f` does not capture it.
GHC chooses among the fields `f` in scope by the type of `r`
(`HasField`); where two fields `f` are in scope, mata-ll takes the
unqualified one, and a selection on a record of the other type is a
type error. Write the selector qualified there (`B.f r`).

What syntax stands for is not subject to any of this, as in GHC: a list
comprehension, a range (`[a .. b]`), a comma between guard conditions,
the failure of a partial pattern and the sequencing of a `do` block mean
the Prelude's `concatMap`, `enumFromTo` (and its three siblings), `&&`,
`error` and `>>=`, whatever the module defines, imports, hides
(`import Prelude hiding (concatMap)`) or binds locally under those
names. A parameter may be called `error` or `concatMap`. (In the emitted
Lua such a local is spelled `__local_error`.)

Every other name is a name of its own as well, as in GHC: a function,
record field, class method or variable spelled like a Lua reserved word
or global (`end`, `select`),
like a function of the runtime library (`show_Int`, `hashmap_insert`),
or like a definition the compiler generates (a `show_Color` next to a
derived `Show Color`, a specialization's name) is the program's own and
never replaces, or is replaced by, the compiler's; names that differ
only in a prime and the text `_prime` (`y'`, `y_prime`), or operators
that differ in any character (`<.>`, `<->`), stay apart.

## Fixity belongs to the operator, as in GHC

An operator occurrence groups by the fixity of what it denotes in the
module that wrote it: a local binder — a parameter used in backticks, an
operator a `where` or `let` group defines — has the fixity its own
group declares for it (`infixl 9` without a declaration), a module's
own operator has its own declaration (or `infixl 9`), an
imported operator has the fixity its defining module declared, and an
operator another module keeps private, or that an import leaves out,
has no influence on an operator of the same spelling. A fixity
declaration for an operator the module does not define is rejected.
A fixity declaration stands where GHC lets it stand — at the top
level, in a class body for the class's methods, in a `where` or `let`
group for the group's own bindings — and names what GHC lets it name: a
function or operator, a constructor operator (`infixl 6 :+:`, ``infixl
5 `Node` ``) or a type operator, and one declaration covers the
constructor and the type of the same spelling the module declares
(`data f :*: g = f :*: g` under one `infixr 6 :*:`). Expression chains,
pattern chains (`a :+ b : rest`) and type chains (`f :+: g :*: h`) are
grouped by one algorithm, and two operators of one precedence that do
not chain are the same precedence error in all three. All of this is
GHC's behaviour.

## Constructor operators: as in GHC, with two gaps in what reads them

A constructor operator — a constructor with a symbolic name (`:+:`,
which begins with a colon) or an alphanumeric one written in backticks
(`` `Node` ``) — is an ordinary constructor: it is declared between its
two fields (`data E = E :+: E`, ``data T = Int `Tag` String``, with
`!` on either operand) or in prefix form (`(:+:) E E`, `(:+) { re ::
Int, im :: Int }`, `(:+:) :: E -> E -> E` in GADT syntax), applied and
matched infix and prefix, used in sections and as a value, imported
and exported through its type (`T(..)`, `T((:+:))`), and written
qualified (`M.:+:`, `` `M.Node` ``). A derived `Show` writes it as GHC's
does (Haskell 2010 §11.4): infix when the declaration is infix, both
operands one above the constructor's precedence whatever its
associativity, the whole in parentheses above that precedence
(`showsPrec`); a symbolic constructor declared in prefix or record form
is shown as `(:+) 1 2` and `(:+) {re = 1, im = 2}`. What differs:

- The Generics substrate reflects a constructor's name (`conName` is
  `":+:"`), arity and record flag; it has no `conFixity`.
- A signature for a constructor (`(:+) :: Int -> Int -> T` at the top
  level) is reported as a signature without a definition, where GHC
  says "Invalid data constructor in type signature".

## Records: as in GHC, with four gaps

A field is a component of a constructor, and every record construct is
the positional form of the constructor it is used with (Haskell 2010
§3.15, §3.17.2), as in GHC: fields are declared one by one or several
under one signature (`P { px, py :: Int }`, `Rect { name :: String, w,
h :: !Int }` — each field gets the type and the strictness flag); a
record pattern `C { f = p, g = q }` names fields in any order, matches
the others with `_`, binds tighter than application (`f P { px = a } n`
takes two arguments) and stands wherever a pattern stands; `C {}`
matches any value built with `C`, whatever `C`'s arity and whether or
not it was declared with field names (`Just {}`, `(:+) {}`); a field
pun `C { f }` is `C { f = f }` in patterns, construction and update
(GHC's NamedFieldPuns, part of its default language GHC2021); a
selector applied to a value whose constructor lacks the field fails
with GHC's "No match in record selector f"; an update applies to the
constructors that have every updated field, fails with
"Non-exhaustive patterns in record update" on the others, and may
change the type in the variables only updated fields mention; a label
may be qualified (`M.P { M.px = a }`). `C { .. }` is rejected, as GHC's
default language rejects it (RecordWildCards). What differs:

- A label next to a constructor — in a record pattern or a record
  construction — is read as a field OF THAT CONSTRUCTOR, whether or not
  the field's name is in scope unqualified: `import M (P(P))` followed
  by `P { px = a }` is accepted, where GHC says `px` is not in scope.
  (A record update's labels are looked up in scope, as in GHC.)
- A record construction that leaves a NAMED field out is an error
  ("Missing field"), where GHC warns and leaves the field undefined
  (and rejects only a missing strict field). For a constructor declared
  without field names there is nothing to name, and `C {}` is GHC's:
  the constructor applied to all its components, each undefined — a
  value (`case Just {} of Just _ -> 1` is 1), with the warning "Fields
  of 'Just' not initialised" (GHC's -Wmissing-fields), whose components
  raise "Missing field in record construction" when used (GHC's text,
  without its source span and without the space GHC leaves for the
  field name); a strict component cannot be left out ("Constructor 'S'
  does not have the required strict field(s)", as in GHC).
- The constructors of built-in syntax take no record braces: `[] {}`,
  `() {}` and `(,) {}` are parse errors (`(:) {}` and `Just {}` are
  fine).
- A failed record selector, update or lazy record pattern raises GHC's
  message without GHC's `file:line:col:` prefix, like every other
  pattern-match failure.

## HashMap, Data.Map, and Data.Set

`HashMap k v` is the primitive, backed by Lua tables — and since the
enumerating operations sort (scalars natively, structural keys by the
structural `compare`), `Data.Map` over it is ORDERED: `M.toList`,
`M.keys`, `M.elems` come back in ascending key order, and `Data.Set`
(`import qualified Data.Set as S`) does the same for elements. Both
export what containers' modules export, with containers' results (see
"The GHC-named library modules" for the few omissions and for the key
class), over this primitive rather than containers' balanced trees — so
with wrapper complexity: enumeration sorts, O(n log n); per-key operations
are hash lookups; a function that builds a new map (`M.map`, `M.filter`,
`M.split`, `M.deleteMin`, ...) is a pass over the ascending entry list,
O(n log n) where containers is often O(log n). `HashMap` itself: The API uses standalone builtin functions (`hmLookup`,
`hmInsert`, `hmFromList`, `hmMember`, etc.) rather than a
typeclass-based interface. (The `hashmap_*` names visible in emitted
Lua are runtime internals, not source names.) For the familiar
`Data.Map` spelling, `import qualified Data.Map as M` provides
`M.lookup`, `M.insert`, and friends as a wrapper over `HashMap`
— the operations must come in qualified (a plain `import Data.Map` is
rejected because its names clash with the Prelude); the type may be
imported unqualified next to the alias, `import Data.Map (Map)`.

Keys are any `Hashable` type: the scalars, and structurally tuples,
lists, and `Maybe` of hashables — `HashMap (Int, Int) v` (grids,
coordinate caches) works. Structural keys are stored under a
type-directed injective encoding, and `hmKeys`/`hmValues`/`hmToList`
enumerate them in structural Ord order (scalar-keyed maps sort keys
natively, as before). `Integer` keys remain rejected: the boxed bignum
has table identity and no scalar encoding. `Hashable` is mata-ll's own
class, with no GHC counterpart: its instances are fixed to those key
types, and a program cannot declare one (`instance Hashable T` is a
compile-time error) — to key a map by your own type, convert the key
to a `String` or a tuple of its fields. Internally the class carries
the key type's encoder and order as evidence, so a `Hashable k =>`
function compiled with dictionary passing (see the performance note
below) reads and writes a map exactly as a specialized one does; a map
also carries its own key order, so the enumerating operations need no
constraint, as `Data.Map.keys` needs none.

A map has `Eq` and `Ord`, and they are containers' instances with
containers' contexts: `(Eq k, Eq v) => Eq (Map k v)` — the same size and
the same ascending entry list, so insertion order and sharing between
versions never show — and `(Ord k, Ord v) => Ord (Map k v)` — `compare`
of the ascending entry lists (a proper prefix is smaller, the empty map
smallest), with `<`, `<=`, `>`, `>=`, `max` and `min` the class defaults
over it. `Data.Set`'s `Set` has containers' two as well (`Eq a => Eq
(Set a)`, `Ord a => Ord (Set a)`, over the ascending element lists). So
maps and sets can be compared, sorted, searched for with `elem`, nested
in lists, tuples, `Maybe` and other maps' values, and be fields of a
type that derives `Eq`/`Ord`. Both also have containers' `Show`
(`fromList [...]`), `Semigroup` and `Monoid` (the left-biased union) and
`Foldable`, and a map `Functor` and `Traversable` (see "Classes and
instances"). Two deviations remain, both consequences of the
representation rather than of the instances: `Map` is an alias of the
primitive `HashMap` type, not a distinct type (error messages name
`HashMap k v`; a `Set` is a type of its own, a newtype over a map to
`True` that costs nothing at run time); and a map or set is not itself a
KEY type — `Set (Set Int)` and `Map (Map k v) w`, which containers
accepts because its keys need only `Ord`, are rejected with `No instance
for 'Hashable (Set Int)'` / `'Hashable (HashMap …)'` (see the key types
above). The six defaulted methods are base's defaults, so a
map holding a NaN value answers as under GHC: `compare nan nan` is `GT`
both ways, `x < y` and `x >= y` ask `compare y x`, and `m < m` is `True`
and `m >= m` is `False` for such a map `m`.

A `Number` key reads back as the double it was stored as — `M.keys`,
`M.toList`, `M.foldrWithKey` and `show` on a `Map Number v` hand out
doubles on every host (Lua 5.3+ stores an integral float key as an
integer; the map carries its key flavor and converts on the way out),
so `map negate (M.keys m)` keeps the sign of zero and `k * k` is double
arithmetic. The one residual is the pinned `negative_zero_keys`
divergence below: a scalar key written as `-0.0` reads back as `0.0`.

A NaN `Number` key behaves as it does under `Data.Map` — `compare nan _`
is `GT` and `nan == nan` is `False`, so an insert under a NaN key lands
(the size grows) and no later lookup, member, delete or insert ever
matches it; `keys`/`toList` show it as `NaN`. Lua refuses NaN as a table
index, so the runtime stores each NaN key under a fresh box (and a
structural key carrying a NaN under a fresh encoding token). Enumeration
places NaN-bearing keys after every ordinary key, in insertion order —
which is GHC's order when the NaN keys are inserted after the ordinary
ones; GHC's own order otherwise depends on the tree's history (a NaN
inserted first sits at the root and later keys go to its right), and
under GHC a second NaN key can even rotate above an ordinary key and hide
it from `lookup`, which the hash-backed map never does. A map holding a
NaN key cannot cross the FFI boundary (a Lua host table cannot hold the
entry); the marshaller raises a plain error rather than dropping it.

A numeric literal used as a key without an annotation (`hmFromList [(1,
"x")]`) defaults to `Int` — a mata-ll deviation: GHC's Data.Map twin
defaults the key to Integer, which has no `Hashable` instance here
(Integer keys are rejected by design). A key type nothing determines
(`hmFromList []` alone) is an ambiguity error, as in GHC.

## Data.IORef is GHC's, without weak references

`Data.IORef` exports the type `IORef` and `newIORef`, `readIORef`,
`writeIORef`, `modifyIORef`, and `modifyIORef'` with GHC's exact
semantics: lazy writes (`writeIORef r undefined` succeeds until the
value is demanded), `modifyIORef` storing the unevaluated `f old`,
`modifyIORef'` forcing to WHNF, and `instance Eq (IORef a)` as
pointer identity with no context.

`atomicModifyIORef`, `atomicModifyIORef'` and `atomicWriteIORef` are
there too, so GHC code that uses them (often only for the strictness of
`atomicModifyIORef'`, or for its result value) compiles unchanged. The
Lua host runs one thread: nothing can come between the read and the write
of one IO action, so each is atomic as it stands. Their laziness is
base's: `atomicModifyIORef` stores the unevaluated new value and hands
back the unevaluated result; `atomicModifyIORef'` stores it the same way
and then forces the pair, the new value and the result, so when one of
them raises the reference already holds the suspended new value, as under
GHC.

What GHC has and mata-ll does not: `mkWeakIORef` — Lua exposes no
weak-reference hook the runtime could attach a finalizer through.

## STArray stores are lazy like GHC's boxed arrays; a read forces the slot

`newSTArray`, `writeSTArray` and `newSTArrayFromList` store the element
as given — `writeSTArray arr i undefined` never read is silent, exactly
GHC's boxed `STArray` (the runtime used to force every stored value on
write). The one deviation is on the read side: `readSTArray` forces the
slot it returns, where GHC's `readArray` hands the suspension back
unevaluated. Observable only for a bottom that is read and then never
used (`x <- readSTArray arr i; pure 5` raises in mata-ll, is silent in
GHC); in exchange a bound read is a value, so its uses need no force.
`modifySTArray` is mata-ll's own operation (GHC's `MArray` has none):
it applies `f` when it runs and stores the result evaluated to WHNF.

Bounds checking is GHC's, not a deviation: an `STArray` of size `n` is
GHC's `STArray s Int Int` with the bounds `(0, n - 1)`, and an access
outside them raises `Ix{Int}.index: Index (i) out of range ((0,n-1))`
(see SPEC.md). One corner differs: on LuaJIT an index of magnitude 2^53
or more is a rounded double like every other `Int` there, so the message
prints the rounded index (`readSTArray arr maxBound` reports
`Index (9223372036854775808)`; Lua 5.3+ prints GHC's
`9223372036854775807`).

## No lazy I/O

There is no `hGetContents`, `readFile` returning a lazy String, or
similar. All I/O is strict. Use `fileLines` to read a file as a strict
list of lines, or `fReadLine` to read line-by-line in a loop.

## `getLine` matches GHC, except EOF is a string error

`getLine :: IO String` is available from the Prelude with no import,
as in GHC: it reads one line from stdin without the trailing newline.
(It was previously absent; `LIO`'s `readLine` was the only console
input.) The one deviation is at end of input: GHC throws an
`IOException` satisfying `isEOFError`, but mata-ll has no exception
type hierarchy (see below), so `getLine` raises the string error
`Prelude.getLine: end of input` — catchable with `try`/`catch` like
any other error.

## Error handling is string-based

There is no exception type hierarchy. `error` throws a string,
`try` catches it as `Either String a`. There are no custom exception
types, `SomeException`, `IOException`, or `catches`.

A failed match raises GHC's text without GHC's source location: a
pattern binding whose pattern does not match raises `Non-exhaustive
patterns in Just k` where GHC writes `FILE:5:7-35: Non-exhaustive
patterns in Just k`; a `case` no alternative matches raises
`Non-exhaustive patterns in case` (GHC: `FILE:(2,7)-(4,9):
Non-exhaustive patterns in case`), and a lambda whose pattern does not
match `Non-exhaustive patterns in lambda`. Why no location: the text is
a string of the generated program, and a path in it would make the
generated Lua depend on where the source file lies. A function's
failure follows the same convention: GHC writes `Non-exhaustive
patterns in function f` whether no pattern matched or every guard
failed, and so does mata-ll — for a top-level function, a local one, an
instance's method (`in function k`), an operator (`in function +++`)
and a guarded value binding (`limit | n > 100 = 1`: `in function
limit`); a pattern binding whose guards all fail raises GHC's
`Non-exhaustive guards in pattern binding`. (The
do-bind failure below does carry
its location: its text is the argument of `fail`, which a program can
observe without an exception.)

Which error a call raises that both fails to match and is given an
argument that is itself an error can differ from unoptimized GHC: an
argument every returning path of a function evaluates is evaluated at
the call (CAVEATS.md, "Non-exhaustive patterns are rejected at compile
time"). GHC takes the same freedom when it optimizes (its "imprecise
exceptions").

## Do-bind failure is MonadFail; the exception is a string

A failable pattern on the left of `<-` in a do-block (`Just x <- action`)
desugars as in GHC (Haskell 2010 §3.14): the mismatch arm calls the
block's monad's `fail`, the method of the Prelude's `MonadFail` class
(`class Monad m => MonadFail m where fail :: String -> m a`). The
instances are GHC's: `[]` drops the element, `Maybe` yields `Nothing`,
`IO` (and the scoped `LuaIO s`) raise. A monad without an instance —
`Either e`, `ST s`, a user monad that declares none — rejects the bind
at compile time ("No instance for 'MonadFail (Either String)'", with a
note explaining the rule); bind the value to a variable and `case` on
it, or write the instance. A pattern that cannot fail — a variable, `_`,
a tuple, `()`, an as-pattern, a bang pattern or parentheses over such, a
lazy pattern `~p` whatever `p` is, a constructor pattern of a
single-constructor type or a newtype whose arguments are irrefutable —
asks nothing of the monad, exactly as GHC's `isIrrefutableHsPat`
decides.

What differs is the exception, because error handling is string-based
(above): GHC's `fail` in IO throws an `IOException` (`userError`), which
`show`s as `user error (Pattern match failure in 'do' block at
FILE:LINE:COL-COL)`. mata-ll raises that same text as the string `try`
and `catch` deliver, with the file name the compiler was given (`mll
foo.mll` reports `foo.mll:…`; a compile from a string reports the bare
`LINE:COL-COL`). An uncaught failure ends the program with that text, as
under GHC. `fail "boom" :: IO a` raises `user error (boom)`, when the
action is run, not when it is built.

`MonadFail` and `fail` are Prelude names. A program that defined its
own top-level `fail` keeps working — the module's own name is the one
its references denote, and `import Prelude hiding (fail)` is honoured;
the do-bind desugaring reaches the Prelude's `fail` regardless, like the
`>>=` it also writes.

## Evaluating an action: the report's semantics, not GHC's optimizer's

An `IO`/`ST` action is a value, and forcing one to weak head normal form
(`seq`, `$!`, a bang pattern, a strict field) evaluates the expression
like any other: the `if`, `case` or pattern match that selects the
action runs, the action's effects do not (SPEC.md, "Evaluation
strategy"). So for

    act :: Int -> IO Int
    act n = case n of
        0 -> pure 0
        _ -> pure 1

``act undefined `seq` ()`` raises. That is the Haskell report's answer
and GHC's without optimization (`runghc`, `ghc -O0` — the oracle of the
test corpus). GHC with `-O` answers `()`: it eta-expands `act` through
the `IO` state token, which moves the `case` into the performance — a
transformation its manual documents as unsound for `seq` on a partial
application and switches off under `-fpedantic-bottoms`. mata-ll keeps
the report's semantics at every optimization level; a program that
relies on GHC's `-O` behaviour here relies on an optimizer artefact.
In the other direction nothing differs: a function whose body is a do
block (`act n = do print n; …`) forces none of its arguments when it is
applied and not run, in both.

## A `do` statement is sequenced with `>>=`, not with the instance's `>>`

Haskell 2010 §3.14 translates a statement without a binder, `e; rest`,
to `e >> rest`. mata-ll translates it to `e >>= \_ -> rest`. The two
agree for every instance that keeps the law `m >> k = m >>= \_ -> k`,
the class default included. An instance that defines a `>>` of its own
which differs from that — `_ >> k = k` in a writer-style monad whose
`>>=` appends the logs — gives another result: `do tell "a"; tell "b"`
yields the log `"b"` under GHC and `"ab"` here. A `>>` written in
the program (`tell "a" >> tell "b"`) is the instance's own method, as in
GHC.

## No deriving for all classes

`deriving` supports `Show`, `Eq`, `Ord`, `Enum`, `Bounded`,
`Functor`, and `Generic`, plus three that have no GHC-Prelude
equivalent: `ToJSON` and `FromJSON` (a JSON encoder/decoder, requiring
`import JSON`) and `LuaDict` (a name-based Lua-interop representation —
a name-keyed table for a single-constructor record, a plain string for
an all-nullary enum). There is no `deriving` for `Read`, `Hashable`,
`NFData`, `Foldable`, `Traversable` or arbitrary classes. There is no
`DeriveAnyClass`.

**Newtypes.** A `newtype` derives `Show`, `Eq`, `Ord`, `Bounded`,
`Functor` and `Generic`. `Eq` and `Ord` are the wrapped type's instance,
method for method (`N x /= N y` is `x /= y`, `max (N x) (N y)` is `N (max x
y)`): GHC derives these two for a newtype by coercing the wrapped
instance, with or without GeneralizedNewtypeDeriving, and so a written
`/=`, `<` or `max` of the wrapped type is the newtype's. `Show`,
`Bounded`, `Functor` and `Generic` follow the rules for a `data` type with
that one constructor, which give GHC's results (GHC coerces `Bounded` as
well; `N minBound` is the same value). Matching a newtype constructor
evaluates nothing, so every derived method is exactly as strict as the
wrapped type's. `ToJSON`/`FromJSON` on a newtype are the wrapped type's
codec — the value is written bare, also for `newtype N = N { unN :: T }`.
`LuaDict` is rejected (a newtype has no runtime layout of its own).
There is no `GeneralizedNewtypeDeriving`, which GHC2021 turns on and
under which GHC gives a newtype any class of the type it wraps by
reusing that instance: `newtype E = E Bool deriving (Enum)` and `newtype
Age = Age Int deriving (Num)` — any class outside the list above —
compile under GHC and are rejected here; the diagnostic says so and names
the instance to write. For the classes in the list no result differs
from GHC's.

**Derived contexts.** The context of a derived instance is inferred as
GHC infers it: the class at every field type, reduced through the
instances in scope (`Show a` for a field `a` or `[a]`, nothing for a
field `Proxy a` whose instance asks nothing of `a`; `Functor f` for a
derived `Functor` over a field `f a`). What stays is a constraint at a
type variable or at a type variable applied to type variables: `data T f
a = T (f a) deriving (Show)` is `instance Show (f a) => Show (T f a)`,
as under GHC. A leftover that is not built from distinct type variables
alone (`Show (f Int)`, `Show (f [a])`, `Show (f (Fix f))`) is rejected
at the declaration, as GHC rejects it; GHC then suggests a standalone
`deriving instance` with a written context, which mata-ll does not have
— write the instance.

**Instance contexts.** A written instance context holds `C a` and `C (f
t …)` — the class at a head variable, bare or applied to arguments:
`instance Show (f a) => Show (T f a)`, `instance (Show (f Int), Show (f
a)) => Show (W f a)`. Narrower than GHC2021's FlexibleContexts in two
ways: a constraint at a concrete type constructor (`Show [a]`, `Show
(Maybe a)`) is rejected in an instance context — write what it reduces
to (`Show a`) — and there is no UndecidableInstances, so a constraint
must satisfy Haskell's Paterson conditions (no variable more often than
in the head, smaller than the head): `instance Show (f (Fix f)) => Show
(Fix f)` is rejected.

**Signature contexts.** A function signature's context and a class
method's own context take every constraint GHC2021 does (`total :: Size
(Pair a b) => …`, `shl :: Show [a] => …`, `showT :: Show (f a) => …`,
`f :: Show (F a) => …`, `g :: Show Int => …`), with GHC's meaning: the
constraint is a given at exactly the type it is written at, used before
any instance, and owed by each caller at the type the caller picks.
`first :: Size (Pair a b) => Pair a b -> Int; first (Pair a _) = size a`
is rejected as GHC rejects it ("Could not deduce (Size a) from the
context: Size (Pair a b)"). A given no instance can ever provide (`f ::
Num Bool => Bool`) is accepted, as in GHC; no program can use `f`. Not
accepted where GHC accepts it: a context on a *local* signature and a
compound constraint in an *existential constructor's* context.

**Derived Functor.** GHC's rule: a field is mapped through tuples (by a
`case`, so an undefined tuple field stays undefined), function results,
function arguments in the opposite direction (so `(a -> Int) -> Int` is
accepted and `a -> Int` is not) and the last argument of a type
constructor that has a `Functor` instance. `(<$)` is a Prelude function,
not a method, so a derived instance has no `(<$)` of its own.

An instance head must be a named type constructor, a list, a tuple or
`()`: `instance Show (a -> b)`, legal Haskell 2010 (the head is the
constructor `(->)` at two distinct variables), is rejected with
"Cannot define an instance for 'a -> b'". Functions have no instance
of any class here, and the solver treats a function type as a definite
"no instance" rather than looking one up.

The head's arguments must be distinct type variables, Haskell 2010's
rule (§4.3.2): `instance Pretty [Int]` and `instance Pretty (Pair a a)`
are rejected ("Instance head '[Int]' is too specific"), and there is one
instance per class and head constructor. GHC accepts both forms, because
its default language GHC2021 includes FlexibleInstances. An instance is
chosen by the head constructor alone here; write the instance for `[a]`
with the element's class in its context.

## Generics: `Data.Generics`, not `GHC.Generics`

Datatype-generic programming is available via `import Data.Generics`
and `deriving (Generic)`, but the representation deviates from
`GHC.Generics` in surface details (the semantics — a sum of products
with datatype/constructor/selector metadata, and `from`/`to`
conversions — match). The module is `Data.Generics`; the metadata is
carried by three distinct wrapper constructors `D1`/`C1`/`S1` rather
than one index-tagged `M1 i c f` (so a generic instance dispatches on
the wrapper's head under mata-ll's head-keyed instance resolution);
`K1` carries no `R` index; the combinators are of kind `Type`, so
`from`/`to` drop the phantom parameter of GHC's `Rep a x`; there is no
`V1`, and a type with no constructors cannot derive `Generic`.
`deriving (Generic)` is for concrete (parameterless) types. `conName`
and `selName` reflect a constructor's / field's *effective* external
name (the `as "…"` rename when present, the source name otherwise).
The marker type in the first argument of `D1`/`C1`/`S1` has no name a
program can write; a diagnostic that prints a representation spells it
`(MetaData "T")`, `(MetaCons "C")`, `(MetaSel "C" i)` — the type, the
constructor, the constructor's i-th field (GHC prints `'MetaData "T"
…`, `'MetaCons "C" …`, `'MetaSel …` there).

The JSON module offers a generic encoder and decoder over this
substrate — `genericToJSON :: (Generic a, GEncode (Rep a)) => a ->
Json` and `genericFromJSON :: (Generic a, GDecode (Rep a)) => Json ->
Either String a`, the analogue of aeson's `genericToJSON`/
`genericParseJSON` — whose wire format and error messages agree with
`deriving (ToJSON/FromJSON)` byte-for-byte. The derives keep their
specialised native codecs (direct code, no representation values at
runtime); the generic pair is the library-programmable alternative and
the substrate's proof of fidelity.

A performance note, meant to be nothing more: a polymorphic function is
specialised at up to 17 distinct types (the guard constant is 16, and
the trip counts strictly more than it); the 18th distinct instantiation
trips the cap, and from then on the monomorphiser switches it (and the
generic-instance methods it uses) to dictionary passing — a function
with no context, which has no dictionary form, to its one generic
copy — which is meant to stay correct at any number of types: the
dictionary-passing form carries every dictionary the declared context
entails, superclasses included, but pays a runtime dictionary
indirection where the first 17 got fully specialised code. A use that
binds a type variable to a function type where the function's body can
tell (`apply (\x y -> x + y) 1 2` against `apply :: (a -> b) -> a ->
b`, `two (\x y -> x + y) 1` against `two :: (a -> b) -> a -> [b]`) is
the one shape neither shared form can serve — every mata-ll function is
one Lua function with one parameter per arrow of its type — so such a
use keeps a copy per arrow shape, one per shape rather than per type,
and a dictionary holds a class method once per arrow shape the program
reads it at (see "Function-typed type variables" below). Method
dispatch in the fallback is the same decision the specialising path
makes, for every form a method use takes (named, infix on either
operand, first-class, prefix negation, an overloaded literal): a
binding that still contains a type variable or an existential type
goes through a dictionary, and the container shapes (list, Maybe,
tuple) compose their Eq, Ord, Show and Hashable dictionaries from the
elements'. A HashMap key is the same case: a `Hashable k =>` body in
the fallback encodes and orders its keys by the `Hashable` dictionary
in scope — the one for `k`, a captured existential's, or one composed
for `[k]`, `(k, Maybe k)` and the like — so the maps it builds are the
maps a specialised body reads, and the other way round (the
`Data.Map`/`Data.Set` wrappers are exactly such bodies once a program
uses them at more than 17 key types). A dictionary for a concrete type
is decided only once the set of dictionary-passing functions is final,
so a method that switches to dictionary passing late is composed into
every dictionary that names it, and a reference to such a method at a
concrete type — a call, a function value, the element function of a
list or Maybe comparison — is a function of that type that passes the
dictionaries. A derived
instance of a parameterized type takes
part like a written one: `deriving` records GHC's derived context (what
the class at each field type reduces to through the instances — nothing
for a phantom parameter), and the fallback composes the instance's
dictionary from it.

## Function-typed type variables: one compiled copy per arrow shape

GHC's functions are curried: a value of type `a -> b` is called with one
argument whatever `b` turns out to be. A mata-ll function value is one
Lua function with one parameter per arrow of its type, so code that is
compiled once for several types must know how many arrows each of its
type variables hides. It does: wherever one compiled body serves more
than one type — a function past the specialization cap, a
dictionary-passing function, a class method read from a dictionary (an
existential's captured dictionary, a class-constrained function past
the cap, a polymorphic recursion, an instance with a context) — the
compiler keeps one copy of the body per ARROW SHAPE of its type
variables, and a dictionary one field per method and shape. `fmap (\x
y -> x + y) xs`, `pure f <*> a <*> b`, `liftA2`'s and `*>`'s class
defaults, `foldr (\x k acc -> …) id t z`, `traverse` at a function
result and `m >>= \f -> …` print what GHC prints through every one of
those paths, below the cap and above it — at a user type that gives
only the minimal methods, Maybe, list, `Either e`, a State-like and a
Reader-like newtype over a function, and an instance with a context
(the cases `function_values_shared_copies` and
`function_values_through_dictionaries`, each with its `_past_cap`
twin).

Two deviations remain.

**More than 17 arrow shapes of one function or method is a compile
error.** In practice only a polymorphic recursion that uses itself at a
function type one arrow longer at every level gets there:

    f :: Int -> a -> a
    f 0 x = x
    f n x = f (n - 1) (\_ -> x) ()

    grow :: Functor f => Int -> f a -> (f a -> String) -> String
    grow 0 x sh = sh x
    grow n x sh = grow (n - 1) (fmap (\a _ -> a) x)
                       (\y -> sh (fmap (\g -> g ()) y))

Both are rejected with "is used at more than 17 distinct function-type
shapes" and a note naming the mechanism, because no finite set of
copies serves them; GHC's curried calls need no copies and it runs
both. Restructure the recursion so the arity does not grow.

**Three kinds of polymorphic value are compiled once and used at types
no copy can be made for, and a function type there is a known, queued
defect** — the program compiles and stops with a Lua error (such as
"attempt to perform arithmetic on a nil value") at the first call that
crosses:

- a local binding left polymorphic, used at a function type: `let g =
  \f x -> f x in g (\a b -> a + b) 1 2` (GHC: 3). A local is one Lua
  closure; bind at the top level.
- a hidden type without a class, in the result of a function the
  package carries: `data T = forall b. T (Int -> b) (b -> String)`
  packed as `T (\x y -> x + y) (\g -> show (g 10))` and used as `k (f
  1)`. The match's body is compiled once, for every package. A hidden
  type with a class is never a function type, and a constructor class's
  hidden type (`forall f. Applicative f => …`) is served through its
  dictionary as above.
- a higher-rank parameter used at a function type: `app :: (forall b.
  (Int -> b) -> b) -> Int`, `app g = g (\x y -> x + y) 5`, called as
  `app (\k -> k 1)`.

Give the hidden or quantified type a non-function shape (wrap the
function in a `data` type) and all three run as in GHC.

## Orphan instances: only the top-level module is checked

An orphan instance (for a class and a type both defined elsewhere) is
rejected only in the main module. Imported modules — the stdlib and user
libraries — may declare instances for types they do not define (as the
`JSON` module does for `Int`, `[a]`, …). mata-ll compiles the whole
program together, so there is no cross-build incoherence for the rule to
guard against in library code; the check still catches a rogue instance
in the program's own module.

## Type operators

Infix type operators whose names begin with `:` are supported, both in
declarations — prefix (`data (:+:) a b = L1 a | R1 b`) or infix (`data
a :+: b = L1 a | R1 b`, `data (f :*: g) p = …`, `type a :-> b = a ->
b`, `newtype a :~> b = Nat (a -> b)`) — and in use (`f :+: g`, or
the prefix `(:+:) f g`), grouping by the fixity declared for the type the operator names in the
using module's scope (as for value operators, with the same error for
two operators of one precedence that do not chain). So is a name in
backticks, as in GHC: a type constructor (``Int `Either` Bool``,
``a `M.Map` b``) or a type variable (``a `f` b``), in use and in the
head of a `data` or `type` declaration (``data a `Pair` b = …``), with
the fixity declared for the name (``infixr 5 `Pair` ``; a variable has
the default, infixl 9). This exists chiefly for the generic
representation combinators (`:+:`, `:*:`). Non-`:` symbolic type
operators (a `TypeOperators`-style `data a + b`) are not supported, and
a class is declared in prefix form.

## Strictness annotations: `~p`, `!p` and `!T` as in GHC; `UNPACK` and `StrictData` are not

Lazy patterns (`~p`, Haskell 2010 §3.17), strict constructor fields
(`!T`, §4.2.1, in positional, record and GADT-syntax declarations) and
bang patterns (`!p`, which GHC's default language GHC2021 enables) have
GHC's meaning, and `!`/`~` are told from the operators of the same
spelling by GHC's whitespace rule (a prefix occurrence is the
annotation; `a ! b` and `a!b` are the operator). What is narrower:

- `{-# UNPACK #-}` on a strict field is ignored with the warning every
  pragma gets. Why: it asks for a representation (the field's contents
  stored inline in the constructor), and a mata-ll value's
  representation is the host's — a Lua table of fields; the field stays
  strict, which is all a program can observe.
- The extensions `StrictData` and `Strict` do not exist, so a field is
  lazy unless flagged and `~T` on a field is rejected, as GHC rejects it
  without `StrictData` ("Lazy field annotations (~) are disabled").
- A failed lazy match raises GHC's text, `Non-exhaustive patterns in
  Just x`, without the source span GHC puts in front (the convention of
  every match failure here, see "Error handling is string-based").
- That a field is strict is not yet used when it is READ: matching `P a
  b` still reads `a` through the general force (which returns an
  evaluated value as it is). Results are the same; a strict field saves
  the thunk at construction, not the check at the match.

A lazy pattern in a loop keeps what GHC keeps — a chain of unevaluated
selectors when each iteration passes the lazily matched parts on (`go
~(a, b) n = go (a, b) (n - 1)`) — and such a chain meets the fixed Lua
stack sooner than GHC's growable one ("Deep thunk chains crash sooner",
above).

## Incomplete matches: GHC's list, as an error, with seven differences

A match that leaves a constructor out is a compile error where GHC
warns (`-Wincomplete-patterns`), and the error names the missing
patterns as GHC's warning does — the same patterns, in the same order,
spelled the same (CAVEATS.md, "Non-exhaustive patterns are rejected at
compile time", describes the check; `typechecker/coverage.rs` computes
the list by GHC's own method). GHC prints the patterns below each other
(and breaks one that does not fit its line); the message here is one
line, the patterns joined by `, `, the `...` that ends a list of more
than four included. Where the two differ:

- **Guards.** An equation or alternative counts as covering what its
  patterns match, whatever its guards — boolean, pattern or `let`. GHC
  follows the guards: a value a guard may refuse is in its list (`f
  (Just x) | x > 0 = x`: GHC `Nothing`, `Just _`; mata-ll `Nothing`),
  and a guard it can see through is not (`| otherwise`, `| True`, a
  pattern guard that cannot fail such as `| (a, b) <- e`, `| let y =
  e`). So mata-ll's list is GHC's without the patterns that only a
  failing guard leaves, and a match whose guards all may fail but whose
  patterns cover the type is accepted without a diagnostic where GHC
  warns.
- **Literals.** A match is not rejected for the values its number or
  string literals leave out; it gets a warning, whose list is GHC's
  (`Rect _ p _ where p is not one of {0}`). When such a match is
  rejected for a constructor, its list is GHC's complete one, literal
  gaps included.
- **Strings.** GHC's `String` is a list of characters and its checker
  spells a string literal as one: `f "a" = …` leaves `[]`, `(p:_) where
  p is not one of {'a'}` and `('a':_:_)`. mata-ll's string is atomic:
  the same match leaves `p where p is not one of {"a"}` — the form GHC
  gives a literal of a type that is no list —, and a case without
  alternatives at `String` leaves `_` (GHC: `[]`, `(_:_)`).
- **Fractional literals.** GHC repeats a fractional literal as the
  source spelled it (`1.50`, `1e3`); mata-ll writes the value as `show`
  does (`1.5`, `1000.0`).
- **What is not checked.** A lambda over a pattern and a pattern
  binding are not under the check (GHC: `-Wincomplete-uni-patterns`,
  which `-Wall` turns on); both fail at run time for a value they do
  not match. Every function definition is checked — a local function
  of a `where`, `let` or do-`let` group exactly like a top-level one,
  with GHC's list ("In an equation for 'go'").
- **Precision.** Coverage that rests on a GADT's index in a nested
  pattern or across columns is not decided: a constructor of an
  index-refined type that a row matches counts as covering every value
  it heads. (A constructor that cannot build a value of the scrutinee's
  type is not asked for, also below a constructor: `Just (GB _)` is not
  missing from a match on a `Maybe (G Int)`.) In the other direction,
  GHC's checker gives up exactness on a match that splits into more
  than thirty cases (`-fmax-pmcheck-models`) and may then list a
  pattern the match covers; mata-ll's list is exact at every size. Up
  to 256 cases it is the list GHC prints with that limit raised; past
  that it names values in the order of the types' declarations, column
  by column, which need not be GHC's selection. A type that is empty
  only through a strict field or a newtype counts as inhabited ("Types
  without constructors", below).

A constructor is named as its module declares it, like every name in a
diagnostic here; GHC writes a name that is not in scope unqualified with
its qualifier (`S.Circle _` under `import qualified Shapes as S`,
`Main.Just _` for a `Just` of the program's own).

## Types without constructors and the empty case: as in GHC, with four gaps

`data Void`, `data Proxy a` and phantom indices (`data Open; data
Closed; newtype Door s = Door Int`) are declared, exported, used as
type arguments and given instances as in GHC, and `case v of {}`
(GHC's EmptyCase, in its default language; with layout, a `case v of`
whose next line is not indented past the enclosing block) eliminates a
value of such a type at any result type, evaluating it. The derived
`Show`, `Eq`, `Ord` and `Functor` of such a type are GHC's
(EmptyDataDeriving): `show` and `fmap` evaluate the value, `==` is
`True` and `compare` is `EQ` without looking at either operand, and
`Enum`/`Bounded` are rejected. `deriving (LuaDict)` is rejected too: a
type without constructors has no Lua form. Four things differ:

- A case without alternatives on a type that HAS values is a compile
  error ("Non-exhaustive patterns in case expression … missing patterns
  for Nothing, Just _"), where GHC warns (`-Wincomplete-patterns`) and
  the program fails at run time. This is the posture of every
  incomplete match here (CAVEATS.md, "Non-exhaustive patterns are
  rejected at compile time").
- Whether the empty alternative list covers a type is decided by the
  type's OWN constructors: a type declared without any, or a GADT index
  no constructor returns (`case (g :: G Int) of {}` when `G`'s only
  constructor is `GB :: G Bool`). GHC's checker also looks through
  strictness — `newtype N = N Void` and `data S = S !Void` have no
  defined value either, and GHC accepts `case n of {}` at them silently;
  mata-ll reports the constructor as missing ("missing patterns for N
  _"). Match the constructor and eliminate its field: `case n of N v ->
  case v of {}`.
- `deriving (Generic)` is rejected for a type without constructors (the
  representation has no `V1`; "Generics", below), and so are `deriving
  (ToJSON)` and `deriving (FromJSON)` ("a type with no constructors has
  no JSON form"): a derived codec maps each constructor to a JSON value.
  Write the instance by hand where such a type must be a field of a
  derived codec.
- Under linear arrows the empty case consumes its scrutinee, as in GHC
  (`absurd :: Void %1 -> a`), but every OTHER `%1` variable in scope
  must still be consumed on that path: `drop :: Int %1 -> Void -> Int;
  drop n v = case v of {}` is rejected ("'n' … is consumed zero times").
  GHC accepts it — a case with no alternative has no branch that could
  fail to consume `n`. The usage checker counts consumptions per path
  and has no notion of a path that cannot be taken (CAVEATS.md, "Linear
  (`%1`) checking rejects conservatively").

`\case` (GHC's LambdaCase, not in its default language) is not part of
the language, so there is no `\case {}`.

## Operators cannot begin with `@`

Two small syntactic gaps against Haskell 2010's grammar:

- The lexer treats every `@` as the as-pattern marker (`xs@(x:rest)`),
  so an operator symbol beginning with `@` (GHC-legal spellings like
  `@@`) cannot be lexed. Operators may *contain* `@` after another
  operator character (`<@>`). Why: as-patterns bind `@` tightly between
  a variable and a pattern with no spaces, and giving `@` a second
  lexical life as an operator head would make `xs@(…)` ambiguous at the
  token level for very little gain — `@`-headed operators are rare even
  in GHC code.

- There is no multi-way `if` (`if | c1 -> e1 | c2 -> e2`, GHC's
  MultiWayIf, not in its default language) and, as said above, no
  `\case`: write a guarded `case () of _ | c1 -> e1 | c2 -> e2` and `\x
  -> case x of …`. A case alternative's guards and `where` block are
  Haskell 2010's and are supported in full (SPEC.md, "Case
  expressions").

Both are loud (a parse error at the exact token), not silent deviations.

Layout itself is Haskell 2010 §10.3 without a gap: every block — after
`where` (of a function, a case alternative, a class, an instance, a
GADT, a type family, the module), `let`, `do` and `of` — may be laid
out or written with `{`, `;` and `}`, the two forms nest in either
direction, and a written `;` separates the items of the innermost open
block, laid out or not (`let a = 1; b = 2 in …`, `do a; b`, `case m of
Nothing -> 0; Just n -> n`).

Every other symbol character heads an operator as in GHC, the
backslash included: `\\`, `/\`, `\/` are operator names, and a lambda's
backslash is the symbol run that is exactly `\` — so `\~(a, b) -> a`,
`\!x -> x`, `\-1 -> 0` and `f $\x -> x` are parse errors here as in
GHC (`\~`, `\!`, `\-`, `$\` are operators); write the space. The one
spelling this leaves different is the tight as-pattern over a lazy or
bang pattern, `xs@~(a, b)` / `xs@!p`: GHC reads the operators `@~` /
`@!` and rejects it, mata-ll cuts the `@` out and accepts it.

## Kinds are inferred; there are no kind annotations

mata-ll has a real kind system — data/newtype parameters, class
variables, aliases and type families all get kinds inferred from use,
every written type is kind-checked, and an instance head must match the
class variable's kind (`instance Foldable []` is well-formed,
`instance Foldable [a]` and `instance Foldable Int` are kind
errors). Differences from GHC:

- **No kind annotations or signatures.** GHC's
  `data T (f :: Type -> Type)` and standalone kind signatures do not
  exist; the kind always comes from how the parameter is used, with
  unconstrained kinds defaulting to `Type` (the same defaulting GHC
  applies without `PolyKinds`).
- **No kind polymorphism** (`PolyKinds`): a definition cannot be
  generic over kinds, and this is where mata-ll and today's GHC give
  different verdicts — GHC2021 turns `PolyKinds` on. A parameter that
  nothing in its own declaration uses at a particular kind is `forall k.
  k` in GHC and may be used at any kind, each use on its own. In mata-ll
  it has ONE kind for the whole program: kinds are solved for all type
  declarations together (and for all classes together), a parameter
  takes the kind some declaration uses it at, and `Type` if none does.
  So these compile in both:

      data P a = P
      data Q = Q (P Maybe)          -- P's parameter is Type -> Type

      data Tagged a = Tagged Int
      type Warm = Tagged 'Red       -- Tagged's parameter is a Color

      class Mark t
      class Mark t => Shaped t where shape :: t Int -> Int
      instance Mark Maybe           -- Mark's variable is Type -> Type

  and these, which GHC2021 accepts, are kind errors here — the smallest
  forms of the one rule:

      data P a = P
      f :: P Maybe -> Int           -- no declaration fixes it: Type

      data P a = P
      data Q = Q (P Maybe)
      f :: P Int -> Int             -- P's parameter is Type -> Type

      class Mark t
      instance Mark Maybe           -- no class fixes it: Type

      class Mark t
      class Mark t => Shaped t where shape :: t Int -> Int
      instance Mark Int             -- Mark's variable is Type -> Type

  The error at a parameter no declaration fixes says that GHC accepts
  the program. Where two declarations disagree, the type that is used
  keeps the kind its own body gives it and the declaration that uses it
  is reported, in whatever order they are written — as GHC reports the
  programs it rejects too (`data P a = P a` with `data Q = Q (P Maybe)`:
  the error is at `Q`).
- **Promoted data types have real kinds** (DataKinds). A parameterless
  data type promotes to a kind named after it: `data Nat = Z | S Nat`
  gives the kind `Nat` with `'Z :: Nat` and `'S :: Nat -> Nat`, and the
  builtin `Bool` promotes too (`'True`/`'False :: Bool`). An index is
  checked to be exactly that kind, so `Vec 'True Int` is a kind
  error (`'True :: Bool`, but the index has kind `Nat`) — as in GHC.
  Limitations: only *parameterless, non-GADT* data types promote (a
  parameterised type would need kind polymorphism, which mata-ll lacks —
  such a type keeps the `Type` approximation for its promoted
  constructors); and a NON-GADT phantom parameter that no declaration
  indexes defaults to `Type`, so a promoted tag in a signature cannot
  index it (`data Tagged a = Tagged Int` with `f :: Tagged 'Red -> Int`
  — GHC without `PolyKinds` rejects that too; GHC2021 accepts it by
  making the parameter kind-polymorphic). Pin the index in a declaration:
  a GADT constructor return type, as `Vec`/`Light`/`Input` do, or a type
  synonym (`type Warm = Tagged 'Red`).
- Kind errors are worded in plain language; GHC's equivalent is usually
  "Expecting one more argument to ..." or
  "Expected kind ..., but ... has kind ...".

## Closed type families reduce, but there is no real Nat kind (yet)

Closed type families reduce both on ground arguments and *symbolically
during unification* (over type variables), so type-level arithmetic like
a length-indexed `vappend :: Vec n a -> Vec m a -> Vec (Plus n m) a`
type-checks and stays sound. Differences from GHC:

- **Only closed families.** There are no open type families and no
  associated types; equations are matched top-to-bottom in one `type
  family … where` block, with GHC's rule for which equation fires: the
  first that matches, provided the argument is apart from every earlier
  equation that would give a different result.
- **Equation patterns are GHC's.** Any monotype is a pattern — a
  function type (`F (a -> b)`, `F (a %1 -> b)` for the linear arrow, `F
  (a %m -> b)` for either), a tuple, a list, an applied constructor, a
  promoted constructor, a wildcard, a variable written twice — and `f a`
  matches every type that is an application, a tuple and a function type
  included (`(Int, Bool)` is `(,) Int` applied to `Bool`, `Int -> Bool`
  is `(->) Int` applied to `Bool`). What GHC rejects in an equation is
  rejected at the declaration (a family application or a `forall` in a
  pattern, a wrong number of patterns, a result variable no pattern
  binds). The application view exists for family equations only:
  ordinary type inference does not unify `f a` with a tuple or a function
  type, and there are no instances at `(,) a` or `(->) r` (see the
  instance tables below).
- **A class at a family application needs the constraint in the
  signature**, as in GHC: `f :: a -> F a -> String; f _ y = show y` is
  "No instance for 'Show (F a)'", and `f :: Show (F a) => …` hands the
  constraint to the caller, at whose type the application reduces. A
  constructor's context may hold it too (`E :: Show (F a) => a -> F a ->
  E`: the value carries the dictionary, a match gives the constraint).
  One place GHC lets the constraint be written and mata-ll does not: an
  *instance context* (`instance Show (F a) => Show (T a)`; GHC with
  FlexibleContexts) holds constraints on type variables only, and
  `deriving` over a field of such a type is rejected as in GHC, whose
  remedy — standalone deriving with the context written out — does not
  exist here.
- **An equality with a family application waits until it can be
  decided**, as in GHC: `F a ~ Bool` is neither true nor false while `a`
  is unknown, so it is kept as a wanted, looked at again whenever a
  variable it mentions is solved, and reported only if nothing in the
  definition ever decides it ("Cannot unify 'F a' with 'Bool'", at the
  expression that needs the two to be equal, with the reason the
  application does not reduce; GHC: "Couldn't match type 'F a0' with
  'Bool'. The type variable 'a0' is ambiguous"). The order an expression
  is written in therefore does not matter: `T True :: T Int` with `data T
  a = T (F a)`, an argument of type `F a` before the argument that fixes
  `a`, `to (from x)`. What the equality leaves different from GHC:
  - *There are no equality constraints to write.* A signature cannot say
    `(F a ~ Int) => …` (it is a parse error), so an equality over a
    signature's own type variable has nobody to be handed to and is an
    error in the definition — as it is in GHC for a signature without
    that context.
  - *A GADT match gives equalities between an index and a type, not
    between a family application and a type.* Matching `GI :: G Int`
    against a scrutinee of type `G (F a)` would give `F a ~ Int` in GHC;
    mata-ll rejects the pattern ("Cannot unify 'F a' with 'Int'").
  - *A signature is not checked for ambiguity where it is written.*
    `idF :: F a -> F a` is rejected by GHC at the signature (no use can
    ever fix `a`: a family is not injective); mata-ll accepts the
    definition and rejects every use, each with the unsolved equality.
  - *A local binding stays monomorphic in a variable such an equality
    still mentions* when the binding is generalized. This is GHC's
    behaviour for a `let`/`where` binding too (GHC2021 with TypeFamilies:
    `let k = \x -> hf True x in (k (1 :: Int), k ())` with `hf :: F a ->
    a -> F a` is rejected there as well); it is listed because GHC would
    quantify a *top-level* binding without a signature over the
    equality, a binding mata-ll does not have.
- **A function type behind a family application can outrun the
  compiler's copies.** A function value is one Lua function with a
  parameter per arrow of its type, so code compiled with a type variable
  unknown cannot call, or build, a function whose type ends in `Fn a`
  when that is a function type at `a := Int` (`type family Fn a where Fn
  Int = Int -> Int`): such a use takes a copy of the enclosing function
  compiled at that type. A class method with such a result (`class C a
  where m :: a -> Fn a`) is covered — at the instance it is called at its
  full arity, and a dictionary holds it at the arity its signature shows
  — and so is a function that only moves such values around. Two programs
  GHC runs are compile errors because no copy can serve them: a function
  that calls through such a type and is used at more than 17 types where
  it is a function type (in practice a polymorphic recursion: "used at
  more than 17 distinct function-type shapes"); and such a function with
  a class context once it is past its specialization limit or
  polymorphically recursive (one dictionary-passing body serves every
  type). A third stays an error for a rarer shape: a class method that
  is *handed* a function with such a result (`m :: (Int -> Fn a) -> a ->
  Int`), when a dictionary for an instance where it is a function type
  is needed. Each error names the function or method and the type. A
  newtype around the function type in place of the family application
  avoids all of them.

## Ord covers containers structurally, like Eq and Show

`Ord` has instances for `Int`, `Integer`, `Number`, `String`,
`ByteString`, `Bool` (GHC's `False < True`), `()`, anything that derives
it — and, structurally, the compiler-owned containers: `Ord [a]`
(lexicographic), `Ord (a, b, …)` (element-wise), and `Ord (Maybe a)`
(`Nothing < Just _`), exactly GHC's derived orderings.

Every `Ord` instance — builtin, derived, or completed by the class
defaults — has GHC's seven methods, each calling the methods of the
component types that GHC's calls, with the operands in GHC's order. For a
lawful total order that is invisible. It shows where the order is partial
— a `Number` NaN is below, above and equal to nothing, while `compare`
calls it `GT` in both directions — and where a written instance's methods
disagree with each other:

- The class defaults are base 4.22's: `x <= y` asks `compare x y`, and
  `x < y = not (y <= x)`, `x > y = not (x <= y)`, `x >= y = y <= x`,
  `max x y = if x <= y then y else x`, `min x y = if x <= y then x else
  y`. An instance that defines `compare` alone therefore answers `x < y`
  by `compare y x`.
- A derived instance of a type with one to three constructors has a
  generated `<` (field by field: `compare` on every field but the last,
  the last field's own `<`) and `a <= b = not (b < a)`, `a > b = b < a`,
  `a >= b = not (a < b)`; `max` and `min` are the defaults over that
  `<=`. With four or more constructors (not an enumeration) only
  `compare` is generated and the defaults give the rest. So `data W = W
  Number` has `W nan <= W 1` `True` and `W nan < W 1` `False`, and the
  same field in a four-constructor type has them the other way round —
  as under GHC.
- `Maybe`, `Either` and the tuples are GHC's derived instances (the first
  rule), the list is base's `compare` with the defaults: `Just nan <=
  Just 1` and `(nan, 1) <= (1, 1)` are `True`, `[nan] <= [1]` is `False`
  and `[nan] < [1]` is `True`.
- `Eq` is `==` and the default `x /= y = not (x == y)` for every derived
  and builtin instance; a newtype has the wrapped type's two methods (see
  "No deriving for all classes").

`sort` and
`sortBy` are GHC 9.14.1's `Data.List` implementation (base 4.22's
`Data.OldList.sortBy`: the natural mergesort with the four-way merge,
ported clause for clause — `sort` under `(>)`, `sortBy cmp` under
`cmp x y == GT`, as base spells them), so a comparator that is no total
order yields GHC's permutation: `sort` of a NaN-bearing `[Number]`, where
`>` is never true of a NaN, and `sortBy compare` of the same list, where
`compare` says GT, print GHC's two different answers, and a comparator
that never answers EQ sorts as under GHC. They live in the Prelude like
the other list functions.

## The Prelude instance table

Every Prelude instance GHC has for a type mata-ll has, mata-ll has, with
GHC's semantics — the table below is the record of what exists, so a
missing instance is a documented gap and never a surprise. Types in
GHC's Prelude that mata-ll lacks (`Char`, `Word`, `Float`, `Double` as
a separate type, `Ratio`) have no row. mata-ll's extra types (`String`
as a primitive, `ByteString`, `HashMap`, `IORef`, `Any`) and its extra
class `Hashable` are mata-ll's own.

| Class | Instances |
|---|---|
| `Show` | `Int`, `Integer`, `Number`, `String`, `Bool`, `ByteString`, `()`, `Ordering`, `Maybe a`, `Either a b`, `[a]`, every tuple, and anything that derives it |
| `Show` (library types) | `HashMap k v` — `Data.Map`'s `Map` — and `Data.Set`'s `Set a` and `Intersection a`: containers' `fromList [...]` of the ascending entries or elements, parenthesized as an application |
| `Eq` | the same types, plus `IORef a` (reference identity, as GHC), `HashMap k v` (`Data.Map`'s `Map`) with containers' context `(Eq k, Eq v)` and `Data.Set`'s `Set a` with `Eq a` |
| `Ord` | the same types but `IORef` (see the previous section); `HashMap k v` (`Map`) with containers' context `(Ord k, Ord v)` and `Set a` with `Ord a`: `compare` of the ascending entry or element lists |
| `Read` | `Int`, `Integer`, `Number`, `Bool`, `String`, `Ordering`, `()` — GHC's grammar per type (see "`read` is GHC's lexer" below), no `Maybe`/`Either`/list/tuple/`Map`/`Set` readers (see "Classes and instances"; there is no `deriving (Read)`) |
| `Enum` | `Int` (GHC.Enum's instance: `[x ..]` ends at `maxBound`, `[x, y ..]` at the bound in its direction, and a range that reaches a bound stops there — `eftInt` exits on equality before it increments, `efdtInt` against `y - delta`), `Integer`, `Number` (GHC's `Enum Double`: `fromEnum` truncates, the ranges are base's `numericEnumFrom` family), `Bool`, `Ordering`, `()`, and derived enumerations — every stepped range takes GHC.Enum's direction: upward iff the second element is not below the first, so `[x, x .. y]` is infinitely many `x` when `x <= y` and `[]` otherwise |
| `Bounded` | `Int`, `Bool`, `Ordering`, `()`, tuples up to the 15-tuple, and derived enumerations and single-constructor products |
| `Num` | `Int`, `Integer`, `Number` |
| `Real` | `Int`, `Integer`, `Number` |
| `Integral` | `Int`, `Integer` |
| `Fractional` | `Number` |
| `Semigroup` | `String`, `[a]`, `Ordering`, `()`, `Maybe a` (with `Semigroup a`), `Either a b`, `IO a` (with `Semigroup a`), tuples of two to five components (componentwise), `Map k v` and `Set a` (union; `Hashable` on the key where containers has `Ord`), `Intersection a` — not `a -> b`, which GHC has (see "Classes and instances") |
| `Monoid` | the same types but `Either a b` and `Intersection a`, as in GHC (`Maybe a` needs only `Semigroup a`) |
| `Functor` | `[]`, `Maybe`, `Either e`, `IO`, `ST s`, `LuaIO s`, the tuple constructors `(,) a` to `(,,,,,,) a b c d e f` (over the last component), `Map k` (with `Hashable k`) — not `(->) r`, which GHC has |
| `Applicative`, `Monad` | `[]`, `Maybe`, `Either e`, `IO`, `ST s`, `LuaIO s`, and the writer instances of `(,) a`, `(,,) a b` and `(,,,) a b c` with `Monoid` on the leading components — not `(->) r`, which GHC has |
| `MonadFail` | `[]`, `Maybe`, `IO`, `LuaIO s` |
| `Foldable` | `[]`, `Maybe`, `Either e`, `(,) a`, `Map k`, `Set` |
| `Traversable` | `[]`, `Maybe`, `Either e`, `(,) a`, `Map k` (with `Hashable k`) |
| `Hashable` (mata-ll) | `Int`, `Number`, `String`, `Bool`, `ByteString`, and tuples, lists and `Maybe` of them |

`Floating`, `RealFrac` and `RealFloat` do not exist as classes:
`sqrt`, `floor`, `truncate` and the rest are plain functions on
`Number` (see "Numeric typeclasses"). `Enum Number`'s `fromEnum` on a
value outside the Int range or on `NaN`/`Infinity` is whatever
`truncate` yields for it (GHC's result is implementation-defined too).
The `Enum ()` error texts (`succ ()`, `pred ()`, `toEnum 1 :: ()`)
follow mata-ll's derived instances ("succ: already at maxBound for
()") rather than base's "Prelude.Enum.().succ: bad argument".

A derived instance is checked as GHC checks it: `deriving (Ord)` needs
an `Eq` instance for the type, a derived `Show`, `Eq`, `Ord` or
`Bounded` needs the class at every field type, and a derived `Functor`
needs `Functor` at every type constructor a field maps through — a
written instance anywhere in the module, a derived one, or a structural
one all count.
What is missing is reported at the data declaration, naming the
deriving clause, the constructor, the field type and the instance to
add.

## `read` is GHC's lexer, over bytes

`read` at `Int`, `Integer`, `Number`, `Bool`, `String`, `Ordering` and
`()` is GHC.Read over Text.Read.Lex, one reader shared by the seven
instances: optional
surrounding white space; any number of matched parenthesis layers, each
allowing white space inside; for a number GHC's `readNumber` — an
optional `-` lexeme (never `+`), white space, then one number lexeme:
decimal digits, `0x`/`0X` hex, `0o`/`0O` octal, `0b`/`0B` binary, and
at `Number` a fraction only when the dot is followed by a digit and an
exponent only when `e`/`E` and an optional sign are followed by a digit
(`.5`, `5.`, `1.e3`, `1e`, `1_000` are no parse, as in GHC), plus the
identifiers `NaN` and `Infinity`; `True`/`False` at `Bool`; one Haskell
string literal at `String` with `lexLitChar`'s escape set (`\n`, `\t`,
`\\`, `\"`, `\'`, `\a` `\b` `\f` `\r` `\v`, decimal `\NNN`,
`\xHH`/`\XHH`, `\oOOO`/`\OOOO`, `\^@` .. `\^_`, the named ASCII
escapes `\NUL` .. `\DEL` and `\SP` with `\SOH` winning over `\SO`,
the empty escape `\&`, and string gaps); the identifiers `LT`, `EQ` and
`GT` at `Ordering`; the two lexemes `(` and `)` at `()`, white space
allowed between them. Anything else, and anything
left over, is `Prelude.read: no parse`. A fraction or an exponent is no
parse at `Int` and `Integer` (`read "1e3" :: Int` fails, as in GHC);
`Int` narrows the exact integer like GHC's `fromInteger` (modulo 2^64
on a host with 64-bit integers; on LuaJIT, whose `Int` is a double, the
nearest double — the documented 2^53 window); `Number` is the correctly
rounded double of the exact decimal, with GHC's placement rule for an
exponent beyond the range (`1e400` is `Infinity`, `1e-400` is `0.0`,
`-1e-400` is `-0.0`, a mantissa of zeros is zero whatever its
exponent); `read (show x) == x` at every one of the seven types.

Two consequences of byte strings (see "Strings and ByteStrings"): a
numeric escape above `\255` is no parse, because a byte string has no
cell for the Char GHC would read (`read "\"\\256\""` is `"\256"` in
GHC) — `show` never emits one, so every shown string reads back; and
white space is `isSpace` over bytes — space, `\t` `\n` `\v` `\f`
`\r` and byte 0xA0 (U+00A0 under the Latin-1 reading `show` uses) —
so a UTF-8-encoded Unicode space (U+1680, U+2000 ..) around a lexeme is
no parse where GHC's `[Char]` skips it.

## Every builtin class carries GHC's defaults; `showList` is absent

Every builtin class has GHC's default methods (base 4.21), so an
instance that gives GHC's minimal complete definition is complete here
too, and one that gives less is warned about at the instance
declaration, as under `-Wmissing-methods` (the warning is on by
default here). The minimal definitions are GHC's:

| class | minimal definition | defaults |
|---|---|---|
| `Eq` | `==` or `/=` | each through the other |
| `Ord` | `compare` or `<=` | the other five, `max`, `min` |
| `Show` | `showsPrec` or `show` | each through the other |
| `Num` | `+`, `*`, `abs`, `signum`, `fromInteger`, and `negate` or `-` | `negate x = 0 - x`, `x - y = x + negate y` |
| `Fractional` | `fromRational`, and `recip` or `/` | `recip x = 1 / x`, `x / y = x * recip y` |
| `Integral` | `quotRem`, `toInteger` | `quot`, `rem`, `div`, `mod`, `divMod` over `quotRem` |
| `Real` | nothing (no `toRational`: no `Rational`) | — |
| `Enum` | `toEnum`, `fromEnum` | `succ`, `pred` and the four ranges through `Int` |
| `Bounded` | `minBound`, `maxBound` | — |
| `Functor` | `fmap` | `x <$ m = fmap (const x) m`; `<$>` (a method here, see below) |
| `Applicative` | `pure`, and `<*>` or `liftA2` | each through the other; `a1 *> a2 = (id <$ a1) <*> a2`, `(<*) = liftA2 const` |
| `Monad` | `>>=` | `>>`, `return = pure` |
| `Foldable` | `foldMap` or `foldr` | each through the other, and base's default for the other fifteen (see "Foldable and Traversable are GHC's classes") |
| `Traversable` | `traverse` or `sequenceA` | each through the other (`traverse f = sequenceA . fmap f`, `sequenceA = traverse id`); `mapM = traverse`, `sequence = sequenceA` |
| `Semigroup` | `<>` | `stimes` (repeated squaring; a multiplier below 1 is the error `stimes: positive multiplier expected`) |
| `Monoid` | `mempty` or `mconcat` | `mempty = mconcat []`, `mappend = (<>)`, `mconcat = foldr mappend mempty` |
| `MonadFail` | `fail` | — |
| `Read` | `read` | — |

Where GHC's minimal definition offers a method mata-ll does not have,
only the other half exists: `Semigroup` has no `sconcat` (it takes a
`NonEmpty`, a type mata-ll does not have), so `<>` is required where GHC
takes `(<>) | sconcat`; `Read` has `read` alone where GHC has `readsPrec
| readPrec`; `Real` requires nothing (no `toRational`). The method sets,
method by method, are the table `mllc/src/ghc_classes.tsv` (see "Classes
and instances"). A `{-# MINIMAL #-}` pragma in a source class is
not read (every pragma is dropped with a warning): a source class gets
GHC's rule for a class without the pragma, every method that has no
default is required, and a class whose methods default through each
other accepts an instance giving neither, silently, as GHC does.

An instance that leaves a required method out is still accepted, as
GHC accepts it, with the warning: a use of a method that has no default
is a compile error here ("No instance for 'fmap' on type 'Box'",
naming the instance) where GHC compiles it and fails at run time — a
use inside another default of the same instance counts (the defaults of
`<$>` and `<$` call `fmap`, so a `Functor` instance without `fmap` is
rejected whether or not the program maps); a
mutual pair with neither half given (`negate`/`-`, `==`/`/=`,
`show`/`showsPrec`, `<*>`/`liftA2`, `foldMap`/`foldr`,
`traverse`/`sequenceA`, …) recurses between the two
defaults at the first use, under GHC and here alike (GHC's run
exhausts its stack; a Lua run reports a stack overflow).

`Eq`'s `/=`, `Ord`'s seven and `Show`'s pair were the first to carry
their defaults; `Show` also has the Prelude's `ShowS`, `shows`,
`showString` and `showParen`, so a hand-written `showsPrec d x =
showParen (d > 10) …` behaves as under GHC: a derived `Show` shows a
positional field at precedence 11 through the field type's own
`showsPrec` (`Just x` likewise), so a precedence-aware instance decides
its own parentheses and a `show`-only instance is never parenthesized —
`Just (Raw 3)` prints `Just Raw 3`, as in GHC. The builtin, derived and
structural instances' `showsPrec` apply GHC's rule (a negative number is
parenthesized above precedence 6, a constructor application — record
syntax included — at 11), and evaluate the precedence where GHC's do:
never for a nullary constructor, a `Bool`, a `String`, a list, a tuple
or a non-negative `Number`; always for an `Int` or `Integer`.

`showList` does not exist: in GHC it serves one purpose, letting `[Char]`
render as a string literal, and mata-ll's `String` is a primitive type
(see "Strings and ByteStrings"). A record field and a list element are
shown with `show` rather than `showsPrec 0`; the two coincide for every
lawful instance.

## Classes and instances

A class the library defines under a GHC class's name has GHC's method
set, GHC's defaults and GHC's minimal complete definition, and a type it
defines under a GHC type's name has the instances base and containers
give it — for everything mata-ll can express. Two tables generated from
the installed GHC (`ghci :info`; base 4.22, containers 0.8) state this
row by row, beside the export table of the next section and written by
the same generator (`mll-tests/regenerate-ghc-tables.py`):
`mllc/src/ghc_classes.tsv` (18 classes: every method, superclass and
minimal definition) and `mllc/src/ghc_instances.tsv` (205 instances of
those classes at the types mata-ll has). The test suite holds the
compiler's class registry and the library's instances to them in both
directions (`mll-tests/tests/run_mll/ghc_exports.rs`): a present method
can be defined by an instance and used at its type, a minimal definition
is complete without a warning and warned about when withheld, a present
instance resolves under exactly its row's context, and an omitted one is
absent.

**Methods.** Of GHC's 82 methods of the 18 classes, 75 are methods here
at GHC's type (`fromRational` at `Number -> a`, for want of `Rational`).
The seven that are not:

| Method | Reason |
|---|---|
| `Show`: `showList`. `Read`: `readsPrec`, `readList` | No `Char` type: a `String` is not a list of characters, and `ShowS`/`ReadS` over a list type's elements are built from the characters |
| `Read`: `readPrec`, `readListPrec` | No type `ReadPrec` |
| `Real`: `toRational` | No type `Rational` |
| `Semigroup`: `sconcat` | No type `NonEmpty` |

Four methods are mata-ll's own: `read` (the one method of `Read`; see
"`read` is GHC's lexer, over bytes"), `<$>` of `Functor` (a plain
function in GHC; a method here so that it dispatches like `fmap`, with
the default `fmap`), and `list_traverse` of `Applicative` and
`list_foldMap` of `Monoid`, the list instances of `traverse` and
`foldMap` selected by the applicative and by the monoid (see "Foldable
and Traversable are GHC's classes").

**Instances.** 181 of the 205 exist, seven of them with `Hashable` on
the key where containers has `Ord` or no context (`Semigroup` and
`Monoid` of `Map k v` and `Set a`, `Semigroup (Intersection a)`,
`Functor (Map k)`, `Traversable (Map k)`). The 24 that do not:

| Instances | Reason |
|---|---|
| `Functor ((->) r)`, `Applicative ((->) r)`, `Monad ((->) r)`, `Semigroup (a -> b)`, `Monoid (a -> b)` | A function type has no class instances: a compiled function has a fixed number of parameters, and a method that returns a function by its instance would hide that number from its caller (see "Function-typed type variables"). Write the composition or the pointwise combination out |
| `Read` of `Maybe a`, `Either a b`, `[a]`, the tuples, `Map k e`, `Set a` | `Read` has the one method `read`: without `readsPrec` the reader of a compound type cannot be built from its components' readers |

A program that needs one of these gets "No instance for …" with a note
that names GHC's instance and gives the reason of its row. (A class over
type constructors at a function — `fmap (+ 1) f` — fails one step
earlier, since a function type is not an application `f a` to unify
with: "Cannot unify 'a b' with 'c -> c'", with the same note.)

A tuple constructor may be written bare or partially applied where a
type constructor is expected — `instance C ((,) a)`, `(,) a b` for `(a,
b)` — up to the 15-tuple; a class over a container's element type meets
a tuple as its constructor applied to all components but the last.

`Data.Set`'s `Set` is a type of its own, as in containers (it used to be
a synonym of `HashMap a Bool`, which would have folded over the `True`s),
and `Data.Map`'s `Map` is the `HashMap` type itself: `HashMap k v` and
`Map k v` are one type with one set of instances, containers'. So `show`
of a `HashMap` is `fromList [(1,"a"),(2,"b")]` (it used to be `{1 ->
"a", 2 -> "b"}`).

## The GHC-named library modules

A library module that carries the name of a GHC module — `Prelude`,
`Data.List`, `Data.Maybe`, `Data.Foldable`, `Data.Traversable`,
`Control.Monad`, `Data.IORef`, and containers' `Data.Map` and `Data.Set` —
exports what that GHC module exports (base 4.22 and containers 0.8, the
versions GHC 9.14 ships), for everything mata-ll's type system and data
representation can express, with GHC's types and GHC's semantics. So
`import Data.List (sort, nub, (\\))`, `import Data.Maybe (Maybe(..))` and
`M.intersectionWith` mean what they mean under GHC. The table behind this
is `mllc/src/ghc_exports.tsv` — one row per entity GHC's module exports,
generated from the installed GHC, each marked present or omitted with its
reason — and the test suite holds the library to it in both directions
(`mll-tests/tests/run_mll/ghc_exports.rs`). An import of an omitted name
is an error whose note gives the reason.

**What is omitted, and why.** Of the 702 entities the nine GHC modules
export, 621 are exported here and 81 are not:

| Reason | Module: entities |
|---|---|
| No `Char` type, and a `String` is not a list of characters | `Prelude`: `Char`, `getChar`, `putChar`, `showChar`, `showList`, and the `ReadS` parsers, which consume a `String` character by character (`ReadS`, `reads`, `readsPrec`, `readList`, `readParen`, `lex`) |
| No class `Floating` | `Prelude`: `Floating`, `pi`, `exp`, `log`, `(**)`, `logBase`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `sinh`, `cosh`, `tanh`, `asinh`, `acosh`, `atanh` (the `Number`-typed functions of `LMath` cover most; `sqrt` is in the Prelude at `Number`) |
| No class `RealFrac` | `Prelude`: `RealFrac`, `properFraction` (`floor`, `ceiling`, `truncate`, `round` exist at `Number -> Int`) |
| No class `RealFloat` | `Prelude`: `RealFloat`, `floatRadix`, `floatDigits`, `floatRange`, `decodeFloat`, `encodeFloat`, `exponent`, `significand`, `scaleFloat`, `isNaN`, `isInfinite`, `isDenormalized`, `isNegativeZero`, `isIEEE`, `atan2` |
| No such type | `Prelude`: `Double` (the one floating type is named `Number`), `Float`, `Word`, `Rational` (and `toRational`, `realToFrac`, which go through it), `IOError` (and `ioError`, `userError`: errors are strings). `Data.List`: `inits1`, `tails1` (`NonEmpty`). `Data.Set`: `intersections` (`NonEmpty`). `Data.Map`: `argSet`, `fromArgSet` (`Arg`) |
| Handle-based file and stream I/O with lazy input and `IOError` | `Prelude`: `getContents`, `interact`, `readFile`, `writeFile`, `appendFile` (see "No lazy I/O"; `LIO` is the host's file interface) |
| No class `Alternative` / `MonadPlus` | `Data.Foldable`: `asum`, `msum`. `Control.Monad`: `MonadPlus`, `mzero`, `mplus`, `mfilter`, `msum` |
| The host has nothing to build it on | `Data.IORef`: `mkWeakIORef` |
| It exposes containers' balanced tree | `Data.Map`: `splitRoot`, `valid`. `Data.Set`: `splitRoot`, `valid`, `showTree`, `showTreeWith` |
| Its result needs a key type that is not `Hashable` | `Data.Set`: `powerSet` (a set of sets), `disjointUnion` (a set of `Either`) |

**Where a type is not GHC's.** 80 of the exported entities have a type
that differs from GHC's, in one of these ways:

- **The key class of `Data.Map` and `Data.Set` is `Hashable`, where
  containers has `Ord`** (read every `Ord k` of containers as
  `Hashable k`; see "HashMap, Data.Map, and Data.Set" for the class). And
  71 functions carry `Hashable k` where containers has no constraint, or
  only `Eq k`: every function that builds a map or set from entries
  (`M.map`, `M.filter`, `M.mapWithKey`, `M.partition`, `M.take`,
  `M.deleteMin`, `M.fromDistinctAscList`, `M.keysSet`, `M.fromSet`,
  `S.singleton`, `S.filter`, `S.mapMonotonic`, `S.cartesianProduct`, ...).
  Building needs the key type's encoder, which is the class's evidence; a
  map carries its key order but not its encoder. (A primitive that builds
  a map with the encoder of an existing one would remove the constraint;
  there is none yet.) The functions that only read — `M.foldr`, `M.keys`,
  `M.elemAt`, `M.lookupMin`, `S.toList`, ... — need no constraint, as in
  containers. The ordered queries (`lookupLT`, `lookupGE`, `split`,
  `lookupIndex`, ...) need no `Ord` either: the order is the map's own
  ascending enumeration, which is the key type's `compare`.
- **`sqrt`, `floor`, `ceiling`, `truncate`, `round` are fixed at
  `Number`** (`Number -> Number`, `Number -> Int`), and `fromRational`
  takes a `Number`, for want of the `Floating` and `RealFrac` classes and
  the `Rational` type.
- **`(^)` and `(^^)` take an `Int` exponent.**
- **`Control.Monad.guard` is `Bool -> [()]`**, the list instance of GHC's
  `Alternative f => Bool -> f ()`.

Everything else is at GHC's type: `find`, `maximumBy`, `minimumBy`,
`mapAccumL`, `mapAccumR` and the rest of `Data.Foldable` and
`Data.Traversable` work on any `Foldable` or `Traversable`; `void` is
`Functor f => f a -> f ()`; `filterM`, `replicateM`, `zipWithM` and
`mapAndUnzipM` need only `Applicative`.

**Where the definition is not GHC's, with the same results.**
`genericLength` accumulates from the left with every partial sum forced
(GHC's right-nested sum, as its rewrite rules turn it at `Int` and
`Integer`), which is the same number for every `Num` with a strict `+`.
`lines` and `words` are scans of the byte string: `words` splits at the
six ASCII white-space characters, so the Unicode spaces GHC's `isSpace`
also accepts (U+00A0, U+2003, ...) are ordinary bytes of a word.
`readIO` fails when its action runs, with `read`'s error string
(`Prelude.read: no parse`) where GHC raises the IOError `user error
(Prelude.readIO: no parse)`. `(^^)` computes its reciprocal as `1 / p`,
the class default of `recip`.

**Laziness and the Lua stack.** The functions are base's definitions and
as lazy as base's — `take 3 (nub (cycle [1, 2, 3]))`, `take 4 (snd
(mapAccumL f 0 [1 ..]))` and `map (take 3) (take 4 (permutations [1 ..]))`
are what they are under GHC — and they run on a list of 10^5 elements in
bounded Lua stack (`mll-tests/tests/cases/ghc_exports_deep.mll`), with
the exceptions the laziness itself brings (see "Deep thunk chains crash
sooner"): the final state of `mapAccumL`/`mapAccumR` under a function
that is strict in the state is a chain of one suspended step per element,
as is a lazily accumulated state of `mapAccumM`; `transpose` of very long
rows nests one suspension per row element when the rows are skipped
rather than consumed in order; and `traverse_`, `for_`, `sequenceA_`,
`replicateM_` and `zipWithM_`, which need only `Applicative` and so
cannot loop through a bind, run flat at IO but nest one force per element
at Maybe and Either, whose `*>` hands back its second argument: 10^5
elements complete on Lua 5.4 and 5.5 and exhaust LuaJIT's stack (`mapM_`,
`forM_` and `sequence_`, which have a bind to loop through, are flat at
all three).

**Names that are not GHC's.** The eight modules with an export list
export nothing GHC's module does not (`Data.List` no longer exports
`append` and `break'`: write `(++)` and `break`; `Data.Map` no longer
exports `values`: it is `elems`). The Prelude has no export list and
provides, beyond GHC's Prelude: `when`, `sort`, `sortBy` and `foldl'`
without an import, `assert`, `try`/`catch`, the `read_Int` family, the
`HashMap`, `STArray` and `IORef` primitives, `Number`, `Any`,
`ExitValue`, `stimes` (the `Semigroup` method, which GHC exports from
`Data.Semigroup` and `Data.List.NonEmpty` only), the monoids the
`Foldable` defaults fold in (`FoldEndo`, `FoldMax`, `FoldMin`, `FoldSum`,
`FoldProduct`, `FoldAny`, `FoldAll` and their accessors), and the
instance functions the compiler dispatches to (`fmap_Maybe`,
`enumFromTo_Int`, ...). A program's own definition of any
of these names wins over the Prelude's, under the rule for every Prelude
name (see "Every module has its own scope"): a definition at another type
is the program's own function; a copy of a Prelude function at the same
type (`unwords`, `unlines`, `readIO`, ... for a program that wrote its
own while the Prelude lacked them) is rejected with the fix — delete the
copy, or `import Prelude hiding (unwords)`; and a name the Prelude's own
code uses can be redefined only with `import Prelude hiding`. `read` is
such a name now (`readIO` uses it).

## The Prelude: GHC's, for what mata-ll can express

The auto-imported `Prelude` (`lib/Prelude.mll` plus a few compiler
builtins) carries every GHC Prelude entity mata-ll can express, at GHC's
definitions; what is absent is listed, with its reason, under "The
GHC-named library modules" above. The list functions it provides without
any import are:

    map  filter  foldl  foldr  foldr1  foldl1  length  reverse  head  tail
    elem  notElem  take  drop  splitAt  takeWhile  dropWhile  span  break
    zip  zip3  zipWith  zipWith3  unzip  unzip3  concat  concatMap
    null  last  init  replicate  iterate  repeat  cycle
    scanl  scanl1  scanr  scanr1  and  or  any  all  sum  product  lookup
    lines  words  unlines  unwords

together with `either`, `maybe`, `curry`, `uncurry`, `asTypeOf`, `until`,
`subtract`, `gcd`, `lcm`, `(^)`, `(^^)`, `($!)`, `(=<<)`, `(<$)`,
`sequence_`, `errorWithoutStackTrace`, `readIO`, `readLn`, the type
`FilePath` and the monadic/Foldable family (`mapM`, `mapM_`, `sequence`,
`when`, …).

`Data.List` (explicit `import Data.List`) exports GHC's `Data.List`: the
Prelude's list functions again, and `sort`, `sortOn`, `sortBy`, `insert`,
`insertBy`, `nub`, `nubBy`, `delete`, `deleteBy`, `deleteFirstsBy`,
`(\\)`, `union`, `unionBy`, `intersect`, `intersectBy`, `group`,
`groupBy`, `find`, `partition`, `maximumBy`, `minimumBy`, `intersperse`,
`intercalate`, `transpose`, `subsequences`, `permutations`, `inits`,
`tails`, `isPrefixOf`, `isSuffixOf`, `isInfixOf`, `isSubsequenceOf`,
`stripPrefix`, `dropWhileEnd`, `uncons`, `unsnoc`, `singleton`,
`compareLength`, `(!?)`, `elemIndex`, `elemIndices`, `findIndex`,
`findIndices`, `unfoldr`, `mapAccumL`, `mapAccumR`, `scanl'`, `iterate'`,
`foldl1'`, the zips and unzips up to seven lists, and the `generic…`
family. Which element wins is base's: `maximumBy` keeps the last of
equal maxima and `minimumBy` the first of equal minima; `nubBy`,
`deleteBy`, `unionBy`, `intersectBy` and `insertBy` call their relation
with base's argument order.

Other bundled modules, also explicitly imported: `Data.Map`, `Data.Set`,
`Data.Maybe`, `Data.Foldable`, `Data.Traversable`, `Control.Monad`,
`Data.IORef`, `ByteString`, plus
`LString`, `LMath`, `LIO`, `LIOLinear` (linear `%1` file handles, in
the style of linear-base's `System.IO.Resource`), `LOS`, `LBit`,
`JSON`, `Regex`. There is no `Data.Char` (there is no `Char` type —
see above).

The lazy list functions stream properly over infinite lists, so e.g.
`takeWhile (< 100) [1 ..]` and `take 10 (filter even [1 ..])` terminate.
They are GHC's definitions clause for clause, so a partial list is
demanded exactly as far as GHC demands it: `take 1 (scanl (+) 0
undefined)` is `[0]` (the seed is emitted before the list is matched, so
`let ps = scanl (+) 1 ps in take 4 ps` ties its knot), `take 1
(intersperse 0 (1 : undefined))` is `[1]`, `span p undefined` and `span
(\_ -> undefined) [1]` raise (the list is matched and `p x` decided
before the pair exists) while `take 2 (fst (span even (2 : 4 :
undefined)))` is `[2, 4]`, and `foldl'` forces the incoming accumulator at
every element — the seed too, whenever the structure is non-empty —
through the list instance, the Maybe/Either instances and the class
default alike (`foldl' (\_ x -> x) undefined [1]` and `... (Just 1)`
raise, `foldl' (\a _ -> a) 0 [undefined]` is `0`). `span` runs its
predicate once per element and hands back the list's own suffix as the
remainder, as GHC's does.

## Control.Monad: GHC's, without MonadPlus

`Control.Monad` exports GHC's `Control.Monad` — the classes `Functor`,
`Monad` and `MonadFail`, the Kleisli arrows `(>=>)` and `(<=<)`,
`forever`, `void` (over any `Functor`, as in GHC), `join`, `when`,
`unless`, `filterM`, `foldM`, `foldM_`, `replicateM`, `replicateM_`,
`zipWithM`, `zipWithM_`, `mapAndUnzipM`, `liftM` to `liftM5`, `ap` and
`(<$!>)` — at GHC's types and definitions. mata-ll has no `Alternative`
or `MonadPlus` class, so `mzero`, `mplus`, `msum` and `mfilter` are
absent and `guard` is fixed at the list instance (`Bool -> [()]`). For
the Maybe spelling write `if c then Just () else Nothing`.

## Foldable and Traversable are GHC's classes

`Foldable` has GHC's seventeen methods (`fold`, `foldMap`, `foldMap'`,
`foldr`, `foldr'`, `foldl`, `foldl'`, `foldr1`, `foldl1`, `toList`,
`null`, `length`, `elem`, `maximum`, `minimum`, `sum`, `product`), GHC's
minimal definition `foldMap | foldr` and base's default for each;
`Traversable` has GHC's four (`traverse`, `sequenceA`, `mapM`,
`sequence`; minimal `traverse | sequenceA`); `Functor` has `fmap` and
`<$`. An instance may define any of them, and one that gives `foldMap`
alone, `foldr` alone or `sequenceA` alone is complete. Each default
calls the method base's default calls — `sum`, `product`, `maximum` and
`minimum` the instance's `foldMap'`, `elem` and `fold` its `foldMap`,
`length` its `foldl'`, `toList` and `null` its `foldr` — so an instance
that defines one method changes exactly the methods it changes under
GHC. The instances are base's and containers': `[]`, `Maybe`, `Either
e`, the pair `(,) a` (a container of its second component: `length (x,
y)` is 1, `fmap (+ 1) ("a", 2)` is `("a", 3)`), `Data.Map`'s `Map k`
(over the values, in ascending key order) and, for `Foldable`,
`Data.Set`'s `Set` (over the elements, ascending). `Either e` also
carries base's Functor, Applicative and Monad instances (`Left`
short-circuits), so do-notation and `mapM`/`traverse` work over it as
under GHC. What remains different:

- **`Functor (Map k)` and `Traversable (Map k)` need `Hashable k`**,
  where containers' instances have no context: they rebuild the map,
  which needs the key type's encoder (see "The GHC-named library
  modules"). `Foldable (Map k)` only reads and has none.
- **The monoids the defaults fold in are the Prelude's own.** base's
  defaults go through `Endo`, `Dual`, `Max`, `Min`, `Sum`, `Product`,
  `Any`, `All` and `First` of `Data.Monoid`/`Data.Semigroup`, modules
  mata-ll does not have; the Prelude defines them as `FoldEndo`,
  `FoldMax`, `FoldMin`, `FoldSum`, `FoldProduct`, `FoldAny`, `FoldAll`
  (and `Data.Foldable` its `First`) with base's instances. A `foldMap`
  an instance writes is called at these types exactly where base calls
  it at its own; the names are taken by the Prelude.
- **`sum`/`product` are `(Foldable t, Num a) => t a -> a`,** as in GHC
  (they used to be fixed at `Int` before the numeric classes
  were added).
- **`mapM`/`mapM_`/`sequence`/`sequence_`/`forM`/`forM_` are generic**,
  as in GHC: `mapM = traverse` and `sequence = sequenceA` at `Monad`
  (Applicative is Monad's superclass), the discarding forms fold over
  any Foldable.
- **`and`/`or`/`any`/`all`/`concat`/`concatMap` are Foldable-generic**,
  as in GHC, short-circuiting included (`any (> 3) [1 ..]` and
  `or (repeat True)` terminate).
- **The library traversals run in bounded Lua stack on long lists**:
  `mapM`/`traverse`/`sequence`/`forM` (at IO, Maybe and Either),
  `mapM_`/`sequence_`/`forM_`, `and`/`or`/`any`/`all`/`elem`/`notElem`,
  `concat`/`concatMap` (and so list comprehensions), `foldMap`/`mconcat`
  at lists and String, `unzip`/`unzip3`/`partition`/`scanr`/`scanr1`
  (each walked spine), `span`/`break` (either component of a 3·10^5
  prefix: the remainder is a tail-recursive skip over the shared
  decisions rather than GHC's chain of `zs` selectors, which `__force`
  would nest one Lua frame per element), and `Data.Set.fromList`/`union`
  complete at a million elements on Lua 5.5 and LuaJIT, with GHC's
  laziness. The list
  `traverse` dispatches on its applicative through an extra
  `Applicative` method, `list_traverse` (GHC's `foldr`/`liftA2`
  definition by default; an accumulating loop at IO, LuaIO, ST, Maybe
  and Either, where the two coincide), so a user applicative keeps GHC's
  definition and its laziness. The list `foldMap` dispatches on its
  monoid the same way, through an extra `Monoid` method, `list_foldMap`
  (`mconcat` of the mapped list by default — base's right-nested
  combination through the instance's own `mconcat`; one walk of the
  list, stopping at the deciding element, at the Bool monoids
  `any`/`all`/`or`/`and` fold in and at the First monoid of `find`), so
  those five at a list are a loop over the list with no intermediate
  list, and a user monoid keeps the default. Both names are taken by the
  Prelude. `Maybe` and `Either e` define every `Foldable` method that
  has a shorter form at a one-element structure directly (each equation
  is what its class default computes there).
- **A fold over `Either` needs the `Left` type determined.**
  `length (Right 1)` is an ambiguity error (monomorphization must pin
  the instance's type); annotate:
  `length (Right 1 :: Either String Int)`. GHC accepts the
  ambiguous form.
- **`maximum`/`minimum` are per instance, as in GHC.** At a list they
  are GHC.List's `foldl1' max` / `foldl1' min`: the Ord instance's own
  `max`/`min`, called as `max acc x`, so a tie yields the last of equal
  maxima and the first of equal minima (`max x y = if x <= y then y else
  x`), an instance's own `max`/`min` are honoured, and at `Number` a NaN
  decides by position (`maximum [nan, 1.0]` is `NaN`, `maximum [1.0,
  nan]` is `1.0`) and `maximum [0.0, -0.0]` is `-0.0`; the empty list is
  the error `Prelude.maximum: empty list`. The class default (every
  instance that does not define its own: `Maybe`, `Either e`, the pair,
  a user type) is base's fold in the `Max`/`Min` monoids, which compare
  with `>=`/`<=` and keep the FIRST of equal elements; its error is
  `maximum: empty structure`. `Map k` and `Set` have containers' own
  (`Data.Foldable.maximum (for Data.Map): empty map`, `Set.findMax:
  empty set has no maximal element`).
- **`foldl'` is in the Prelude**, as in GHC (base 4.20 and later export
  it from the Prelude); `Data.List` and `Data.Foldable` re-export it.
- **`toList`, `fold`, `foldMap'` and `foldr'` are only in
  `Data.Foldable`**, matching GHC's Prelude (which exports the class
  without these four methods), so a program's own `toList` meets no
  Prelude name, and a use without the import is "Unbound variable" with
  a note naming the module. `Data.Foldable` and `Data.Traversable`
  export GHC's modules in full but for `asum` and `msum` (see "The
  GHC-named library modules"): the class with all its methods,
  `foldlM`, `foldrM`, `traverse_`, `for_`, `sequenceA_`, `maximumBy`,
  `minimumBy`, `find`; `for`, `forM`, `mapAccumL`, `mapAccumR`,
  `mapAccumM`, `forAccumM`, `fmapDefault`, `foldMapDefault`.
- **`Semigroup` and `Monoid` have base's instances** for the types
  mata-ll has (see "The Prelude instance table" and "Classes and
  instances"): `(<>)`, `mappend`, `mempty`, `mconcat` and `stimes` work
  at `String`, lists, `Ordering`, `()`, `Maybe`, `Either`, `IO`, tuples
  of two to five components, `Map` and `Set`; the classes and the
  instances are ordinary declarations in the library. An undetermined
  `mempty` is a compile-time ambiguity error, as in GHC (see the next
  point). The `String` instance's append is the Lua string-concatenation
  primitive, because a mata-ll `String` is opaque and has no `(++)`; the
  list instance uses `(++)`. `stimes` at `stimes 0` and at a negative
  multiplier is base's per instance (`stimes 0 "ab"` is `""`, `stimes 0`
  at a type with only the default is the error `stimes: positive
  multiplier expected`).
- **Class methods carry their class constraint, including
  return-position-only methods.** A user class `class Default a where
  def :: a` behaves like GHC's: using `def` where nothing determines `a`
  (no annotation, no argument, no context) is a compile-time *ambiguity*
  error, not a silent resolution or a runtime crash. A method whose
  class variable is fixed by an argument (`greet :: a -> String`)
  resolves silently as before; a use at a type with no instance is a
  compile-time "No instance" error. (Previously this ambiguity check
  existed only for the builtin classes; it now applies uniformly to
  every source-defined class.)
- **A class method's own context is part of its type**, as in GHC:
  `class Describe a where describeWith :: Show b => a -> b -> String`
  lets an instance body (or a default body) use `show b`, and a use of
  `describeWith` at a `b` with no Show instance is a compile-time "No
  instance" at the use. The context may also constrain the **class
  variable** (`class C a where m :: Eq a => a -> a -> Bool`: GHC's
  ConstrainedClassMethods, part of GHC2021) or a **compound type**
  (`showIt :: Show (f a) => f a -> String`: FlexibleContexts), with
  GHC's meaning: a use owes the constraint at the type it picks, and an
  instance's body is given it at the instance's type — `Eq [a]` inside
  `instance C [a]`, which is no evidence for `Eq a`. An instance at a
  type that lacks the class (`instance C Blob`, no `Eq Blob`) is still
  an instance; `m` cannot be used at `Blob`.
- **User instances of Functor, Applicative and Monad carry GHC's
  defaults.** An instance writes `fmap`; `pure` and either `<*>` or
  `liftA2`; and `>>=` — `<$>` defaults to `fmap`, `<*>`/`liftA2` to each
  other, `*>` to `(id <$ a1) <*> a2` and `<*` to `liftA2 const` (base's
  definitions; an instance may give its own, as base's IO, Maybe and
  list instances give `*>`), `>>` to `>>=`, `return` to `pure`. (`<$>`
  is a class method here, where GHC has a plain `(<$>) = fmap`; the
  default makes the difference invisible. `<$` is a plain function over
  `fmap`, not a Functor method as in GHC: an instance cannot override
  it.) A `newtype State s a = State (s -> (a, s))`
  with the three instances works with do-notation, `mapM`/`mapM_`,
  `when` and the rest, as under GHC; the program corpus
  (`mll-tests/tests/programs/state_monad.mll`) is the reference.

## Existentials, and how far where-bindings generalize

Existential types behave as in GHC: unpacking skolemizes the hidden
variable, escapes are rejected, constructor contexts
(`forall a. Show a => …`; on any variable of the constructor and at any
type, see "What a GADT match gives") are enforced at pack and unpack
and their class dictionaries are captured in the constructor (so `show
x` on the unpacked value prints as GHC does), and record fields with
existential types have no selector and no record update.

`where`-bindings generalize exactly like `let`-bindings — see "Local
bindings are generalized as GHC does with MonoLocalBinds" for the rule
(dependency order, closed groups, the monomorphism restriction, class
constraints, signatures and their scoped variables) and for the two
uses of a class-polymorphic local binding that are compile errors here.
The definition-vs-use type errors of a local binding are reported at
the use, as GHC's are. A signature that names a binding the block does
not define, or two signatures for one name, are the parse errors GHC
reports.

## Higher-rank arguments: direct application and `$`, no Quick Look

A higher-rank parameter (`applyBoth :: (forall a. a -> a) -> (Int,
Bool)`) is supplied exactly as GHC without `ImpredicativeTypes` allows:
by a direct application or by `$`, which is typed like a direct
application. The quantifier is never instantiated through a type
variable, so `map applyBoth xs`, `applyBoth . id`, `flip applyBoth` and
`runST . pure` are rejected, as GHC rejects them, and a lambda-bound or
do-bound variable cannot be passed on (`(\f -> applyBoth f) id`: GHC's
"type variable 'a' would escape its scope"). A rank-3 parameter is met
by a lambda, whose binder gets the polymorphic type, or by a function
with the signature.

Two deviations, both on contrived shapes. GHC switches Quick Look on
for `$` and for operator sections even without `ImpredicativeTypes`, so
`(applyBoth $) id`, `($ id) applyBoth` and `(. applyBoth) id id` are
accepted there; mata-ll has no Quick Look, lowers a section to a lambda
(`\x -> applyBoth $ x`), and rejects the three (the first as an escape
of the rigid variable into the section's operand, the other two as a
polytype mismatch) — write the application out. In the other direction,
GHC refuses to bind a unification variable to a type that merely
CONTAINS a `forall` (`id applyBoth id`, `seq applyBoth 1`: "Cannot
instantiate unification variable with a type involving polytypes");
mata-ll binds it, which is sound — the quantifier is still checked when
the function is finally applied — and lets those two through.

## GADT matches need their result type where they are checked

A GADT constructor pattern refines the scrutinee's index for its branch
as in GHC — in a clause pattern, a case alternative, a nested pattern
under an existential, and under pattern guards (SPEC.md, "GADTs"). The
deviation is WHEN the result type must be known. GHC's solver collects
the branch equalities as implications and solves the outer equalities
first, so a use that comes later in the source can still determine the
result type of the match: `ev e = r where r = case e of { I n -> n; B
b -> b }` typechecks under GHC because `r` is used at `a`. mata-ll's
checker unifies as it goes: the case in the unannotated `r` is
inferred, the `I n` branch fixes the inferred result to `Int`, and the
`B b` branch cannot agree with it. The rejection carries a note saying
so; write the case where its result type is known (the clause body of
`ev`, whose signature gives `a`). For the same reason a lambda whose
parameter is matched on a GADT constructor needs its parameter type
from an annotation, not from the argument it is later applied to, and a
`where`/`let` function with a GADT signature of its own (`go :: E b ->
b`) is checked against that signature only after its body has been
inferred, so its constructor patterns do not refine `b` (rejected as a
signature mismatch; GHC accepts it).

## What a GADT match gives: as in GHC, with no untouchable variables

A pattern match on a constructor gives the alternative it guards what
GHC gives it: the equalities of the constructor's result type, and
every constraint of the constructor's context, at whatever type the
context is written — on an existential variable (`MkBox :: Show a => a
-> Box`), on a variable of the result type (`Ev :: Applicative f => Ev
f`, `MkG :: Functor f => f a -> G (f a)`), at a compound type (`MkS ::
Show (f a) => f a -> S f a`), in GADT syntax or after a `forall`.
Applying the constructor owes the context at the types of the use, the
value carries the dictionaries, and a class constraint raised anywhere
in the alternative — in its body, a guard, a where-binding, a lambda or
a local function — is solved under what the match gives, however late
inference determines its type: `late g x = k x where k = \y -> case g
of { GI -> show y; GB -> show y }` is accepted, the `Show` of `y` being
`Show Int` in the first alternative although `y` only becomes `a` at
`k x`. A given is used as GHC uses it: at exactly the type it is stated
at (`Show [a]` gives no `Show a`), and rewritten through the match's
equalities — under `a ~ (b, b)` from `P :: E b -> E b -> E (b, b)` the
signature's `Show a` is `Show (b, b)`, so `show (ev x, ev y)` is
solved and `show (ev x)` is "No instance for 'Show b'". The variable
`b` is rigid in the alternative, as in GHC. A constraint on a variable
the constructor's type does not mention is rejected as ambiguous, and a
type with a constructor that has a context has no derived instance
("has constraints in its type"), both as in GHC.

Three differences remain.

*No untouchable variables (mata-ll accepts more).* GHC does not let an
alternative with givens decide a type variable from outside it, and it
generalizes a closed local binding even when its body matches a GADT
constructor; so `viaLet e = let k = \Ev -> pure 9 in k e` (with `viaLet
:: Ev f -> f Int`) is rejected there — `k` is generalized to `Ev f1 ->
f Int`, and its `Applicative f1` says nothing of `f`. mata-ll keeps a
local binding monomorphic in every variable of a class constraint that
was raised under the givens of a pattern match, and in the variables
those givens mention, so `k e` connects the two and the program is
accepted. The other direction of the same rule is
the deviation of the next paragraph.

*An ordinary equality inside an alternative is decided where it is
met.* A class constraint and an equality with a type-family application
wait for their types; a plain equality does not. `k y = case g of { GI
-> show (y + 1); GB -> show (not y) }`, with `k` applied to an `a`
afterwards, makes `y` a `Bool` in the second alternative, for the whole
of `k`, and the first alternative then disagrees. GHC defers `y ~ Bool`
under the alternative's `a ~ Bool` and accepts. Give the parameter its
type where it is written — match in the clause, or pass the indexed
value to a function with a signature (the same remedy as for a GADT
match whose result type is inferred, above).

*Where the type is known at the match, the instance is used.* A match
at a closed type (`pureWith (Ev :: Ev Maybe) x`, in the copy of
`pureWith` for `Maybe`) dispatches `pure` through the `Maybe` instance,
not through the dictionary the value carries; GHC always uses the
given. The two are the same dictionary in every program mata-ll
accepts (it has no overlapping or incoherent instances), so nothing
observable differs. The stored dictionary is what is used wherever no
instance can be read off the type: at an existential's hidden type, at
a variable a match introduced (`same :: G b -> b; same (MkG x) = fmap
id x`), and at a type variable of a function that is compiled once for
every type — and at a closed type that has no instance at all (`W ::
Show Blob => Int -> W` without a `Show Blob` is a constructor nothing
can apply; `f (W n) = show Blob` compiles, as under GHC).

## Linear types match GHC's `LinearTypes`

mata-ll implements GHC's linear arrows. A function arrow may carry a
*multiplicity*: `a %1 -> b` promises the function consumes its argument
*exactly once*, while a plain `a -> b` (spelled `a %Many -> b` or
`a %'Many -> b`) is unrestricted. A signature may quantify over a
multiplicity variable — `apply :: (a %m -> b) -> a %m -> b` — which each
caller instantiates. The semantics are GHC's: a second use of a `%1`
value is the double-close/double-free class of bug, *zero* uses leak the
resource, and both are compile errors. Unification is invariant, as in
GHC — a plain-arrow function is not interchangeable with a `%1` one
(`map close conns` is a type error either way).

**Scalars have no exemption — this is strict GHC parity.** A scalar
(`Int`, `Number`, `Bool`, `String`) derived from a `%1`/`%m` value —
destructured from a match, `<-`-bound, or held in a `let`/`where`
binding — is tracked exactly-once like every other alias, exactly as GHC
does. GHC has no `Movable`-style relaxation in its type system, and
neither does mata-ll: `go + go where go = useOnce t` (a scalar read
twice) is rejected, even though duplicating a scalar is operationally
harmless under the memoizing runtime. Enforcement is a dedicated usage
pass over the fully-substituted typed IR (0/1/ω use counting), not a
re-threading of inference; it erases completely (the emitted Lua is
byte-identical with or without the annotations).

The deviations that remain go both ways. GHC decides whether a use is
linear by the arrow of the function the value is handed to; mata-ll's
usage pass counts what the runtime does with the value. It therefore
rejects some programs GHC accepts, and accepts the shapes listed below
that GHC rejects — two of them at the price of a double use or a leak
the checker does not see:

- **FFI boundary trust (deliberate — the standing exception to parity).**
  The Lua side of a `%1` FFI declaration is trusted: mata-ll charges the
  argument once per call and cannot see whether the host actually
  consumes it. FFI is one of mata-ll's few deliberate departures from
  parity in general, and this is its linear-types instance.
- **FFI exports must use marshallable types — like GHC.** mata-ll rejects
  an `export` whose signature crosses the Lua boundary with a type that
  has no marshalling: a polymorphic type variable, a class-constrained
  type, a region-scoped `ST` handle, or an `IO`/`LuaIO` action anywhere
  but as the export's own result (see CAVEATS). This mirrors GHC, whose `foreign
  export` likewise admits only marshallable (FFI/`Storable`) types and
  rejects polymorphic or class-constrained foreign signatures; the
  concrete allowed set differs (mata-ll marshals lists, tuples, `Maybe`,
  maps, newtypes and — at every depth — recursive `LuaDict` records
  structurally, where GHC would require `Storable`
  wrappers), but the principle — no polymorphism, no dictionaries, no
  unrepresentable handles across the boundary — is the same. Two
  mata-ll-only points on the IMPORT side, where GHC's `foreign import`
  admits a type variable only under `Ptr`/`FunPtr`/`StablePtr`: an
  import that takes a callback may thread ONE opaque state variable
  through the host (the fold pattern; the value crosses untouched), and
  a callback's other type variables stand for the type each use picks,
  the value crossing by that type's form — every use is checked, and a
  use at a type with no form is rejected there. And a type some of
  whose values have no host form in their position — a `Nothing` as a
  map value (`HashMap k (Maybe a)`), `Just Nothing` (`Maybe (Maybe
  a)`), likewise with `()` and `Any` — is rejected at the declaration
  in every position whose values go OUT to Lua, and accepted where they
  only come in, where no host value is lost or read two ways (SPEC,
  "`nil` at the FFI boundary").
- **Unannotated `let`/`where` that is never forced charges zero uses
  (accept direction, operationally sound).** GHC's typing rule for an
  unannotated `let`/`where` charges its right-hand side unconditionally,
  so GHC rejects `let u = t in useOnce t` (with `t` linear) even though
  `u` is never forced. mata-ll's use-count scaling *accepts* it: under
  the lazy runtime the thunk never runs, so nothing is consumed
  twice and nothing leaks. This is more permissive than GHC, but it does
  not admit a double-use or a leak at run time — it reflects mata-ll's
  laziness where GHC's rule is syntactic.
- **The Prelude's operators, `pure`, `return` and `id` consume an
  operand once (accept direction).** `f :: Int %1 -> Int; f x = x + 1`,
  `f h = return h` and `g h = id h` are accepted. GHC rejects all three:
  base's `+`, `return` and `id` have unrestricted arrows, and a linear
  value passed at one is used "many" times. The operators are `+`, `-`,
  `*`, `/`, `^`, `==`, `/=`, `<`, `>`, `<=`, `>=`, `<>`, `++`, `div`,
  `mod`, `rem` and `quot`. The rule reads the operator's name, not the
  instance behind it, so it is wrong at an instance that ignores an
  operand: with `instance Eq H where _ == _ = True`, `f :: H %1 ->
  Bool; f h = h == H` is accepted although nothing consumes `h`.
  That leak is a known defect.
- **A bind in `IO`, `LuaIO s` or `ST s` runs its continuation once
  (accept direction).** `f :: H %1 -> IO (); f h = putStrLn "x" >> close
  h` (with `close :: H %1 -> IO ()`) and the same body as a `do` block
  are accepted: the continuation of these three monads' `>>=` and `>>`
  runs exactly once per run of the action. GHC rejects it, because
  base's `>>=` takes its continuation at an unrestricted arrow. A
  `Maybe` continuation, which `Nothing` skips, may not consume a linear
  value; any other monad's continuation counts as used many times.
- **A guard condition may consume (accept direction).** `f h | ok h = 1
  | otherwise = 0` with `ok :: H %1 -> Bool` is accepted; GHC rejects
  the use of a linear variable in a guard condition. Within one
  equation the count is right
  (a guard that consumes `h` and a body that consumes it again is a
  double use and rejected), but each equation is checked by itself: in
  `f h | ok h = 1` followed by `f h = use h`, a failed guard has
  consumed `h` and the second equation consumes it again, and the pair
  is accepted. That double use is a known defect.
- **Conservative over-rejections (reject direction).** A wildcard over a
  *tainted scalar scrutinee* (`case useOnce t of 0 -> …; _ -> …`) is
  rejected by the blanket wildcard rule, although forcing the scrutinee
  to compare literals would in fact consume it — replace the `_` with a
  variable pattern and use that binder. Discarding a non-`()` result
  built from a linear value (a `>>` or `_ <-` whose result type is not
  `()`) is rejected, since the pending consumption may live in that
  never-forced result. A record update over a tainted record is rejected
  outright. An operator whose declared type uses `%1`/`%m` arrows is
  charged `%1` only when *both* operand arrows are literally `%1`; a rigid
  `%m` operand arrow charges ω.

Of the accept-direction rules, the lazy `let` and the three monads'
binds admit no double use and no leak at run time. The operator rule
and the guard rule each admit one, in the two shapes named above.

## Diagnostics name GHC's position, with three differences

A type error is reported at the expression or pattern it is in, as `line:col`
of that node's first token, and where both compilers find the same node
inconsistent the position is GHC's: the wrong literal of `Just "a" -> …`,
the guard that is no `Bool`, the argument that does not fit, the operator a
missing instance arises from ("No instance for 'Num Bool'" at the `+`), the
`do` statement that is no action of the block's monad. Three things differ:

- **mata-ll reports the argument, GHC what is wrong inside it.** GHC checks
  an argument against the function's parameter type and descends into it:
  `not (negate n)` with `n :: Int` is reported at `n`. mata-ll infers the
  argument's type and compares, so it reports the argument — the `negate
  n`. (Parentheses are looked through in both: `not (n)` is reported at
  `n`.) The same holds for a local equation against its signature: GHC
  reports the pattern or expression that contradicts the signature,
  mata-ll the equation. Forms that are checked in both compilers agree: a
  lambda against a known function type (its patterns), the branches of an
  `if` or `case`, the body of a `let`, a tuple's components, a clause
  body.
- **The number of reports can differ.** A mistake is reported once, and
  so is each mistake that does not depend on it — GHC's rule, and for
  mismatches GHC's positions. Two lines are drawn differently. A failed
  expression or binding is a marker that fits every use, so a later
  misuse of a binding whose own definition failed is not reported; GHC
  goes on with the type it has (`y = x <> "a"` with `x :: Int` leaves `y
  :: Int`) and reports `y <> "s"` as well. And an unsolved class
  constraint ("No instance", "Ambiguous type") is held back only for the
  equation that has a mismatch in it; GHC holds every one of the module
  back until no mismatch is left.
- **A tab is one column.** The lexer counts a tab as one character and the
  excerpt prints it as one space, so the position and the caret under it
  agree; GHC advances to the next multiple of eight and reports a larger
  column for whatever follows a tab.

An unsolved constraint is reported once per definition, at its first use
in the source: `3 + 4` as a statement of an `IO` block gives one "No
instance for 'Num (IO ())'", at the `3`, as in GHC. A type inside a
declaration is reported where it stands (`data T = T (Maybe Int Int)` at
the `Maybe`, GHC's position), and the context line names the innermost
binding the program wrote ("in the where-binding 'y' (definition of
'f')", "in the instance method 'k' of 'K Int'") where GHC lists every
enclosing construct.
