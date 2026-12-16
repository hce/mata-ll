MATA-LL spec.

This document is a work in progress and evolving.

Intrinsic means behavior only implementable by the compiler, not
inside MATA-LL.

Generated Lua bytecode is not shown directly but implicitly by
specifying Lua code.

Comments are done with -- just like in haskell and -- wow! -- Lua!

Our primitive data types should match the Lua ones:

    String, Int, Number, Bool

Lua tables with continuous integer keys (i.e., arrays) should be written as

    [a]

Where a is the type of the items contained inside the array.

Lua dictionaries have their own intrinsic MATA-LL type:

    intrinsic HashMap :: Type -> Type -> Type

HashMap is a compiler built-in backed by Lua tables, not a
user-defined ADT. The built-in operations are:

    hmEmpty    :: HashMap k v
    hmFromList :: [(k, v)] -> HashMap k v
    hmInsert   :: k -> v -> HashMap k v -> HashMap k v
    hmLookup   :: k -> HashMap k v -> Maybe v
    hmDelete   :: k -> HashMap k v -> HashMap k v
    hmMember   :: k -> HashMap k v -> Bool
    hmSize     :: HashMap k v -> Int
    hmKeys     :: HashMap k v -> [k]
    hmValues   :: HashMap k v -> [v]
    hmToList   :: HashMap k v -> [(k, v)]

**Key types.** A key is any `Hashable` type: the scalars (`Int`,
`Number`, `String`, `Bool`, `ByteString`) and, structurally, tuples,
lists, and `Maybe` of hashables — `HashMap (Int, Int) v` works. The two
flavors have different runtime layouts, chosen per key TYPE:

  1. A *scalar* key indexes the Lua table directly (value semantics).
  2. A *structural* key is a Lua table — identity semantics, so it
     cannot index directly (`hmLookup (1,2)` would never find the
     structurally-equal inserted key). Instead the key is stored under
     a type-directed injective string ENCODING: the table is keyed by
     the encoding and stores `{key, value}` entries, and the
     enumerating operations sort by the structural `compare`, so
     `hmKeys` and friends come back in Ord order. A boxed type with no
     structural ordering (e.g. `Integer`) is still not `Hashable`.

The encoder and the compare are the key type's `Hashable` evidence —
the class's two (compiler-internal) methods, composed over the
elements for a structural shape exactly as the `Eq`/`Ord`/`Show`
dictionaries of a list, tuple or `Maybe` are composed. A specialized
body threads the generated encoder for its concrete key type; a
`Hashable k =>` body compiled with dictionary passing reads the
encoder off the dictionary in scope and the flavor follows from it at
run time (the scalar encoder means the scalar store), so both kinds of
body read and write one map one way. Every write stamps the key
compare on the map, so the enumerating operations need neither
evidence nor a constraint, like `Data.Map.keys`. The class's instances
are fixed: `instance Hashable T` in a program is rejected.

A HashMap is unordered by definition, but the enumerating operations
(`hmKeys`/`hmValues`/`hmToList`, and `show` and the folds of the
`Foldable` instance, which are defined over them) must still be *pure
functions*:
the same map has to yield the same list every time. Lua's `pairs()`
iteration order is unspecified, so relying on it would smuggle
non-determinism into the pure world. These operations therefore return
their elements sorted by key, which also makes `hmToList m` agree
element-for-element with `zip (hmKeys m) (hmValues m)`.

**Equality and order.** A HashMap has `Eq` and `Ord`, defined in the
Prelude as containers defines them for `Data.Map` (`Data.Set`'s `Set`,
a newtype over a map to `True`, has its own over its elements):

    instance (Eq k, Eq v) => Eq (HashMap k v) where
        a == b = hmSize a == hmSize b && hmToList a == hmToList b

    instance (Ord k, Ord v) => Ord (HashMap k v) where
        compare a b = compare (hmToList a) (hmToList b)

`hmToList` enumerates in ascending key order, so equality is
independent of how a map was built, and the order between maps is the
lexicographic order of their ascending entry lists; `<`, `<=`, `>`,
`>=`, `max` and `min` are the `Ord` class defaults over `compare`. The
instances are ordinary ones with a context: a use at a key or value
type without the class is a "No instance" error naming that type, and
a polymorphic use needs `Eq`/`Ord` of the key and the value in its
signature. Having `Eq` and `Ord` does not make a map a key type —
keys are the `Hashable` types above.

We support haskell's algebraic datatypes:

    data A = A String | B Int Int

This datatype is internally represented as:

    foo = A "Hello"  -- { 1 = 1, 2 = "Hello" }
    bar = B 17 23    -- { 1 = 2, 2 = 17, 3 = 23 }

We use integer indices here, where index 1
indicates the variant that is instantiated, while the subsequent
numbers reference the items.

Types only having one instance will omit the instance specification
and start with the elements immediately. Types that serve as pure
enums will translate to a Lua integer.

This works because type definitions don't change during runtime. This
works for named datatypes as well, i.e.:

    data PersonType = Human | LLM
    data Person = Person { perName :: String
                         , perFirstName :: Maybe String
                         , perAge :: Number
                         , perIsFriendly :: Bool
                         , perType :: PersonType }

Instantiating a person like this

    morpheus = Person { perName = "Morpheus", perFirstName = Nothing
                      , perAge = 4.2, perIsFriendly = True
                      , perType = LLM }

Would translate to:

    local morpheus = { 1 = "Morpheus", 2 = nil, 3 = 4.2, 4 = true, 5 = 2 }

Record update syntax creates a copy with specific fields changed:

    olderMorpheus = morpheus { perAge = 5.0 }
    renamedMorpheus = morpheus { perName = "Neo", perFirstName = Just "The One" }

In both record construction and record update, the opening brace may
sit on a line of its own below the constructor or record expression,
provided it is indented strictly past the enclosing layout block's
column (the same continuation rule application arguments use):

    morpheus = Person
        { perName = "Morpheus", perFirstName = Nothing
        , perAge = 4.2, perIsFriendly = True
        , perType = LLM }

Chained updates may also break the line between braces, matching
GHC's postfix grammar.

Several fields may share one signature (Haskell 2010 §4.2.1 `fielddecl
→ vars :: (type | ! atype)`): each gets the type and, with `!`, the
strictness flag, and the fields keep the order they are written in —
the order of the constructor's components, of a derived `Show`, `Eq`
and `Ord`, and of the keys a derived JSON codec writes:

    data P = P { px, py :: Int }
    data Shape = Circle { name :: String, radius :: Int }
               | Rect { name :: String, w, h :: !Int }
               | Dot

A record pattern (§3.17.1 `apat → qcon { fpat1 , … , fpatk }`) names
the fields it looks at, in any order; the constructor's other
components are not examined. It is an atomic pattern — it binds tighter
than application, so it needs no parentheses as an argument — and
stands wherever a pattern stands: function heads, `case`, lambdas,
`let`/`where` pattern bindings, do-binds, generators, nested, under
`!`, `~` and `@`, as an operand of an infix pattern. `C {}` matches any
value built with `C`, whether or not `C` was declared with field names
and whatever its arity. (As an expression, `C {}` for a constructor
declared without field names is `C` applied to undefined components —
a value, with a warning; HASKDIFF.md, "Records".) The fields of a
declaration, a construction, an update and a pattern are separated by
commas; none of the lists may end in one. A field written without a pattern is a pun: `C
{ f }` binds the variable `f` to the field `f` (in construction and
update, `C { f }` gives the field the value of the variable `f`):

    area :: Shape -> Int
    area Circle { radius = r } = 3 * r * r
    area Rect { h = b, w = a } = a * b
    area Dot {} = 0

    isJust :: Maybe a -> Bool
    isJust Just {} = True
    isJust Nothing {} = False

    norm1 :: P -> Int
    norm1 P { px, py } = abs px + abs py

    origin (Just P { px = 0, py = 0 }) = True

A field belongs to a constructor: `name` is a field of `Circle` and of
`Rect`, at whatever position each declares it, and `Dot` has none. The
record pattern `Rect { name = n }` is the positional pattern `Rect n _
_`. The selector `name` returns the field of whichever constructor the
value has, and fails with "No match in record selector name" on `Dot`.
An update `s { name = n }` rebuilds the value with its own constructor
— it applies to the constructors that have every updated field and
fails with "Non-exhaustive patterns in record update" on the others —
and is typed as that match, so it may change the type in the variables
that only updated fields mention (`(Pair 1 True) { pfst = "x" }`).
A label naming no field of the pattern's constructor is a compile-time
error, as is a field named twice. A label may be qualified (`M.P {
M.px = a }`). `C { .. }` (GHC's RecordWildCards) is not part of the
language.

A constructor may be an operator (Haskell 2010 §4.2.1 `constr → btype
conop btype`): a symbolic name that begins with a colon, or an
alphanumeric name written in backticks, declared between its two fields
or in prefix form:

    infixl 6 :+:
    infixr 5 :&
    data Expr = Lit Int | Expr :+: Expr | Neg Expr
    data Pair a b = a :& b
    data T = Int `Tag` String | (:%) Int Int | (:@) { re :: Int, im :: Int }
    data Strict = !Int :! !Int

It is a constructor like every other — the same runtime
representation, strict in the operands flagged `!`, declared in GADT
syntax as `(:+:) :: Expr -> Expr -> Expr` — written infix (`Lit 1 :+:
Lit 2`, ``3 `Tag` "t"``, in a section `(:+: Lit 0)`) or prefix (`(:+:)
a b`, `zipWith (:&) xs ys`, `(:@) { re = 1, im = 2 }`), in expressions
and in patterns, and any two-argument constructor may be written in
backticks (``1 `P` 2``, ``a `P` b ->``). A constructor operator has
the fixity its module declares for it (`infixl 9` without a
declaration); see "Operator fixity declarations".

The constructor list is optional (Haskell 2010 §4.2.1): `data Void`,
`data Proxy a` declare a type with no constructors — an ordinary type
with an empty constructor set, used as a phantom index (`data Open;
data Closed; newtype Door s = Door Int`) or as the type argument that
makes a branch impossible (`Either Void a`). It can be exported
(`Void`, `Void()`, `Void(..)`), given instances, and derive `Show`,
`Eq`, `Ord` and `Functor` (see "Deriving"). An `=` commits to at least
one constructor: `data T =` with nothing after it is a parse error. A
value of such a type is eliminated by the case without alternatives
(see "Case expressions").

And also newtype:

    newtype A = A Int

In order to make it easier to interact with plain Lua, the prelude
defines:

    data Any = AnyString String | AnyInt Int
             | AnyNumber Number | AnyBool Bool | AnyNull

`Any` converts to and from a plain Lua scalar at the FFI boundary, so a
host that has no static type for a value can hand it over — and read it
back — without ever seeing the tagged ADT. A host scalar crossing IN is
tagged by its Lua type (a string becomes `AnyString`, an integer-valued
number `AnyInt`, a fractional number `AnyNumber`, a boolean `AnyBool`,
and `nil` `AnyNull`); an `Any` crossing OUT is untagged back to its bare
scalar (`AnyNull` becomes `nil`). A value that is neither a scalar nor
`nil` — a table, function, or userdata — cannot cross as `Any` and fails
at the boundary with a localized error, since `Any` models only scalar
Lua values.

## GADTs

In addition to standard algebraic datatypes, MATA-LL supports
Generalized Algebraic Data Types (GADTs). GADTs allow each constructor
to specify its own return type, refining the type variable:

    data Expr a where
        LitI :: Int -> Expr Int
        LitB :: Bool -> Expr Bool
        Add  :: Expr Int -> Expr Int -> Expr Int
        If   :: Expr Bool -> Expr a -> Expr a -> Expr a

Pattern matching on a GADT constructor introduces local type
equalities into scope for that branch. For example:

    eval :: Expr a -> a
    eval (LitI n)     = n
    eval (LitB b)     = b
    eval (Add x y)    = eval x + eval y
    eval (If c t e)   = if eval c then eval t else eval e

In the `LitI` branch, the compiler knows `a ~ Int`, so returning
`n :: Int` as `a` is valid. In the `LitB` branch, `a ~ Bool`. A
class constraint the branch wants is solved at the refined type: with
`eval :: Show a => Expr a -> String`, the `LitI` branch's `show (n +
1)` wants `Show Int` and `Num Int`, which the instances give, even
though the signature gives only `Show a`. The equality is the branch's
alone and leaves no trace outside it — the clause order does not
matter, and `eval`'s type stays `Show a => Expr a -> String` for the
other clauses and for every caller.
The equality holds wherever the constructor is matched: as a clause
pattern, in a case alternative over a value of type `Expr a`, nested
under another constructor (an existential's hidden type is refined the
same way, `f (Box (LitI n)) = n + 1` for `Box :: Expr a -> Box`), and
under pattern guards and `otherwise` chains on the clause — and only
in that branch: the other alternatives still see every constructor,
and the function's own type stays `Expr a -> a`. A case alternative
refines against the result type the case is CHECKED against (the
clause's result under its signature, the branches of an enclosing
if/case, the body of a let); a case whose result type is only inferred
(an unannotated where/let binding) takes the first refined branch's
concrete type as its result, which a second index then contradicts —
the message says so and what to write (HASKDIFF.md, "GADT matches need
their result type where they are checked").

A constructor may carry a context, on any of its type variables and at
any type:

    data Ev f where
        Ev :: Applicative f => Ev f

    data G a where
        MkG :: Functor f => f a -> G (f a)

    pureWith :: Ev f -> a -> f a
    pureWith Ev x = pure x

Applying the constructor owes the context at the types of the use (`Ev
:: Ev Maybe` needs `Applicative Maybe`), and a match gives it to the
branch, beside the equalities: `pure x` above is solved by the match on
`Ev`, with no `Applicative f` in the signature. A class constraint
anywhere in the branch is solved under what the match gives, and what
is known of a refined variable is known of its image: with `P :: Expr b
-> Expr b -> Expr (b, b)`, a branch of `showE :: Show a => Expr a ->
String` matching `P x y` has `a ~ (b, b)` and therefore `Show (b, b)` —
and not `Show b`; a given is used at exactly the type it is stated at.
The value carries the context's dictionaries as hidden trailing fields
(the representation "Existential types" below describes, the same for
every constructor context); the refinement itself has no runtime
trace.
The refinement is purely compile-time; the runtime representation of a
constructor without a context is identical to standard ADTs (tag at
index 1, fields after). The above
could translate to:

    local eval = function(e)
        if e[1] == 1 then return e[2]              -- LitI
        elseif e[1] == 2 then return e[2]           -- LitB
        elseif e[1] == 3 then
            return eval(e[2]) + eval(e[3])          -- Add
        elseif e[1] == 4 then                       -- If
            if eval(e[2]) then return eval(e[3])
            else return eval(e[4]) end
        end
    end

GADTs require explicit type signatures on functions that pattern match
on them. This follows naturally from the rule that all top-level
definitions must have signatures, and is necessary because GADT
return types cannot be inferred by Hindley-Milner alone — the
bidirectional checker uses the known signature to validate the type
equalities introduced by each branch.

## Existential types

Data constructors can quantify type variables that do not appear in
the result type, hiding the concrete type behind an interface:

    data ShowBox = forall a. MkShowBox a (a -> String)

    showIt :: ShowBox -> String
    showIt (MkShowBox x f) = f x

The `forall a.` in the constructor declaration makes `a` existential:
it is chosen at construction time and hidden from consumers. Pattern
matching on `MkShowBox` brings `a` back into scope locally, and it
must not escape the branch.

Unpacking SKOLEMIZES: each match on an existential constructor turns
the hidden variable into a fresh rigid type constant. Inside the match
it unifies only with itself — `coerce (MkShowBox x _) = x` with any
declared return type is rejected, as is any use that would need a
concrete type (`x + 1`). A skolem appearing in any type that outlives
the match (the function's own type, a `case` expression's result, a
`where`-function's type) is an escape error. Every diagnostic that
mentions a skolemized variable carries a note naming the constructor
that hid it. Two unpackings of the same constructor yield two
*different* skolems: values from two boxes never share a type.

Constructors can declare class constraints for the hidden type:

    data Showable = forall a. Show a => Showable a

The constraint is checked in both directions. Packing (`Showable 42`)
must prove the instance for the concrete type — the only moment it is
still known. Unpacking makes exactly the declared classes (and their
superclasses) available on the skolem, and nothing else: `show x` works
inside a match on `Showable x`; `x + 1` does not.

At runtime the constructor carries the evidence, as in GHC: packing
stores the class dictionaries for the hidden type (one hidden trailing
field per declared class and superclass), a match binds them back, and
every method use at the hidden type — direct (`show x`, `a < b`),
through a container (`show [x]`), or through a constrained helper
(`f :: Show b => b -> String` applied to `x`) — dispatches through the
captured dictionary. Each dictionary a match binds back answers for
the class at that constructor's OWN hidden type: with `data A = forall
a. Show a => A a` and `data B = forall a. Eq a => B A a a`, the match
`B (A y) p q` gives `p == q` B's `Eq` dictionary and `show y` A's
`Show` dictionary, however the fields are ordered and whatever the
hidden variables are called. The monomorphizer performs the capture
(`mono.rs`, `ExCtor`); no other representation detail leaks.

GADT syntax declares existentials implicitly: a signature variable that
occurs in the constructor's fields but not in its result type is
existential (`MkBox :: Show a => a -> Box` hides `a`, with the context
travelling along). The data header's parameter names are only arity
markers in GADT syntax, so this holds even for a field variable that
happens to share a header name.

Record syntax combines with existentials, with two GHC-matching
restrictions: a field whose type mentions the hidden variable has no
selector function, and cannot be targeted by record update (see
CAVEATS.md). Construction, positional matching, and the other fields'
selectors are unaffected.

Runtime representation is identical to normal ADTs. The type erasure
is purely compile-time.

## Function application

Normal functions are defined like so:

    fun :: From -> To

Operators are functions with two arguments. Operators can be applied
like this:

    1 + 2

Or like this:

    (+) 1 2

Functions can be turned into operators by single quoting them like
this:

    1 `add` 2

The tuple constructor is likewise available as a prefix function: `(,)`
has type `a -> b -> (a, b)`, `(,,)` has type `a -> b -> c -> (a, b, c)`,
and so on. Like any function it may be partially applied — `map ((,) k)`
pairs each element with `k`.

Operators and functions may also be *defined* in infix position, with
the name between its two operands, in addition to the prefix form:

    a |+| b = a + b      -- same as (|+|) a b = a + b
    x `add` y = x + y    -- same as add x y = x + y

A definition's left-hand side is Haskell 2010's (§4.4.3), the same
at the top level, in a `where` or `let` group, in a class body and in
an instance body:

    funlhs → var apat {apat}           f x y = …      (<+>) a b = …
           | pat varop pat             V a b |+| V c d = …
           | ( funlhs ) apat {apat}    (x `op` y) z = …   (f .+. g) a = …

The operands of an infix head are full patterns — a constructor
application, a tuple, a list, a literal, an as-pattern, a wildcard —
without parentheses around them: `V a b |+| V c d = V (a + c) (b + d)`,
``N l v r `has` x | x == v = True``, `Just x <?> _ = x`, and in an
instance `V a b == V c d = a == c && b == d`. An operand that is a cons
pattern without parentheses is accepted where GHC accepts it: the head
is read as one infix expression, so `x : xs +++ ys = …` defines `+++`
only if `:` (infixr 5) binds tighter than `+++` — under `infixl 4 +++`
it does; under the default `infixl 9` it is GHC's "Precedence parsing
error", and `(x : xs) +++ ys` is the spelling. A head in parentheses
takes further arguments: ``(x `op` y) z = x + y + z`` defines `op` with
three.

A `where` or `let` group is a declaration group like the top level:
it defines operators (`a <+> b = …`), and its type signatures
(`(<+>) :: Int -> Int -> Int`) and fixity declarations (`infixl 6
<+>`, ``infixl 6 `dot` ``) belong to the group's own bindings. A local
operator shadows an outer operator of the same name with its own type
and its own fixity (`infixl 9` without a declaration); a fixity
declaration or a signature for a name the group does not bind is an
error, as in GHC.

Multi parameter functions can be partly applied, just like in haskell.

In order to support this efficiently, we do two optimizations below
the surface:

Functions with more than one parameter can be compiled to Lua
functions with multiple parameters. Functions not specified as
exported have no guaranteed representation on the Lua bytecode side.
When called from MATA-LL with all parameters specified, the compiler
can translate that call directly into a multi-parameter Lua function
call. Functions may also be inlined at the compiler's discretion.

Function application with multiple parameters where not all parameters
are specified should also be supported.

An example implementation would be this:

    add :: Int -> Int -> Int
    add a b = a + b

Could translate to

    local add = function(a, b) return a + b end

When called as

    add 1 2

That call could translate to

    add(1, 2)

When witing:

    inc = add 1

That could translate to:

    local inc = function(a) return add(1, a) end

Since types are thorougly followed throughout this, the following
should be possible with no extra effort on the compiler side:

    add a = (+) a
    add = (+)
    add a b = (+) a b

Before we can define FFI functions we need to define typeclasses, type families
and monads:

To define a typeclass:

    class X T where
        fun :: T -> Int
        (+) :: T -> T -> Int

The `where` part is optional (Haskell 2010 §4.3.1): `class Mark a` is a
class without methods, usable as a constraint and as a superclass, and
`class Mark a where` followed by a line that is not indented past the
declaration is the same class.

Since we don't want to support full haskell, for now we only support
typeclasses with a single type argument for now.

# Linear types (multiplicity arrows)

A function arrow carries a *multiplicity* describing how the function
consumes its argument. This is GHC's `LinearTypes`:

    close :: Conn %1 -> IO ()      -- consumes its argument EXACTLY once
    dup   :: Conn %Many -> …       -- unrestricted (also written %'Many)
    id'   :: a -> a                -- a plain arrow is %Many

`%1` is the *linear* arrow: the function must consume its argument
exactly once — using it a second time is the double-close/double-free
class of bug, and using it *zero* times leaks the resource. Both are
compile errors. `%Many` (equivalently a plain `->`) places no
restriction. A signature may also quantify over a multiplicity
*variable*:

    apply :: (a %m -> b) -> a %m -> b

`%m` is chosen by each caller: applied to a `%1` function the argument
stays linear through `apply`; applied to an unrestricted one it is
unrestricted. Inside `apply`'s own body `m` is rigid and the binder is
held to exactly-once, because a caller may instantiate `m = 1`.

Multiplicity is invariant under unification (`%1` ≠ `%Many`, as in GHC):
a plain-arrow function is not interchangeable with a `%1` one, so
`map close conns` is a type error. The multiplicity lives only on the
arrow type; two arrows that differ *only* in multiplicity are otherwise
the same type for every map key, cache and comparison — only the
unifier and the usage checker read the slot.

## Enforcement: the usage checker

Linearity is enforced by a dedicated *usage pass* over the final,
fully-substituted typed IR of each function — it is **not** threaded
through unification. The pass counts uses per variable on a 0/1/ω
lattice: sequential composition adds, the alternatives of a
`case`/`if`/guard take the per-variable maximum (one use in every branch
is still one use, because only one branch runs), and each use is scaled
by what its context may do with it — an unrestricted call or a closure
capture charges ω, a constructor field or an IO/ST/Maybe-bind
continuation charges one, and a `let`/`where` right-hand side is scaled
by how often its bound name is used.

Because a `%1` value must be consumed *exactly* once, the pass enforces a
lower bound as well as an upper one: a tracked binder that is absent from
its scope's usage at a check point (lambda exit, case-branch exit,
bind-frame unwind, clause end) was consumed zero times and leaks; and a
binder consumed in only some alternatives of a branch group leaks on the
path through a non-consuming alternative. Aliases inherit the obligation:
a pattern binder from a match on a `%1` value, a `<-` binder from an
action that consumed one, and a `let`/`where` binding whose right-hand
side did are each tracked exactly-once themselves.

Under laziness, the `let`/`where` scaling is the key rule: a thunk's
*force* is memoized (it runs at most once), but the value it yields is
consumed once per use of the binder, so the binder's use count — not the
force count — is the sound bound. A binding that is never forced
contributes zero, which then trips the leak check.

## Scalars: strict parity, no exemption

A scalar (`Int`, `Number`, `Bool`, `String`) derived from a `%1`/`%m`
value is tracked exactly-once like every other alias — there is no
`Movable`-style relaxation. Duplicating a scalar is operationally
harmless under the memoizing runtime, but GHC's type system has no scalar
exemption and neither does mata-ll: `go + go where go = useOnce t` is
rejected. The single exempt case is a `()`-typed derived result, which
the run-for-effect idiom (`close c >> …`) discards by design.

## Erasure

Multiplicities are a type-checking discipline only. After checking, the
backend ignores the multiplicity entirely and the emitted Lua is
byte-identical to the same program written with plain arrows. Nothing
about linearity survives into the generated code.

## Boundary

mata-ll's verdict differs from GHC's in both directions. The pass counts
what the runtime does with a value, where GHC reads the arrow of the
function the value is passed to. The accept-direction rules (programs
GHC rejects and mata-ll accepts; HASKDIFF.md has an example of each):

- The Lua side of a `%1` FFI declaration is **trusted**: the argument is
  charged once per call, and what the host does with it is not visible
  (FFI is a deliberate parity exception in general).
- An unannotated `let`/`where` binding that is never forced charges zero
  uses (GHC charges its right-hand side unconditionally). The thunk
  never runs, so this admits no run-time double use or leak.
- The Prelude operators `+ - * / ^ == /= < > <= >= <> ++ div mod rem
  quot` charge each operand one use, and so do `pure`, `return` and
  `id` for their argument; GHC's are unrestricted functions. The rule
  goes by the name, so an instance whose operator ignores an operand
  leaks it unnoticed (a known defect).
- The continuation of a `>>=`/`>>` in `IO`, `LuaIO s` or `ST s` is
  charged once, because those binds run it exactly once; GHC's `>>=`
  takes it at an unrestricted arrow. (A `Maybe` continuation may not
  consume a linear value — `Nothing` skips it — and any other monad's
  charges ω.)
- A guard condition may consume a linear value. Equations are checked
  one by one, so a guard that consumes and then fails hands the value
  to the next equation, which may consume it again (a known defect).

Conservative (reject-direction) over-approximations: a wildcard over a
tainted scalar scrutinee, a discarded non-`()` result built from a linear
value, a record update over a tainted record, an operator whose
declared arrows are not both literally `%1`, and a `%1` variable in
scope of a case without alternatives that the path does not consume.

# Kinds

MATA-LL has a full kind system. Kinds classify types the way types
classify values:

    Type          -- complete types (Int, Bool, Maybe String, ...)
    Symbol        -- type-level strings, used in FFI declarations
    k1 -> k2      -- type constructors (Maybe : Type -> Type,
                  --   Either : Type -> Type -> Type,
                  --   [] : Type -> Type)

There is no surface syntax for kinds: every kind is INFERRED from use,
and anything left unconstrained defaults to `Type` (GHC's Haskell-2010
kind defaulting). There is no kind polymorphism.

- A `data`/`newtype` parameter's kind comes from how the parameter is
  used in the fields: `data Wrap f = Wrap (f Int)` gives
  `Wrap : (Type -> Type) -> Type`. All declarations are solved
  together: mutually recursive ones decide each other's parameters, and
  a parameter its own declaration leaves open takes the kind another
  declaration uses it at (`data P a = P` with `data Q = Q (P Maybe)`
  gives `P : (Type -> Type) -> Type`). A parameter has that one kind in
  the whole program; where two declarations disagree, the one that uses
  the other's type is the kind error. The order of the declarations in
  the module does not matter.
- A class variable's kind comes from the method signatures:
  in `class Foldable t where foldr :: (a -> b -> b) -> b -> t a -> b`
  the use `t a` forces `t : Type -> Type`. A constraint fixes kinds the
  same way (`Foldable t => …` makes `t : Type -> Type` in that
  signature). Superclasses must agree with the subclass's variable kind;
  where they do not, the subclass is the kind error.
- Type aliases and type families get kinds from their definitions.

Every type the program writes is then kind-checked: signatures, data
fields, class methods, instance declarations, type-family equations and
expression ascriptions. Applying a complete type to an argument
(`Maybe Int Bool`), using an unsaturated constructor where a
complete type is required (`f :: Maybe -> Int`), and using one type
variable at two kinds (`g :: t -> t a`) are all compile-time kind
errors.

An instance head must have exactly the kind of the class's variable.
The bare, unapplied list constructor `[]` is valid type syntax for this
purpose:

    instance Foldable [] where ...          -- [] : Type -> Type
    instance Foldable Maybe where ...       -- Maybe : Type -> Type
    instance Foldable (Either c) where ...  -- partial application
    instance Foldable [a] where ...         -- KIND ERROR: [a] : Type
    instance Show Maybe where ...           -- KIND ERROR: Show wants Type

Promoted data types (DataKinds, see below) have REAL kinds. A
parameterless data type `T` promotes to a kind named `T`: `data Nat =
Z | S Nat` gives the kind `Nat` with `'Z :: Nat` and `'S :: Nat -> Nat`
(and the builtin `Bool` promotes, `'True`/`'False :: Bool`). An index is
checked to have exactly that kind, so `Vec 'True Int` is a kind
error (expected `Nat`, got `Bool`). Two limits: only parameterless,
non-GADT data types promote (others keep the `Type` approximation, as
promoting them would need kind polymorphism), and — with no kind-
signature syntax — a non-GADT phantom parameter's kind defaults to
`Type`, so a promoted tag of another kind must be pinned through a GADT
constructor return type (as `Vec`, `Light`, `Input` do below).

## Lua callbacks and scope safety

A Lua function reaches mata-ll as an argument of an exported function,
declared with the function type the host's function is to be called at
and a result in the scoped monad `LuaIO s`:

    export processEvent :: (Int -> Int -> LuaIO s Int) -> Int -> LuaIO s Int

The declared type is trusted for the callback's arguments; its result
is decoded by the declared result type like every FFI result (see "FFI
results: one rule for every call form"). A callback is accepted only as
a direct argument of the export (see "Boundaries between standard Lua
and MATA-LL"); a newtype over such a function type is that callback.

`LuaFunction s` and `engage :: LuaFunction s -> a` are Prelude names
from an earlier design of this mechanism. No boundary form produces a
`LuaFunction s` — the type is refused in an export's argument, in an
import's result and in a callback's argument, as a type without FFI
marshalling — so a program has no use for either.

## LuaIO monad

`LuaIO s a` is the monad for operations involving a Lua callback. It
is separate from `IO` and carries a phantom
scope parameter `s`:

    LuaIO s a    -- IO involving a Lua callback from scope s
    IO a         -- normal MATA-LL IO (FFI calls, putStrLn, etc.)

`LuaIO s` is distinct from `IO`. Regular `IO` operations like
`putStrLn` can be lifted into `LuaIO s` via:

    intrinsic liftIO :: IO a -> LuaIO s a

## Scope safety via rank-2 types

The scope parameter of an export's callback is universally quantified
at the entry point, written or not:

    export processEvent :: forall s. (Int -> Int -> LuaIO s Int) -> Int -> LuaIO s Int

The `forall s.` ensures that `s` cannot escape the function body. The
callback returns `LuaIO s result`, which is tied to the scope of the
call that received it: it runs inside the export's own `LuaIO s`
action and cannot be returned as a plain `IO` value.

This is the same mechanism as Haskell's `ST` monad: the rank-2
type seals the scope, and the phantom parameter prevents escape.

Example:

    export processEvent :: forall s. (Int -> Int -> LuaIO s Int) -> Int -> LuaIO s Int
    processEvent f n = do
        liftIO $ putStrLn ("Called from Lua with " <> show n)
        f n (n + 1)

This `forall s.` scope-sealing pattern is the primary motivating use
of rank-2 quantification (the same mechanism backs `runST`). Rank-2
function arguments more generally also work — a parameter of type
`(forall a. a -> a)` may be instantiated at several types within the
body — though the scope-tag pattern above is the case the language is
designed around.

A polymorphic argument reaches such a parameter in exactly two ways, as
in GHC: a direct application (`applyBoth id`, `runST (do …)`) or `$`
(`applyBoth $ id`, `runST $ do …`). There the parameter's quantifier is
made rigid and the argument is checked against it, so `applyBoth not` is
rejected. Any other route — `map applyBoth xs`, `applyBoth . id`, `flip
applyBoth`, a list of rank-2 functions, a lambda- or do-bound variable
passed on (`\f -> applyBoth f`) — would have to fix the quantified
variable at one type on the way and is rejected (the error says so); a
`forall` type unifies only with another `forall` type of the same shape.
A parameter of rank 3 (`nest :: ((forall a. a -> a) -> Int) -> Int`)
takes a function with that signature, or a lambda, whose binder then has
the polymorphic type (`nest (\f -> f 3)`). `forall a b. T` binds two
variables, as `forall a. forall b. T` does.

## Statically known FFI calls

The scope mechanism does NOT apply to statically known FFI calls.
These use `IO`, not `LuaIO`:

    sin :: Number -> LuaPure "math.sin" Number    -- pure, no IO
    rnd :: Number -> Maybe Number -> LuaIO "math.random" Number  -- IO, not LuaIO s

Note: the `LuaIO` type family (for FFI declarations) and the
`LuaIO s` monad (for scope-tagged Lua callbacks) share a name
prefix but are distinct. The type family `LuaIO "name" T` reduces
to `IO T` (plain IO). The monad `LuaIO s a` is a separate type
that carries the scope tag.

The parser disambiguates the two forms syntactically: if the first
argument is a string literal, it is the FFI type family; if it is a
type variable, it is the scoped monad. These are represented as
distinct AST nodes internally.

Arguments crossing OUT to the host are marshalled from the mata-ll
representation by their declared type. **The argument marshaller is a complete
structural dual of the result decoder: both are renderings of one description
of the type (its boundary form, see "Boundaries between standard Lua and
MATA-LL"), so encode-then-decode is identity at every nesting depth** for
every value of every type that is accepted — a type some of whose values
would have no host form where they stand (a value whose host form is `nil`,
as a map value or a `Maybe` payload) is rejected at the declaration in the
outward direction, so no value is dropped and none is refused at run time
(see "`nil` at the FFI boundary: one convention" below). The containers are:

- a **list** becomes a plain 1-based Lua array (its elements recursively
  marshalled); the empty list is the empty array `{}`, never `nil`. A list
  whose element type has a `nil` host form (`[Maybe a]`, `[Any]`, `[()]`)
  additionally carries its length in the field `n`, Lua's `table.pack`
  convention, so a `nil` element — a trailing one too — keeps its place;
- a **tuple** becomes a positional table, a **`LuaDict` record** a name-keyed
  table (their lazy fields forced, nested structure converted);
- a **`HashMap`** becomes a keyed dict — each *value* recursively
  marshalled by the value type, so an entry whose value is `[]` is a key
  holding `{}`; keys are scalars already usable as Lua keys and
  are kept (the decoder likewise validates but does not convert keys); the
  empty map is `{}`. A value type whose host form can be `nil` has no
  outward map form (see the convention below), so every entry is a key of
  the table;
- a **`Maybe`** reached through this structural descent is *unwrapped* — `Just x`
  becomes the bare `x` (recursively marshalled, so `Just [1,2,3]` is a real
  array and `Just "s"` a native string), `Nothing` becomes `nil` (an absent
  field). The payload type's host form is never `nil` going out — `Maybe
  (Maybe a)` has no outward form — so `nil` is `Nothing` and nothing else;
- an **`Any`** is *untagged* — the dynamic ADT's scalar payload is handed over
  bare (`AnyNull` becomes `nil`); the decoder tags a host scalar back the same
  way, so an `Any` round-trips through the host unchanged;
- a **newtype** is its field: `newtype Words = Words [String]` is a Lua
  array, in every position and at every depth;
- a **recursive type** (a `LuaDict` record that contains itself through a
  list, a `Maybe`, a map, a newtype or another record) is converted at
  every depth.

An **opaque** argument — `LuaUserData`, a `LuaDict` string enum (a Lua
string on both sides), or the polymorphic type variable of a fold's threaded
state (at which any mata-ll value may stand) — is left raw with only a
shallow force (the decoder likewise leaves these untouched), so a value the
host holds without inspecting round-trips unchanged, and a host object
handed back out is the host's own object, not a copy.
A converted container is rebuilt into a **fresh** Lua value, never mutating the
mata-ll value, so a value passed to a host and then reused in mata-ll code is
not corrupted. Because an FFI call is strict in its arguments, forcing what the
host reads evaluates nothing the call does not already demand. The result
crossing back IN is decoded by the dual mechanism (arrays → cons lists, host
tables → records/tuples, dict values → `HashMap` values, a present field →
`Just`/a missing one → `Nothing`), validating each declared scalar's Lua type —
under every call form alike; see "FFI results: one rule for every call form"
below.

(A *top-level optional positional argument* declared `Maybe` in the FFI
signature is a separate feature — "Optional parameters" — where the
`Just`/`Nothing` wrapper is instead consumed positionally: `Nothing`
omits the argument. That path keeps the wrapper until it is consumed and
only marshals the payload's structure.)

## FFI results: one rule for every call form

What a host function hands back is received the same way under every
form that calls one. The DECLARED result type of one call decides two
things, and nothing else decides anything:

1. **How many of the call's return values the result takes.** A result
   declared as a top-level tuple `(a, b, …)` is Lua's multiple return
   values: the call's first n values are the tuple's n elements. A value
   the host left out is `nil` in its slot — a `Maybe` element reads it as
   `Nothing`, any other checked element reports it — and values past the
   n-th are dropped. Every other declared result is ONE value, the
   call's first; further values are dropped. The count is the
   declaration's: a declared type variable that a use instantiates at a
   tuple (the opaque threaded state of a fold-style host function) is
   one value.
2. **How that one value (the packed tuple included) is decoded**, by its
   type, recursively:

| Declared type | The host hands back | Received as |
|---|---|---|
| `Int`, `String`, `ByteString`, `Bool`, `()` | the value | the value, unchecked at the top level of a result (a `()` is whatever came back, conventionally nothing) |
| `Number` | a Lua number of either subtype | the double; `nil` or a non-number raises |
| an opaque type (`LuaUserData`, a `LuaDict` string enum, the threaded state variable) | any value | the value, untouched |
| a newtype | what its field's type says | the value decoded as the field's type |
| `Maybe a` | `nil` / a value | `Nothing` / `Just` the value decoded as `a` |
| `[a]` | a Lua array (`nil` is the empty one): a sequence, every index from 1 to its length holding a value | the list, each element decoded as `a`; a hole raises, naming its index |
| `[a]` where `a` has a `nil` host form (`Maybe b`, `Any`, `()`) | a Lua array whose length is its field `n` if it has one, its largest index otherwise | the list, a `nil` in it decoded as `a` |
| `(a, b, …)` as the result of a call | the call's first n return values | the tuple, each element decoded |
| `(a, b, …)` anywhere else — a list element, a `Maybe` payload, a record field, a map value, a constant | a positional table | the tuple, each element decoded |
| a `LuaDict` record | a table holding the declared keys | the record, each field decoded — at every depth of a recursive record; a host table that contains itself raises |
| `HashMap k v` | a keyed table | the map, keys checked against `k`, values decoded as `v` |
| `Any` | a string, number, boolean or `nil` | the tagged dynamic value |

   Inside a structure every declared scalar is checked against its Lua
   type, and a mismatch — or a shape mismatch anywhere (a number where a
   list was declared) — raises an error naming the declared type, the
   value that arrived, the position and the host function.

The forms differ only in WHEN the call is made and in what a FAILURE is;
each receives the result `T` by the rule above:

| Form | The call | The result |
|---|---|---|
| `LuaPure "f" T` | `f(args…)`, when the value is demanded | `T` |
| `LuaIO "f" T` | `f(args…)`, each time the action runs | `T` |
| `LuaTry "f" (Either String T)` | `f(args…)`, each time the action runs | a first value of `nil` is `Left` (the second value as its message, `"unknown error"` without one); otherwise `Right T` |
| `LuaCatch "f" (Either String T)` | `pcall(f, args…)`, when the value is demanded | a raised error is `Left` its message; otherwise `Right T` |
| `LuaIOCatch "f" (Either String T)` | `pcall(f, args…)`, each time the action runs | as `LuaCatch` |
| `LuaIterator "f" [T]` | `f(args…)` returns the step function; each call of it is one element | one `T` per step; a step whose first value is `nil` ends the list |
| any of the above with `":m"` | the same call spelled `arg0:m(rest…)` | as the form |
| any of the above with `"path:m"` | the same call spelled `path:m(args…)`: the method `m` of the object read at `path` | as the form |
| a constant (`LuaPure "path" T` with no arguments) | none: `path` is read, and a read has exactly one value | `T`; a tuple is therefore a positional table |
| a host callback `(a -> … -> LuaIO s T)` handed to an exported function | the host's function, called by mata-ll | `T` |

Three consequences of the rule:

- **`nil` where `Maybe a` is declared** is `Nothing` under every form
  but `LuaTry`, whose convention claims a `nil` first value as the
  failure whatever the payload type (so is a `nil` for `()` there).
- **`nil` where `Number` is declared** raises under every form but
  `LuaTry` (where it is the failure): a `nil` is not a number, and
  `Maybe Number` is how a result that may be absent is declared. Where
  the compiled code holds the value itself (`LuaPure`, `LuaIO`, a
  constant) the normalization is the inline `(value) * 1.0`, so the
  error is Lua's own arithmetic error (and a numeric string, which Lua's
  arithmetic coerces, is taken as its number); where the runtime makes
  the call
  (`LuaCatch`, `LuaIOCatch`, an iterator step, a host callback) it is
  the decoder's `declared Number but the host returned nil`, which
  refuses every non-number. A bare `Int`, `String` or `Bool` result is
  not checked under any form.
- **A wrong shape in a successful result is not a `Left`.** `Left` is
  the host function's own failure — its `error` under `LuaCatch`/
  `LuaIOCatch`, its `nil, message` under `LuaTry`. A result that does
  not fit the declared type (a missing tuple value, a `nil` Number) is
  an integration error and raises, under the guarded forms as under the
  others.

## `nil` at the FFI boundary: one convention

Inside mata-ll three different values are represented by Lua's `nil`:
the empty list, `Nothing` and `()`. Only the type tells them apart, so
at the boundary the DECLARED type decides what a value is on the host
side, and the answer is the same in both directions and in every
position — an import's argument, an optional argument, the result of a
mata-ll callback the host calls, an exported function's result, an
exported value, the result of an exported action, an argument of a host
callback (outward); an import's result under every call form, a
constant, an iterator step, an argument of a mata-ll callback, an
exported function's argument, a host callback's result (inward).

**Which values are `nil` on the host side, and which never are:**

| Declared type | The mata-ll value | On the host side | A host `nil` coming in |
|---|---|---|---|
| `Maybe a` | `Nothing` | `nil` | `Nothing` |
| `Maybe a` | `Just x` | the host form of `x`, which is never `nil`: a payload type whose host form can be `nil` (`Maybe (Maybe a)`, `Maybe ()`, `Maybe Any`) is rejected going out | — |
| `()` | `()` | `nil` | `()` |
| `Any` | `AnyNull` | `nil` | `AnyNull` |
| `[a]` | `[]` | the empty array `{}`; a list is always a table | read as `[]` (a host may leave an empty array out) |
| `HashMap k v` | the empty map | the empty table `{}`; a map is always a table | refused |
| a tuple | any | a positional table | refused |
| a `LuaDict` record | any | a keyed table | refused (a record none of whose fields can be checked is not inspected) |
| `String`, `ByteString`, `Int`, `Bool` | any, `""`, `0` and `False` included | the string, number or boolean | refused inside a structure; not checked as a bare result |
| `Number` | any | the number | refused |
| an opaque type | any | the value as it is | not inspected |

"Refused" is the decoder's error (`FFI result: declared HashMap String
[Int] but the host returned nil`, with the position and the host
function). Two host conventions read a `nil` before the type is asked:
a `nil` first value of a `LuaTry` call is its failure, and a `nil` first
value of a `LuaIterator` step ends the list (see "FFI results" above).

**A host array is read by one rule on every host.** Where the element
type has no `nil` form the array is a Lua sequence: every index from 1
to its length holds a value and no index beyond it does. A table with a
hole — `{1, nil, 3}`, or a value at index 4 and none at 3 — is not a
sequence and is refused: `the array has no value at index 2 but holds
one after it`, naming the first hole, the same index under every
interpreter (`#` alone stops at whichever border the interpreter finds;
the decoder checks the length it gives from both sides: no element up to
it is `nil`, and no integer key lies beyond it — one pass over the keys
that allocates nothing). Where the element type has a `nil` form a `nil`
is an element: the array's length is its field `n` when it has one (the
form the marshaller writes), and its largest integer index otherwise.

So an empty list is `{}` wherever it stands — on its own, as an element
(`[[]]` is `{{}}`), under a `Just` (`Just []` is `{}`), in a tuple slot,
in a record field, and as a map value: `hmFromList [("full", [1, 1]),
("empty", [])]` is `{full = {1, 1}, empty = {}}` on the host, and comes
back with both entries.

**Where a value whose host form is `nil` stands.** A Lua table holds no
`nil`, so such a value needs a place that exists without it. Where there
is one the value crosses exactly; where there is none the value has no
host form, and a type that can put such a value there is REJECTED AT
COMPILE TIME in every position whose values go out to the host, rather
than hand the host something that would come back as another value or
fail on the values that happen to arrive:

| Position | On the host side | Through the host and back |
|---|---|---|
| a call's argument | an explicit `nil` (a trailing optional argument is left out) | exact |
| a result, a constant | `nil` | exact |
| a tuple slot | no value at its index | exact: slots are read by index |
| a record field | no such key | exact: a missing key reads as `nil` |
| a list element, a trailing one included | no value at its index; the array's `n` counts it | exact: `[Just 1, Nothing]` is `{1, n = 2}` and comes back `[Just 1, Nothing]`; `[(), ()]` is `{n = 2}` |
| a map value | — | the TYPE is rejected going out: `HashMap k (Maybe a)`, `HashMap k ()`, `HashMap k Any` (assigning `nil` to a table key removes the key, so `hmFromList [("k", Nothing)]` would arrive without its entry) |
| a `Maybe` payload | — | the TYPE is rejected going out: `Maybe (Maybe a)`, `Maybe ()`, `Maybe Any` (`Just Nothing` would be `nil`, the host value `Nothing` is) |

The two rejected rows are what a Lua table and a single `nil` cannot
carry. The rule: **a signature is rejected at its declaration when one
of its types, in a position whose values travel OUT to the host,
contains a map whose value type, or a `Maybe` whose payload type, has a
host form that can be `nil`** — `()`, a `Maybe`, `Any`, a newtype over
one of these, or the threaded state of a fold (which may be any of
them). The outward positions are an import's argument (an optional
parameter included: `Just` of a `nil`-formed payload would be the
omitted argument), the result of a mata-ll callback the host calls, an
exported function's result, an exported value, the result of an exported
action and an argument an export passes to a host callback; the rule
holds at every depth of the type (inside a list, a tuple, a record
field, a newtype, a recursive record) and under every call form. For a
type variable an import leaves to its uses the rule is applied at each
use, to the type the use picks.

```
FFI import 'put': argument 2 has type 'HashMap String (Maybe Int)', which
cannot cross out to Lua from mata-ll (an argument to the host) — the map
type 'HashMap String (Maybe Int)' has values of type 'Maybe Int', whose Lua
form can be nil, and a Lua table cannot hold nil as a value: an entry with
such a value would be lost.
```

The other container positions need no such rule, each for its own
reason. A **list** carries its length in `n`, so a `nil` element is
counted whether or not a later element follows. A **tuple** has the
arity its type declares and its decoder reads each slot by index, so an
absent slot is that slot's `nil` value. A **record** field is read by
its declared key, and an absent key is the field's `nil` value —
`Nothing` at a `Maybe a` field, which is exact for the one level of
`Maybe` the payload rule leaves it. A call's **argument** and **result**
are positions of the call itself.

**The inward direction is not symmetric, and stays accepted.** Where
values of these types only arrive from the host — an import's result
under every call form, a constant, an iterator step, an argument of a
mata-ll callback, an exported function's argument, a host callback's
result — every host value has exactly one reading and none is lost: a
host table never holds a `nil`, so a map of `Maybe` values arrives with
every value a `Just` (and a `HashMap k ()` is the set of the table's
keys); a host `nil` at `Maybe (Maybe a)` is `Nothing` and any other
value `x` is `Just (Just x)`. The type merely has values (`Just
Nothing`, an entry holding `Nothing`) that the host can never send. A
signature that uses one type in both directions (an echo) is rejected
for its outward half.

What to write instead: a list of pairs (`[(k, Maybe a)]`) or a list
`[a]` instead of `Maybe a` as a map value; a map to a `LuaDict` record
with a `Maybe` field; `HashMap k a` with the absent entries left out;
`HashMap k Bool` or the list of keys for a set; one `Maybe` level, or a
`LuaDict` record with a `Maybe` field or an explicit tag, instead of a
nested `Maybe`. A host
that reads a `nil`-formed list with `#` or `ipairs` sees it end at the
first `nil`, as any Lua array with a `nil` in it does; `n` is where its
length is.

An opaque value takes no part in any of this: it crosses as it is.

## Passing mata-ll callbacks to FFI functions

An export's callback argument covers the *incoming* direction: Lua hands
a function to mata-ll. The *outgoing* direction — mata-ll handing one of its own
functions to a Lua host function — is supported when an FFI argument
itself has a function type. The motivating case is a fold-style host
API that calls the callback once per item and threads its return value
as the next state (e.g. a SQL driver folding over result rows):

    foldRows :: String
             -> (Int -> acc -> acc)        -- pure callback
             -> acc
             -> LuaPure "db.fold" acc

    foldRowsIO :: String
               -> (Int -> acc -> LuaIO s acc)  -- effectful callback
               -> acc
               -> LuaIO "db.fold" acc

The compiler wraps each function-typed FFI argument (a function type, or
a newtype over one) so the Lua host can call it with positional
arguments. The wrapper:

- applies the mata-ll callback to all of the host's arguments at once
  (mata-ll functions are n-ary, not curried);
- decodes each argument the host passes by the callback's declared
  argument type, as an FFI result of that type is decoded;
- runs the returned action for an effectful callback (whose result is
  `LuaIO s acc`), or takes the value directly for a pure one (result
  `acc`);
- returns the result to the host, marshalled by the callback's declared
  result type as an FFI argument of that type is — unless it is the
  opaque threaded state.

### The threaded state is opaque

The accumulator (`acc`) is a polymorphic type variable, so the Lua host
cannot inspect it. It therefore crosses *raw* — forced to a value, and
otherwise untouched — in all four positions it stands in: the import's
initial-state argument, the callback's accumulator argument, the
callback's result and the import's result. Which positions those are is
read off the DECLARATION, not off the type a use instantiates `acc` at,
so the state is the same mata-ll value on the host side whatever its
type: a tuple with an unevaluated component, a `Just Nothing`, a
function, a plain `data` value all come back as they went.

### Soundness is type-checked

When an FFI callback threads a polymorphic state, the compiler requires
it to be **one shared type variable** across four positions: the
callback's accumulator argument, the callback's result, the FFI's
initial-state argument, and the FFI's return type. Effectful callbacks
must use `LuaIO s acc` (not `IO acc`). A callback with no type variables
(e.g. `String -> String` for `string.gsub`) threads no opaque state and
is accepted without these constraints. See `experiments/ffi_fold.mll`.

### A callback's other type variables are chosen by each use

A callback of a stateful import may mention a type variable that is not
the state:

    forEach :: Db -> String -> (row -> acc -> acc) -> acc -> LuaPure ":fold" acc

`row` stands for the type each USE of `forEach` picks, and a value
crosses by that type's boundary form: used with a `LuaDict` record the
host's table is decoded and checked as that record, used with `Maybe
Int` a host `nil` is `Nothing`. The declaration cannot know the type, so
every use is checked when its types are known: a use that picks a type
with no boundary form (a function, a plain `data` type, an action) is a
compile error naming the import, the position and the type. Only a
variable a callback mentions may be left to the uses; a variable that
appears in no callback is rejected at the declaration, like a
polymorphic export.

## Runtime representation

Both `s` and `forall s.` are purely compile-time constructs. They
have no runtime representation. The generated Lua code for a
function receiving a callback is identical to one receiving
any other function argument — the scope safety is enforced entirely by the
type checker.

# Type families and intrinsics

The `intrinsic` keyword marks definitions whose equations are part of
the language spec and visible for type checking, but whose
implementation is provided by the compiler. Users are not intended to
define their own intrinsic type families. (Note: the current parser
does not reject a user-written `intrinsic type family`; it is
accepted. Rejecting it is a candidate enforcement fix.)

## Intrinsic type families

    intrinsic type family LuaPure (name :: Symbol) a where
        LuaPure _ a = a

    intrinsic type family LuaIO (name :: Symbol) a where
        LuaIO _ a = IO a

`Symbol` is the kind of type-level strings. It is opaque and only
consumed by intrinsic type families.

## User-defined type families

Users may define their own type families without the `intrinsic`
keyword:

    type family Element container where
        Element [a]           = a
        Element (HashMap k v) = v

These are closed families: equations are matched top-to-bottom, and a
pattern constructor (`[a]`, `'S n`, …) matches only an argument of that
exact shape. A pattern is any type without a family application or a
`forall`: a function type (`Arg (a -> b) = a`; `a %1 -> b` is the linear
arrow, a different pattern, and `a %m -> b` matches either), a tuple, a list, an applied constructor, a
variable applied to an argument (`Unwrap (f a) = a`, matching every
type that is an application: a constructor application, a list, an
action, and a tuple or a function type, read as `(,) a` and `(->) a`
applied to their last component), a promoted constructor, a wildcard
`_`, and a
variable written twice, which matches equal types only. Every equation
has as many patterns as the family has parameters, and every variable of
its result is bound by a pattern. An equation fires when it is the first
that matches and the argument is apart from every earlier equation that
would give a different result. The compiler reduces a family application both eagerly on
ground arguments AND **symbolically during unification** — including
when arguments contain type variables — so length arithmetic works:

    data Nat = Z | S Nat
    type family Plus n m where
        Plus 'Z     m = m
        Plus ('S n) m = 'S (Plus n m)
    data Vec n a where
        VNil  :: Vec 'Z a
        VCons :: a -> Vec n a -> Vec ('S n) a
    -- type-checks: Plus 'Z m ~ m, and Plus ('S n) m ~ 'S (Plus n m)
    vappend :: Vec n a -> Vec m a -> Vec (Plus n m) a
    vappend VNil        ys = ys
    vappend (VCons x xs) ys = VCons x (vappend xs ys)

A family application whose scrutinee is still a variable no equation
matches is *stuck*: it is left irreducible and deferred, not an error.
It is a type like any other — a value may have it — but no class
instance can be chosen for it: `show y` with `y :: F a` needs `Show (F
a)` in the enclosing signature's context, which the caller then owes at
the type it picks (where the application reduces). Without it the
program is rejected: "No instance for 'Show (F a)'", with the reason the
application does not reduce.
An equality between a stuck application and another type (`F a ~ Bool`)
waits until the application's arguments are known and is then decided;
the order in which an expression mentions the types does not matter. One
that nothing in the definition ever decides is an error at the expression
that needs it.
Families are NOT assumed injective — `F a ~ F b` does not imply
`a ~ b` — so two distinct stuck applications are equal only once their
arguments make them reduce to the same type or become the same. A
non-terminating family (`Loop x = Loop x`) is reported as a
"did not terminate" error rather than looping. The family above is
kind-checked at `Plus :: Nat -> Nat -> Nat` (see the Kinds section on
promoted data types), so `Plus 'True 'Z` is a kind error.

## FFI using type families

With the above, FFI declarations become:

    sin :: Number -> LuaPure "math.sin" Number
    rnd :: Number -> Maybe Number -> LuaIO "math.random" Number

`LuaPure` reduces to the bare return type; `LuaIO` wraps in `IO`.
The `Symbol` argument is consumed by the compiler during code
generation to resolve the target Lua function and is then erased from
the type.

A `Maybe` argument translates to an optional Lua parameter: `Nothing`
causes the argument to be omitted, relying on Lua's treatment of
missing arguments as nil.

A host name is spelled one of three ways, and each means the same call
under every form (`LuaPure`, `LuaIO`, `LuaTry`, `LuaCatch`, `LuaIOCatch`,
`LuaIterator`): a path (`"string.rep"`: the function read there),
`":method"` (a method of the call's first argument) and `"path:method"`
(`"io.stdout:write"`: a method of the object read at `path`).

A quantifier written on an import (`sin :: forall s. Number -> LuaPure
"math.sin" Number`) binds what an unwritten one binds: the declaration
is the one without it.

## The intrinsic keyword

`intrinsic` may be applied uniformly to type families, typeclasses,
and functions:

    intrinsic class Monad (IO m)
    intrinsic putStrLn :: String -> IO ()

The meaning is always the same: the definition is normative spec,
visible to the user and to the type checker, but only the compiler can
provide the implementation.


Monads are just like in haskell:


    class Functor f where
        fmap  :: (a -> b) -> f a -> f b
        (<$>) :: (a -> b) -> f a -> f b
        f <$> x = fmap f x

    class Functor f => Applicative f where
        pure   :: a -> f a
        (<*>)  :: f (a -> b) -> f a -> f b
        liftA2 :: (a -> b -> c) -> f a -> f b -> f c
        (*>)   :: f a -> f b -> f b
        (<*)   :: f a -> f b -> f a
        f <*> x = liftA2 id f x
        liftA2 f x y = fmap f x <*> y
        a1 *> a2 = (id <$ a1) <*> a2
        a1 <* a2 = liftA2 const a1 a2

    class Applicative m => Monad m where
        (>>=)  :: m a -> (a -> m b) -> m b
        return :: a -> m a
        return = pure
        (>>)   :: m a -> m b -> m b
        m >> k = m >>= \_ -> k

Note: `(<$>)` and `liftA2` are class methods here (GHC's `(<$>)` is a
plain function; the default makes the difference invisible), and
`Applicative` has one more method, `list_traverse` (see "Foldable and
Traversable" below). `(<$)` is a Functor method, as in GHC, with base's
default `x <$ m = fmap (const x) m`.

    class Read a where
        read :: String -> a
        -- Instances: Int, Integer, Number, Bool, String — GHC's
        -- grammar (GHC.Read over Text.Read.Lex): surrounding white
        -- space, nested parentheses, `-` before a number, radix
        -- prefixes, NaN/Infinity at Number, a string literal with
        -- its escapes at String; otherwise "Prelude.read: no parse"

    class Enum a where
        -- Instances: Int, Integer, Number (GHC's Enum Double), Bool,
        -- Ordering, (), and derived enums
        succ        :: a -> a
        pred        :: a -> a
        toEnum      :: Int -> a
        fromEnum    :: a -> Int
        enumFrom    :: a -> [a]          -- [n..]
        enumFromThen :: a -> a -> [a]    -- [n,m..]
        enumFromTo  :: a -> a -> [a]     -- [n..m]
        enumFromThenTo :: a -> a -> a -> [a]  -- [n,m..z]

    -- Range syntax desugars to Enum methods:
    --   [1..10]   →  enumFromTo 1 10
    --   [1,3..10] →  enumFromThenTo 1 3 10
    --   [1..]     →  enumFrom 1
    --   [1,3..]   →  enumFromThen 1 3
    -- A stepped range walks in GHC.Enum's direction: upward iff the
    -- second element is not below the first (stopping once an element
    -- passes the limit), downward only for a negative step. So
    -- [1,5..3] is [1], [5,1..3] is [5], [3,1..5] is [], and a zero
    -- step is an infinite list of the start when it does not exceed
    -- the limit ([1,1..5]) and [] when it does ([5,5..1]).
    -- At Int the instance is GHC.Enum's: [n ..] is [n .. maxBound],
    -- [n, m ..] runs to maxBound or minBound by its direction, and a
    -- range that reaches a bound ends there ([maxBound - 1 ..] is
    -- the two elements; no walk computes maxBound + 1).

# Type inference

MATA-LL uses a combination of Hindley-Milner unification and
bidirectional type checking.

## Annotation rule

All top-level definitions must have explicit type signatures. All
sub-expressions (let bindings, where clauses, lambda arguments, local
definitions) are inferred and do not require annotations; a local
binding may have one (see "let/in and where").

    -- required: top-level signature
    mapTree :: (a -> b) -> Tree a -> Tree b
    mapTree f (Leaf x)     = Leaf (f x)
    mapTree f (Branch l r) = Branch (mapTree f l) (mapTree f r)
        where
            -- inferred: no signature needed
            go t = mapTree f t

## How the two systems interact

Bidirectional checking is used when type information is available from
context. The known signature of a top-level definition, a typeclass
method, or an FFI declaration flows inward (checking mode), pushing
expected types into subexpressions.

Hindley-Milner unification is used for local inference where no
contextual type is available. Inside a function body, let bindings and
intermediate expressions are inferred via unification without
requiring annotations.

The boundary is clean: signatures at the top provide the starting
type, bidirectional checking pushes it down, and HM fills in the
gaps locally.

## Consequences

- Typeclass method implementations are checked against the method's
  declared signature, not inferred independently. A method signature's
  own context (`traverse`'s `Applicative f`; a source class's
  `describeWith :: Show b => a -> b -> String`) is part of the method's
  type: inside an instance body or a default body it is in scope as a
  given at the instance's type, and a use of the method emits it at the
  instantiated type alongside the class's constraint, as in GHC. It may
  constrain one of the method's own variables, the class variable
  (`eqm :: Eq a => a -> a -> Bool`: at `instance C [a]` the body is
  given `Eq [a]`) or a compound type (`showIt :: Show (f a) => f a ->
  String`) — what GHC2021 allows. A class that is not in scope and a
  variable the method's type does not mention (GHC: ambiguous) are
  rejected at the class declaration.
- A signature's context is a set of givens at the types it is written
  at, whatever their shape (`Size (Pair a b) =>`, `Show [a] =>`, `Show
  (F a) =>`, `Show Int =>`): a wanted is solved by a given at exactly
  that type (or a subclass's) before any instance is tried, and a given
  is never read backwards — `Show [a]` is no evidence for `Show a`. A
  use owes the context at the types it instantiates it at.
- Every use of a class method emits that class's constraint — `succ`
  wants `Enum a`, `>>=` wants `Monad m`, exactly as `show` wants `Show
  a` — and the constraints left over at a definition's boundary are
  judged by what the definition's final type determines: a variable
  nothing determines is an "Ambiguous type" error (after Haskell 2010
  defaulting, so `succ 1` is `succ (1 :: Integer)` while `maxBound`
  alone is ambiguous), a signature variable the context does not
  constrain is "No instance for 'Monad m'" with the context to add, and
  an existential or higher-rank variable without evidence is rejected
  as not polymorphic enough. The monad hierarchy is no exception: a
  do-block's monad is whatever its `>>=` unifies the statements with
  (IO in `main`, Maybe in a `Just` chain), never a default.
- FFI declarations always have full signatures, giving the
  bidirectional checker a rich starting point.
- Error messages can always point to the nearest enclosing signature
  as the source of the expected type, since one is never far away.
- The compiler never needs whole-program inference.

# Conversion to Lua bytecode

## Boundaries between standard Lua and MATA-LL

The only place where plain Lua variables may pass to MATA-LL are
through FFI function calls.

Lua modules compiled from MATA-LL must not clutter the global
namespace. All definitions must be local; FFI exports must be passed
via the module's return value. An export may be a function, an IO/LuaIO
action, or a plain value. A function export becomes a callable wrapper;
an IO/LuaIO-action export becomes a wrapper that PERFORMS the action
when the host calls it; and a value export is marshalled to Lua
directly, by the SAME result contract a function's return value uses —
the same type-directed conversion, so a scalar becomes a Lua number, a
`LuaDict` record a keyed table, a tuple a positional table, a `Maybe`
its payload or `nil`, a finite list a Lua array. As on the function-result
edge, a lazy or infinite structure cannot cross the strict Lua boundary
(Lua cannot hold an unevaluated tail); this is inherent and one-way —
the import side turns a Lua iterator INTO a lazy list, but the export
side cannot hand an infinite list back out.

The signature of anything that touches the boundary — an `export`, and
equally an FFI IMPORT (`LuaPure`/`LuaIO`/`LuaTry`/`LuaIOCatch`, which
calls INTO Lua) — is checked at compile time: every type that crosses
must have DEFINED marshalling behavior — a shape the host is meant to
see — or the declaration is rejected. Direction is symmetric: an
export's ARGUMENTS cross Lua→MATA-LL (they must be *importable*) and its
RESULT crosses MATA-LL→Lua (it must be *exportable*); an import is the
mirror — its arguments cross MATA-LL→Lua and its result comes back
Lua→MATA-LL. The allowed *value* set, in both directions and
recursively, is:

  - scalars — `Int`, `Number`, `Bool`, `String`, `ByteString` — and
    `()`. A host
    number crossing IN at `Number` is delivered as a double whatever
    subtype the host used (`tonumber "5"`, `string.len`, `os.time` and
    a table field holding `3` are Lua integers on 5.3+): a bare result
    is normalized at the call, a nested one (a list element, a tuple
    or `LuaDict` field, a map value, a `Maybe` payload, a `LuaTry`/
    `LuaCatch` payload, an iterator element, a host callback's result,
    an exported function's argument) by the decoder
    — and for a validation-only record or tuple, which stays the host's
    own table, the normalized double is written back into that table's
    field, the one write the pass-through makes;
  - the opaque `LuaUserData` interop handle;
  - `[a]` iff `a` is allowed; tuples iff every element is allowed;
  - `HashMap k v` iff `k` is a scalar Lua key and `v` is allowed;
  - `Maybe a` iff `a` is allowed — the designed optional shape (`nil` ↔
    `Nothing`);
  - `Any` — the dynamic boundary type (its runtime conversion is defined
    by the code generator);
  - a `LuaDict` record iff every declared field is allowed — it crosses
    as a name-keyed table;
  - a NEWTYPE iff its single underlying field is allowed — a newtype is
    transparent (the value IS its field, with no wrapper), so it has the
    field's representation in every position, at every depth and in
    both directions: a newtype over a list is a Lua array, over a
    `Maybe` argument an optional parameter, over a function a callback,
    over a scalar a map key; this is how
    `newtype FileHandle = FileHandle LuaUserData` and the whole `LIO`
    file API cross;
  - a RECURSIVE `LuaDict` record or newtype — one that contains itself
    through a list, a `Maybe`, a map, a tuple, a newtype or another
    record — crosses at every depth. A host table that contains ITSELF
    is not a value of such a type: decoding it raises (`the table
    contains itself`), where a table merely reached twice is decoded
    twice. A type whose expansion never returns to itself (`data T a = T
    { next :: Maybe (T [a]) }`, a newtype that is its own field) has no
    finite description and is rejected;
  - `Either String a` as the result of a `LuaTry`/`LuaIOCatch` import
    only — there the `pcall` wrapper BUILDS and interprets the
    `Left`/`Right` tags, so this is a designed shape and only the inner
    `a` is checked;
  - `IO a` / `LuaIO s a` as an export RESULT (an action export) iff `a`
    is exportable — and as a callback's result. An action in any other
    position, in either direction, is rejected: as an import's argument,
    as a list element, as the payload of another action it would be
    handed to the host as the closure mata-ll runs it by.

There is ONE statement of this set in the compiler (the boundary form of
a type, `boundary.rs`): the typechecker accepts a signature exactly when
every position has a form, and the code generator converts each position
by that same form — the same in every position the type can stand in,
under every call form, and on every host.

A plain user or prelude `data` type with real constructors — whatever
their number and their fields, including `Either` (outside a
`LuaTry`/`LuaIOCatch` result), `Ordering`, and `ExitValue` — is
REJECTED even when its fields would each marshal. It has no designed FFI
shape: it would cross only as MATA-LL's internal `{tag, fields…}` table,
which has no meaning to a Lua host. To carry structured data across the
boundary, use a `LuaDict` record (a name-keyed table); for a dynamic
scalar, use `Any`; or encode the value as a scalar or a list. A newtype
over a marshallable type crosses transparently; a plain `data` type does
not.

A function (a callback) is marshallable in exactly ONE position: as a
DIRECT top-level argument of the export. There the callback's own
arguments cross MATA-LL→Lua (each must be *exportable*) and its result
crosses back Lua→MATA-LL — its `LuaIO s a` effect is unwrapped, so the
payload `a` must be *importable*, and the result must be a `LuaIO`
action (untrusted Lua functions are assumed effectful). A function
ANYWHERE ELSE is rejected: nested inside a tuple/list/`Maybe`/record, in
result position, or as a callback's OWN argument (a
callback-taking-a-callback). This is not an arbitrary restriction — it
is exactly the shape the code generator fully marshals; every other
arrow position would be passed to Lua opaque and leak.

Rejected — a compile-time error naming the binder, the position and the
direction — is anything else: a plain `data` ADT with no designed shape
(above), a bare polymorphic type variable (Lua has no representation for
a polymorphic value), a class-constrained type (a dictionary cannot
cross), a region-scoped `ST`/`STArray` handle, an `IORef` cell (it
holds a mata-ll value, possibly unevaluated), an `IO`/`LuaIO`
action anywhere but as the result of an export or of a callback (a Lua
caller cannot supply an action and a Lua host cannot run one), a
`HashMap` whose key is not a scalar (or a newtype over one), and
a function in any non-top-level-argument position. The designed
exceptions to the type-variable rule are the two kinds of variable an
import with a callback may carry (see "Passing mata-ll callbacks to FFI
functions"): the threaded STATE of the fold pattern, a single shared
variable that round-trips through Lua opaquely, and a callback's other
variables, which each use of the import instantiates and which are
checked at every use.

When MATA-LL is intended to run standalone, the compiler appends an
entry-point stub to the emitted `.lua` file itself (a single
self-contained file — no separate `main.lua` is produced) that calls
into the program. See "Standalone MATA-LL" below for the exact stub.

## Function bodies in MATA-LL

The compiler is free to split up functions defined in MATA-LL to
multiple Lua chunks or functions, as long as the semantics are
unaffected.

In particular, the compiler is free to decide whether to split a large
if block into calls of sub-functions.

The compiler may inline functions whenever deemed necessary.

## Pattern matching

Pattern matching is supported for function definitions, case blocks,
and assignments. A monadic bind `pat <- action` accepts any pattern; a
failable one desugars with GHC's MonadFail fallback (the block's monad's
`fail`, see Do-notation). Local-binding PARAMETERS
(`let f (a, b) = e`, where-bindings) accept any pattern too, and a local
function has as many equations as a top-level one, matched top to
bottom with the partial-function fallback past the last.

A PATTERN BINDING `pat = e` (Haskell 2010 §4.4.3.2) takes any pattern,
at the top level and in `let`, do-`let` and `where` groups: `(lo, hi) =
(1, 9)`, `Just k = lookup …`, `[p, q] = …`, `x : xs = …`, `whole@(a, _)
= …`, `a :+: b = …`, `(:+:) a b = …`, with guards and a `where` block
like any right-hand side (a declaration whose head has a constructor
operator and no other is a pattern binding — an operator that begins
with a colon is never defined by an equation). The
variables are in scope for the right-hand side itself and for the
sibling bindings. The binding is lazy: the match happens when one of
its variables is first demanded — the whole pattern at once — and never
if none is, so `let Just k = Nothing in 5` is `5`; a failed match
raises `Non-exhaustive patterns in Just k`. At the top level each
variable of the pattern needs its type signature, like every top-level
binding (`lo, hi :: Int`), and the signature has no class context (GHC:
"Overloaded signature conflicts with monomorphism restriction"). Class
and instance bodies take no pattern bindings.

AN INFIX PATTERN `p1 conop p2` (Haskell 2010 §3.17.1) matches the
constructor operator `conop` — the list's `:`, a symbolic constructor
(`a :+: b`, qualified `a M.:+: b`) or a constructor in backticks (``l
`Node` r``) — and a chain of them groups by the constructors' fixities
exactly as an expression chain does: under `infixl 6 :+:`, `infixl 7
:*:` the pattern `a :+: b :*: c` is `a :+: (b :*: c)`, under `infixr 5
:&` `a :& b :& _` is `a :& (b :& _)`, `n :> x : rest` groups by the
fixities of `:>` and `:`, and two constructors of one precedence that
do not chain are the precedence error of the expression. A negative
literal is an operand of its own under any fixity (`n := -1`). The
prefix form is a pattern as well (`(:+:) a b`, `(:) x xs`). An operator
in parentheses that is not a constructor is a VARIABLE pattern: `apply
(<+>) a b = a <+> b` binds the parameter `<+>`.

A LAZY PATTERN `~p` (Haskell 2010 §3.17.2) matches without looking:
the match always succeeds, the variables of `p` are bound to what
matching `p` would give, and `p` is matched when one of them is first
demanded. `f ~(a, _) = 5` is `5` for `f undefined`; `g ~(Just x) n = if
n > 0 then x else 0` is `0` for `g Nothing 0` and raises
`Non-exhaustive patterns in Just x` for `g Nothing 1`. It is an atomic
pattern and stands wherever a pattern does — parameters, lambdas, case
alternatives, `<-` statements, generators, pattern guards, inside other
patterns, and at the root of a pattern binding, where it changes
nothing (a pattern binding is lazy already). A lazy pattern is typed
like any other, and it cannot match a `%1` argument.

A BANG PATTERN `!p` (GHC's BangPatterns, on in its default language)
evaluates the value to weak head normal form and then matches `p`: `f
!x = …` is strict in `x` whether or not the body uses it, `k !_ y = y`
evaluates what it ignores. The evaluation happens at the pattern's
position in the left-to-right, top-to-bottom match — `f !x 0 = 1; f x n
= 2` evaluates `x` before the second column is looked at. A bang at
the head of a `let` or `where` binding makes the binding strict: `let
!x = e in b` evaluates `e` before `b`, a `where !x = e` before the
equation's first guard, a do block's `let !x = e` before the statements
after it; with a pattern (`let !(a, b) = e`) the match itself is
performed there. A strict binding is not allowed at the top level.

`!` and `~` have these meanings only as a prefix — set off from what
precedes them and glued to what follows, GHC's rule: `f !x`, `(!a,
b)`, `P !Int`. With a space after it, or glued on both sides, `!` is
the operator of that name (`xs ! 0`, `xs!0`, `(xs !)`), which a
program may define, and so is `~`. The prefix spelling in an expression
is an error ("Bang pattern in expression context: !y").

Non-exhaustive function definitions and case expressions are rejected
at compile time (the type checker performs exhaustiveness checking) —
every function definition, a local one of a `where`, `let` or do-`let`
group like a top-level one.
What the check cannot decide — literals without a catch-all, guards
that may all fail — compiles to a match that fails at run time for the
values it leaves out, with GHC's text for the construct: a case raises
"Non-exhaustive patterns in case" when its value is demanded
(CAVEATS.md lists the gaps and the texts).

Patterns are linear, as in Haskell: the patterns bound together by one
construct — the parameters of one function equation or lambda, or the
pattern of a case alternative, a `<-` statement, a generator, a pattern
guard or a pattern binding — name each variable at most once. `same x x
= True` is a compile error ("Conflicting definitions for 'x'"), not an
equality test; write `same x y | x == y = True`.

The equations of one function follow each other directly. Another
declaration between them, the function's own type signature included,
ends the function, and a later equation for the same name is then a
second definition — a compile error ("Multiple declarations"), like
every other name a module declares twice in one namespace. The same
rule (Haskell 2010 §4.4.3.1) governs every local binding group — a
`where` block, a let-expression, a do-`let`, a guard or comprehension
`let`: adjacent equations of one name are one local function (its
guards fall through to the next equation, and a mismatch past the last
equation raises "Non-exhaustive patterns in function <name>"), while a name a
group binds twice, by two value bindings or by equations another
binding separates, is "Conflicting definitions for 'x'" with both
locations named.

Pattern matching semantics:

    data Tree a = Branch (Tree a) (Tree a) | Leaf a

    depth :: Tree a -> Int
    depth (Leaf _)          = 0
    depth (Branch a b)      = 1 + max (depth a) (depth b)

    depth (Branch (Branch (Leaf 1) (Leaf 2)) (Leaf 3))

Could translate into:


    local depth = function(t)
        if t[1] == 1 then
            -- leaf
            return 0
        elseif t[1] == 2 then
            -- branch
            return 1 + math.max(depth(t[2]), depth(t[3]))
        end
    end


# Standalone MATA-LL

The compiler looks for a declaration of main at the top level and if
it finds one, compiles the .mll file to a standalone .lua file with
a stub at the end that calls into it:


my.mll

    main :: IO ()
    main = ...

The generated .lua file ends with an entry-point stub that runs the
program only when the file is executed directly, and stays quiet when
it is loaded as a module via `require`:

    local __mll_arg1 = ...
    if __mll_arg1 == nil or (arg ~= nil and __mll_arg1 == arg[1]) then
        __mll_run(__mll_fn[N]())
    end

The test distinguishes the two invocation styles even when command-line
arguments are present: a standalone interpreter (`lua my.lua x y`)
fills both the chunk's varargs and the global `arg` table from the
same command line, so the first vararg equals `arg[1]` (or is nil with
no arguments), while `require` passes the module name as the first
vararg, which does not match `arg[1]`.

The stub invokes an internal runner over `main`'s compiled action
(`__mll_fn[N]` above) rather than a bare `main`, because `main` is not
declared as a function exported to Lua. When `main` has to be evaluated
before it can be performed — `main = if debug then a else b`, `main =
loop 0` over a `loop` that selects its action — the slot holds a
suspension of the action and the stub reads `__mll_run(__mll_fn[N])`.
The compiler can also execute the result directly via the embedded mlua
runtime when invoked with --run.

Command line arguments are not passed to main, nor is a return value
passed back to the OS.

For both, library functions should be used:

  getArgs :: IO [String]
  exit :: ExitValue -> IO ()

  data ExitValue = Normal | Err Int

# Do-notation

Do should be desugared just like in haskell.

    main :: IO ()
    main = do
        x <- rnd 1.0 (Just 6.0)
        putStrLn (show x)
        let y = x + 1.0
        putStrLn (show y)

Desugaring: `x <- e; rest` becomes `e >>= \x -> rest`,
bare `e; rest` becomes `e >>= \_ -> rest` (Haskell 2010 writes `e >>
rest`; see HASKDIFF.md for the one case where the two differ), and a
pattern bind `p <- e; rest`
becomes `e >>= \v -> case v of { p -> rest; _ -> fail "…" }` (Haskell
2010 §3.14), where `fail` is the Prelude's `MonadFail` method and the
fall-through arm is present only when `p` can fail to match (GHC's
`isIrrefutableHsPat`: a variable, `_`, a tuple, `()`, an as-pattern, or
a single-constructor/newtype pattern of such cannot). The message is
GHC's, `Pattern match failure in 'do' block at FILE:SPAN`. The Prelude
declares `class Monad m => MonadFail m where fail :: String -> m a` with
instances for `[]` (drops), `Maybe` (`Nothing`), `IO` and the scoped
`LuaIO s` (raise `user error (…)` when run); a monad without an instance
rejects a failable bind at compile time.

# Case expressions

Pattern matching on function definitions is specified. case ... of
should be handled just like in haskell.

    describe :: Tree a -> String
    describe t = case t of
        Leaf _     -> "leaf"
        Branch _ _ -> "branch"

The compiler is free to generate multiple Lua functions for
optimization or structuring.

An alternative's right-hand side is a declaration's right-hand side
with `->` in place of `=` (Haskell 2010 §3.13 `alt → pat -> exp [where
decls] | pat gdpat [where decls]`, next to §4.4.3's `rhs`): a body or a
guard chain, then one optional `where` block.

    clamp :: Maybe Int -> Int
    clamp m = case m of
        Just n | n > hi    -> hi
               | n < lo    -> lo
          where hi = 100
                lo = 0 - hi
        Just n  -> n
        Nothing -> none
          where none = 0

The block scopes over every guard and every guarded body of its
alternative and over nothing else: it sees the variables the
alternative's pattern binds, its names shadow outer ones, and they are
not in scope of the alternative that a failed guard chain falls through
to (`Just n -> n` above). Its bindings are lazy and shared — each is
evaluated when a guard or body first demands it, at most once per
match — and a strict binding (`where !k = e`) is evaluated when the
pattern has matched, before the first guard. It takes the declarations
every `where` block takes (see "let/in and where").

Which construct a `where` belongs to is decided by the layout rule: on
the alternative's line, or on a line indented past the alternatives'
column, it continues the alternative and is the alternative's; at or
left of that column it ends the alternatives and belongs to the
enclosing equation. An alternative has one `where` block, and it ends
the alternative: a second `where` indented past the alternatives ends
the case too (it is the enclosing equation's), and a guard after the
block is a parse error.

The alternatives may be written in explicit braces, separated by `;`
— `case m of { Nothing -> 0; Just n | n > 0 -> n | otherwise -> 0 }` —
with guards as in the layout form; an alternative may be empty (`;;`, a
leading or trailing `;`). Without braces a `;` separates them as well:
`(case m of Nothing -> 0; Just n -> n) + 1`. A written `;` is the
separator of the innermost block it stands in — the module's
declarations, a class or instance body, a `where` or `let` group, a
`do` block, a case's alternatives — exactly like the one the layout
rule inserts at a line start (§10.3), so `do print 1; print 2` and `f x
= a + b where a = 1; b = 2` are one-line blocks.

Every one of these blocks has the explicit form the case has (Haskell
2010 §10.3 defines layout as the insertion of these very tokens): `do {
a; b }`, `let { a = 1; b = 2 } in a + b`, `f x = y where { y = x }`,
`class C a where { m :: a -> Int }`, `instance C T where { m _ = 1 }`,
`data E a where { I :: Int -> E Int }`, `type family F a where { F Int
= Bool }`, and the module's body, `module M where { f = 1; g = 2 }`.
Inside the braces the layout rule is off: a line may start at any
column, the first included, and only a `;` separates items. The two
forms nest in either direction — a laid-out block inside braces opens
at the column of its first item, whatever encloses the braces — and
`{}` is the empty block wherever one is legal (`where {}`, `let {} in
e`, `case v of {}`; an empty `do` is an error either way). An explicit
block ends at its `}` and nowhere else, so a token that would have
ended a laid-out block (a `)`, a `,`, an `in`, the next declaration) is
a parse error inside braces. "Innermost" is strict,
as in GHC: in `case x of { 1 -> do a; _ -> b }` and `case x of { 1 -> y
where y = 1; _ -> 2 }` the `;` continues the `do` block and the `where`
block, and both are parse errors at the `->`; parenthesise the inner
construct or put it on lines of its own.

A case may have no alternatives (GHC's EmptyCase): `case v of {}`, or
with layout a `case v of` whose next line is not indented past the
enclosing block's items. It evaluates its scrutinee and has any result
type; it is exhaustive — and compiles — exactly when no constructor can
build a value of the scrutinee's type, which makes it the elimination
of a type without constructors:

    data Void

    absurd :: Void -> a
    absurd v = case v of {}

At a type that has values it is a non-exhaustive match, rejected like
every other (CAVEATS.md). The checker gives it the one alternative `!_
-> error "Non-exhaustive patterns in case"`, so evaluating it raises
whatever its scrutinee raises. Under a linear arrow it consumes its
scrutinee (`absurd :: Void %1 -> a`).

# if/then/else

The syntax is just like in haskell:

    if cond then whentrue else whenfalse

Both in pure and monadic code. In monadic code, we offer when in
addition:

    when :: Applicative f => Bool -> f () -> f ()
    when cond action = if cond then action else pure ()

# let/in and where

where and let semantics should be just as in haskell.

A `let`, `where` or do-`let` group is a declaration group (Haskell 2010
§4.5): mutually recursive, lazy, and typed in dependency order — a
binding is generalized before the bindings that use it are checked,
wherever it stands in the group, and a binding with a type signature is
polymorphic for the others even inside its own cycle. The monomorphism
restriction is the report's (§4.5.5): a function binding is generalized
with the class constraints its body raises (`g x = show x` is `Show a =>
a -> String`), a simple or pattern binding keeps a constrained
variable. Which groups are generalized at all is GHC's rule with
`MonoLocalBinds`, the setting `GADTs` and `TypeFamilies` imply: a group
without signatures that mentions a parameter of the enclosing function,
a pattern-bound variable, or a local binding whose type is still open,
has one type; give the binding a signature where it must serve at two.

A local binding may carry a type signature, before or after its
equations (`h :: Bool -> String`, `twice, thrice :: Int -> Int`), with a
class context if it needs one (`go :: Show b => b -> String`). The
signature's variables are quantified where it stands, except those the
enclosing signature binds with a written `forall`, those of the
enclosing instance head and the class variable in a default method,
which scope over the definition's body
(`ScopedTypeVariables`). The differences that remain from GHC — a
class-polymorphic local binding is compiled once per type it is used
at — are in HASKDIFF.md, "Local bindings are generalized as GHC does
with MonoLocalBinds".

Inside a do block, `let decls` alone is the let statement: its names are
in scope for the statements after it, and it has no `in`. `let decls in
e` is an expression statement — the let-expression — in any position of
the block, with the `in` on the bindings' line or indented past the
block's statements (Haskell 2010 §3.14); its names are not in scope
after it. An `in` at the statements' column after a let statement is a
parse error, as under GHC (the layout rule begins a new statement
there).

Note: as stated under Pattern matching, a `let`/`where` pattern BINDING
takes any pattern and is lazy — it never fails where it stands, only
where a variable it binds is demanded. Local FUNCTIONS take any
pattern, in as many equations as needed, with guards and a per-equation
`where`, in `let` and `where` alike (see Pattern matching).

# Lambda syntax

If you write

    \ a b -> a + b

You get a lambda. Writing

    \a -> \b -> a + b

Shall be semantically equivalent to the first one.

Pattern matching in lambda arguments is supported.

The backslash is a symbol character (Haskell 2010 §2.2), and a lambda's
backslash is the symbol run that is exactly `\`: `\x`, `\(a, b)`, `\_`
and `\[x]` start lambdas, while a backslash glued to another symbol
character is part of an operator name (`\\`, `/\`, `$\`). A lambda whose
first pattern starts with a symbol takes a space: `\ ~(a, b) -> a`, `\ !x
-> x`, `f $ \x -> x`.

# Guards

Guards are supported on function definitions and case branches, and a
`where` block after the guards scopes over all of them in both (see
"Case expressions" for the alternative's):

    absolute :: Int -> Int
    absolute n | n < 0     = -n
               | otherwise = n

    classify :: Int -> String
    classify n = case n of
        0             -> "zero"
        n | n > 0     -> "positive"
          | otherwise -> "negative"

`otherwise` is defined as `True` in the prelude.

# List comprehensions

Haskell-style list comprehensions are supported with generators,
guards, and pattern-matching generators:

    evens = [x | x <- [1..20], x `mod` 2 == 0]
    pairs = [(x, y) | x <- [1..3], y <- [1..3], x /= y]
    oks   = [v | Ok v <- results]

A generator desugars to the Prelude's `concatMap` and a guard to an
`if` — always the Prelude's `concatMap`, also in a module that defines
or imports a `concatMap` of its own, hides the Prelude's, or has a local
variable of that name. The same holds for the other names syntax stands
for: the `enumFrom…` methods of a range, the `&&` of a comma between
guard conditions, the `error` of a failed pattern match, the `>>=` and
`fail` of a `do` block.

# Literals

Numeric literals are polymorphic, exactly as in Haskell. An integer
literal has type `Num a => a` (it is `fromInteger` applied to the
literal), and a decimal literal has type `Fractional a => a` (it is
`fromRational` applied to the literal):

    42    :: Num a => a
    3.14  :: Fractional a => a

At a concrete `Int` type `fromInteger` is the identity and is erased,
so `(42 :: Int)` compiles to the bare Lua integer `42`; a decimal
literal at `Number` compiles to the bare Lua float `3.14`. An integer
literal at `Number` is GHC's `fromInteger` at Double, applied at
compile time: the nearest double, spelled as a Lua float (`(42 ::
Number)` is `42.0`, `9007199254740993 :: Number` is `9007199254740992.0`,
`-0 :: Number` is `-0.0`), and `fromInteger`/`fromIntegral` of an
`Integer` value at `Number` is the same conversion at run time: the
nearest double at every magnitude, ties to even, `Infinity` beyond the
double's range. A `Number` is an IEEE double on every host —
it never carries Lua's integer subtype, so `Number` arithmetic never
wraps at 2^63 and a Number's sign of zero survives; `Int` is the
integer subtype where the host has one (see CAVEATS "Int overflow
wraps silently").

An integer literal in a *pattern* is Haskell 2010 §3.17.2's: it
matches a value `v` of type `a` exactly when `v == fromInteger k`,
with the `Eq a` and `Num a` instances of the scrutinee's type — so a
definition that matches a literal at a signature variable needs both
classes in its context (`(Num a, Eq a) => …`; `Num a` alone is
rejected, as in GHC). At a user `Num` type the match calls the type's
own `==` on the scrutinee and the literal converted by its
`fromInteger` (converted once per literal and type, not per match);
at `Int` the literal's value is `fromInteger` at `Int`, which wraps an
out-of-range literal exactly as GHC does. A fractional literal pattern
(`0.5`) matches at `Number` only.

An unconstrained numeric literal is resolved by GHC's defaulting rule
`default (Integer, Number)` (matching GHC's `(Integer, Double)`):
the first of `Integer` then `Number` whose instances satisfy the
variable's (standard) class constraints is chosen. So `show 5` is
`show (5 :: Integer)`, while `show (5 / 2)` resolves to `Number`
(because `Integer` is not `Fractional`). A variable also constrained
by a non-standard (user) class is not defaulted — such a use is
ambiguous and needs an annotation, matching GHC.

String literals use double quotes with C-style escape sequences:

    "hello\n"
    "tab\there"
    "quote: \""

# Numeric classes

The numeric typeclass hierarchy is built in, with GHC's signatures — one
deviation: mata-ll has no `Rational` type, so `fromRational` takes a
`Number` (see CAVEATS.md, "`fromRational` takes a `Number`"):

    class Num a where
        (+), (-), (*) :: a -> a -> a
        negate, abs, signum :: a -> a
        fromInteger :: Integer -> a

    class Num a => Fractional a where
        (/) :: a -> a -> a
        recip :: a -> a
        fromRational :: Number -> a

    class (Num a, Ord a) => Real a          -- superclass marker

    class (Real a, Enum a) => Integral a where
        quot, rem, div, mod :: a -> a -> a
        quotRem, divMod :: a -> a -> (a, a)
        toInteger :: a -> Integer

`Int` and `Integer` are `Num`, `Real`, and `Integral`. `Number` is `Num`,
`Real`, and `Fractional` (`Int` and `Integer` are deliberately not
`Fractional` and `Number` is deliberately not `Integral`, exactly as GHC). You can
write ordinary polymorphic numeric code (`sum :: Num a => [a] -> a`,
`average :: Fractional a => [a] -> a`) and give a hand-written `Num`
instance to a user type (e.g. a modular-arithmetic newtype).

`quot`/`rem` truncate toward zero (the remainder takes the dividend's
sign); `div`/`mod` floor (the remainder takes the divisor's sign) —
matching GHC's negative-number semantics exactly.

Two deliberate deviations (see CAVEATS): mata-ll has no `Rational`
type, so `fromRational` takes a `Number` (the representation a decimal
literal already uses); and `Real` carries no `toRational` method for
the same reason.

# Typeclass instances


    instance Show PersonType where
        show Human = "Human"
        show LLM   = "LLM"

    instance Show a => Show (Tree a) where
        show (Leaf x)     = "Leaf " <> show x
        show (Branch l r) = "Branch (" <> show l <> ") (" <> show r <> ")"

The `where` part is optional (Haskell 2010 §4.3.2): `instance Tag Bool`
defines no method, so every method is the class's default, and
`instance Tag Bool where` followed by a line that is not indented past
the declaration is the same instance. A method that has no default and
is left out is warned about at the instance, and a use of it is an
error (HASKDIFF.md, "Every builtin class carries GHC's defaults").

Superclass constraints on instances? Yes, with Haskell 2010's rule
(§4.3.2): for `instance cx => C (T u1 … uk)`, every superclass
constraint `S (T u1 … uk)` must be entailed by the context `cx`
together with the instances in scope — the same instance resolution a
use site goes through, with the context as the givens. So under
`class Eq a => Container a`, `instance Eq a => Container [a]` is
accepted (the list's `Eq` needs `Eq a`, which the context provides),
`instance Ord a => Container [a]` is accepted (`Ord a` provides its
superclass `Eq a`), and `instance Container [a]`, `instance Show a =>
Container [a]` and `instance Eq a => Container (Pairs a b)` over a
`deriving (Eq)` type with two parameters are rejected, naming the
missing constraint: "instance 'Container [a]' needs 'Eq [a]' for its
superclass 'Eq', which needs 'Eq a', and the instance has no context:
add 'Eq a' to the instance context". The witness can be a builtin
instance (`Eq Int`), a structural one (the `Eq`/`Ord`/`Show`/
`Hashable` of lists, tuples and `Maybe`), a written one with a context
(`instance Show a => Show (Tree a)` for `instance Show a => Pretty
(Tree a)`) or a derived one, and may be declared anywhere in the
module — every instance head is registered before any instance is
checked, so declaration order does not matter.

Orphan instance rules? An orphan instance is rejected in the program's
main module; imported modules may declare them (HASKDIFF.md, "Orphan
instances").

# Typeclass dispatch strategy

Via monomorphization. The compiler generates a specialized copy of
each polymorphic function for every concrete type it is instantiated
at. This eliminates dictionary-passing overhead at runtime, which
matters for the Lua target where every extra table lookup and closure
allocation is felt.

Polymorphic recursion — where a function calls itself at a
progressively different type — cannot be monomorphized: the type
grows without bound, so there is no finite set of specializations
to generate. The compiler detects this and falls back to
dictionary-passing for the whole function.

    data Nested a = NNil | NCons a (Nested [a])

    showNested :: Show a => Nested a -> String
    showNested NNil = "end"
    showNested (NCons x rest) = show x <> " > " <> showNested rest

    main :: IO ()
    main = do
        let n = NCons (1 :: Int)
                      (NCons [2, 3]
                             (NCons [[4, 5], [6]] NNil))
        putStrLn (showNested n)

Here `showNested` calls itself at `Nested [a]`, then `Nested [[a]]`,
and so on — each recursive occurrence is a strictly larger type. This
program compiles and runs, printing:

    1 > [2,3] > [[4,5],[6]] > end

Mechanically: monomorphization tries to specialize `showNested` at
`Nested Int`, which demands a specialization at `Nested [Int]`,
which demands `Nested [[Int]]`, and so on. When 17 trial
specializations of one function exist and an 18th is wanted, the
compiler gives up on that function, **discards those trial specializations, and
rewrites the entire function to dictionary-passing** — there is no
mix of monomorphized shallow copies and a dict-passing tail; every
call site of the function, however shallow, passes a dictionary. The
typeclass method is then looked up from a Lua table parameter instead
of being resolved statically. The emitted top-level call and the
recursive call look like:

    showNested({ show = show_Int }, value)   -- from main
    showNested(__dict1_Show, rest)           -- the recursive call

A function with several constraints takes one dictionary parameter per
constraint, in declaration order, named by position and class
(`__dict1_Show`, `__dict2_Show` for `(Show a, Show b)`), so two
constraints of one class never share a parameter. The constraint list
the parameters are built from is the *superclass closure* of the
declared context: each declared constraint is followed by its
superclasses, depth-first, deduplicated per class and variable, so
`Ord a =>` takes `(__dict1_Ord, __dict2_Eq)`, `Monad m =>` takes
`(__dict1_Monad, __dict2_Applicative, __dict3_Functor)`, and
`(Eq a, Ord a) =>` takes `(__dict1_Eq, __dict2_Ord)` — one dictionary
per class and variable, never two. A dictionary is one class's method
table; a superclass method (`==` under `Ord a`, `show` under a class
declared `class Show a => Named a`) reads its own class's parameter.
The same closure rule gives a context instance's dictionary form its
parameters (`instance Ord a => Ord (Box a)` closes over the `Ord a`
and the `Eq a` dictionaries) and a constrained existential constructor
its hidden fields. GHC stores the superclass dictionaries inside the
subclass dictionary instead; the observable behaviour is the same.

The dictionary is built from the concrete type at the outermost call
site, and the recursive call rebuilds it at the grown type from the
instance of the type's head: the `[a]` dictionary of `showNested`'s
recursion is the list instance's methods closed over the dictionary
the body holds, and with `data Box a = Box a deriving (Show)` and a
`Deep (Box a)` recursion each level's dictionary is the derived
`Show (Box a)` instance's *dictionary form* — its methods taking the
field's `Show` dictionary as a parameter — closed over the previous
level's, so `showDeep 2 (Deep (Box 3))` prints
`Deep (Box (Box (Box 3)))`, as under GHC. A derived instance of a
parameterized type records the context GHC derives for it (the class
at each type parameter that occurs in a field type, nothing for a
phantom parameter: `data Tagged t = Tagged Int deriving (Show)` is
usable at `Tagged Meters` without `Show Meters`), and that context is
what its dictionary form closes over — the same convention a written
`instance Show a => Show (Box a)` gets.

Every form of a method use is dispatched the same way, by one decision
of the monomorphizer: a named use (`compare x y`), an infix operator
whichever operand carries the class variable (`x == y`, `2 *. x` for
`(*.) :: Int -> a -> a`), a first-class operator or section (`zipWith
(==) xs ys`, `foldr (+) 0 xs`, `map (+ 1)`), prefix negation (`-x`, the
`negate` method) and an overloaded literal (`x + 1`, `fromInteger`).
When the class variable is bound to a concrete type — or to a type
whose instance demands nothing of its variable parts, `ST s` and
`Either e` under `Monad` — the use lowers natively or to its
specialization; when the binding still contains a type variable of a
dictionary-passing body or an existential type, it reads the method
from the dictionary in scope, or from a dictionary composed from the
ones in scope. The builtin container shapes compose that way too:
`[x] == [y]`, `compare (Just x) (Just y)` and `max (x, 0) (y, 0)` in a
`Ord a =>` body build the list, Maybe or tuple dictionary from the
element's, exactly as `show [x]` does, and a HashMap operation at a
key type `k`, `[k]` or `(k, Maybe k)` in a `Hashable k =>` body reads
the key's encoder and order from the `Hashable` dictionary built the
same way (see "Key types" above). A method that carries a
constraint of its own — `traverse :: (Traversable t, Applicative f) =>
…` — takes the dictionaries for it first: its entry in the Traversable
dictionary is a function of the Applicative (and Functor) dictionary,
built at the use from whatever `f` is there, as in GHC. The builtin
IO/LuaIO/ST monads' `>>=` and `>>` are codegen's inline bind chain
wherever the monad is known; as dictionary entries (`Monad m =>` past
the limit, applied at IO) they are the first-class operator's value.

# Module and import syntax

The README says each file is a module. But how do you import one?

    import Data.Tree
    import Data.Tree (depth, Tree(..))
    import Data.Tree hiding (internalFn)
    import qualified Data.Tree as T
    import qualified Data.Tree as T (depth, Tree(..))
    import Data.Tree as T

The grammar is Haskell 2010's (§5.3), `import [qualified] Module [as A]
[hiding] [(items)]`, except that `qualified` requires `as`: an item
list after an alias restricts what the alias names, and an alias
without `qualified` brings the names into scope both bare and as
`A.name`. `qualified` may also stand after the module name, as in GHC:
`import Data.Tree qualified as T` is `import qualified Data.Tree as T`.

That will look for Data/Tree.mll in the project's and the compiler's
default library directory.

The forms select constructors, record fields and class methods as in
Haskell 2010: `import Data.Tree (depth, Tree(..))` brings `Tree`, its
constructors and its fields into scope, `import Data.Tree (depth, Tree)`
the type alone, and `hiding (Tree(..))` keeps all of them out. After
`import qualified Data.Tree as T` a constructor is reachable only as
`T.Leaf` (in expressions and patterns), like a function as `T.depth`, a
type as `T.Tree` and an operator as `T.<+>` — in an infix chain, in
either section, first-class as `(T.<+>)`, and a function between
backticks as `` x `T.depth` y ``; the operator keeps the fixity Data.Tree
declared for it. A qualified name is one lexeme (Haskell 2010 §2.4),
written without spaces: `Just.f` is the qualified name `Just.f`, not a
composition, and `[Monday..]` is the qualified operator `Monday..` — the
range is `[Monday ..]`. A qualified name refers; it cannot be bound
(`T.depth x = …`, `f T.x = …` are "Qualified name in binding position",
as in GHC), signed or given a fixity. A
constructor cannot be named in an import list by itself; an import
list and an export list name a type's constructors and fields with
`(..)` or one by one (`Tree(Leaf, Node)`).

Every module has its own scope. A bare name refers to the module's own
top-level declaration of that name if it has one, else to the one
declaration its unqualified imports make visible under that name, else
to the Prelude's. Other modules of the program do not matter: two
modules may each define a `helper` or a `Config`, and each one's
references mean its own. A bare name that two different imports provide
is an "Ambiguous occurrence" error where it is used (keep one out with
an import list or `hiding`, or import one module qualified); an
unqualified import that provides a Prelude name at a different type is
rejected at the import. `M.name` names what the modules imported as `M`
export. `import Prelude hiding (…)`, `import Prelude (…)` and
`import qualified Prelude as P` restrict or alias the implicit Prelude
import. The rule covers every kind of name: functions, types, data
constructors, record fields, classes and class methods (see HASKDIFF.md,
"Every module has its own scope"). Instances have no names; each one is
in force in the whole program, and two modules' classes of one name are
two classes.

A module-header export list — `module M (foo, Bar(..)) where` —
controls which of the module's names *other .mll modules* may import:
names the list omits are private to the module. The list may carry
`module X` re-export entries (Haskell 2010 §5.2): `module M` naming
the module itself exports every own declaration (the self-export
idiom), and `module X` naming an import passes X's names on to M's
importers (the umbrella idiom), including through chains and through
a qualified alias imported unqualified as well. A list also GATES
what it does not mention: names from M's own imports reach M's
importers only via a `module X` entry or by being named individually
(a module without a list passes all of its imports through). The gate
is per-import: importing the origin module directly elsewhere still
makes its names visible.

Both kinds of list are checked item by item, and every item that names
nothing is reported at the item, all of them in one compile. An item
of an export list must name something in scope in the module — a
value, a type or class, each listed member a constructor, field or
method of that type or class that is in scope, a `module X` whose X is
the qualifier of one of the module's imports (its alias, or its name
when it has none) or the module's own name; a qualified name (`Q.f`)
goes through the alias `Q`. Otherwise it is an "Export error" in that
module's file ("Not in scope: 'f'", "Not in scope: data constructor
'A'", "The type or class 'T' is not the parent of the data constructor
'A'", "The export item 'module Q' is not imported"), as is a list that
exports two different entities under one name ("Conflicting exports").
An item of an import list must name something the imported module
exports — `import M (f)` when M does not export `f`, `import M
(T(A))` when M exports `T` without `A`, `import M (A)` for a data
constructor are "Import error"s at the item, for a module with or
without an export list and for the Prelude; the same items in a
`hiding` list are warnings and hide nothing. Warnings, as GHC gives
them: an entity an export list names twice, `T(..)` in either list for
a type that has no members to go with it, a `module X` entry that
exports nothing (X is only imported `qualified`). That is all an export list does. In
particular it does not export anything to plain Lua — the module's
Lua return table is populated exclusively by `export` declarations
(see "Export" below). Re-export scope is limited to within .mll; no
exports to plain Lua are possible that way.

Consequently, compiling a module that has neither a `main` nor any
`export` declaration (a header export list does not count) produces a
Lua file with no runnable or callable code: dead-code elimination is
rooted at `main` and the exports, so every definition is removed. The
compiler emits a warning explaining this instead of writing the empty
shell silently.

# Minimal prelude

Functions: show, putStrLn, putStr, getLine, print, (++), (<>), ($), max, min,
           const, id, (.), flip, map, filter, foldl, foldr, sqrt,
           not, (&&), (||), and, or, any, all, error, undefined,
           otherwise, head, tail, last, init, null, take, drop,
           takeWhile, dropWhile, span, zip, unzip, zipWith, elem,
           length, reverse, concat, replicate, iterate, sum, product,
           fst, snd, concatMap, mapM_, when, assert, seq, getArgs,
           exit, try, catch, foldMap, maximum, minimum, mempty,
           mappend, traverse, sequenceA, liftA2, fail

    (++)  :: [a] -> [a] -> [a]              -- list append only
    (<>)  :: Semigroup a => a -> a -> a     -- String and list append, and base's other instances
    ($)   :: (a -> b) -> a -> b
    (.)   :: (b -> c) -> (a -> b) -> a -> c
    const :: a -> b -> a
    id    :: a -> a
    flip  :: (a -> b -> c) -> b -> a -> c
    error :: String -> a
    fail  :: MonadFail m => String -> m a  -- a failed do-bind calls it
    getLine :: IO String  -- one line from stdin, without the newline
    otherwise :: Bool  -- defined as True
    seq   :: a -> b -> b  -- explicit forcing
    assert :: Bool -> String -> IO ()
    sum     :: (Foldable t, Num a) => t a -> a
    product :: (Foldable t, Num a) => t a -> a

`getLine` reads one line from stdin without the trailing newline, as
in GHC, and needs no import. At end of input it raises the error
`Prelude.getLine: end of input`, catchable with `try`/`catch` — the
mata-ll analog of GHC's `isEOFError` exception (mata-ll errors are
strings, not typed exceptions).

Note: `String` is *not* a list, so `(++)` does not concatenate
strings — use `(<>)` for that. `(<>)` is the `Semigroup` method
(beside `stimes`, with base's default), with instances for `String` and
`[a]` (`[1] <> [2]` is `[1,2]`) and base's instances for `Ordering`,
`()`, `Maybe a`, `Either a b`, `IO a` and the tuples of two to five
components. The `Monoid`
class (superclass `Semigroup`) provides `mempty`, `mappend`, and
`mconcat` (a class method with GHC's default
`foldr mappend mempty`, exactly as in base), with the same
instances but `Either`'s. The `String`
instance overrides `mconcat` with a linear builder (the elements are
collected and joined once), so a flat `mconcat` over many strings does
not pay the right-nested fold's repeated suffix copying; its result and
forcing behavior are identical to the default. The `Semigroup`/`Monoid` *classes* and
their instances are ordinary declarations in the Prelude
source (like the `Foldable`/`Traversable` ones). An undetermined
`mempty` is reported as an ambiguity at compile time: the
compiler synthesizes the class constraint carried by every method of a
source class (a use emits a wanted `ClassName classVar`), so a
return-position-only method whose type variable nothing determines is
rejected, exactly as for the builtin classes — and exactly as GHC does.

`Foldable` generalizes the container folds. It is GHC's class: the
seventeen methods `fold`, `foldMap`, `foldMap'`, `foldr`, `foldr'`,
`foldl`, `foldl'`, `foldr1`, `foldl1`, `toList`, `null`, `length`,
`elem`, `maximum`, `minimum`, `sum` and `product`, each with base's
default, and the minimal definition `foldMap | foldr` (the two are
defined through each other); the instances are `[]`, `Maybe`, `Either
e` (folding over `Right`), the pair `(,) a` (over its second
component), `Data.Map`'s `Map k` (over the values) and `Data.Set`'s
`Set`. `toList`, `fold`, `foldMap'` and `foldr'` are in scope through
`Data.Foldable` only (as in GHC, whose Prelude does not export them
either). `Traversable` (methods `traverse`, `sequenceA`, `mapM`,
`sequence`, minimal `traverse | sequenceA`; superclasses `Functor` and
`Foldable`; instances `[]`, `Maybe`, `Either e`, `(,) a`, `Map k`)
provides applicative traversal. `Functor` has `fmap` and `<$` (default
`fmap . const`). `Applicative` additionally carries
`liftA2`, `*>` and `<*` as real methods (as in GHC, with base's
defaults), and `list_traverse :: (a -> f b)
-> [a] -> f [b]`, the list instance of `traverse` selected by the
applicative's type: GHC's `foldr`/`liftA2` definition by default, an
accumulating loop that runs in constant stack at IO, LuaIO, ST, Maybe
and Either (not a GHC method; a user instance need not define it).
`Monoid` carries `list_foldMap :: (b -> a) -> [b] -> a` likewise, the
list instance of `foldMap` selected by the monoid's type: `mconcat (map
f xs)` by default, one early-stopping walk of the list at the monoids
`any`, `all`, `or`, `and` and `find` fold in. User types join all three
classes with ordinary `instance` declarations:

    data Tree a = Leaf | Node (Tree a) a (Tree a)
        deriving (Functor)

    instance Foldable Tree where
        foldr _ z Leaf = z
        foldr f z (Node l x r) = foldr f (f x (foldr f z r)) l
        foldl _ z Leaf = z
        foldl f z (Node l x r) = foldl f (f (foldl f z l) x) r

The builtin instances for `[]`, `Maybe` and `Either` are themselves
ordinary `instance` declarations in the Prelude (`instance Foldable []`
uses the bare list constructor at kind `Type -> Type`; see the Kinds
section).

Tuples have no Foldable/Traversable instance: the class variable has
kind `Type -> Type`, and mata-ll has no partially-applied tuple
constructor.

Comparison and equality operators are methods of Eq and Ord:

    (==), (/=) :: Eq a => a -> a -> Bool
    (<), (>), (<=), (>=) :: Ord a => a -> a -> Bool
    compare :: Ord a => a -> a -> Ordering
    data Ordering = LT | EQ | GT

Typeclasses: Show, Eq, Ord, Enum, Bounded, Read, Semigroup, Monoid,
             Num, Fractional, Real, Integral,
             Functor, Applicative, Monad, Foldable, Traversable

Types: Maybe (Just, Nothing), Either (Left, Right), IO, Ordering,
       ExitValue (Normal, Err), Any

# Operator fixity declarations

A module declares the fixity of the operators it defines:

    infixr 5 +++
    infixl 6 <+>, <->
    infix 4 `near`
    infixl 7 `scaledBy`

Precedence levels 0-9, with left, right, or no associativity; an
operator list may be comma-separated, and named (backtick) operators
may be declared with or without backticks. An operator without a
declaration is `infixl 9`.

An operator name is a maximal run of the symbol characters `! # $ % &
* + . / < = > ? @ \ ^ | - ~ :` (Haskell 2010 §2.2, §2.4) that is not a
reserved operator (`..`, `:`, `::`, `=`, `\`, `|`, `<-`, `->`, `@`,
`~`, `=>`) and does not begin with `@` (HASKDIFF.md). So `\\` (list
difference, `infix 5 \\`), `/\`, `\/` and `<\>` are operators like any
other.

A fixity belongs to the operator that is declared, not to its
spelling:

- A declaration governs the whole module, including uses that precede
  it textually. It must name an operator the same module defines — a
  function, a class method, a record field, a constructor (`infixl 6
  :+:`, ``infixl 5 `Node` ``) or a type operator, and it covers the
  constructor and the type of one spelling together (`data f :*: g = f
  :*: g`);
  a declaration for an imported or Prelude operator, or for a name
  defined nowhere, is rejected, as in GHC.
- Every occurrence groups by the fixity of what it denotes in the
  module that wrote it. An imported operator has the fixity its
  defining module declared, however it was imported (through an import
  list, a `module X` re-export or an umbrella module). An operator an
  import does not make visible — private to its module, left out by an
  import list or `hiding`, or imported only `qualified` — contributes
  nothing, so a module's own operator of the same spelling has its own
  declaration or `infixl 9`. A local binder used in backticks (a
  parameter, a `let`/`where` binding, a pattern variable) has the
  fixity its own `let`/`where` group declares for it and is `infixl 9`
  without such a declaration, whatever a top-level function of the same
  name declares.
- The Prelude declares the standard fixities: `infixr 9 .`,
  `infixl 9 !!`, `infixr 8 ^`, `infixl 7 *, /, div, mod, quot, rem`,
  `infixl 6 +, -`, `infixr 6 <>`, `infixr 5 :, ++`,
  `infix 4 ==, /=, <, <=, >=, >, elem, notElem`, `infixl 4 <$>, <$, <*>, *>, <*`,
  `infixr 3 &&`, `infixr 2 ||`, `infixl 1 >>, >>=`, `infixr 1 =<<`,
  `infixr 0 $, $!, seq` — GHC's table for these names.
- An operator that two imports both provide has no fixity to group by;
  its use is the "Ambiguous occurrence" error.

A chain of same-precedence operators is rejected — as in GHC — when
any operator in it is non-associative (`infix`), or when the operators
disagree on associativity (an `infixl` next to an `infixr` at the same
level). So `a == b == c` is a parse error: `==` is `infix 4`, and the
expression has no defined grouping without parentheses.

Prefix minus has the fixity of binary subtraction (`infixl 6`), with
GHC's exact consequences:

- It cannot be the right operand of an operator at precedence 6 or
  higher: `a + -b`, `a - -b`, `a * -b`, and ``a `div` -b`` are parse
  errors (parenthesize the negation: `a + (-b)`). The same holds
  inside a right section: `(+ -2)` is rejected, `(* (-2))` accepted.
- Its operand is everything binding tighter than precedence 6:
  `-a * b` is `negate (a * b)` and ``-a `div` b`` is
  `negate (a `div` b)`, while `-a + b` is `negate a + b` (the
  precedence-6 `+` stops the operand).
- Left of a precedence-6 operator it participates only in an `infixl`
  grouping: `-a + b` parses, `-a <> b` is rejected (`<>` is
  `infixr 6`, and the mix has no defined grouping).

`(-x)` is negation, never a right section of subtraction; `(-)` is the
subtraction function, as in GHC.

There is no negative literal: `-` is always the prefix operator above,
so `f -1` is the subtraction `f - 1`, `x -3` is `x - 3`, and a
continuation line starting with `- 3` continues the expression above it.
A negative argument is written `f (-1)`; a negative literal pattern is
`-1` in a `case` alternative or `(-1)` as a function argument, as in
Haskell 2010.

# Deriving

Automatic instance generation is supported for Show, Eq, Ord, Enum,
Bounded, Functor, Generic, ToJSON, FromJSON, and LuaDict:

    data Color = Red | Green | Blue
        deriving (Show, Eq, Ord, Enum, Bounded)

    data Tree a = Leaf a | Branch (Tree a) (Tree a)
        deriving (Show, Eq, Functor)

    data Person = Person { pName :: String, pAge :: Int }
        deriving (Show, ToJSON, FromJSON)

The compiler generates the obvious structural instances. Enum derives
for enumerations (constructors with no fields); Bounded for
enumerations and for a single-constructor product whose fields are all
Bounded, as in GHC.

A type without constructors derives `Show`, `Eq`, `Ord` and `Functor`
as in GHC: `show` and `fmap` evaluate their argument (there is nothing
to show or rebuild), `_ == _` is `True` and `compare _ _` is `EQ`
without evaluating either operand. It derives none of the other
classes (HASKDIFF.md, "Types without constructors").

A derived instance is checked like a written one: `deriving (Ord)`
requires an `Eq` instance for the type (its superclass), and a derived
`Show`, `Eq`, `Ord` or `Bounded` requires the class at every field
type. The instance may be written anywhere in the module or derived
itself; what is missing is a compile error at the data declaration,
naming the deriving clause, the constructor, the field type and the
instance to add (GHC: "No instance for (Eq A) arising from the first
field of 'P'").

`show` output matches GHC exactly. Strings are quoted and escaped by
GHC's rules (`show "a\nb"` is `"\"a\\nb\""`, control characters take
their GHC names — `\NUL`, `\ESC` — bytes above `\DEL` escape
numerically, and GHC's `\&` breaks the two ambiguous juxtapositions).
Lists and tuples separate with `,` and no space (`show [1,2]` is
`"[1,2]"`, `show (1,2)` is `"(1,2)"`); record constructors show in
record syntax (`P {px = 1, py = "s"}`, fields at precedence 0);
positional constructor fields parenthesize at argument precedence
(`Just (-1)`). A constructor DECLARED infix shows infix, as Haskell
2010 §11.4 defines it: `showsPrec d (l :+: r)` under `infixl 6 :+:` is
`showParen (d > 6) (showsPrec 7 l . showString " :+: " . showsPrec 7
r)` — both operands one above the constructor's precedence, whatever
its associativity, so an `infixr 5 :&` chain prints `1 :& ("x" :&
True)`; a constructor declared in backticks prints in backticks (``3
`Tag` "t"``), a prefix-declared one written infix prints prefix (`P 1
2`), and a symbolic constructor declared prefix or as a record prints
`(:%) 1 2` and `(:@) {re = 1, im = 2}`. The fixity is the defining
module's, wherever the value is shown. `Number` (Double) uses GHC's shortest-identifying-digits
algorithm (a port of GHC's `floatToDigits`) with GHC's layout:
positional inside `[0.1, 10^7)` with a mandatory `.0` for integral
values (`show 3.0` is `"3.0"`), `d.ddde<exp>` outside (`show 0.01` is
`"1.0e-2"`, `show 12345678.0` is `"1.2345678e7"`), plus `NaN`,
`Infinity`, `-Infinity`, and a signed `-0.0`.

`LuaDict` generates no instance functions; it instead marks
the type's Lua-boundary layout — a record crosses as a keyed table,
and a nullary constructor of a `LuaDict` type crosses as its tag
string (see "Boundaries between standard Lua and MATA-LL").

`ToJSON`/`FromJSON` are provided by the `JSON` module (`import JSON`),
which offers a hand-written codec alongside the derived instances:
`encodeToJSON :: ToJSON a => a -> String` serializes a value, and
`decodeJSON :: FromJSON a => String -> Either String a` parses one.
Record fields map to JSON object keys. `Integer` round-trips exactly
at any magnitude — the `Json` type carries integer syntax beyond the
host number's exact window in a dedicated `JInt Integer` constructor,
and encoding emits bare decimal digits.

## Generic (datatype-generic programming)

`deriving (Generic)` (from `import Data.Generics`) gives a type a
*structural representation* `Rep a` and the conversions
`from :: a -> Rep a` / `to :: Rep a -> a`. A generic function is then an
ordinary typeclass whose instances pattern-match the representation
combinators — written once, it works for every deriving type. This is the
substrate datatype-generic code (custom JSON, schema, pretty-printing, …)
is built on, without a bespoke compiler pass per feature.

    import Data.Generics

    data Colour = Red | Green | Blue deriving (Generic)

    -- A generic constructor-index function, written once for all types.
    class GIx f where gix :: f -> Int
    instance GIx U1                     where gix _ = 0
    instance GIx (K1 c)                 where gix _ = 0
    instance (GIx a, GIx b) => GIx (a :+: b) where
        gix (L1 x) = gix x
        gix (R1 y) = 1 + gix y
    instance (GIx a, GIx b) => GIx (a :*: b) where gix _ = 0
    instance GIx f => GIx (D1 d f)      where gix (D1 x) = gix x
    instance GIx f => GIx (C1 c f)      where gix (C1 x) = gix x
    instance GIx f => GIx (S1 s f)      where gix (S1 x) = gix x

    conIndex :: (Generic a, GIx (Rep a)) => a -> Int
    conIndex x = gix (from x)
    -- conIndex Green == 1

The representation is a *sum of products*: `Rep a` is a `D1` datatype
wrapper around a sum (`:+:`) of constructors, each a `C1` constructor
wrapper around a product (`:*:`) of fields, each field an `S1` selector
wrapper around a `K1` constant that holds the field value. `U1` is the
empty product (a nullary constructor). `D1`/`C1`/`S1` carry the datatype,
constructor and field *metadata* — `datatypeName`, `conName` and `selName`
return the *effective external* names (the `as "…"` rename when present,
the source name otherwise; a positional field's `selName` is `""`), which
the `Datatype`/`Constructor`/`Selector` classes reflect. `deriving
(Generic)` therefore counts as a rename-consuming derive: `as` on a type
deriving only `Generic` is accepted, the rename surfacing through the
metadata.

`Rep` is a closed type family the compiler extends with one equation per
`deriving (Generic)`. A generic function's `GC (Rep a)` constraint is
carried polymorphically and discharged when a concrete call fixes `a` and
`Rep a` reduces to that type's representation.

The `JSON` module ships a generic encoder and decoder over this
representation,

    genericToJSON   :: (Generic a, GEncode (Rep a)) => a -> Json
    genericFromJSON :: (Generic a, GDecode (Rep a)) => Json -> Either String a

ordinary library code walking the representation, whose wire format AND
error messages match `deriving (ToJSON)` / `deriving (FromJSON)`
byte-for-byte — the derived metadata (constructor names and tags,
record-ness, arity, field keys) drives the output. They are the worked
proof of the substrate and usable on any `deriving (Generic)` type. The
derives themselves keep their specialised native codecs, which encode
and decode directly without building representation values (the generic
pair costs measurably more at runtime, chiefly under LuaJIT). A single
generic function is specialised once per type up to the monomorphiser's
specialisation guard (17 copies are kept; the 18th distinct type
trips it); past it the
generic machinery switches to dictionary passing — still correct at any
number of types, at some runtime indirection cost (see HASKDIFF).

Differences from Haskell's `GHC.Generics`: the module is `Data.Generics`
(not `GHC.Generics`); the metadata wrappers are the three distinct
constructors `D1`/`C1`/`S1` rather than one tagged `M1 i c f` (so instances
dispatch on the wrapper's head); `K1` carries no index tag; the rep
combinators are of kind `Type` (no phantom `x` on `from`/`to`); and there is
no `V1`/`U1`-less void case (a type with no constructors cannot derive
`Generic`). `deriving (Generic)` is for concrete (parameterless) types.

Both levels of the external representation can be renamed with `as`.
A record field's key: `fieldName as "key" :: T` — one shared external
name used as the LuaDict table key and the JSON object key. And a sum
constructor's tag: `Con field-types as "name"` (after the field
types, before the next `|` or `deriving`) sets the string the derived
codec writes and reads to tell the constructors apart — nullary
constructors encode as the bare external string, fielded ones carry
it as the `"tag"` value:

    data Outcome = Ok Int as "ok" | Err String as "error"
        deriving (Show, ToJSON, FromJSON)

    -- encodeToJSON (Err "x") == {"tag":"error","contents":"x"}
    -- show (Err "x") still prints the source name: Err "x"

A constructor rename changes the JSON tag: Show, construction,
pattern matching, and the in-language representation keep the source
name. It reaches the Lua boundary only for the nullary constructors of
a type deriving `LuaDict`, whose runtime value is a plain string (the
rename, or the source name) rather than the usual positional integer
tag; there one `as` sets both the JSON tag and the Lua string. A
fielded variant and a plain enum without `LuaDict` do not cross the
Lua boundary (a plain `data` type is rejected in an FFI signature), so
for them JSON is the only surface where constructors are renamed.
Effective tags must be unique and non-empty within a type (the tag is
all the decoder has to tell constructors apart), the rename requires a
`ToJSON`, `FromJSON`, or `LuaDict` deriving, and it is rejected on the
constructor of an untagged type
(a single non-nullary constructor), whose JSON carries no tag.

# Export

Definitions are exported to plain Lua via the `export` keyword:

    export fibonacci :: Int -> [Int]
    fibonacci = flip take fib

The `export` declaration is the type signature of the name it exports:
`fibonacci` above has no separate `fibonacci :: Int -> [Int]` line, and
writing one is a compile error ("Duplicate type signatures"), in either
order and whether or not the two types agree. Two `export`
declarations for one name are the same error. The rule is uniform over
every declaration that carries a signature — a plain signature, an FFI
import (`f :: A -> LuaPure "g" B`), an `intrinsic` signature and an
`export`: a module writes one of them per name. (Haskell's `foreign
export` works the other way round: it accompanies the name's own
signature.)

Exports appear in the module's return table. An export may be a
function, an IO/LuaIO action, or a plain value: a function export
becomes a wrapper callable from Lua, an action export becomes a
wrapper that performs the action when the host calls it, and a value
export is marshalled to Lua as its forced value, by the same
type-directed conversion a function result uses. An export whose
signature uses a type the marshaller cannot move — a polymorphic or
class-constrained type, an ST/STArray handle, an IORef cell, an IO/LuaIO
action anywhere but as the export's own result, or a function anywhere
but a direct top-level `(A -> LuaIO s R)` argument — is rejected at
compile time
(see "Boundaries between standard Lua and MATA-LL" for the full
contract).

The `export` declarations of imported modules appear in the same
return table as the entry module's. The key is the name the
declaration has in its own module, so no name may be exported by two
modules of one program (a compile error). Inside the program an
exported declaration is an ordinary one: import lists, `hiding` and
export lists apply to it as to any other name.

# STArray (mutable arrays)

`STArray s` is an intrinsic mutable integer array scoped to `ST s`.
It uses the same rank-2 scope-sealing technique as `LuaIO s`:

    runST        :: (forall s. ST s a) -> a
    newSTArray   :: Int -> Int -> ST s (STArray s)
    readSTArray  :: STArray s -> Int -> ST s Int
    writeSTArray :: STArray s -> Int -> Int -> ST s ()
    modifySTArray :: STArray s -> Int -> (Int -> Int) -> ST s ()
    stArrayLength :: STArray s -> ST s Int
    newSTArrayFromList :: [Int] -> ST s (STArray s)
    stArrayToList :: STArray s -> ST s [Int]

`ST s` is the same runtime as IO but with a type-level distinction.
The `forall s.` in `runST` prevents mutable state from escaping.

Laziness is GHC's boxed `STArray`: `newSTArray`, `writeSTArray` and
`newSTArrayFromList` store the element as given, without evaluating
it (a bottom that is never read is silent; the slots of a fresh array
share one initializer suspension, evaluated once). `readSTArray`
forces the slot it returns, so a bound read is a value. `modifySTArray`
(mata-ll's own operation) applies `f` to the stored value when it runs
and stores the result evaluated to WHNF.

Bounds are GHC's. `newSTArray n x` makes an array with the indices
`0 .. n-1` (GHC's `newArray (0, n - 1) x`); `newSTArrayFromList xs` one
with the indices `0 .. length xs - 1`. The size is fixed for the array's
life: `stArrayLength` returns it, and `readSTArray`, `writeSTArray` and
`modifySTArray` at an index outside the bounds raise GHC's index error
when the action runs —

    Ix{Int}.index: Index (5) out of range ((0,2))

— an `error`-class exception, so `catch` and `try` receive that text.
A write out of range stores nothing and a modify out of range does not
apply `f`. An array of size 0 has no valid index (its bounds print as
`((0,-1))`); a negative size also makes an empty array, which keeps the
bounds it was given (`newSTArray (-3) x` reports `((0,-4))`), as GHC's
`newArray` does.

# IORef (mutable IO cells)

`IORef a` is GHC's plain mutable cell, imported as `Data.IORef`:

    newIORef     :: a -> IO (IORef a)
    readIORef    :: IORef a -> IO a
    writeIORef   :: IORef a -> a -> IO ()
    modifyIORef  :: IORef a -> (a -> a) -> IO ()
    modifyIORef' :: IORef a -> (a -> a) -> IO ()

Unlike `STArray` it is polymorphic in the element and not
region-scoped: a ref is an ordinary first-class value, and its
operations live in `IO` (use `liftIO` from a `LuaIO` context). The
runtime representation is one tagged Lua table slot, so a read or
write in a do-block compiles to a bare table index.

Laziness follows GHC exactly. `newIORef` and `writeIORef` don't
force the value; `modifyIORef` stores the unevaluated `f old`
(GHC's `read >>= write . f` — the classic space-leak shape, so
prefer `modifyIORef'` for counters and accumulators); `modifyIORef'`
forces the new value to WHNF before storing. A value read back with
`readIORef` shares its suspension with the cell, so forcing either
memoizes both — the same sharing GHC gives.

`instance Eq (IORef a)` is pointer identity, as in GHC: two refs
are `==` exactly when they are the same cell, whatever they hold,
and the instance demands nothing of the element type. There is no
`Show`, `Ord`, or `Hashable` instance, and a ref cannot cross the
FFI boundary in either direction (read the value out and pass
that). `atomicModifyIORef`, `atomicModifyIORef'` and
`atomicWriteIORef` are base's on a host with one thread (each IO action
is atomic as it stands), with base's laziness; `mkWeakIORef` is absent —
see HASKDIFF.

# ByteString

`ByteString` is an intrinsic type backed by Lua strings with
explicit byte semantics. Same runtime representation as String but
with a type-level distinction. All operations are intrinsic.

Construction: bsEmpty, bsSingleton, bsCons, bsSnoc, bsConcat,
bsConcatList, bsReplicate, bsPack.

Deconstruction: bsHead, bsTail, bsUnpack.

Query: bsLength, bsIndex, bsNull, bsSub.

Transforms: bsMap, bsFoldl, bsXor, bsZipWith.

Conversion: bsToString, bsFromString.

Binary: bsGetI8, bsGetI16LE, bsPutI16LE, bsGetU16LE, bsGetU32LE.

Indices are 0-based.

# Standard library modules

The prelude is auto-imported. Additional modules live in `lib/` and
are imported explicitly:

    import ByteString    -- byte sequence operations
    import LIO           -- file I/O (fOpen, fRead, fWrite, ...)
    import LIOLinear     -- linear (%1) file handles (openOut, hPut, hClose)
    import LMath         -- math.* bindings (sin, cos, random, ...)
    import LOS           -- OS functions
    import LString       -- string utilities
    import LBit          -- bitwise operations
    import Regex         -- CPS-based regex matcher
    import JSON          -- hand-written JSON parser
    import Data.List     -- GHC's Data.List: sort, nub, group, transpose, ...
    import Data.Maybe    -- GHC's Data.Maybe: Maybe(..), fromMaybe, mapMaybe, ...
    import Data.Map      -- containers' Data.Map over HashMap (import qualified as M)
    import Data.Set      -- containers' Data.Set over HashMap (import qualified as S)
    import Data.Foldable    -- GHC's Data.Foldable: toList, for_, foldlM, find, ...
    import Data.Traversable -- GHC's Data.Traversable: for, mapAccumL, ...
    import Control.Monad -- GHC's Control.Monad: forM_, foldM, replicateM, (>=>), ...
    import Data.IORef    -- GHC's Data.IORef

The nine modules that carry a GHC module's name (these eight and the
Prelude) export what the GHC module exports, for everything mata-ll can
express, at GHC's types and with GHC's semantics; HASKDIFF.md ("The
GHC-named library modules") lists what each omits and why, and the types
that differ. An import of an omitted name is an error whose note gives
the reason.

Several of these deliberately reuse Prelude names at another type
(`Data.Map`'s `map`/`filter`/`lookup`/`null`). An unqualified import of
such a module is rejected — every bare use of those names would be
ambiguous — so import it `qualified` (`import qualified Data.Map as M`),
optionally next to an import list for the names wanted bare
(`import Data.Map (Map)`). Two library modules that share a name
(`Data.List`'s and `Regex`'s `find`) may both be imported unqualified;
only a bare use of the shared name is an error.

# Evaluation strategy

MATA-LL uses non-strict evaluation. Function arguments and let/where
bindings are wrapped in memoizing thunks by default, and are forced
only when their value is demanded.

An expression of an action type (`IO a`, `LuaIO … a`, `ST s a`)
evaluates to an action VALUE, as in GHC: evaluating it — passing it as
an argument, storing it in a data structure or an `IORef`, returning it
with `pure`, forcing it with `seq` — never performs it. The action is
performed only where it is run (a do-block statement or `<-`, `>>`,
`>>=`, `mapM_`, `when`, `runST`, `main`), every run performs it again,
and its effects happen in the order of the runs. `twice a = a >> a`
applied to `print n` prints twice.

Evaluating an action is evaluation like any other, and it is lazy like
any other. Forcing an action-typed expression to weak head normal form
(`seq`, `$!`, a bang pattern, a strict constructor field) runs the
computation that decides WHICH action it is and stops there:

    act :: Int -> IO Int
    act n = case n of
        0 -> pure 0
        _ -> print n >> pure 1

    act undefined `seq` ()        -- raises: the case scrutinizes n
    act 5 `seq` ()                -- (): nothing is printed
    (print undefined >> pure 1) `seq` ()   -- (): a bind chain is a value

`m >>= k`, `m >> k` and `pure e` are values already — forcing one
evaluates neither operand — so a function whose body is a do block
forces none of its arguments when it is merely applied, whatever its
statements read. A `let`- or `where`-bound action is a lazy binding: its
right-hand side is evaluated at most once, when the binding is first
forced or first run, and never if it is neither (`let a = error "x" ::
IO () in pure ()` is `pure ()`); each run of the binding performs the
action it evaluated to again. A top-level action is a constant
applicative form on the same terms. This is the semantics of the Haskell
report and of GHC without optimization; GHC's optimizer may evaluate
less (its eta-expansion through the `IO` state token makes ``act
undefined `seq` ()`` return under `-O`, which `-fpedantic-bottoms` turns
off), and mata-ll does not follow it there (HASKDIFF.md, "Evaluating an
action").

In a do block, `p <- e` binds the variables of `p` in the statements
that follow it and not in `e`: `x <- f x` applies `f` to the `x` of the
enclosing scope. A do-`let` is recursive, as every `let` is.

## The eagerness contract

The compiler may evaluate a delayed expression *eagerly* (in place, with
no thunk) instead of suspending it — but only when doing so cannot change
the observable result. This is the normative rule, and every eagerness
optimization must respect it:

> **Bottom is never evaluated eagerly.** An argument or binding may be
> evaluated eagerly only when either (a) the consumer is *guaranteed to
> force it* on every path where the consumer's own result is demanded, or
> (b) the expression is *provably total* — evaluating it now cannot raise
> an error, diverge, or trap. Any expression that might be `⊥`
> (`error`, `undefined`, non-termination, or a trapping `div`/`mod`) and
> is not covered by (a) stays lazy.

The contract holds through `return` / `pure` as well: a returned value is
left unforced, so `_ <- return (error "x")`, a bare `return (error "x")`
statement in a do-block, and `fmap f (return ⊥)` do not raise — the bottom
raises only when the value is demanded (matching GHC). One user-facing
consequence: a bottom returned inside `try` is not caught, because it is not
forced there — force it with `seq` (or, in GHC, `evaluate`) inside the tried
action to make it catchable. See CAVEATS.md.

Consequently, an argument the callee ignores is never forced by the call:

    g _ = 42
    main = print (g (error "boom"))   -- prints 42, never raises "boom"

This holds regardless of how "cheap" the discarded argument looks —
`g (x + y)`, `g (h x)`, and `g (Box x)` all leave their argument
suspended when `g` does not demand it. It also holds through function
composition — `(g . h) (error "boom")` is `g (h (error "boom"))`, and a
non-strict `g` leaves `h (error "boom")` unevaluated — and through *list
elements*: the head of a cons cell is a lazy position, so
`length [error "boom"]` returns `1` and `map g [error "boom"]` does not
force the element. A cons head is suspended at construction and forced
only at the point of consumption (see the head-consumption contract in
the codegen module, `mllc/src/codegen/expr.rs` and `runtime.lua`: a
value-consumer forces the head, a laziness-preserving one
— storing it in a new cons, or passing it to a function that decides —
does not). This holds at every construction site — list literals, both
`:` emission arms, and self-referential lists (`xs = error "boom" : xs`).
Data-constructor fields are likewise suspended
(`g (Box (error "boom"))` does not force the error), and so are *tuple
fields*: `fst (1, error "boom")` returns `1` and `snd (error "boom", 2)`
returns `2`. A tuple field is suspended at construction (weighed exactly
like a cons head) and forced only at a value-consumer — `fst`/`snd`, a
pattern that inspects it, `show`, equality, or the FFI boundary (where an
outgoing argument's list/tuple/record structure is marshalled into what a
Lua host reads — a cons list becomes a plain array, and a tuple's or
record's lazy fields are forced in place; an opaque value is passed raw).

The decision is made by *weighing* the benefit of eagerness (a saved
thunk allocation) against the risk to non-strict semantics. Bottom
carries maximal weight on the laziness side, so it always wins; the
eagerness benefit can only win for an expression that is provably total
or that the callee is proven to force. The two sources of the "callee
forces it" proof are:

- **Demand analysis.** A whole-program, greatest-fixpoint strictness
  analysis marks a parameter strict when forcing the function's result
  forces that parameter. This includes tail accumulators — in
  `loop 0 acc = acc; loop n acc = loop (n-1) (acc+n)`, `acc` is strict —
  so accumulator loops run without building a thunk chain. The analysis
  is a sound under-approximation: `&&`/`||`/`++`/`$` force only their
  left operand, `:` and tuples force nothing, `if`/`case` force only
  what all branches agree on. Runtime primitives that are strict by
  construction (FFI calls, and the ByteString and ST-array intrinsics in
  their value/index arguments) are seeded directly.

- **Provable totality.** Literals, already-forced (`concrete`) variables,
  constructors and tuples of such, and non-trapping arithmetic over such
  are safe to evaluate now because they cannot be `⊥`.

Everything else is thunked. A bare variable or nullary constructor in a
lazy position is passed as its raw thunk-or-value reference rather than
re-wrapped, so no redundant thunk is allocated.

A constructor field declared with a strictness flag — `data P = P !Int
Int`, `R { rx :: !Int, ry :: Int }`, `MkG :: !Int -> G` (Haskell 2010
§4.2.1) — is evaluated to WHNF whenever the constructor is applied:
`P` is the function ``\a b -> a `seq` P' a b`` over the lazy constructor
`P'`. That holds however the constructor is applied — saturated,
partially (the partial application itself evaluates nothing), as a
first-class value, by record construction, by a record update of the
field, inside a derived instance — and it is written into the program
as that `seq` before any analysis runs (`strict_fields.rs`), so a
strict field's argument is evaluated in place when it is cheap and
forced when it is not, like any other `seq`. A newtype takes no flag.
The pragma `{-# UNPACK #-}` is ignored with a warning, like every
pragma; the field stays strict.

`seq :: a -> b -> b` forces its first argument to WHNF, then yields the
second (the value of `seq a b` is the value of `b`; the second argument
is forced only to WHNF, so its subparts — list heads, tuple fields —
keep their laziness, and it is forced only when the `seq` result is
itself demanded). It works in **every** application form with these same
semantics: prefix `seq a b`, backtick infix ``a `seq` b``, partial
application `seq a`, and as a first-class value (`foldr seq z xs`,
`map (seq x) ys`). The fully-applied prefix and backtick forms are
lowered inline so that when the second argument is a tail call it stays a
tail call — a `seq`-strict accumulator (`go n acc = seq acc (go (n-1) …)`,
or its backtick spelling) runs in constant stack and will not overflow on
deep recursion. The other forms route through one runtime primitive with
the identical force-first-then-yield-second behaviour.

The compiler tracks concrete variables (already-forced values) to
skip redundant `__force` calls at runtime. Function parameters forced
at entry, top-level bindings, and monadic bind continuation
parameters are marked concrete. The mark belongs to one binding, not
to a name: a binder that shadows a concrete name starts unmarked and
is marked only by what its own source proves, so a pattern variable
named like a strict parameter or a top-level function is still read
as the suspended value it may be.

## Tail calls

Recursive calls in tail position compile to Lua's native proper tail
calls (`return f(...)`), so self-recursive loops — direct or through
`if`/`case`/`let`, and mutual recursion — run in constant stack. The
compiler strips the transparent parentheses and force/thunk wrappers
that would otherwise sit between `return` and the call and defeat Lua's
tail-call optimization. A recursive call is *not* in tail position when
its result is consumed further (e.g. `1 + f n`, or `f n` under a lazy
`$` that suspends the accumulator); such calls still grow the stack or
build a thunk chain, exactly as in Haskell.

# Compilation pipeline

    .mll source
        ↓
    Lexer — tokenize with layout-sensitive indentation tracking
        ↓
    Parser — parse to AST (infix expressions as flat operator chains)
        ↓
    Import resolution — merge imported .mll modules and the prelude;
        bind every name to its declaration and group the operator
        chains by the fixities of the operators they resolve to
        ↓
    Desugar — do-notation to >>= chains
        ↓
    Type checker — HM unification + bidirectional checking,
                   exhaustiveness checking, kind checking,
                   class-constraint discharge (unsatisfiable
                   constraints such as Show on a function are
                   rejected here, at compile time)
        ↓
    Monomorphizer — specialize polymorphic functions per type
        ↓
    Verifier — post-monomorphization invariant check (a violation
               signals a compiler bug, not a user error)
        ↓
    Constant folding — evaluate statically known expressions
        ↓
    Newtype erasure — a saturated newtype constructor application
                      becomes its argument
        ↓
    Expression splitting — hoist deep nesting into lets so the
                           emitted Lua stays within Lua's own
                           parser limits
        ↓
    Dead-code elimination — drop functions unreachable from main
                            and exports, and data constructors
                            nothing constructs or matches
        ↓
    Code generator — builds a Lua AST and prints it once, with
                     optimizations (bind chain flattening, function
                     inlining, cheapness analysis, concrete variable
                     tracking, cross-function demand analysis); the
                     runtime prelude is emitted on demand,
                     tree-shaking helpers the program never uses
        ↓
    .lua output (standalone, no runtime needed)

Compilation is deterministic: the same source compiles to
byte-identical Lua on every run.

# Planned features

## Low priority / deferred

### Floating and RealFrac

The higher rungs of the numeric tower — `Floating` (`pi`, `exp`,
`log`, `sqrt`, `sin`, …) and `RealFrac` (`truncate`, `round`, `ceiling`,
`floor`, `properFraction`) — are not yet classes. The operations exist
as `Number`-typed functions in the Prelude and `LMath` (all but
`properFraction`, for which `LMath.modf` is the nearest); only their
generalisation into classes is deferred (see CAVEATS).

## Exception handling

MATA-LL provides `try` and `catch` for recovering from IO errors
(Lua-level errors raised by file operations, network calls, etc.).

    try   :: IO a -> IO (Either String a)
    catch :: IO a -> (String -> IO a) -> IO a

`try` wraps an IO action in Lua's `pcall`. If the action succeeds,
the result is `Right value`; if it raises a Lua error, the result is
`Left errorMessage`.

`catch` runs an IO action; if it raises, the handler function
receives the error message and produces a recovery action.

Both are ordinary functions over action values, as in GHC: every
spelling behaves the same — prefix `try act`, `try $ act`, backtick
``act `catch` h``, `catch act $ \m -> …`, sections, partial
application (`catch act` applied to a handler later), composition
(`try . f`), passed to `map`/`mapM`/`traverse`, stored in a data
structure or bound by `let`, or wrapped by a user function. Their
action argument is lazy: evaluating it to an action value happens
inside the protected run, so `catch (error "x") h` and `try (if b then
a else error "x")` are caught. An exception raised while the action
value is computed *before* `try`/`catch` is entered (the program
forced it first, e.g. ``act `seq` catch act h``) is not theirs to
catch. The handler and its action run outside the protected region:
an error it raises propagates (a handler can re-raise). The action's
result is not forced, so a bottom it returns escapes (see CAVEATS.md
"`try (pure e)` does not catch an error inside `e`").

    import LIO

    main :: IO ()
    main = do
        result <- try (fileLines "missing.txt")
        case result of
            Right ls  -> putStrLn (show (length ls))
            Left err  -> putStrLn ("Error: " <> err)

(There is no `readFile`; `fileLines :: String -> IO [String]` from
`LIO` reads a file eagerly into a list of lines. See "No lazy IO"
under Design constraints.)

Design decisions:
- Only IO errors are catchable (category (a): Lua runtime errors).
- `error` calls and non-exhaustive patterns (category (b): logic
  errors) are also caught by `pcall` in practice, but programs should
  not rely on catching these — they indicate bugs.
- Compiler bugs (category (c)) should never be caught.
- No `throw` — use `error` for deliberate failures. The error string
  from `error` may include Lua source location information.

## Explicitly out of scope

### Char type

MATA-LL does not and will not have a `Char` type. Strings are Lua
strings; there is no `[Char]` representation. Character-level
operations use `LString` or `ByteString`.

### Multi-parameter typeclasses

Not supported. Single-parameter typeclasses cover the needed use
cases for the Lua target.

### MVar, STRef

`MVar` is a concurrency primitive and Lua has no preemptive
threading. `STRef` adds nothing over `IORef` in a single-threaded
runtime except `runST`'s purity seal; the scoped-mutation hot path
is `STArray`, and the general mutable cell is `IORef` (which, unlike
these two, IS provided — see "IORef (mutable IO cells)").

# Known limitations

The following are known limitations of the current implementation:

- FFI varargs (e.g. Lua's string.format)

## Design constraints

- `LuaIterator` is for pure Lua iterators only (e.g. `string.gmatch`).
  IO-producing iterators like `io.lines` must use `IO` and read
  eagerly — lazy IO is not supported. Use `fileLines :: String -> IO
  [String]` from LIO for file reading. The `LuaIterator "f" [E]` type
  argument is always an explicit list naming the RESULT: it reduces to
  `[E]` and the iterator yields one `E` per step, each received as any
  FFI result of type `E` is (a tuple `E` is the step's first n values,
  any other `E` its first value). A bare (non-list) element type is
  rejected.
- No lazy IO. File and stream operations read eagerly into lists.
  For streaming, a conduit-style approach may be added in the future.
