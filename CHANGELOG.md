# Changelog

All notable changes to mata-ll are recorded here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Both crates — `mllc` (the compiler library) and `mata-ll` (the `mll`
command-line compiler and runner) — share a single version line, so each entry
below applies to both.

## Versioning

mata-ll has not reached 1.0, so it uses a pre-1.0 scheme (`0.MINOR.PATCH`) with
a stronger stability promise than Semantic Versioning requires for `0.x`:

- **The `0.1.x` series is initial development.** Any release may change the
  language, the CLI, or the generated Lua in backward-incompatible ways relative
  to the previous release. `0.1.x` releases are not assumed interchangeable.
- **From `0.2.0` onward the minor version is the compatibility boundary.**
  Within a `0.MINOR` line, patch releases are backward compatible: upgrading
  `0.2.3 → 0.2.4` never breaks a program that compiled and ran under `0.2.3`. A
  breaking change requires a minor bump (`0.2.4 → 0.3.0`).

A change is *breaking* if an `.mll` program, a build invocation, or a Lua-host
integration that worked on the previous release must be modified to keep
compiling and behaving the same. (This covers the language, the `mll` CLI, and
observable behavior of the generated Lua; it does not govern the internal Rust
API of the `mllc` library crate.)

## [Unreleased]

## [0.1.9] - 2026-12-17

### Added

- **The rest of GHC's Prelude that mata-ll can express**, with GHC's
  definitions: `either`, `maybe`, `curry`, `uncurry`, `asTypeOf`, `until`,
  `($!)`, `(=<<)`, `(<$)`, `sequence_`, `gcd`, `lcm`, `splitAt`, `break`,
  `scanl`, `scanl1`, `scanr`, `scanr1`, `foldr1`, `foldl1`, `zip3`,
  `zipWith3`, `unzip3`, `notElem`. `maybe` (Data.Maybe), `scanl`/`scanr`
  (Data.List) and `sequence_` (Control.Monad) moved into the Prelude and
  stay re-exported from their old modules. Found by the PSE dogfood round:
  a program written in ordinary Haskell reached for `either` and `maybe`
  and the program corpus had been dodging the gap with local copies.
  (GHC-goldened case `prelude_ghc_extras`.)

### Fixed

- **The library's classes have GHC's method sets and its types GHC's
  instances** (Q29, Q177, Q176). Three reports with one cause: a name
  GHC makes a class method was a Prelude function here, and the
  instances base and containers give a type had been added one request
  at a time. *Q29*: `instance Foldable Tree where foldMap f … = …` was
  "'foldMap' is not a method of class 'Foldable'" — the class had
  `foldr`, `foldl` and `foldl'`, and `foldMap`, `toList`, `length`,
  `sum`, `elem`, `null`, `maximum` and the rest were functions over the
  structure's `foldr` list view, so an instance could neither be given
  by `foldMap` (half of GHC's minimal definition `foldMap | foldr`) nor
  define its own `length`. `Foldable` now has GHC's seventeen methods
  with base's defaults, each over the method base's default calls
  (`foldMap` and `foldr` through each other; `sum`/`product`/`maximum`/
  `minimum` through `foldMap'` in base's `Sum`/`Product`/`Max`/`Min`
  monoids, `elem` through `any`, `length` through `foldl'`), so an
  instance that defines one method changes exactly what it changes
  under GHC; `Traversable` has `traverse`, `sequenceA`, `mapM` and
  `sequence` (minimal `traverse | sequenceA`), `Functor` has `<$`, and
  `Semigroup` has `stimes` (`sconcat` needs `NonEmpty`, which mata-ll
  does not have). The built-in instances keep direct definitions, so that a
  list or Maybe program pays nothing for the methods: the list instance
  defines every method with GHC.List's definition (`length`, `sum` and
  `product` compile to the code they compiled to; the others no longer
  build a list view of the list first), `Maybe` and `Either e` define
  each method at their one element with the equation its default
  computes there, and `any`, `all`, `or`, `and` and `find` — base's
  definitions over the structure's `foldMap`, so that a user instance
  drives them — are one early-stopping loop at a list: the list's
  `foldMap` dispatches on its monoid through a `Monoid` method of
  mata-ll's own, `list_foldMap` (the twin of `Applicative`'s
  `list_traverse`; `mconcat` of the mapped list by default). The list's
  `maximum`/`minimum` on the empty list now
  raise GHC's `Prelude.maximum: empty list` (it was `maximum: empty
  structure` for every structure; that text is the class default's, as
  in base). `toList`, `fold`, `foldMap'` and `foldr'`, now methods, stay
  exports of `Data.Foldable` and not of the Prelude, as in GHC: a use
  without the import is "Unbound variable" with a note naming the
  module, and a program's own `toList` meets no Prelude name. *Q177*: `sum m`,
  `length m`, `traverse_ print m`, `fmap (+ 1) m` and `traverse f m` at
  a `Data.Map` map were "No instance for 'Foldable (HashMap Int)'" (and
  Functor, Traversable), and at a `Data.Set` set `sum s` was "No
  instance for 'Num Bool'" — a `Set a` was a synonym of `HashMap a
  Bool`. `Map k` now has containers' Functor, Foldable and Traversable
  (over the values, in ascending key order — never the hash order),
  Semigroup and Monoid (the left-biased union) and Show (`fromList
  [(1,"a")]`, parenthesized as an application); `Set` is a type of its
  own — a newtype over the map, free at run time — with containers'
  Foldable (over the elements, ascending), Semigroup, Monoid, Eq, Ord
  and Show, and `Intersection` has its derived instances. Functor and
  Traversable of `Map k`, and the Semigroup and Monoid instances, carry
  `Hashable k` where containers has no context or `Ord k` (building a
  map needs the key's encoder; HASKDIFF). *Q176*: `fmap (+ 1) ("a",
  2)` was "Cannot unify 'a b' with '(String, c)'". A tuple is now its
  constructor applied to its components (`(,) a b`; the bare and the
  partially applied constructor can be written in a type and in an
  instance head), and the Prelude declares base's instances: Functor,
  Foldable and Traversable of `(,) a` (`length (1, 2)` is 1), the
  writer Applicative and Monad of `(,) a`, `(,,) a b` and `(,,,) a b c`
  under `Monoid`, Functor up to the 7-tuple; Semigroup and Monoid of
  `Ordering`, `()`, `Maybe a`, `IO a` and the tuples of two to five
  components, Semigroup of `Either a b`; Read of `Ordering` and `()`.
  *The audit.* Two tables generated from the installed GHC
  (`mllc/src/ghc_classes.tsv`: 18 classes, 82 methods;
  `mllc/src/ghc_instances.tsv`: 205 instances), written by one generator
  with the export table (`mll-tests/regenerate-ghc-tables.py`), state
  for every method and every instance `present` or the reason it is
  omitted, and the test suite holds the compiler's class registry and
  the library to them in both directions. Omitted, each for a reason
  that is a property of the language (HASKDIFF, "Classes and
  instances"): seven methods (`showList`, `readsPrec`, `readList`,
  `readPrec`, `readListPrec`, `toRational`, `sconcat`), the five
  instances of function types (`Functor`/`Applicative`/`Monad ((->)
  r)`, `Semigroup`/`Monoid (a -> b)`) and `Read` of the compound types;
  a "No instance" error at one of them carries the reason as a note
  (as does "Cannot unify 'a b' with 'c -> c'", the error of a class
  over type constructors used at a function).
  Three defects of dictionary passing surfaced with the new methods and
  are fixed with them: a method with a constraint of its own (`elem`'s
  `Eq a`, `traverse`'s `Applicative f`) used at a decided instance but
  an open element type or applicative — `elem x xs` at a list of an
  existential's hidden type — compiled to a copy with nothing to
  dispatch `==` on ("attempt to call a nil value") and now goes through
  the instance's dictionary; the dictionary form of an instance method
  confused a type variable of the instance head with a like-named one
  of the method's signature (`instance (Show a, Show b) => C (a, b)`
  under `m :: Show b => b -> t -> String` showed the second component
  with the first component's dictionary); and a dictionary at a type
  with variables whose head's instance has no context is built with its
  methods at the arrow shape of that type. **Behaviour changes for
  existing programs:** `show` of a `HashMap`/`Map` prints `fromList
  [(1,"a")]` where it printed `{1 -> "a"}`; a `Set a` is no longer
  interchangeable with a `HashMap a Bool` (use `Data.Set`'s functions,
  or `M.keysSet`/`M.fromSet`); `maximum []` and `minimum []` raise
  `Prelude.maximum: empty list` / `Prelude.minimum: empty list`; a
  `Foldable` instance without `foldr` and a `Traversable` instance
  without `traverse` are accepted when they give `foldMap` or
  `sequenceA`, and an instance that gives neither half is the
  mutual-pair warning instead of an error.

- **A local variable named like a Prelude function no longer puts the
  Prelude function into the output.** Dead-code elimination read every
  name in a function body as a reference to the top-level function of
  that name, whatever was bound locally: `firstTwo all@(x : y : _) =
  (all, [x, y])` emitted the Prelude's `all` — a generic copy nothing
  calls — together with everything that copy references. The
  reachability walk now carries the local binders in scope (pattern
  variables, lambda parameters, `let` and `where` names) and reads a
  name one of them spells as that local; outside the binder's scope the
  name is the function again. Programs get smaller; nothing else
  changes.

- **A local binding group is typed the way the report says** (Q23,
  Q138, Q122). A `let`, `where` or do-`let` group was inferred as one
  recursive group in source order and generalized at its end, with every
  variable a class constraint was on kept monomorphic. Four things
  followed, each a program GHC accepts that was rejected or — worse —
  compiled to a different answer. *Use before definition* (Q23): `let {
  h = (g 1, g True); g = \x -> x }` was "Cannot unify 'Int' with
  'Bool'", because `g` was still its monomorphic placeholder while `h`
  was checked; reordering the two lines made it compile. A group is now
  a declaration group of Haskell 2010 §4.5: its bindings are split into
  the strongly connected components of the "uses" relation — by the
  dependency walk the top level already used for type declarations —
  and checked in dependency order, each component generalized before
  the components that use it; a use of a binding that has a signature
  is not a dependency, so such a binding is polymorphic for the others
  even inside its own cycle. The order is an order of typing only: the
  bindings are emitted where the program wrote them, lazy and recursive
  as before. *Class constraints* (Q23): a function binding is
  generalized WITH the constraints its body raises, as the report's
  monomorphism restriction says — `where g x = show x` is `Show a => a
  -> String` and serves at `Int`, `Bool` and `String` in one group, `let
  inc x = x + 1` at `Int` and `Number`, `let k x = return x` at `IO` and
  `Maybe` — and each use is its own instance, so `go k = k + 1` used as
  `go 9223372036854775807` next to `go n` at `Int` is at `Integer` for
  the literal, as in GHC; the shared monomorphic `go` computed it at
  `Int` and printed `-9223372036854775808` where GHC prints
  `9223372036854775808`. A simple binding `x = e` and a pattern binding
  keep a constrained variable, as before and as in GHC. *A context on a
  local signature* was refused ("a where- or let-bound binding cannot
  carry" one — the deviation HASKDIFF documented): `go :: Show b => b ->
  String` is now a signature like any other, its context owed by each
  use and assumed by its body. A class-polymorphic local binding is
  compiled the way a top-level one is, once per type it is used at: the
  typed binding carries its scheme to the end of its definition's
  check, where it is replaced by one copy per distinct use type and each
  use is rewritten to its copy; a binding used at one type is the single
  local function it always was. Nor does generalizing a binding before
  its siblings are checked change the code of a group that compiled
  before: a variable every use of the binding gives the same type, the
  group's own uses among them, is bound to that type when the
  definition's check ends, which is the type the binding had when the
  group was typed as one. Across the test corpus, the benchmarks and the
  examples the emitted Lua is unchanged except where the typing is
  meant to differ: a local function applied to a bare literal beside a
  use at `Int` now has an `Integer` copy for the literal, and a helper
  that mentions a parameter of the enclosing function is no longer
  generalized over a variable without a constraint, so the library
  functions it calls are called at its one type and not at a type
  variable (`forever`'s `a'`, `replicateM_`'s `loop`). *A local signature at an applied type*
  (Q138): `viaWhere x = go x where { go :: Int -> ST s Int; go k = pure
  (k + 1) }` was "No instance for 'Applicative s'" — every class
  constraint of the body that so much as mentioned a variable of the
  signature was held against the signature's context, `Applicative (ST
  s)` included, which asks nothing of `s`. The body's constraints are
  now reduced through the instances first; what they come down to at a
  signature variable is given by the context or is the missing-context
  error, and the rest is the enclosing definition's. A variable the
  enclosing signature binds with a written `forall`, a variable of the
  enclosing instance head and the class variable in a default method
  scope over the local signatures and the type ascriptions of the body, as with GHC's ScopedTypeVariables (they
  were always fresh variables: `f :: forall a. Show a => …` with a local
  `go :: a -> String` using `show` was "No instance for 'Show a'").

  WHICH groups are generalized is now GHC's rule under `MonoLocalBinds`
  — in force whenever `GADTs` or `TypeFamilies` are on, as they always
  are in mata-ll and in the oracle's pragmas: a group without signatures
  is generalized only if it is closed, that is if everything it
  mentions is top-level, a closed local binding, or a local binding with
  a closed type. **This rejects programs that compiled before**, the
  ones GHC rejects with those extensions: a helper that mentions a
  parameter of the enclosing function and is used at two types (`f x =
  (g 1, g True) where g y = (x, y)`: "Cannot unify 'Int' with 'Bool'"),
  and such a helper in `ST` used under `runST` ("would escape": it has
  one `s`). A type signature on the helper is the remedy in both, as in
  GHC. Three differences from GHC remain and are documented (HASKDIFF,
  "Local bindings are generalized as GHC does with MonoLocalBinds"):
  polymorphic recursion in a local binding with a class context and a
  use of a class-polymorphic local binding at a type hidden inside a
  pattern match it stands outside of are compile errors (a local binding
  has no dictionary-passing form; the second compiled before and printed
  the hidden value through the type-erased `show`, a constructor as a
  tuple), and a variable whose constraint is stuck (`Show (f a)`) or was
  raised under the givens of a match inside the binding stays
  monomorphic. `fmap` over `newtype Rd r a = Rd (r -> a)` with `instance
  Functor (Rd r)` (Q122, "Ambiguous type … '(Rd a)'") no longer
  reproduced at the commit this work started from — it printed 2, as in
  GHC — and is pinned by the new case. Cases `local_dependency_groups`, `local_class_polymorphism`,
  `local_signature_applied_types` (GHC-goldened); rejections in
  `compile_errors::local_groups_follow_mono_local_binds`,
  `class_polymorphic_local_binding_limits`, `local_signature_rejections`.

- **What a GADT match brings into scope is given to every class
  constraint raised under it** (Q123, Q159, Q30, Q164). Four rejections
  of programs GHC accepts, and one acceptance of programs it rejects,
  were one missing thing: a pattern match gives the alternative it
  guards the equalities of the constructor's result type AND the
  constraints of its context, and a class constraint raised anywhere in
  the alternative is solved under them, whenever its type is finally
  known. *A constructor's context on a variable of its result type* was
  refused at the declaration: `data Ev f where Ev :: Applicative f => Ev
  f` and `MkG :: Functor f => f a -> G (f a)` were "Constraint … does
  not mention any of its existential variables" (Q123, Q159). A context
  is now at any type, on any variable of the constructor, in GADT syntax
  and in the `forall` form — `Applicative f`, `Show (f a)`, a family
  application — with GHC's meaning: applying the constructor owes each
  constraint at the types of the use (`Ev :: Ev Blob` is "No instance
  for 'Applicative Blob'"), the value carries the dictionaries, and a
  match gives each constraint at the types of the match (`pureWith ::
  Ev f -> a -> f a; pureWith Ev x = pure x`). A constraint on a variable
  the constructor's type does not mention is ambiguous, as in GHC, and a
  type with such a constructor has no derived instance. *A class
  constraint at a structured refinement* had no evidence (Q30): matching
  `P :: E b -> E b -> E (b, b)` at `E a` proves `a ~ (b, b)`, and `show
  (ev x, ev y)` under `Show a =>` was "Ambiguous type: nothing here
  determines the type '(a, a)'". What is known of `a` is now known of
  the image — the signature's `Show a` is `Show (b, b)` in that
  alternative, GHC's rewriting of the given through the equality — and
  of nothing else: `show (ev x)` wants `Show b`, which the given does
  not provide ("a given is used as it stands"; GHC: "Could not deduce
  (Show a1) from the context: Show a"). *A class constraint whose type
  inference connected to the refined index only after the alternative*
  was judged without the refinement (Q164): `late g x = k x where k = \y
  -> case g of { GI -> show y; GB -> show y }` asked for `Show a` in
  the signature. And *a variable of the constructor's own type left in
  a refinement's image* (`b` above) was a flexible variable the
  alternative could bind: `bad (P x y) = ev x + 1` made it `Int`, was
  accepted, and failed at run time on a pair ("attempt to perform
  arithmetic on a table value"); `leak :: S a -> Int; leak (MkS x) = x`
  with `MkS :: b -> S [b]` returned a Bool as an Int. It is now the
  rigid variable GHC makes it ("'b' is a rigid type variable bound by
  the pattern match on constructor 'P'"). Mechanism: a wanted class
  constraint carries the givens in force where it was raised
  (`Wanted::givens`: the equalities and the class constraints of the
  enclosing matches, exactly what a deferred equality carries) and is
  judged under them at the function boundary (`judge_under`,
  `entail_step`'s lookup of `local_givens` before any instance); the
  typed tree's alternatives are read through the equalities once the
  final substitution is known (`TClause::read_through_match_eqs`), so a
  method is dispatched at the alternative's type in every form of the
  function; a pattern node records what its match gives
  (`tir::MatchGivens`); and the monomorphizer's captured dictionaries —
  until now for an existential's context only — are one mechanism for
  every constraint of a constructor's context, bound at a match to the
  constraint at the match's types (a rigid type, or a type variable of
  a body compiled once for every type: `pure` in the shared form of a
  polymorphic-recursive `depth :: Int -> Ev f -> a -> f Int` reads the
  stored dictionary), while a constraint solved through an equality is
  dispatched at the type read back through it (the instance at `(Int,
  Int)` in a copy, the dictionary held for `a` elsewhere). A local
  binding's variable that a pattern match's given mentions stays
  monomorphic like a wanted's. (GHC-goldened cases
  `gadt_constructor_context`, `gadt_refinement_given`,
  `gadt_late_class_constraint`; rejections in compile_errors, "What a
  GADT match gives".)
- **A class constraint the program wrote is a constraint the checker
  has** (Q26, Q158). Two places dropped or refused a context GHC2021
  accepts. A *signature's context at a compound type* was not a given:
  `total :: Size (Pair a b) => Pair a b -> Int; total p = size p` was
  "No instance for 'Size a'", because the wanted `Size (Pair a b)` was
  reduced through the instance for `Pair` to `Size a` and `Size b`,
  which the signature never promised; `shl :: Show [a] => a -> String;
  shl x = show [x, x]` failed the same way. And a *class method's own
  context* was carried only at one of the method's own variables: `eqm
  :: Eq a => a -> a -> Bool` (the class variable; GHC's
  ConstrainedClassMethods, in GHC2021) and `showIt :: Show (f a) => f a
  -> String` (a compound type; FlexibleContexts) were rejected at the
  class declaration. GHC accepts all of it: a context is a set of
  givens at the types it is written at, a wanted is solved by a given
  at exactly that type before any instance is tried, a caller owes the
  context at the type it picks, and a method's context is given to each
  instance's body at the instance's type. Now the givens at compound
  types of the definition being checked are looked up first by the one
  entailment step every solver walk goes through, so `Size (Pair a b)`
  is solved by the given, `Size [Pair a b]` reduces through the list
  instance to it, and `Size a` is still "could not deduce" — with a
  note naming the context that does not cover it. A method's
  constraints keep their structured argument; at `instance Key [a]` the
  body of `eqm` is given `Eq [a]`, so a default `eqm x y = x == y`
  needs no `Eq a` from the instance, and an instance at a type without
  the class (`instance Key Blob`, no `Eq Blob`) is still an instance
  whose other methods work. In the dictionary-passing world a compound
  given is one dictionary parameter found by its type, and it stands
  for that type alone: under `Size [a] =>` the polymorphic recursion
  `grow (n - 1) [x]` passes the list instance's dictionary built over
  the parameter (the parameter itself was handed over for `Size [[a]]`,
  a latent miscompile no accepted program could reach); a method's
  constraint on the class variable is a dictionary parameter of the
  method, built by each use at the type the class variable has there.
  Still rejected, as in GHC: a given read backwards (`Show [a]` for
  `Show a`), a use at a type without the instance, a method context
  that names a variable the method's type does not (ambiguous). Not
  changed: instance heads must still be a constructor applied to
  distinct variables (Q119, FlexibleInstances — see HASKDIFF.md), and a
  local signature or an existential constructor takes no compound
  context. An instance method's missing-context message now names the
  variable as the instance head spells it (`Eq a`, it was `Eq _inst`).
  (GHC-goldened cases `signature_context_compound`,
  `method_context_flexible`.)
- **A library module that carries a GHC module's name exports what that
  GHC module exports** (Q54, Q55, Q77, Q101, Q140, Q163). `import
  Data.List (sort)` was "module 'Data.List' does not export 'sort'"
  (`sort` lived only in the Prelude); `nub`, `delete`, `union`,
  `intersect`, `(\\)`, `maximumBy`, `minimumBy` and most of the rest of
  Data.List did not exist; `Data.Map.intersectionWith`, `unionWith`,
  `alter` and a hundred more were unbound; `unwords`, `words`, `lines`
  and `unlines` were missing from the Prelude; `import Data.Maybe
  (Maybe(..))` failed because Data.Maybe did not export the type; and
  each of these modules' export lists was a hand-picked subset. GHC
  accepts all of it. Now `Prelude`, `Data.List`, `Data.Maybe`,
  `Data.Foldable`, `Data.Traversable`, `Control.Monad`, `Data.IORef`,
  `Data.Map` and `Data.Set` export GHC's export set (base 4.22,
  containers 0.8) restricted to what the type system and the data
  representation can express: 621 of GHC's 702 entities, up from 337, at
  GHC's types and with base's and containers' definitions — which
  element wins on a tie (`maximumBy` the last of equal maxima,
  `minimumBy` the first), the argument order a `…By` function calls its
  relation with, which map's value a combining function gets first,
  laziness on infinite and partial lists, error texts — each pinned
  against GHC by a goldened case per module
  (`ghc_exports_*.mll`), and bounded Lua stack on 10^5 elements
  (`ghc_exports_deep.mll`). The 81 omissions each have a reason that is
  a property of the language (no `Char`; no `Floating`, `RealFrac`,
  `RealFloat`, `Alternative`, `MonadPlus` class; no `Rational`, `Word`,
  `NonEmpty` type; Handle-based lazy I/O; containers' tree internals; a
  key type that is not `Hashable`), and 80 entities have a documented
  type deviation, 71 of them the `Hashable` key class of `Data.Map` and
  `Data.Set` on a function that builds a map. The mechanism is a table,
  `mllc/src/ghc_exports.tsv`, generated from the installed GHC (`ghci
  :browse`) and checked against it — one row per entity, marked
  `present`, `present:<deviation>` with the mata-ll type, or
  `omitted:<reason>`. The audit test
  (`mll-tests/tests/run_mll/ghc_exports.rs`) compiles an import of every
  present entity and a use at its type, asserts every omitted one is
  absent, and asserts no module exports a name GHC's does not; the
  compiler reads the same table, so `import Data.List (inits1)` says
  "GHC's 'Data.List' exports 'inits1', and mata-ll's 'Data.List' leaves
  it out: it needs the type 'NonEmpty', and mata-ll has no such type".
  What changed for existing programs: `Data.List` no longer exports the
  non-GHC `append` and `break'` (write `(++)` and `break`) and `Data.Map`
  no longer exports `values` (it is `elems`); `Data.Foldable.find` and
  `Data.List.find` are one function over any Foldable, as in GHC, where
  `find` was list-only; `Control.Monad.void` is `Functor f => f a ->
  f ()`, where it needed `Monad`; `Data.IORef` gains
  `atomicModifyIORef`, `atomicModifyIORef'` and `atomicWriteIORef` (on a
  host with one thread each IO action is atomic as it stands; their
  laziness is base's). New in the Prelude besides the four line and word
  functions: `(^^)`, `errorWithoutStackTrace`, `readIO`, `readLn`,
  `FilePath`; a program that does not use them compiles to the same Lua
  as before. Two verdicts change with the new Prelude names, under the
  existing rule for Prelude names: a program that defines its own
  `unwords`, `unlines`, `(^^)`, `errorWithoutStackTrace`, `readIO` or
  `readLn` at the Prelude's type is now told the Prelude provides it
  (delete the copy, or `import Prelude hiding (...)`), and a top-level
  `read` of the program's own needs `import Prelude hiding (read)`,
  because `readIO` uses `read`. (GHC reports both as ambiguous
  occurrences.) See HASKDIFF, "The GHC-named library modules".
- **A name a module re-exports is in scope by an import of that module,
  whatever another import declaration leaves out** (found by W93).
  `import Data.List` next to `import Data.Foldable (toList)` made a bare
  `find` an error ("'find' is not exported by its module") as soon as
  `find` was declared in Data.Foldable and re-exported by Data.List:
  import resolution kept a name out of scope when the import of its
  DECLARING module did not list it, even though another imported module
  exported it. GHC's scope is the union of what the imports bring
  (Haskell 2010 section 5.3). The rule was meant for a module WITHOUT an
  export list, which in mata-ll passes its imports on and in GHC exports
  only its own declarations — there a name hidden on the direct import
  must not come back; it now applies to exactly that case, and a module
  that names the entity in its export list brings it into scope
  (`modules.rs`, the import scope; case
  `import_reexport_beside_list.mll`).

- **An equality with a type-family application is settled when it can
  be, not where it is met** (Q90, Q130). `to (from x)` over a derived
  `Generic` was rejected — in every spelling: `let r = from x in to r`,
  `(to . from) x`, an annotated `to (from (P 3 True)) :: P` — and so was
  `t :: T Int; t = T True` with `data T a = T (F a)`: "Cannot unify 'F
  a' with 'Bool'", with a note that said what was missing ("mata-ll
  settles a type equality where it meets it, in the order the
  expression is written, and does not come back to it once the argument
  is known; GHC defers such an equality"). The unifier decided `F a ~
  Bool` on the spot, while `a` was a variable the rest of the expression
  had yet to fix, and a mismatch was all it could say. GHC keeps such an
  equality as a wanted, rewrites it when `a` is solved, and reports it
  only if it never is. mata-ll does that now, with one mechanism beside
  the class-constraint solver: the checker's unifier
  (`types::unify_deferring`) hands an undecidable pair back instead of
  refusing it, the checker keeps it (`wanted_eqs`), and after every
  unification `settle_equalities` looks again at each equality that
  mentions a variable the unification solved — it holds (and what it
  binds joins the substitution, which may wake the next one), still
  waits, or is false. What still waits at the end of a definition is
  reported there, once per equality, at the expression that raised it
  and with the reason its application does not reduce
  (`discharge_wanted_equalities`); one that turned out false is
  reported where it arose, not at the expression that fixed its
  variable. So the order an expression is written in no longer decides
  whether it types — an argument of type `F a` before the argument
  that fixes `a`, through `flip`, `.`, `$`, a section, a lambda, a let-
  or where-bound intermediate, an annotation inside or outside — and a
  class at an application solved late (`Show`, `Eq`, a literal's `Num`)
  is judged at the reduct, an application that turns out to be a
  function type is called at its arity, an equality raised inside a
  GADT alternative holds under the alternative's refinement also when
  its variable is solved afterwards. Three things GHC does with such an
  equality are kept: a variable it still mentions is not generalized by
  a local binding (`let k = \x -> hf True x in (k (1 :: Int), k ())` is
  rejected by GHC2021 with TypeFamilies too), is not defaulted (`h 1
  False` with `h :: a -> F a -> F a` is "the type variable 'a0' is
  ambiguous" whatever `F Integer` is), and no class constraint is
  reported beside an unsolved equality. `a ~ F a` is an equality that
  waits as well, not an "Infinite type".
  The unifier's shortcut for two applications of one family is gone
  with it: `F α ~ F t` used to bind `α := t`, which is how `to (from
  x)` typed where it did — and how a program GHC calls ambiguous was
  accepted (`twice x = to (from (poly (to (from x))))`, a function with
  the signature `idF :: F a -> F a` applied to anything). A family is
  not injective; such an equality waits like every other and, if
  nothing fixes the variable, is the error GHC reports. This is the one
  change for a program that compiled before: it must have relied on
  that shortcut with nothing else determining the type.
  A diagnostic that prints a derived representation no longer shows the
  generated marker type names (`D1 __Meta_D (C1 __Meta_C …)`): they are
  spelled in the program's names, `D1 (MetaData "P") (C1 (MetaCons "P")
  (… (S1 (MetaSel "P" 0) (K1 Int)) …))` (`register_meta_type`). The
  audit of diagnostics already refuses such a name in a debug build; no
  test had produced a diagnostic with one, and several do now.
  Not there (HASKDIFF, "Closed type families"): equality constraints in
  a signature (`(F a ~ Int) => …` does not parse), a family-application
  equality as the GIVEN of a GADT match, and GHC's ambiguity check of a
  signature where it is written.

- **Every block may be written with braces and semicolons, and it is the
  same block** (Q88, Q67). `let { a = 1; b = 2 } in a + b`, `where { y =
  x; z = 2 }`, `do { print (f 1); print 2 }`, a class, instance, GADT or
  type-family body in braces and a module body in braces (`module M
  where { f = 1; g = 2 }`, or the braces alone) were parse errors on the
  `{`; only `case … of { … }` had an explicit form, read by a loop of
  its own. Haskell 2010 §10.3 DEFINES layout as the insertion of `{`,
  `;` and `}`, so GHC reads the two spellings as one, mixed and nested
  in either direction. They are one now: `Parser::open_block` reads
  what follows a layout keyword as one of three delimitations of the
  same block (`Block::Braces`, `Implicit(column)`, `Empty`) and
  `block_items` reads the items of all three with ONE loop
  (`block_loop`) and the item reader of the construct — there were nine
  hand-written loops (the module, a GADT's constructors, class and
  instance bodies, a family's equations, `where`/`let` groups, `do`,
  and two for `case`), one of which took braces. Inside braces the
  layout rule is off (a line may start at any column, column 1
  included; a written `;` is the only separator; items may be empty,
  `{ ; a;; b; }`), a laid-out block nested in braces opens at any
  column past the first and an explicit one nested in a laid-out block
  suspends it; `then`/`else` may follow a `;` (§3.6), `where {}` and
  `let {} in e` bind nothing, `do {}` is GHC's "Empty 'do' block". An
  explicit block ends at its `}` only: a token that would have ended a
  laid-out block by the parse-error rule (`)`, `,`, `in`, `where`, the
  next line) is "parse error on input …" with a note naming the `{`,
  and the end of the file inside braces is GHC's "parse error (possibly
  incorrect indentation or mismatched brackets)". The block loop also
  enforces what the nine did not: after an item comes a separator or
  the end of the block — two items of one block on one line without a
  `;` are a parse error at the second, as in GHC. The same reader makes
  an empty laid-out `let` group legal (`let` followed by a line that is
  not indented past the enclosing block, `let in e`: §10.3's `{}`),
  which was "Expected a binding after `let`". (GHC-goldened cases
  `explicit_layout_blocks`, `layout_empty_let_group`; `compile_errors`
  `explicit_blocks_end_at_their_closing_brace`,
  `a_module_body_may_be_written_in_braces`; the parser fuzz now writes
  each generated block program laid out and with braces and requires
  one parse tree.)
- **A name in backticks is an infix operator in a type** (Q93). ``f ::
  Int `Either` Bool -> Int`` was a parse error on the backtick. GHC
  reads a type constructor (qualified or not) and a type variable in
  backticks as a type operator wherever a type stands, grouped by the
  fixity declared for the name (``infixr 5 `Pair` ``, default infixl 9).
  `parse_type_op` now takes the three tokens as an operator of the
  type's infix chain, which module resolution groups with the one
  fixity algorithm (`fixity::group`) under the fixity of the type the
  name denotes in scope — a variable has the default — and builds as
  the application it stands for (``a `Either` b`` is `Either a b`;
  ``a `f` b`` applies the variable). So: signatures (top-level, local,
  class method), data fields, instance heads, synonyms, family
  equations; and the head of a declaration (``data a `Pair` b = …``,
  ``type a `Fn` b = …``). An unknown name is reported at the backtick,
  as GHC reports it; a diagnostic prints the type prefix (`Either Int
  Bool`), as GHC prints an alphanumeric constructor. (GHC-goldened case
  `backtick_type_operators`.)
- **A `forall` binder does not fix its variable's kind, and the context
  behind it is the signature's context** (U13). `app :: forall f a.
  Functor f => f a -> f a` was two kind errors ("'f' has kind Type"):
  kind inference unified every `forall`-bound variable with `Type` at
  the binder (a rule written for the scope variable of `forall s. … ->
  LuaIO s a`). The variable now has the kind its uses in the body give
  it, like one quantified implicitly, and the binder opens a scope: it
  shadows an outer variable of its name at a kind of its own; a
  variable used at two kinds is the kind error it was, at the
  conflicting use. With the kinds right the signature still failed —
  "No instance for 'Functor f'" in the body — for a second reason, and
  the same one made `sh :: forall a. Show a => a -> String` fail before:
  the context of a signature was looked for at the top of the type
  only, so one written behind a quantifier was dropped (a function's,
  and a local binding's, where it slipped past the documented "a local
  signature carries no class context" check), and where it was found
  (class methods, exports, GADT constructors — three loops of their
  own) the freshened signature did not rename the quantified variable
  in it. One reader now (`ast::Type::signature_context`) for all five,
  and `freshen_sig_type_mapped` reports the renaming of a quantified
  variable like that of an implicit one. (GHC-goldened case
  `forall_binder_kinds`.)
- **`C {}` for a constructor without field names is a value, not the
  constructor function** (Q96). `Just {}` in an expression was `Just`
  itself: `length [Just {}]` counted a function, and `case Just {} of
  Just _ -> 1` was the type error "Cannot unify 'a -> Maybe a' with
  'Maybe b'". Haskell 2010 §3.15.2 reads `C {}` as `C` applied to all
  its components, each left undefined, and GHC accepts it with the
  warning -Wmissing-fields; a component raises "Missing field in record
  construction" when it is used, and a strict component cannot be left
  out. That is what `Checker::fieldless_construction` builds now: the
  saturated application to `error "Missing field in record
  construction"` thunks (GHC's text without its source span, like
  every other failure text), the warning "Fields of 'Just' not
  initialised" at the construction, and for a constructor with a strict
  component the error "Constructor 'S' does not have the required
  strict field(s)" (GHC-95909). A label written in such braces is "Not
  in scope: record field 'x'" (it was "Unknown field"), the text a
  record pattern gives. A constructor declared WITH field names is
  unchanged: leaving one of its fields out stays an error (HASKDIFF).
  (GHC-goldened case `record_braces_without_fields`.)
- **A second brace group after a record pattern is reported as what it
  is, where it is** (Q98). `f P { px = a } { py = b } = …` was "Expected
  '=', found '{'" at the second brace. GHC-08195: "Not a record
  constructor: P {px = a}" at the pattern the group follows; the same
  message and position now, in an equation, a case alternative and a
  pattern binding, with a note saying that a record pattern takes one
  group.
- **`import M qualified as X`** — `qualified` after the module name
  (GHC's ImportQualifiedPost, part of its default language) was a parse
  error. It is the prefix form's flag read at a second place
  (`parse_import_decl`), with an item list or a `hiding` list as
  before; written at both places it is GHC's "Multiple occurrences of
  'qualified'". (GHC-goldened case `import_qualified_post`.)
- **What is wrong inside the braces of a record update is reported
  there.** The update was read speculatively and abandoned on any
  error, so `r { px = 1, }`, `r {}` and `r { px 1 }` were all "parse
  error on input '{'" at the opening brace. A `{` directly after an
  expression is nothing but an update (a block's brace follows its
  keyword), so the reader commits: the error is the field list's, at
  its token, and `r {}` is GHC's "Empty record update" at the
  expression.

- **An export list and an import list are checked item by item against
  what exists, as GHC checks them** (Q92, and the two things the
  diagnostics change left open: export-list entries carried no positions,
  and an import error stood at the import declaration instead of at the
  item). *Export lists.* `module M (T(Nope), nothere, C(m, zz)) where`
  compiled: nothing checked that an item of an export list names
  something. The one check there was, a `module Q` entry for a module
  that is not imported, was raised while the IMPORTER was compiled, as
  an "Import error" without a position. GHC reports each such item at
  the item, in the module that wrote the list ("Not in scope: data
  constructor 'Nope' / In the export: T(Nope)", "Not in scope:
  'nothere'", "The export item 'module Q' is not imported"). Every item
  is now resolved in the scope of the module that writes the list, in
  its namespace — a value, an operator, a type or class alone, with
  `(..)`, with listed constructors, fields or methods, a qualified name
  (`Q.f`, `(Q.+++)`, `Q.T(A)`), `module X` — and each one that names
  nothing is an "Export error" at the item, in that module's file,
  all of them in one compile, whether the module is imported or is the
  entry module: a name that is not in scope, a data constructor named
  by itself, a member its type does not have, a member that belongs to
  another type ("The type or class 'T' is not the parent of the data
  constructor 'A'"), a `module X` no import carries as its qualifier,
  an ambiguous name, and two different entities exported under one name
  ("Conflicting exports for 'helper'": `module A, module B` with a
  `helper` each used to compile and made every importer's `helper`
  ambiguous). What GHC warns about is a warning at the item: an entity
  exported twice (-Wduplicate-exports, with GHC's condition — `f, f`,
  `T, T(..)`, `V(A, A)`, `f` next to the `module X` that covers it, a
  `module X` written twice; not `module A, module B` naming the same
  entities), `T(..)` for a type with no member in scope, and a
  `module X` that exports nothing (-Wdodgy-exports). `module X` means
  what Haskell 2010 §5.2 says — the entities in scope both unqualified
  and under the qualifier X — so `module N` for a module imported only
  `as X` is the "not imported" error (it was accepted), `module
  Prelude` passes the Prelude on (it was rejected), and a type exported
  with members exports the members that are in scope (`import N (T)`
  followed by the export `T(A)` is an error, as in GHC). *Import
  lists.* Only the first defective item of an import list was reported,
  at the module name, and only a module WITH an export list was checked
  at all: `import M (nothere)` compiled when `M` had no header list,
  and so did `import Prelude (nothere)`. Every item of every import —
  plain, `hiding`, qualified, aliased, the Prelude's — is now checked
  against what the module exports and reported at the item, all of
  them together: "module 'M' does not export 'g'", "… does not export
  'Nope' as part of 'T'", "… does not export 'A' by itself: 'A' is a
  data constructor of 'V'". In a `hiding` list the same items are
  warnings (GHC: -Wdodgy-imports), which `hiding (T(Nope))` and `hiding
  (T(..))` for a type exported without members did not give; a bare
  capitalized name in a `hiding` list that names a data constructor
  hides it silently (it warned "does not export"). `T(..)` for a type
  exported without members warns in an import list too. *Import
  declarations.* `import qualified M as X (f, T(..))`, `import qualified
  M as X hiding (f)`, `import M as X`, `import M as X (f)` and `import M
  as X hiding (f)` were parse errors; Haskell 2010 §5.3 makes the alias
  and the item list independent of `qualified` and of each other, and
  all combinations are read now: an alias names what its import's item
  list admits, and an unqualified import with an alias brings its names
  into scope both bare and under the alias. `import M hiding` without a
  list, a variable with members (`f(..)`), an operator without its
  parentheses in an export list and a missing `)` were accepted or
  misread and are parse errors, as in GHC; `(,)` is the empty list.
  *Rejected now, as GHC rejects them:* a program whose import list
  names something the module does not export where the module has no
  export list, or where the module is the Prelude
  (`experiments/basic/Interp.mll` asked LMath for `abs`, which LMath
  does not define; the item is gone, the program unchanged). Mechanism: the
  parser keeps every item with its position (`ast::ListItem`,
  `ExportItem`; `Decl::Import` carries `qualified` and `alias` next to
  the item list), `ModuleLoader::check_import_items` judges one list
  against one module's surface, and phase 8 of `resolve_module` builds
  the surface from the export list's items (`ExportList`), reporting
  through the new `CompileError::Export`. The table of every item form
  with GHC's verdict is pinned by `compile_errors` (the item-form
  tests) and the GHC-goldened case `list_item_forms`.
- **A diagnostic speaks the program's language: it names what the
  program wrote, reports one mistake once, and says where** (Q7, Q91,
  Q106, Q108, Q109, Q110, Q112, Q113, Q117, Q118, Q124, Q129, Q132).
  *Names.* An error inside an instance's method was "in definition of
  'k_Maybe a'", "Non-exhaustive patterns in 'k_Maybe a'", "Equations for
  'foo_Int' have different numbers of arguments" — the checker's
  generated definition with an underscore, a name no source has. It is
  "in the instance method 'k' of 'K (Maybe a)'", and the message says
  `'k'`, `'foo'` (GHC: "In an equation for 'k' / In the instance
  declaration for 'K Int'"); a class default checked at an instance is
  "the default method 'k' of class 'K', at the instance 'K Bool'". A
  top-level pattern binding was "in definition of '__pat_1'" and is "the
  pattern binding at 3:1"; the linearity check named the binders of the
  guard lowering ("'__pga_4' must be consumed exactly once", "'__pgj_7'
  …") and now describes them ("the argument", "the equations a failed
  guard falls through to"). A type variable printed with the checker's
  number — "No instance for 'C (R a3751)'" for `f :: R a -> Int; f r = c
  r` — and prints as the signature wrote it, `C (R a)`, as in GHC. A type
  is printed with the parentheses the parser requires: `IO (IO Int)` was
  'IO IO Int', `Maybe (IO Int)` 'Maybe IO Int', `(forall a. a -> a) ->
  Int` lost its parentheses. All of it goes through one respelling
  (`types::DisplayNames::spell`) and one type printer, and a debug build
  checks every diagnostic of every compile for a generated name
  (`audit.rs`), so the test suite and the fuzzers hold the rule.
  *One mistake, one report.* `do { print 1; 3 + 4 }` reported "No
  instance for 'Num (IO ())'" three times, at three columns; an unsolved
  constraint is reported once per definition, at its first use (GHC: one
  error, 4:3). A where binding `y = x <> "a"` that failed was given the
  unit type, and its use `y + z` then reported "Cannot unify '()' with
  'Int'"; a failed expression or binding is now a marker that unifies
  with anything, so nothing that uses it is reported (GHC: one error).
  And the other direction: inference stopped at the first mistake of an
  equation, so `(x + True) + (x + "s")`, two wrong bindings of one `let`
  or two wrong statements of one `do` reported one of two; every
  independent mistake is reported, at GHC's positions. The class
  constraints of an equation with a mistake in it are not judged on top
  of it. *Where.* Kind errors, unknown types, deriving errors,
  duplicate declarations, a missing signature, FFI and export boundary
  errors, the missing-method warning and import errors carried no
  position; of 1535 diagnostics the test suite produced, 276 had none.
  Declarations and types now say where they stand (`Decl::span`,
  `Type::Spanned`): `data T = T (Maybe Int Int)` is reported at 1:13,
  `instance C (Maybe)` at 9:13, `g :: Either Int -> Int` at 3:6 (GHC's
  positions), the missing-method warning at the instance head (GHC:
  7:10), an import error at the import, a syntax error with its line and
  a caret and, in an imported module, in that module's file. Linear
  overuse, a method use the monomorphizer finds no implementation for and
  a call of an FFI import at a type that cannot cross were reported at
  the head of the equation (or nowhere) and are reported at the
  expression. The context line names the innermost binding as the program
  wrote it — a `let` of a do block was "in definition of 'main'" where
  its `where` twin named the binding; a lazy pattern's variables were
  "the where-binding 'a'" in a program without a `where`. *Texts.* "'f'
  is used at more than 16 distinct function-type shapes … up to the
  specialization limit of 16" stated a limit that is 17 (17 copies are
  kept, the 18th is refused): `SPEC_LIMIT` is now the number of copies
  kept and every check and message reads it. A function none of whose
  equations accepts its arguments raised five different texts — a
  top-level one Lua's own error with a position in the emitted file
  ("out.lua:876: Non-exhaustive patterns"), a local one "Non-exhaustive
  patterns in go", a guarded value "Non-exhaustive guards in 'v'", a
  local guard chain "non-exhaustive guards", equations with pattern
  guards "Non-exhaustive patterns in pg" — and raises GHC's, "Non-exhaustive
  patterns in function f" (without the source span, like the case and
  lambda texts), from one emitter (`ast::function_failure`), for
  top-level, local, instance-method and operator definitions alike; a
  pattern binding whose guards all fail raises GHC's "Non-exhaustive
  guards in pattern binding". Programs that print such a caught text see
  the new one. Cases: `function_match_failure.mll` (GHC-goldened), the
  runtime test `function_without_a_matching_equation_raises_ghcs_error`,
  and the W89 block of `compile_errors.rs`.

- **The coverage check sees every match the program writes, and names
  what is missing as GHC does** (review ids U19, U18, U20; Q94, Q100,
  Q102). *Matches with pattern guards are checked.* `f (Just x) | Just y
  <- Just x = y` compiled, and `f Nothing` raised "Non-exhaustive
  patterns in f" at run time; so did the `case` twin, an instance method,
  an equation with a `let` guard, and a case alternative with guards
  under its own `where` block. GHC warns `Nothing` for each; the
  boolean-guard twin was already rejected. The parser lowers such a group
  to one row over fresh variables before the checker reads it, and the
  check saw that row — all variables, so complete. The variables now
  carry the patterns they stand for (`Pattern::Lowered`), and the check
  judges the rows as written. A row counts as covering what its patterns
  match whatever its guards are, the rule boolean guards already had.
  *The list is the same on every run.* For `data C = C1 | … | C8` and `f
  C1 = 1`, three compiles named `C2, C3, C4, C5`, `C3, C4, C6, C7` and
  `C7, C4, C8, C2`: a type's constructors were read off the constructor
  table, a hash map. They are read in declaration order, and `Maybe` and
  the list are registered in the order base declares them (`Nothing`
  before `Just`, `[]` before `:`). *The list is GHC's.* Whether a match is
  incomplete is still the coverage matrix's answer; what the diagnostic
  lists is computed by the method of GHC's checker
  (`typechecker/coverage.rs`), which gives GHC's selection and order — `(False, _)` before `(True, (Just _))`, the
  first four patterns and then `...` — and written by GHC's rules: `[_,
  _]` and `(_:_)` where it was `(_ : (_ : []))`; `_ Pair _` for a
  constructor declared in backticks where it was `Pair _ _`, and `_ :+:
  _` unparenthesised at the top; `(Just _) (Right _)` for two arguments
  where it was `Just _ Right _`; `Rect _ p _ where p is not one of {0}`
  in the literal warning where it was `Rect _ (not one of 0) _`; a case
  without alternatives at `Bool`, a list, a tuple and `()` names their
  constructors (`False, True`) where it said `_`. A match rejected for a
  constructor that also matches literals lists GHC's complete list
  (`Nothing, Just p where p is not one of {1}`). 144 lists are pinned
  against GHC 9.14's, string for string. *A GADT's index reaches nested
  patterns.* A complete match on a `Maybe (G Int)` or a `[G Bool]` was
  rejected for a constructor of another index (`Just (GB _)`), which GHC
  does not ask for: a field's type is now its declared type under the
  type of the value it belongs to. Programs that compiled and are now
  rejected are the pattern-guard groups above that leave a constructor
  out; what differs from GHC's list — guards, strings, local functions —
  is in HASKDIFF.md, "Incomplete matches". (Cases
  `coverage_written_matches`; compile_errors "W88".)

- **An IO action is a value, and a bound name is in scope only where
  Haskell puts it** (three miscompiles; review ids Q41, Q125, Q15, Q63).
  *Bind hands its continuation the action's result.* `pure (greet "a")
  >>= putStrLn` printed `table: 0x…` where GHC prints `hello a`, for
  every continuation that was not a lambda and every payload that was not
  a constant. The emitter had two forms of a performed action — the
  consumed result, and the result as it travels to a runner, which for
  `pure e` is a `__mll_pure` box — and the `>>=` arm took the second for
  its left operand. There is one emitter now and it is told which form it
  is asked for (`action_run_ast`); the protocol is stated once, at
  `__mll_run` in the runtime, which is the only place that opens a box
  (five open-coded box tests became one). *Evaluating an action
  evaluates it.* For `act n = case n of 0 -> pure 0; _ -> pure 1`,
  ``act undefined `seq` pure 1`` returned where GHC raises, and so did
  `seq` on `let a = error "x" :: IO ()`: a single-clause IO function's
  value was a closure around its whole body, and a let-bound action a
  closure around its whole right-hand side, so the computation that
  selects the action ran when the action was performed — once per
  performance — and never when it was forced. An action expression is
  now evaluated like any other (`$!`, bang patterns, strict fields and
  top-level actions included): a function whose body selects its action
  builds it when applied (`evaluating_builder_block`; the performer that
  run-position calls reach is unchanged), a function whose body is a
  bind chain still defers, since there is nothing to evaluate, and a
  let-, where- or top-level-bound action is a lazy binding of its action
  value, evaluated at most once and performed by every run. The opposite
  error is fixed with it: evaluating a call of an ST function, a
  multi-clause IO function or `readIORef` forced the arguments that only
  PERFORMING reads (``seq (readIORef undefined) ()`` raised; GHC returns),
  because the demand rows describe a run and were applied where an action
  is only built. Action-returning functions have an evaluation row beside
  the run row (`eval_params`), and only a performed call uses the latter.
  A guarded top-level action (`x | c = a | otherwise = b`) is the action
  its guards select; it was a function that was never performed and
  crashed its first user. GHC's own optimizer evaluates less than the
  report here (HASKDIFF.md, "Evaluating an action"). *A do-bind binder is
  not in scope in its own right-hand side.* `bump <- try (print (bump
  one "a"))` with a top-level `bump` printed nothing and bound `Left`:
  the binder was declared before the right-hand side was emitted, so a
  suspended argument inside it read the new local — nil at the time —
  instead of the function. The right-hand side is emitted first, for
  every binder (a parameter, an earlier binder, a pattern's variables;
  IO, ST, Maybe, list); a do-`let` stays recursive. (GHC-goldened cases
  `monad_bind_result`, `action_evaluation`, `do_binder_scope`.)
- **The FFI boundary honours every signature it accepts** (signatures
  that compiled and crossed wrongly: values lost, crashes, Lua that did
  not load, results that differed between LuaJIT and Lua 5.5; review ids
  U10, U11, U12, Q25, Q37, Q64, Q65, Q68, Q69). The FFI is mata-ll's own
  design, so there is no GHC behaviour to match; the reference is the
  SPEC's FFI chapter, corrected here where it described a defect. What a
  type is at the Lua boundary was decided in more than a dozen places —
  the typechecker's whitelist, codegen's shape classification, its nil
  predicate, two descriptor builders, the scalar table, the callback and
  optional-parameter markers, the callback arm, the export wrapper with
  its own fallbacks, and three untyped walkers in the runtime — and each
  finding was two of them disagreeing. There is now one: the *boundary
  form* of a type (`mllc/src/boundary.rs`). The typechecker rejects a
  signature exactly when a position has no form, every use of a
  polymorphic import is checked again at its monomorphized types, and
  codegen renders the same form as the marshal and the decode
  descriptor; nothing else inspects a type.
  - **Q65** `newtype Words = Words [String]` as a result arrived as a raw
    table typed as a list (`show: expected a list but got a raw table
    value`) and as an argument reached the host as a cons cell. A newtype
    is now its field in every position, at every depth, in both
    directions — over a list, a scalar (a map key too), a `Maybe`
    argument (an optional parameter), a function argument (a callback),
    another newtype, and inside records.
  - **Q68** a recursive `LuaDict` record was converted one level deep:
    an exported `Tree` had `t.kids[1].kids == nil` and
    `t.kids[2].kids` a raw cons cell, and a nested host table died with
    "attempt to index a nil value". A recursive type's descriptor is now
    registered once in a per-module table (`__mll_fd`) and refers to
    itself by index, so the type crosses at every depth — through lists,
    `Maybe`, maps, tuples, newtypes and other records. A host table that
    contains itself raises `the table contains itself`; a type whose
    expansion never returns to itself is rejected at the declaration.
  - **Q25** `mathSin :: forall s. Number -> LuaPure "math.sin" Number`
    compiled to a constant read of `math.sin` ("attempt to compare
    function with number"): the quantifier hid the arrows. It is peeled
    where the signature is collected.
  - **Q64** `LuaIOCatch "io.stdout:write"` emitted `__mll_pcall(…,
    io.stdout:write, …)`, which Lua does not load. A host name has one
    reading — path, `:method`, `path:method` — under every call form.
  - **Q37** a pure `:method` result is decoded by its declared type; this
    was already so at this revision (fixed with the shared result path)
    and is now pinned next to the others.
  - **Q69** `{{'x',{}},nil,{'z',{}}}` at `[(String, [Int])]` was
    `[("x",[])]` on Lua 5.5 and a decode error on LuaJIT. An array at an
    element type without a nil form must be a sequence on every host: a
    hole is `the array has no value at index 2 but holds one after it`,
    found by checking `#` from both sides (one extra allocation-free pass
    over the keys).
  - **U12** `[Just 1, Nothing]` came back `[Just 1]`, a map entry holding
    `Nothing` vanished, `Just Nothing` came back `Nothing`. A list whose
    elements can be nil for the host now carries its length in the field
    `n` and round-trips every element; a type with a nil-formed map
    value or `Maybe` payload, which no Lua table can hold, is rejected
    at the declaration where its values go out (see the Changed entry;
    a first version of this fix refused the VALUE in the marshaller).
    Coming in the types stay accepted: there they lose nothing.
  - **U11** an `IO` action was accepted as an import's argument, as a
    list element and under another action, and reached the host as a
    closure. An action is accepted as the result of an export or of a
    callback only.
  - **U10** every type variable of a callback was passed raw, whatever
    type a use picked. The threaded state is now read off the
    DECLARATION and crosses untouched on all four of its edges (it used
    to be marshalled by the type of the use: a `Just Nothing` state came
    back `Nothing`, a lazy tuple state was forced whole); a callback's
    other variables stand for the type each use picks, cross by that
    type's form, and a use at a type without one (a function, a plain
    `data` type) is a compile error at the use.
  Behaviour changes for programs that compiled before: an opaque host
  value returned by an export is the host's own object (it was deep-
  copied, losing identity and metatable); arrays of nil-formed elements
  gain the field `n`; a host array with a hole and a cyclic host table
  at a recursive type now raise; an action outside an export's or
  callback's result, a use of a callback's type variable at a type
  without an FFI form, and a type with a nil-formed map value or `Maybe`
  payload going out, are compile errors. The untyped runtime walkers (`__mll_to_lua`,
  `__lua_to_mll`, `__mll_wrap_callback`) are gone. (Self-asserting case
  `ffi_boundary_forms` on both hosts; `ffi_nil_convention` updated where
  it pinned the lost values; `ffi_export_recursive_and_newtype_forms`
  and three `compile_errors` tests.)

- **A class constraint at a type-family application is solved by a given
  or by nothing** (accepted programs GHC rejects, one of them an internal
  compiler error; miscompiled calls of functions hidden behind a family
  application; review id U4). `type family F a where F Int = Bool`, `x ::
  F String`, `x = 5`, `show (x, 1 :: Int)` is GHC's "No instance for 'Num
  (F String)'" and "No instance for 'Show (F String)'"; `f :: a -> F a ->
  String; f _ y = show y` is "No instance for 'Show (F a)' arising from a
  use of 'show'". mata-ll accepted the second, and `show` on a field of
  type `F a` under an existential constructor was "Internal compiler
  error: type-erased 'show' applied at concrete type 'F a'". Instance
  resolution answered "deferred" for an application that does not reduce
  — the answer it gives a type variable, which the enclosing context
  discharges — and nothing ever came back to it. The step now has an
  answer of its own for a constraint no instance decides (`Stuck`: an
  unreduced family application, and a type variable applied to arguments,
  where `g :: f a -> String; g x = show x` was accepted the same way):
  only a constraint the enclosing signature declares at exactly that type
  provides it (`f :: Show (F a) => …`; `Ord (F a)` gives `Eq (F a)`), a
  caller owes that constraint at the type it calls the function at — a
  constraint at a compound type used to emit no wanted at a use at all,
  and a use standing above the function's definition in the module
  emitted none for any constraint — and every other one is "No instance
  for 'Show (F a)'" with the reason the application does not reduce: no
  equation of the closed family matches it and none ever can, which
  equation applies depends on a named type variable, or it matches an
  equation an earlier one could still claim. A deriving clause over a
  field of such a type is rejected at the clause (GHC: "No instance for
  'Show (F a)' arising from the first field of 'T'"), and a family
  application in an instance head is rejected instead of being reduced
  and the instance declared for the reduct (GHC: "Illegal type synonym
  family application in instance"). What the checker hands on is in
  family-normal form: every type of the typed tree is reduced after the
  final substitution, and again in the monomorphizer after each copy's
  (`a := Int` turns the stuck `Fn a` into `Int -> Int`), and an instance
  method's type is the class signature's reduced at the instance
  (`instance C Int where m x y = …` under `m :: a -> Fn a` was "The
  equation for 'm' has 2 arguments, but its type 'Int -> Fn Int' has only
  one"). That closes the miscompile behind the question the arrow-shape
  work left open: `two :: a -> (a -> Fn a) -> [Fn a]` at `a := Int`, with
  `Fn Int = Int -> Int`, called its two-parameter argument with one
  ("attempt to perform arithmetic on a nil value"), because the copy for
  `Int` still read `Fn Int` as a type without an arrow. A shared copy
  (compiled with the variable unknown) cannot serve such a use at all, so
  the use takes the copy at its type (`family_widening`); the
  monomorphizer's declared-type matcher no longer binds a variable through
  a family application, where it took whatever stood in the same place of
  the reduct. A class method whose result is such an application
  (`class C a where m :: a -> Fn a`) is read from a dictionary by code
  that sees only the arrows the signature shows; a dictionary now holds
  the method behind an adapter of that arity (`family_arity_adapter`,
  and the same in an instance's dictionary form), so the method works
  through a dictionary whichever way the instance spells it. Two programs GHC runs have no copy
  that could serve them and are compile errors instead of wrong calls
  (HASKDIFF, "Closed type families"): a polymorphic recursion whose
  family application is a function type at every level, and the same
  function under a class context. Both compiled before and failed at run
  time.
- **A type-family equation matches exactly the types GHC's matches**
  (rejected programs GHC accepts, and equations that silently never
  matched; review id U14). `type family Arg f where Arg (a -> b) = a`,
  `x :: Arg (Int -> Bool)`, `x = 5`: "Cannot unify 'Int' with 'Arg (Int ->
  Bool)'"; GHC reduces it. The matcher had no arm for a function type and
  answered "no match" for every pattern form it did not know. It has one
  per monotype now: a function type matches a function type of the same
  multiplicity (`a -> b` and `a %1 -> b` are different patterns, as in
  GHC), an application `f a` matches a constructor application, a list and
  an action, a wildcard `_` is a pattern (it was a parse error), and an
  application with more arguments than the family takes applies the reduct
  to the rest (`Head (Maybe Int) Bool` with `Head (f a) = f`). A later
  equation fires on an argument that is not apart from an earlier one when
  the two are compatible — they give the same result wherever both apply
  (`And 'True b = b; And a 'True = a`: `And x 'True` is `x`) — which is
  GHC's rule and was a false "stuck". The application view is GHC's all
  the way: `f a` also matches a tuple and a function type (`(Int, Bool)`
  is `(,) Int` applied to `Bool`, `Int -> Bool` is `(->) Int` applied to
  `Bool`), and a multiplicity variable on a pattern's arrow (`F (a %m ->
  b)`) matches either arrow and can be used in the result. What GHC
  rejects in an equation is rejected at the declaration with the reason:
  a family application or a `forall` in a pattern, a pattern count that
  is not the family's parameter count (it was a kind error about "the
  family's result"), a result variable no pattern binds, a wildcard as a
  result.
- **A kind conflict is reported at the declaration that uses the type**
  (a kind error at the wrong declaration; review id U21). `data Q = Q (P
  Maybe)` written above `data P a = P a`: the error was "'a' has kind Type
  -> Type … but it is used here where a complete type is required — in
  the definition of data type 'P'"; GHC reports `Q` ("Expecting one more
  argument to 'Maybe' … In the definition of data constructor 'Q'").
  `class Sup t => Sub t where sub :: t Int -> Int` above `class Sup t
  where sup :: t -> Int` was reported at `sup`; GHC reports `Sub`. Kinds
  are solved for all declarations together, the first-solved kind wins a
  disagreement, and the declarations were walked in source order. They
  are walked in dependency order now (a declaration after the declared
  types it mentions, a class after its superclasses; Haskell 2010's
  dependency groups), so a type's own body decides its kind before a
  declaration that uses it is looked at. Nothing else changes: the
  substitution is still one for the whole program, so a parameter its own
  declaration leaves open still takes the kind a later declaration uses
  it at (`data Tagged a = Tagged Int` with `type Warm = Tagged 'Red`,
  `data P a = P` with `data Q = Q (P Maybe)`, a method-less `class Mark t`
  under `class Mark t => Shaped t where shape :: t Int -> Int` — pinned
  by the GHC-goldened `kind_fixed_by_later_use`), and every program that
  compiled before compiles. The review's own program — the two
  declarations above plus `f :: P Int -> Int` — is rejected at `f`'s
  signature as before: GHC2021 accepts it by making `P` kind-polymorphic
  (`PolyKinds`), which mata-ll does not have (HASKDIFF, "Kinds are
  inferred", lists these programs). A kind error at a parameter that no
  declaration fixes, used at another kind in a signature or an instance
  head, now says that GHC accepts the program.
- **Every `Ord` instance has GHC's methods, call for call** (wrong
  results where an order is not total or an instance is written
  inconsistently; review id U2, queue note Q78). `data W = W Number
  deriving (Eq, Ord)`: `W nan <= W 1` was `False` and `max (W nan) (W 1)`
  was `W NaN`; GHC answers `True` and `W 1.0`. `Just nan <= Just 1` and
  `(nan, 1) <= (1, 1)` were `False` (GHC: `True`), `[nan] < [1]` was
  `False` (GHC: `True`), and an instance that defined `compare` alone
  answered `x < y` by `compare x y` where base asks `compare y x`. A
  NaN is the everyday case — `compare` calls it `GT` in both directions
  while `<`, `<=`, `>`, `>=` are all `False` — and a written instance
  whose methods disagree shows the same thing. The mechanism: mata-ll
  built `<`, `<=`, `>`, `>=`, `max` and `min` of every derived and
  builtin instance from that instance's `compare`, and its class defaults
  were `case compare x y of …` for all four operators. GHC does
  something else in each place, and all of it is now what mata-ll does:
  - *the class defaults* are base 4.22's: `x <= y` over `compare x y`,
    then `x < y = not (y <= x)`, `x > y = not (x <= y)`, `x >= y = y <=
    x`, `max`/`min` by `x <= y`;
  - *a derived instance of one to three constructors* generates `<`
    field by field (`compare` on every field but the last, the last
    field's own `<`) and writes `a <= b = not (b < a)`, `a > b = b < a`,
    `a >= b = not (a < b)`; one of four or more constructors generates
    `compare` alone and takes the defaults; `max` and `min` are the
    defaults in both;
  - *`Maybe`, `Either` and the tuples* are such derived instances in
    base, the *list* defines `compare` alone — on the specialized path
    and in the dictionaries built for a shape over a constrained or
    hidden element type alike;
  - *a newtype's `Eq` and `Ord`* are the wrapped type's instance, method
    for method (`N x /= N y` is `x /= y`, `max (N x) (N y)` is `N (max x
    y)`): GHC derives these two by coercion in every language mode, where
    mata-ll applied the one-constructor rules. This is not
    GeneralizedNewtypeDeriving, which stays absent.
  `Data.Map`'s and `Data.Set`'s `Ord` (containers' `compare` with the
  defaults) follows from the first point, which removes the deviation
  HASKDIFF recorded for `m < m` at a map holding a NaN. Comparisons at
  `Int`, `Number`, `String` and enumerations emit what they emitted
  before. (GHC-goldened cases `ord_method_calls` — a component type whose
  methods report every call, so each line is the list of component calls
  a method makes —, `ord_partial_order_nan` and
  `ord_partial_order_shapes`.)

- **Derived instances are the instances GHC derives** (wrong results,
  crashes and wrong rejections; review ids U1, U3, U16, U17, Q27, Q103,
  Q104).
  - *Derived Functor* (U3, U16). `data C a = C (a, a) Int deriving
    (Functor)`: `fmap f (C undefined 3)` had a tuple field of two undefined
    components where GHC's is an undefined tuple — the derive built the
    tuple from projections of the unevaluated field; it is GHC's `case t
    of (x, y) -> (f x, f y)` now. `data Cont a = Cont ((a -> Int) -> Int)
    deriving (Functor)` was rejected with "GHC rejects this deriving for
    the same reason"; GHC accepts it. The generator follows GHC's by field
    shape and flips direction at every function argument, so only the bare
    parameter under an odd number of them is refused. `data T f a = T (f
    a) deriving (Functor)` had no context, and wherever its `fmap` was not
    specialized (polymorphic recursion, the 17-type limit) it called an
    unbound Lua global `fmap`: the derived fmap uses the class method at
    each type constructor it maps through, the instance is `Functor f =>
    Functor (T f)`, and a field type without a Functor instance is
    reported at the declaration whether the instance is declared before
    or after it.
  - *Derived contexts* (U1's mechanism, Q27). The context of a derived
    instance was "the class at every parameter that occurs in a field";
    it is GHC's inference now — the class at every field type and every
    superclass at the head, reduced through the instances of the program,
    all derived contexts solved together. `data T a = T (Ph a) deriving
    Show` over a phantom `Ph` shows at `T (Int -> Int)`; `data P a = P
    deriving Show`: `print P` is no longer "ambiguous" (a type variable
    that no constraint asks anything of is not ambiguous anywhere: the
    check reads the constraint's residual, as GHC does). The value methods
    `minBound`/`maxBound` of a parameterized product (U1) were already
    right at 762b43a and are pinned in the dictionary-passing world.
  - *Contexts at an applied type variable.* `data T f a = T (f a)
    deriving (Show, Eq, Ord)` has GHC's context `Show (f a)`. It was
    registered with the ill-kinded `Show f`: `show` worked when
    specialized, `==` was refused at the use ("no instance 'Eq Maybe'"),
    and a dictionary-passing body crashed in Lua. An instance context now
    holds the class at a head variable applied to arguments, derived or
    written (`instance Show (f a) => Show (T f a)`, under the Paterson
    conditions), with one dictionary per constraint in the instance's
    dictionary form. Two defects of the existing function contexts of that
    form (`showT :: Show (f a) => …`) are fixed with it: a call from a
    dictionary-passing body handed the callee the enclosing body's first
    dictionary of the class, and `f a` at `f := []` reached dictionary
    construction as an application of the list constructor ("cannot build
    the 'Eq' dictionary for type '[] a'"). A derived context GHC does not
    infer (`Show (f Int)`, `Show (f (Fix f))`) is rejected at the
    declaration, as under GHC.
  - *Newtypes* (U17). A newtype derived `Show`, `Eq` and `Ord` only. It
    derives by the rules of a one-constructor `data` type: also `Bounded`,
    `Functor`, `Generic`, and `ToJSON`/`FromJSON` as the wrapped type's
    codec. Its derived `==`, `compare`, `<`… and `showsPrec` claimed to
    evaluate their operands; matching a newtype constructor evaluates
    nothing, so they are as strict as the wrapped type's methods and no
    stricter. `Enum`, `LuaDict` and other classes on a newtype are rejected
    with the true reason (GHC2021's GeneralizedNewtypeDeriving accepts
    them; see HASKDIFF).
  - *showsPrec* evaluates its precedence only where GHC's does: not for a
    nullary constructor, `Bool`, `String`, a list, a tuple, `Nothing` or a
    non-negative `Number` (`showsPrec undefined Red ""` is `"Red"`).
  - *Empty types* (Q103, Q104). `deriving (LuaDict)` on a type without
    constructors was accepted and meant nothing; it is rejected. The
    derived `Show`/`Eq`/`Ord`/`Functor` methods of such a type were
    already GHC's and are pinned.

- **A `case` that no alternative matches fails, wherever the compiler
  puts it** (silent wrong result, or a crash far from the cause). For

      g :: Int -> Int
      g x = case x of
        1 -> 10
        2 -> 20
      main :: IO ()
      main = do
        print (g 1 + 1)
        print (g 6 + 1)

  GHC prints `11` and raises `FILE:(2,7)-(4,9): Non-exhaustive patterns
  in case`. mata-ll printed `11` and stopped with "attempt to perform
  arithmetic on a nil value": `g 6` was Lua's nil. Where nothing
  inspected the value it travelled on — `try (g 6 `seq` pure ())` was
  `Right`, a case that chooses between actions ran nothing and reported
  success, `let !v = g 6 in 5` was `5` — and the compiler's own warning
  at such a case promised the error that did not come ("the unmatched
  values fail at runtime with 'Non-exhaustive patterns'").

  A case is emitted by one of two emitters. In statement position — the
  body of a function, the last statement of an action — it goes through
  the match compiler that also emits a function's equations, which puts
  a fall-off statement behind every chain it cannot see to be complete.
  In value position — a suspended value, an argument, a copy of `g`
  inlined where the scrutinee is the constant `6` — it builds its own
  `if` chain, and that chain ended at its last `elseif`. So the same
  case raised or yielded nil depending on where it was written and on
  what the inliner did with it, for every literal type the match is
  native for (`Int`, `Number`, `String`; an `Integer` case happened to
  raise because its function was not inlined), and also for a case in a
  class method, a `where` binding, a local function or a lambda.

  That a case is complete is now established once, where it can be
  known: in the type checker. A case in the typed tree is total — the
  coverage matrix proves that its alternatives match every value and
  yield a result for it (a third posture of the matrix, in which a
  literal covers only itself, nothing about a GADT's index is taken on
  trust, and an alternative whose guards may all fail contributes
  nothing), or its last alternative is `_ -> error "Non-exhaustive
  patterns in case"`, written by the checker (`lower_match_failures`).
  The failure is an ordinary call of `error`, so every later stage
  already treats it correctly: both emitters emit it as the branch it
  is, in every position and in every inlined or specialized copy; a
  suspended case stays suspended and fails only when its value is
  demanded; `try` and `catch` receive exactly GHC's text (without GHC's
  source span; the fall-off statement's message arrived with the
  position of the generated Lua in front). Demand analysis leaves the
  failing alternative out of what "every alternative forces", as it
  always left the fall-off out, so an accumulator threaded through such
  a case stays strict. A case that is proven total — a catch-all, every
  constructor, guards ending in `otherwise` — compiles to exactly the
  Lua it compiled to before. One that is not proven carries the branch
  also where it is in fact total (`n | n > 0 -> …; n | n <= 0 -> …`).

  The same text now ends a case whose guards all fail and the
  fall-through of alternatives with pattern guards or a `where` block
  (both raised the bare `Non-exhaustive patterns`, and inside a local
  function `Non-exhaustive patterns in <that function>`), and a lambda
  whose pattern does not match raises GHC's `Non-exhaustive patterns in
  lambda` (it raised "non-exhaustive lambda pattern"). What is rejected
  at compile time is unchanged — a constructor the alternatives leave
  out is still the error — and so is the warning for literals without a
  catch-all. A function without a matching equation keeps its own
  fall-off and text (HASKDIFF.md, "Error handling is string-based").
  (Fresh-eyes Q105; GHC-goldened case `case_match_failure`;
  `case_without_a_matching_alternative_raises_ghcs_error`,
  `partial_case_keeps_its_rejections_and_its_warning`,
  `failing_alternative_is_emitted_only_for_an_unproven_case`,
  `linear_scrutinee_of_a_partial_case_is_checked_as_written`.)

- **A function-typed value keeps its parameter count through every
  compiled body that is shared between types** (crash). For

      data Box a = Box a
      instance Functor Box where
        fmap f (Box a) = Box (f a)
      instance Applicative Box where
        pure = Box
        Box f <*> Box a = Box (f a)
      data SomeApp = forall f. Applicative f => SomeApp (f Int -> String) (f Int) (f Int)
      run :: SomeApp -> String
      run (SomeApp sh a b) = sh (liftA2 (\x _ -> x) a b)
      showBox :: Box Int -> String
      showBox (Box n) = show n
      main :: IO ()
      main = putStrLn (run (SomeApp showBox (Box 1) (Box 2)))

  GHC prints `1` and mata-ll stopped with "attempt to call a number
  value". A function value of type `T` is one Lua function with a
  parameter per arrow of `T`, counted on the ground type: the lambda is
  a function of two parameters. A body compiled with a type variable
  unknown counts no arrow the variable hides, and `liftA2`'s class
  default `fmap f x <*> y` uses `fmap` at `b := b' -> c`: the one copy of
  Box's `fmap` that served every polymorphic use called the lambda with
  one argument, and `<*>` then called the number it got back. The
  compiler already kept a copy of a shared body per ARROW SHAPE, but
  asked for one only where the function's own result became a function
  (`apply (\x y -> …) 1 2`: more arguments than parameters); a function
  type bound to any other variable the body can observe went to the
  shape-blind copy. That was every such use of a function past the
  specialization cap (`two :: (a -> b) -> a -> [b]` at `b := Int ->
  Int`), of a dictionary-passing function, of an instance method from
  a polymorphic body, and of every class method read from a dictionary:
  `fmap (\x y -> …) xs`, `pure f <*> a <*> b`, the defaults of `liftA2`,
  `*>` and `<*`, `m >>= \f -> …`, `foldr (\x k acc -> …) id t z`,
  `traverse` at a function result — in a class-constrained function
  past the cap, under an existential's dictionary, in a polymorphic
  recursion, in an instance with a context.

  The rule is now stated once and asked everywhere a body is shared.
  A type variable is ARROW-EXPOSED in a declared type where binding it
  to a function type changes the parameter count of some function
  value of that type (`exposes_arrow`): the result of an arrow at any
  depth, and an argument of a data type that puts its parameter there
  (`tycon_arrow_params`, the least fixpoint over the constructors'
  fields; `f a` with a type variable in head position exposes `a`). A
  use that binds an exposed variable to a function type
  (`arity_widening`) takes the copy of the body at its arrow shape —
  for a shared function, a dictionary-passing function (whichever way
  the use reaches it: the main walk, a call inside a dictionary-form
  body, a stub, a call site reverted at a trip — `widened_dict_callee`),
  an instance method that is shared past its cap (`shared_method_at`),
  and the use that itself trips the cap. A dictionary cannot be copied
  per use, since its reader does not know the instance, so it now holds
  each method once per arrow shape the program reads it at
  (`method_shapes`): a dictionary-routed use at a function-typed
  variable of the method reads the field of its shape (`method_shape`),
  a static dictionary holds the instance method specialized at that
  shape (`shape_impl`; the plain implementation where the instance's
  type hides the variable, a function of the shape's type around a
  runtime definition such as the list's `map`), and a composed one the
  instance's dictionary form compiled at it (`add_shape_dictform`,
  `generate_dictform`). The reading body is compiled at one shape of
  its own variables, so the shape of each use is known statically: a
  call into compiled code goes through no adapter and allocates nothing
  it did not allocate before (a runtime definition behind a field is
  adapted as at a direct use), and specialized code is unchanged. A new shape is part of the dictionary
  phase's fixpoint, and a composed dictionary takes its instance's
  final method list when the phase ends (`SpecKind::DictCtor::head`).

  Two things changed with it. A call of a dictionary-passing function
  at a type whose remaining variables are all dead for it — the call
  `concatMap f xs` inside a copy of the list's `>>=` compiled for an
  arrow shape — gets its dictionaries (they are built for the ground
  bindings of the constrained variables); the call-site rewrite passed
  over every call whose type still held a variable, which a copy
  compiled for a shape rather than a type always does. And the static
  dictionary of
  an instance with a context at a ground type holds methods
  specialized at the context's bindings: `Monad (Wrap Maybe)` under
  `instance Monad f => Monad (Wrap f)` held the generic `>>=`, whose
  inner `>>=` at the unknown `f` was erased ("attempt to index a
  function value" on `m >>= \x -> return (x + 1)` through an
  existential's dictionary).

  More than 17 arrow shapes of one function or method — a polymorphic
  recursion that uses itself at a function type one arrow longer at
  every level — is a compile error naming the mechanism, as it was for
  a function; GHC needs no copies and accepts it. Three kinds of
  polymorphic value are compiled once and used at types no copy can be
  made for, and still call a function at the wrong parameter count
  when such a type is a function type: a local binding left polymorphic
  (Q17), a hidden type without a class in the result of a function an
  existential package carries (`data T = forall b. T (Int -> b) (b ->
  String)`), and a higher-rank parameter used at a function type
  (HASKDIFF.md, "Function-typed type variables"). (Fresh-eyes Q60;
  GHC-goldened cases `function_values_shared_copies` and
  `function_values_through_dictionaries`, each with a `_past_cap` twin
  that prints the same lines above the specialization cap, and
  `method_arrow_shape_ladder_past_the_limit_is_rejected`.)

- **A top-level value that mentions its own name is stored like every
  other definition** (silent wrong output). For

      pr :: ([Int], [Int])
      pr = case (0 : map (+ 1) od, map (+ 1) ev) of (a, b) -> (a, b)
      ev :: [Int]
      ev = case pr of (ev, _) -> ev
      od :: [Int]
      od = case pr of (_, od) -> od
      main :: IO ()
      main = print (take 4 ev, take 4 od)

  GHC prints `([0,2,4,6],[1,3,5,7])` and mata-ll printed `([0],[])`,
  without a diagnostic. In Haskell a local binder and a top-level
  definition of one spelling are two entities, the local one visible in
  its binder's scope only (Haskell 2010 §3.12, §3.13), and a value that
  refers to itself is an ordinary recursive binding (§4.4.3). The code
  generator had a separate arm for a top-level VALUE whose body
  "references its own name" (`function_stmts`, function.rs), and that
  arm was wrong in five ways, all gone with it:
  - it wrote the value to a bare Lua GLOBAL of the definition's name
    instead of its definition slot, and kept the name registered as a
    local for the rest of the module — so definitions emitted after it
    read the global and definitions emitted BEFORE it read the slot
    nobody assigned (`ys = map (+ 1) xs` written above `xs = map (+ 1)
    (0 : xs)` was `[]`; GHC: `[2,3,4,5…]`);
  - the test for "references its own name" compared spellings without
    regard to scope, so a body that only BINDS a local of that name — in
    a case alternative, a `let`, a `where`, a lambda, a `do` bind, a
    generator, a field pattern, a lazy pattern, a pattern binding, a
    local function — took the arm too (the program above);
  - it dropped the definition's `where` block (`xs = take 5 (zipWith (+)
    ys (0 : xs)) where ys = …` read `ys` as a nil global);
  - it claimed the self-reference to be an evaluated value while the body
    was emitted, so a use under a lambda skipped its force (`p = (1, \x ->
    fst p + x)`: "attempt to perform arithmetic on a table value");
  - a value of the form `h : t` was built when the module loads, reading
    whatever `h` mentions at that moment — a definition written further
    down was still unassigned (`zs = n : map (+ 1) zs` above `n = length
    [1, 2, 3]`: "arithmetic on a nil value").

  A value that mentions itself now has no arm of its own. It is the
  one-element case of values that refer to each other: stored in its
  definition slot, read through the slot from everywhere including its
  own body, built at load only under the rule every value is (cheap and
  reading no other definition outside a lambda) and suspended otherwise,
  so the self-reference is read when the suspension runs. Nothing a
  definition's body binds stays registered after the definition
  (`ScopeSnapshot::restore`; the variant that kept the locals is gone),
  and no definition is written to a Lua global. The same holds in an
  imported module, in class and instance methods, and for `export`ed
  names, whose Lua-visible name is the declared one. A self-referential
  list of the form `h : t` is now a suspension forced at its first use
  instead of a cell built at load; its elements and sharing are the
  same. (Fresh-eyes Q83; GHC-goldened case `own_name_locals` with helper
  module `OwnNameDefs`, and `ffi_export_binding_a_local_of_its_own_name`.)

- **A type error is reported where it is** (wrong position). For

      f :: Maybe Int -> Int
      f m =
        case m of
          Nothing -> 0
          Just "a" -> 1

  GHC says `5:10` — the literal — and mata-ll said `2:3`, the head of the
  equation, as it did for an error in a guard condition, in a pattern
  guard's qualifier, in any pattern of a case alternative, a lambda, a
  `do` bind, a comprehension generator or a pattern binding, in a
  comprehension qualifier, and for everything inside a `where` binding.
  Only the BODIES of statements carried a position (the `Expr::Spanned`
  marker of `parse_stmt_expr`), patterns carried none at all, and the
  checker reported at the innermost position it had crossed. There is
  now one invariant instead: every expression of the program can say
  where it begins, and so can every pattern that can refuse a type. The
  parser marks each ATOM — a name, a literal, a parenthesised, bracketed
  or record form, a form that begins with a keyword — at the one place
  atoms are read (`parse_expr_atom_dotted`), and each constructor,
  literal, tuple, list, record and infix pattern (`Pattern::Spanned`; a
  variable or wildcard matches at every type and carries nothing). A
  compound expression begins where its leftmost atom does
  (`Expr::start`), so applications, infix applications and what fixity
  grouping builds from a chain need no marker of their own; an
  operator's own position travels on the node that names it
  (`InfixApp::op_at`), a prefix minus is marked at its `-`, the operands
  of a pattern chain keep their positions through grouping
  (`PatChain::starts`), and a local binding and its signature line know
  theirs (`LocalDef::span`, `sig_span`). The type checker records the
  position of the innermost expression or pattern whose check failed
  (`Checker::error_span`, set by `blame` only while nothing deeper has
  set it): `infer_expr` and `check_expr_typed` blame the expression they
  were given, `check_pattern` the pattern, and a rule that knows which
  part is at fault blames that part — an application its argument
  (inside its parentheses, as GHC names it), an `if` and a guard their
  condition, a `case` the alternative's body, a `do` block the statement
  that is no action of its monad, a record update the new value. A
  class constraint is reported where it arose: GHC's "No instance for
  'Num Bool' arising from a use of '+'" position, the `+`. Three
  typing rules changed so that the node found inconsistent is the one
  GHC names: a lambda against a known function type is checked binder
  by binder (`h :: Int -> Int; h = \(Just q) -> q` is reported at the
  pattern, 7:7, not at the lambda), a comprehension's generator is typed
  before the qualifiers after it (`[y | x <- xs, let y = x + 1, y &&
  True]` is reported at `y`, not at `xs`), and each cons cell of a list
  literal stands at its element. A case that does not cover its
  scrutinee is reported at the `case` (it had no position), a local
  signature's unknown type at the signature line, and an error in a
  `where` binding no longer lends its position to the error after it
  (the recorded position was never consumed there). The markers have no
  effect on the generated code: the checker erases them when it builds
  the typed tree, takes them off without a recursion level
  (`enter_marked`), and every reader of a shape looks under them with
  one accessor (`Expr::unspanned`, `Pattern::unspanned`). Where the two
  checkers find different nodes inconsistent, mata-ll reports the one
  it found, inside the construct that holds the error: GHC checks an
  argument against the parameter type and descends into it (`not
  (negate n)` is reported at `n`), mata-ll infers the argument and
  reports the argument; GHC checks a local equation against its
  signature, mata-ll infers it and reports the equation. Review F13.

- **A case alternative takes a `where` block** (wrong rejection). GHC
  accepts

      f m = case m of
        Just n | n > k -> n - k
               | otherwise -> k
          where k = 10
        Nothing -> z
          where z = 0 - 1

  and mata-ll answered "parse error on input 'Nothing'": the reader of
  alternatives knew no `where`, so the keyword ended the alternatives'
  block, the enclosing equation took the block as its own, and the next
  alternative had nothing left to belong to. Haskell 2010 §3.13 gives an
  alternative the right-hand side §4.4.3 gives a declaration, with `->`
  in place of `=` — `alt → pat -> exp [where decls] | pat gdpat [where
  decls]` — and the parser now has one reader for the two
  (`Parser::parse_rhs`, taking the separator token): a body or a guard
  chain, then one optional `where` block. The block scopes over every
  guard and guarded body of its alternative, sees the variables the
  alternative's pattern binds, shadows outer names, is evaluated lazily
  and at most once per match however many guards read it, and is out of
  scope in the alternative a failed guard chain falls through to
  (§3.17.3). It holds whatever a `where` block holds anywhere: functions
  with guards and their own `where`, pattern bindings, operators with a
  signature and a fixity, strict bindings (`where !k = e`, evaluated
  before the first guard). Alternatives are lowered by the function that
  lowers function clauses and local equations (`lower_match_rows`): a
  `where` block is a `let` inside the alternative's pattern match and
  around its guard chain, and the fall-through target is a join point
  bound outside it. Which construct a `where` belongs to is the layout
  algorithm's answer, as in GHC: on the alternative's line or on a line
  indented past the alternatives it is the alternative's; at or left of
  the alternatives' column it ends the case and belongs to the enclosing
  equation. Rejected as in GHC: a guard after the `where` block, a
  further alternative after a second `where`, and a use of the block's
  names in another alternative ("Unbound variable").
  **Behaviour change:** a `where` written after a case's LAST
  alternative and indented past the alternatives used to be read as the
  enclosing equation's, in scope of the whole equation; it is now that
  alternative's, as in GHC, and a use of its names outside the
  alternative is "Unbound variable". A `where` meant for the equation
  stands at or left of the alternatives' column. No program of the test
  corpus, the examples or the benchmarks was written the old way. An
  alternative with a guard chain under a `where` block is matched through
  the fall-through lowering pattern guards use, so constructors the case
  does not cover are found at run time ("Non-exhaustive patterns"), not
  by the compile-time coverage check (CAVEATS.md). There is no `\case`
  and no multi-way `if` in mata-ll (HASKDIFF.md). (Fresh-eyes F12l;
  GHC-goldened case `case_alt_where`.)

- **A `;` separates the items of every layout block** (wrong
  rejection). GHC accepts `(case m of Nothing -> 0; Just n -> n) + 1`,
  `[case b of True -> 1; False -> 0 | b <- bs]`, `do print 1; print 2`,
  `f x = a + b where a = 1; b = 2` and `a :: Int; a = 1`; mata-ll
  accepted the `;` between the bindings of a `let` or `where` group and
  inside an explicit `case … of { … }` only — "Expected ')', found ';'".
  Haskell 2010 §10.3 only adds braces and semicolons to the token
  stream, so a written `;` is the separator of the implicit block it
  stands in exactly like an inserted one; it is now read where the
  layout `;` is read (`Parser::at_separator`), for every block: a
  module's declarations, a class or instance body, `where`, `let`, `do`
  and `of`, with empty items (`a;; b`) and the optional `;` before
  `then` and `else` (§3.6). **Behaviour change:** the `;` belongs to the
  INNERMOST open block, in GHC and now here. `case x of { 1 -> case y
  of A -> 1; B -> 2 }` gives `B -> 2` to the inner case (it was the
  outer's second alternative), and `case x of { 1 -> do a; _ -> b }` and
  `case x of { 1 -> y where y = 1; _ -> 2 }` are GHC's parse error on
  the `->` (the first was accepted with `_ -> b` as the outer case's
  alternative); the error carries a note that says which block took the
  `;`. Parenthesise the inner construct or give it its own lines. The
  explicit braces of `do { … }`, `let { … }` and `where { … }` stay
  unsupported (HASKDIFF.md). (Fresh-eyes Q97; GHC-goldened
  case `block_semicolons`.)

- **A class or instance declaration needs no `where`** (wrong rejection).
  GHC accepts `instance Tag Bool` (every method is the class's default),
  `class Mark a` (a class without methods, used as a constraint or a
  superclass) and `instance Mark Bool where` directly before the next
  declaration; mata-ll demanded the keyword — "parse error on input
  'instance' … ('where' expected)". Haskell 2010 §4.3.1 and §4.3.2 make
  the `where` part optional (`class [scontext =>] tycls tyvar [where
  cdecls]`, `instance [scontext =>] qtycls inst [where idecls]`), and
  §10.3 makes a `where` whose next line is not indented past the
  enclosing block an empty block. The body is now "the block after
  `where`, if there is one" (`Parser::open_body_block`, over the
  `open_block` every other block uses), so the head alone, the head with
  an empty `where`, and `where` on a line of its own are one declaration,
  as the last declaration of the file too. An instance that leaves out a
  method without a default is the same instance in both spellings: the
  `-Wmissing-methods` warning at the declaration, and the existing error
  at a use of that method. Still rejected, as in GHC, with a note that
  says why: a member line indented under a head that has no `where`
  ("parse error on input 'tag'": the line continues the head). The
  explicit-brace body `where { … }` stays unsupported like every other
  braced declaration block, now with the note the braced `do` has.
  (Fresh-eyes F12m; GHC-goldened cases `class_instance_no_body`,
  `empty_types_import`.)

- **A data declaration needs no constructors, and a case needs no
  alternatives** (wrong rejection; a crash and invalid output behind it).
  GHC accepts `data Void`, `data Proxy a`, the phantom indices of `data
  Open; data Closed; newtype Door s = Door Int`, and eliminates such a
  value with `absurd v = case v of {}`; mata-ll rejected the declaration
  ("parse error … ('=' expected)") and the case — at every type, the
  GADT-syntax `data V where` included ("Non-exhaustive patterns in case
  expression … missing patterns for _"; in the layout form "case
  alternative expected"). Haskell 2010 §4.2.1 makes the constructor list optional
  (`data [context =>] simpletype [= constrs] [deriving]`), and GHC's
  default language has EmptyCase and EmptyDataDeriving.
  A type without constructors is an ordinary type with an empty
  constructor set: a signature, a type argument, a parameterised type, an
  export (`Void`, `Void()`, `Void(..)`), an instance head. The case
  without alternatives — `case v of {}`, or with layout a `case v of`
  whose next line is not indented past the enclosing block — is
  exhaustive exactly when no constructor can build a value of the
  scrutinee's type (a type declared without constructors, a GADT index no
  constructor returns), at any result type; at every other type it is the
  compile error an incomplete match is in mata-ll ("missing patterns for
  Just _, Nothing"; GHC warns and fails at run time). It evaluates its
  scrutinee, as GHC's does: `case (error "boom" :: Void) of {}` raises
  "boom". The checker lowers it to the one alternative `!_ -> error …`
  once the binding's usage check has read it (`lower_empty_cases`), so no
  later stage meets a case without branches, and under a `%1` arrow the
  case consumes its scrutinee (`absurd :: Void %1 -> a`). The
  derives of a type without constructors are GHC's: `Show` and `Functor`
  evaluate the value (`showsPrec _ z = case z of {}`), `==` is `True` and
  `compare` is `EQ` without evaluating either operand (the instances
  claim no strictness). For `data V where`, which the parser already
  read, they were methods without clauses (`(undefined :: V) ==
  undefined` raised "attempt to call a nil value"), and `deriving
  (FromJSON)` was a compiler panic (index out of bounds). `Enum` and `Bounded` are rejected
  as in GHC; `Generic`, `ToJSON` and `FromJSON` are rejected with the
  reason (the representation has no `V1`; HASKDIFF). The alternatives of
  an explicit `case … of { … }` are now read by the reader of a layout
  block's: a guarded alternative inside braces (`case () of { () | True
  -> 1 }`) was "Expected '->', found '|'", and empty alternatives (`;;`,
  a trailing `;`) are accepted as §3.13 has them. Behaviour change: a
  `case … of` whose alternatives are not indented past the enclosing
  block's items used to be reported at the `of` ("case alternative
  expected"); the case is now empty, as in GHC, and the error is the one
  GHC gives — on the stray alternative line — with a note that names the
  indentation. (Fresh-eyes F12n; GHC-goldened cases `empty_data_types`,
  `empty_types_import`, `case_braces_guards`.)

- **`\` is a symbol character: `\\`, `/\`, `\/`, `<\>` are operators**
  (wrong rejection). GHC accepts `infix 5 \\`, `xs \\ ys = …`, `a /\ b = a
  && b` and the section `(\\ [1])`; mata-ll cut every backslash out as the
  lambda's ("Expected operator after fixity precedence", "Expected
  pattern, found '\'"). Haskell 2010 §2.2 lists `\` among the symbol
  characters and §2.4 makes an operator the maximal run of them, with the
  lambda backslash the run that is exactly `\`. The lexer now reads it so
  (`is_operator_char`, one operator arm): `\x`, `\(a, b)`, `\_`, `\[x]`
  and `\"s"` start lambdas because the next character is no symbol;
  `M.\\` is the qualified operator; a string's escapes are another
  production and unchanged. The operator's Lua name has its own escape
  word (`bslash`), distinct from every other spelling. Behaviour change,
  each one GHC's reading: a backslash glued to another symbol character is
  part of an operator, so `\~(a, b) -> a`, `\!x -> x`, `\-1 -> 0`, `f $\x
  -> x` and `m >>=\x -> …` — accepted before — are parse errors (GHC:
  "parse error on input '->'"); write `\ ~(a, b)`, `f $ \x`. The error
  carries a note that names the operator the run became. `--\` no longer
  opens a comment (`--` followed by a symbol character is an operator,
  §2.3). (Fresh-eyes F12o; GHC-goldened cases `backslash_operators`,
  `backslash_operators_import`.)

- **Records by constructor: record patterns `C { f = p }` / `C {}`, fields
  declared under one signature `C { a, b :: T }`, and selectors and
  updates that find a field where the value's constructor has it** (wrong
  rejection, and wrong output). GHC accepts `data P = P { px, py :: Int
  }`, `Rect { name :: String, w, h :: !Int }`, `swapP P { px = a, py = b
  } = …`, `area Dot {} = 0`, `isJust' Just {} = True` and `Circle { name
  = n } -> …`; mata-ll rejected each with a parse error ("Expected '::',
  found ','", "Expected '=', found '{'"). And for `data S = A { v :: Int
  } | B { w :: Int, v :: Int }` it compiled `v (A 1)` to a read of slot 3
  of a two-slot table (`nil`, then "attempt to perform arithmetic on a
  nil value"), and `(R { rx = 1, ry = 2 }) { rx = 5 }` on `data Q = Q Int
  | R { rx, ry :: Int }` to a copy that dropped `ry`. One cause: a
  field's position was kept per field NAME (the last constructor
  declaring it won), where it is a fact about a (constructor, field)
  pair. Haskell 2010 defines every record construct by the positional
  form of the constructor it is used with (§3.15, §3.17.2), and that is
  now how each is compiled, over one table of each constructor's fields
  (`typechecker/records.rs`).
  *Declarations.* `fielddecl → vars :: (type | ! atype)`: every field of
  the list gets the type and the strictness flag, in the order written —
  the order of the components, of derived `Show`/`Eq`/`Ord`, of the JSON
  and Generic derives; each may carry its own `as "key"` rename. A field
  repeated inside one signature is the duplicate-field error with both
  places, and `newtype W = W { a, b :: Int }` is the one-field error.
  *Patterns.* `apat → qcon { fpat1 , … , fpatk }` is one alternative of
  the atomic pattern, so it stands in every pattern position — function
  and operator heads (several arguments, no parentheses: it binds tighter
  than application), `case`, lambda, `let`/`where` and top-level pattern
  bindings, do-binds (a pattern on a type's only constructor is
  irrefutable there, a refutable one goes through `fail`), generators,
  pattern guards, nested, under `!`/`~`/`@`, as an operand of a
  constructor-operator chain. The type checker replaces it by `C p1 …
  pk` with `_` for the fields not named, before anything reads a
  pattern, so `C {}` matches any value of `C` — record constructor or
  not, any arity (`Just {}`, `(:+) {}`, a GADT constructor, `True {}`) —
  and exhaustiveness, the match compiler and code generation needed no
  change. A field pun `C { f }` is `C { f = f }` in patterns,
  construction and update (GHC's NamedFieldPuns; part of GHC2021). A
  failed lazy record pattern names the pattern as GHC prints it
  ("Non-exhaustive patterns in Circle {radius = r}").
  *Selectors.* A field that every constructor of its type has at one
  position is still read by index. Any other is a function that matches
  on the constructor and fails with GHC's "No match in record selector
  v" on a constructor without the field (it used to return another
  component or `nil`) (Q2).
  *Update.* `e { f = v }` applies to the constructors that have every
  updated field, keeps their other components, and fails with
  "Non-exhaustive patterns in record update" on the rest; on a type with
  several constructors, and on a newtype record (which was "Unknown
  record field"), it is the constructor match the Report defines it as
  (Q86, Q14). It is typed as that match, so an update may change the
  type in the variables only updated fields mention (`(Pair 1 True) {
  pfst = "x" }`, rejected before), and a new value takes its field's
  type from the constructor: `let px = 50 in p { px = px }` typed `50`
  as an `Integer` inside an `Int` field, because the field's type was
  looked up under the field's name in the local scope. Fields of no
  common constructor, and a field updated twice, are GHC's errors.
  *Labels.* A label may be qualified, `M.P { M.px = a }`, in patterns,
  construction and update (Q69).
  *Errors*, each GHC's: "Constructor 'Circle' does not have field 'w'"
  with the constructor's fields in a note, "Not in scope: record field
  'zz'", "Duplicate field name 'px' in record pattern" with both places,
  "Illegal `..' in record pattern" (RecordWildCards is not in GHC's
  default language either; the note shows the spelling without it).
  (GHC-goldened cases `record_patterns`, `record_patterns_declarations`,
  `record_patterns_import`, `record_patterns_qualified`,
  `record_field_positions`, `record_shared_field_types`; case
  `record_shared_fields_derives`; compile_errors and runtime tests.
  Review ids F12d, F12e, Q2, Q86, Q14, Q69.)

- **Constructor operators: infix constructors `a :+: b` and backtick
  constructors ``a `C` b``, in declarations, expressions and patterns**
  (wrong rejection). GHC accepts all of it and mata-ll knew one infix
  constructor, the list's `:`: `data E = Lit Int | E :+: E` was a parse
  error at `:+:`, and so were `data Pair a b = a :& b`, ``data T = Int
  `Tag` String``, the patterns `eval (a :+: b)`, `firsts (a :& b :& _)`
  and ``a `P` b ->``, and the application ``1 `P` 2``. A constructor
  operator is a constructor whose name is symbolic or which is written
  infix, and nothing else about it differs (Haskell 2010 §4.2.1), so the
  fix removes the assumption "a constructor name is a capitalised
  identifier, and the only infix constructor is `:`" where it was made,
  instead of adding a second kind of constructor.
  *Declaration.* `constr → btype conop btype`: `E :+: E`, ``Int `Tag`
  String``, with `!` on either operand (`!Int :! !Int` — strict fields,
  evaluated by every application), next to prefix, record and
  existential alternatives; the prefix spellings `(:+:) E E`, `(:+) {
  re :: Int, im :: Int }`, GADT-style `(:+:) :: E -> E -> E`, and
  `newtype W = (:!) Int`. `data T = Int +++ Int` and ``data T = Int
  `tag` Int`` are GHC's "Not a data constructor".
  *Expression.* A constructor operator is an operator of the chain like
  any other, grouped by its fixity (`infixl 9` without a declaration),
  in sections (`(:+: x)`, `(x :+:)`, ``(`P` 1)``), as a value (`zipWith
  (:&) xs ys`), qualified (`M.:+:`, `` `M.Node` ``), and with record
  braces (`(:+) { re = 1, im = 2 }`). Module resolution writes its
  application as the constructor application `App(App(Con c, a), b)` —
  the node saturated, partial and first-class construction already go
  through, strict fields included — so no later stage has an infix form
  of construction to classify (`fixity::Op::apply`).
  *Pattern.* `pat → lpat qconop pat`: the pattern parser returns a flat
  chain (`Pattern::OpChain`) and module resolution groups it by the
  fixities of the constructors it names, with the algorithm expression
  chains are grouped by (`fixity::group`, now generic over expressions,
  patterns and types). `a :& b :& _` under `infixr 5 :&` is `a :& (b :&
  _)`, `n :> x : rest` groups by the fixities of `:>` and `:`, and two
  constructors of one precedence that do not chain are the precedence
  error of the expression. The list's `:` is the Prelude's `infixr 5`
  constructor in that chain, no longer right-nested by the parser. The
  prefix forms `(:+:) a b` and `(:) x xs` are patterns; a negative
  literal is an operand under any fixity (`n := -1`), as in GHC, which
  resolves the fixity of a pattern's constructor operators only.
  *Declaration heads.* `a :+ b = e` and `(:+) a b = e` are GHC's pattern
  bindings (they used to be rejected with "cannot be defined by an
  equation … no infix constructor but ':'"), and an infix definition's
  operand may be a chain of constructor operators, each checked against
  the fixity of the operator being defined.
  *Fixity.* `infixl 6 :+:` and ``infixl 5 `Node` `` name the module's
  constructor; one declaration covers the constructor and the type
  operator of the same spelling (`data f :*: g = f :*: g`); an imported
  constructor operator keeps its defining module's fixity. Import items
  take a member list (`T((:+:))`, `T(A, B)`, checked against what the
  module exports of `T`), and `(:+:)(..)` in an import list names the
  type with its constructors, as in an export list.
  *Derived Show.* `showsPrec` as Haskell 2010 §11.4 defines it: a
  constructor DECLARED infix shows infix, both operands one above its
  precedence whatever its associativity (`1 :& ("x" :& True)` under
  `infixr 5 :&`), in parentheses above that precedence (`Neg (Lit 1 :+:
  Lit 2)`, `Just (1 :& 2)`); a backtick-declared constructor shows in
  backticks (``3 `Tag` "t"``), a prefix-declared one used infix shows
  prefix (`P 1 2`), a symbolic constructor declared prefix or as a
  record shows `(:%) 1 2` and `(:@) {re = 1, im = 2}`, and a GADT-style
  operator constructor shows infix when it has two fields and a fixity
  declaration (GHC's rule). The constructor carries its declared fixity
  from the table the chains are grouped by (`Constructor::fixity`,
  `Rename::constructor`), so a value shown from another module is
  parenthesised by the defining module's fixity. Derived `Eq`, `Ord`,
  `Enum`, `Bounded`, `Functor`, `ToJSON`/`FromJSON` and `Generic` work
  over such types; the JSON tag and `conName` are the symbolic name
  (`":+:"`), as aeson and GHC.Generics have it. A missing alternative is
  reported as it is written: `(_ :+: _)`, `(Just _ : _)`.
  *Type level.* The same production one level up: `data a :+: b = …`,
  `data (f :*: g) p = …`, `type a :-> b = …` and `newtype a :~> b = …`
  declare a type operator between its parameters, and a chain of type
  operators goes through the one grouping — an `infix` type operator
  chained with itself, or an `infixl` next to an `infixr` of one
  precedence, is now GHC's precedence error instead of nesting rightward
  (Q12).
  *Operator-named variables.* An operator in parentheses that is no
  constructor is a variable pattern: `apply (<+>) a b = a <+> b` binds
  the parameter `<+>` (Q84).
  GHC-goldened cases `constructor_operators`,
  `constructor_operators_import`, `constructor_operators_qualified`,
  `infix_type_heads`, `operator_pattern_variables`; case
  `constructor_operators_derives`. (F12c)

- **Strictness annotations: lazy patterns `~p`, strict constructor
  fields `!T`, and bang patterns `!p`** (wrong rejection). GHC accepts
  all three in its default language and mata-ll had none of them: `g
  ~(Just x) n = …` was "Expected '=', found 'n'", `case e of ~(a, b) ->
  …` "Expected ')', found '->'", `data P = P !Int !Int` "parse error on
  input '!'", `sumTo !acc 0 = acc` "Expected '=', found integer literal
  '0'", and `let !x = e` "Expected a binding after `let`". The three
  are one concern — the program says when a value is evaluated — and
  each is now implemented as its semantics, on both hosts.
  *Lexing.* `!` and `~` are a bang and a tilde only as a PREFIX
  occurrence: not preceded by a closing token (an identifier character,
  a quote, a closing bracket) and directly followed by an opening one —
  GHC's operator-whitespace rule, character for character
  (`lexer::prefix_occurrence`, tokens `Bang` and `Tilde`). Every other
  occurrence is the operator it always was, so `xs ! 0`, `xs!1`, `(xs
  !)`, `(! 1)`, `(!)` and a definition `xs ! n = …` are unchanged, and a
  prefix inside an expression (`x !y`, `xs !0`, `(!1)`, `id ~x`) is
  GHC's "Bang pattern in expression context: !y" / "Lazy pattern in
  expression context: ~x".
  *Lazy patterns* (Haskell 2010 §3.17.2: matching `~p` always succeeds;
  `p` is matched when one of its variables is demanded). `~p` is an
  atomic pattern in the one pattern grammar, so every position takes
  it: function, method and local-function parameters, lambdas, case
  alternatives, do binds, comprehension generators, pattern guards,
  nested inside tuple, constructor, cons and as-patterns, and pattern
  bindings (where the tilde at the root is redundant). Each construct
  that binds a pattern replaces `~p` by a fresh variable and binds the
  variables of `p` to lazy selectors over it — the report's own
  translation (§3.17.3) and the one lowering a pattern binding already
  had (`Parser::take_lazy_patterns`, `pattern_selectors`) — in the
  scope the pattern's variables have: an equation's `where` group (so
  guards, `where` bindings and body all see them; a `where` binding of
  the same name shadows), a `let` around a lambda's or alternative's
  body, a `let` qualifier in front of each guard of a guarded
  alternative, a `let` statement after a `<-`. No stage after the
  parser sees a lazy pattern: the position is a variable, which is why
  the demand analysis, the entry-force rule, the clause-column forcing,
  the exhaustiveness check, the tail-loop and fusion passes are all
  right about it without knowing it. `f ~(a, _) = 5` returns `5` for
  `undefined`, also in a multi-clause function whose later column is
  refutable and under a self-recursive loop; a match that fails when
  demanded raises GHC's "Non-exhaustive patterns in Just x" (the
  message of a failed pattern binding; a pattern is now named as GHC
  names it there too, without its outer parentheses). A lazy pattern is
  still typed (`f :: Int -> Int; f ~(_, _) = 5` is a type error) and
  cannot match a `%1` argument (GHC: "non-variable lazy pattern aren't
  linear").
  *Bang patterns* (`!p`: evaluate the value to weak head normal form,
  then match `p`). A new pattern node, `Pattern::Bang` / `TPattern::Bang`,
  through the type checker, the monomorphizer, newtype erasure and the
  demand analysis into the match emitter, under the one predicate every
  forcing decision already asks (`TPattern::forces_scrutinee`): a bang
  forces at its position in the clause condition, left to right, so `f
  !x 0 = 1; f x n = 2` evaluates `x` for `f ⊥ 1` as GHC does (a guard
  that `seq`s would not), `!_` evaluates what nothing uses, and a
  banged `False`, `Nothing` or `[]` — Lua's false values — matches. A
  strict binding `let !x = e` / `where !x = e` is evaluated when its
  group's scope is entered — before the body, the statements after a
  do-`let`, or the first guard of the equation the `where` belongs to —
  by GHC's translation (``let x = e in x `seq` body``,
  `ast::Expr::let_in`); `let !p = e` for a pattern performs the match
  there, so a failed one raises at the `let`. A top-level `!x = e` is
  GHC's "Top-level strict bindings aren't allowed".
  *Strict fields* (§4.2.1: `P !t` makes ``P x = x `seq` P' x``). The
  flag is a property of the constructor (`ast::Constructor::strict`,
  `TConstructor::strict`), in positional, record (`rx :: !Int`) and
  GADT-syntax (`MkG :: !Int -> G`) declarations, and one pass over the
  checked module (`strict_fields.rs`, the last step of type checking)
  writes the report's definition wherever a strict constructor is an
  expression: saturated (``let a = e in a `seq` P a b``), partial and
  first-class (a lambda over the missing fields — `P ⊥` evaluates
  nothing, as GHC's wrapper), record construction, record update
  (decided by the record's run-time constructor when the constructors
  of a type disagree about a field), and everything a derived instance
  builds (`fmap`, a decoded JSON value, the generic representation). A
  record decoded at the FFI boundary is built from host values, which
  are evaluated. After the pass a strict field is an ordinary `seq`, so
  no later stage has to know. `sndP (P (error "…") 2)` raises, `sndL (L
  undefined 2)` with a lazy first field does not. A newtype's field
  takes no flag ("A newtype constructor must not have a strictness
  annotation"), `P ! Int` and `~Int` in a declaration and a `!` in any
  other type are GHC's errors, and `{-# UNPACK #-}` stays an ignored
  pragma with its warning. GHC-goldened cases `lazy_patterns`,
  `strict_fields` and `bang_patterns`; runtime tests that pin the
  evaluation itself — 21 bang shapes, 14 constructions of a strict
  field and 4 failing lazy matches, each raising exactly where GHC
  does; compile-error tests for every rejection above. (F12a, F12b)

- **A declaration is `(funlhs | pat) rhs` in every declaration group:
  infix definitions over full patterns, parenthesised function heads,
  pattern bindings, and operators with their own signature and fixity
  in `where` and `let`** (wrong rejection; formerly a silent scoping
  miscompile). GHC accepts all of these and mata-ll rejected them:
  `V a b |+| V c d = V (a + c) (b + d)` at the top level ("parse error
  on input 'V'"), `k |*| V a b = …` ("Expected '=', found 'a'" — the
  right operand was read as one atom), ``N l v r `has` x | x == v = …``
  with a second equation ``L `has` _ = False``, ``(x, y) `pairPlus` (u,
  v) = …``, `Just x <?> _ = x`; the parenthesised heads ``(x `op` y) z =
  …`` and `(f .+. g) a = …` ("Expected operator" — the parenthesis was
  read as a section); the pattern bindings `(lo, hi) = (1, 9)`, `Just k
  = Just 5`, `[p, q] = [2, 3]` at the top level and `let Just k = …`,
  `where Just r = …` locally (only tuple patterns in `let` and `where`
  existed); and in a `where` or `let` group `infixl 6 <+>`, `(<+>) ::
  Int -> Int -> Int` and `x <+> y = …` (parse errors on `infixl`, on the
  `(` and "Expected pattern, found '|>'"; a local group could not define
  an operator at all). Two functions each declaring their own `<+>` in
  a `where` group — `(<+>) :: …` / `a <+> b = …` — were, until the
  layout rule became a property of the token stream (below), silently
  HOISTED to the top level: the `where` block ended at the `(` and the
  lines were read as top-level declarations, so the two operators
  collapsed into one definition.
  Haskell 2010 §4.4.3 gives every declaration group one grammar, `decl →
  gendecl | (funlhs | pat) rhs` with `funlhs → var apat {apat} | pat
  varop pat | ( funlhs ) apat {apat}`, and the parser had five
  hand-written subsets of it: the top level read `ident op atom`, class
  and instance bodies additionally a parenthesised left operand, `where`
  and `let` groups a name and atomic patterns, each its own signature
  and tuple-binding code. Now one head parser (`parse_decl_head`) serves
  the top level, `where`/`let` groups (one loop, `parse_local_decls`),
  class bodies and instance bodies: a signature (`f ::`, `(<+>) ::`, `a,
  b ::` — the multi-name form is new at the top level and in class
  bodies), or a function head in any of the three forms, or a pattern.
  The operands of an infix head are read by the pattern parser itself,
  so they are whatever a pattern is — constructor applications, tuples,
  lists, literals (negative ones included, `-1 |^| k = …`), as-patterns,
  wildcards — and the operator the pattern parser leaves is the name
  being defined, as GHC's `isFunLhs` decides. An operand that is a cons
  pattern WITHOUT parentheses follows GHC's `checkPrecMatch`: `x : xs
  +++ ys = …` defines `+++` only where `:` (infixr 5) binds tighter —
  accepted under `infixl 4 +++`, and under the default `infixl 9` (or
  `infixr 5` for a left operand) GHC's "Precedence parsing error: cannot
  mix ':' [infixr 5] and '+++' [infixl 9] in the same infix
  expression"; module resolution runs the check, where the operator's
  fixity is known (it may be declared below the definition, or belong
  to the class of an instance method). A head with two operators is
  GHC's "Parse error in pattern: a +++ b", a parenthesised head without
  a further argument "Parse error in pattern: x \`op\` y", and an
  equation for an operator that starts with `:` is refused as the
  constructor it is. A pattern binding takes any pattern, with guards
  and a `where` block, in `let`, do-`let` and `where` groups and at the
  top level, and is lazy as §4.4.3.2 requires: the match happens when a
  variable of the pattern is first demanded (`let Just k = Nothing in 5`
  is `5`; a top-level `Just never = Nothing` costs nothing), and a
  failed match raises GHC's "Non-exhaustive patterns in Just k"
  (without GHC's source span). Locally it lowers as tuple bindings
  always did (a scrutinee binding and one lazy selector per variable);
  at the top level the scrutinee binding holds the match — the
  pattern's variables as a tuple — and takes the tuple of the variables'
  signatures as its own, so the right-hand side is checked against the
  variables' declared types. The variables of a top-level pattern
  binding need type signatures like every top-level binding of mata-ll
  ("Missing type signature for 'hi'", with the rule), and a class
  context on one is GHC's "Overloaded signature conflicts with
  monomorphism restriction". A `where` or `let` group's signatures and
  fixity declarations belong to the group's own bindings (§4.4.1,
  §4.4.2): a local operator shadows an outer one of the same name with
  its own type and its own fixity — `n <+> 2 * 3` is `106` under a
  group's `infixl 6 <+>` and `306` under another group's `infixl 8 <+>`
  — in chains, sections and as a value, a local function takes a fixity
  for its backtick use, a local group may redefine a Prelude operator
  (`a + b = a - b` with `infixl 7 +`), and a fixity declaration or
  signature without a binding in its group is GHC's error ("The fixity
  signature for '<+>' lacks an accompanying binding"). Module
  resolution carries the group fixities in its local scope
  (`modules::Scope`) and writes the application of a local symbolic
  operator as the plain application of the variable, so no later stage
  can mistake it for the top-level or Prelude operator of that
  spelling. Class and instance bodies take function bindings only:
  a pattern binding there is GHC's "Pattern bindings (except simple
  variables) not allowed in instance declaration", and a signature in
  an instance body is refused with the reason (GHC's default language
  accepts it; HASKDIFF). A `;` now separates the bindings of a `where`
  group as it did a `let`'s. GHC-goldened cases `declaration_heads`
  (the three head forms at the top level and in class and instance
  bodies, with guards, several equations, literal, as-, tuple, list and
  cons operands, the cons operand without parentheses under `infixl 4`
  and `infixr 5`, parenthesised heads with one and two further
  arguments, `A == A = True`), `pattern_bindings` (every pattern form
  at the top level, in `let`, do-`let` and `where`, with guards and
  `where`, mutual recursion through a top-level pattern binding, a
  polymorphic one, and the laziness proofs) and `local_operator_scope`
  (two groups with their own `<+>` and fixities next to a top-level
  `<+>`, a nested group, a local backtick fixity, sections and
  first-class use, a redefined `+` and `*`, local infix equations over
  patterns with guards, the do-`let` form); a runtime test for the
  failed match in `let`, `where` and at the top level; compile-error
  tests for every rejection above. (F12h, F12i, Q31, Q61, U22, X3)

- **Qualified operators and backtick-qualified names in every operator
  position, and a qualified name is one lexeme** (wrong rejection / wrong
  resolution). `1 O.<+> 2` after `import qualified Ops as O` died with
  "Unbound variable: (.<+>)", `(O.<+> 1)`, `(5 O.<+>)` and `(O.<+>)`
  likewise, `(P.+ 1)` through `import qualified Prelude as P` the same
  way, and ``3 `O.plus` 4`` was a parse error ("Expected identifier,
  found 'O'") where GHC computes `3`, `7` and `[2,3]`. Haskell 2010 §2.4
  makes a qualified name a single lexeme — `qvarid → [modid .] varid`,
  `qvarsym → [modid .] varsym`, `modid → {conid .} conid` — and the
  lexer did not: `.` is a symbol character, so `O.<+>` lexed as the
  constructor `O` followed by the operator `.<+>`; the qualified
  identifier case was assembled afterwards, in two places — the parser
  joined `M.Con` and `M.Map` from adjacent tokens, and import resolution
  collapsed `M.f`'s field-access parse (`App(Var <field f>, Con M)`) into
  the qualified reference when `M` was a known alias — and the backtick
  arms read an unqualified identifier only. Now the lexer produces the
  lexemes (`Token::QualIdent`, `QualUpperIdent`, `QualOperator`, spelled
  as written) under GHC's maximal munch: after a constructor name, a
  `.` glued to a conid extends the module path, to a varid closes a
  qualified variable, to a symbol run closes a qualified operator; a
  space on either side, a digit, a bracket, a keyword, a reserved
  operator or a comment after the dot leave it the operator it was
  (`Just . f`, `Just .f`, `(Just.)`, `M.where`, `M.->`, `[1..3]`), and a
  lowercase head is never a module (`r.field` is unchanged). The parser
  takes the three tokens wherever a name is referred to — expression
  atoms, infix chains, both sections, first-class `(O.<+>)`, backticks in
  chains and sections, patterns, types, record construction, module
  headers and imports (a dotted module name is one token) — and rejects
  them wherever a name is bound, in GHC's words: `O.plus a b = …`,
  `a O.<+> b = …`, `f O.x = …`, a lambda, case, `where` or `let` binder
  are "Qualified name in binding position: O.plus", `O.plus :: T` is
  "Invalid qualified name in type signature", `infixl 6 O.<+>` names an
  unqualified operator (Haskell 2010 §4.4.2). Import resolution resolves
  the spelling as written through the alias tables, so a qualified
  operator groups by the fixity its DEFINING module declared
  (`1 O.<+> 2 * 3` is `16` under `infixl 6 <+>`, `False O.<&&> True ||
  True` is `True` under `infixr 3 <&&>`), and a qualified spelling
  nothing answers is unbound under that spelling with the reason — the
  alias's modules do not export the name, or no import declares the
  alias (GHC's two notes). The parser's token-joining tail rule and the
  resolution-time collapse are gone, and with them a documented
  deviation: an import alias that is also a data constructor (`import
  qualified Foo as M` next to `data Mode = M | N`) now gives both `f M`
  and `M.f` their GHC meanings — the two were one parse, so the
  constructor had to win and the compiler warned that the qualified form
  would not resolve. Consequences GHC shares: `Just.f` is the qualified
  name `Just.f` ("Unbound variable: Just.f", no module named `Just` is
  imported), and `[Monday..]` is the qualified operator `Monday..` —
  the error says so and shows `[Monday ..]`. A dotted import alias (`as
  Qual.Ops`, legal in Haskell 2010) is refused at the import with the
  one-segment rule stated, where it used to fail at its first use.
  GHC-goldened case `qualified_lexemes` (helper module `QualOps`:
  qualified functions, backtick chains and sections, qualified operators
  in chains, both sections and first-class with the defining module's
  fixities, mixed with the unqualified imports of the same names, an
  alias that is also a local constructor, qualified constructors in
  function and case patterns, qualified types, qualified record
  construction with field access, a qualified Prelude alias with `P.+`
  sections and `P..`, and the dot spellings that stay composition,
  sections of `.`, ranges and literals); `alias_ctor_collision` now
  goldened with the qualified form in use; compile-error tests for every
  binding position, the signature, the fixity declaration, the three
  unbound shapes (unknown alias, name the alias does not export, glued
  `Just.negate`) for variables, operators, constructors and types, the
  glued range, and the dotted alias; lexer unit tests for the lexeme
  rule, its exceptions and the tokens' source spans. Found by the 2026-10
  fresh-eyes review (F10).
- **A line indented past the enclosing block's column continues the
  construct above it, whatever that construct is** (wrong rejection). A
  guard's `=` on its own line (`| n < 0` / `  = -1`), a `newtype`'s or
  `data`'s `=` on the next line, constructor fields continued onto
  following lines (`data P = P` / `  Int` / `  Int`), `deriving` on its
  own line with the class list on the next, a signature's `::` or `->`
  starting a line, a case alternative's `->` on the next line, a class or
  instance head's `=>` on the next line, and more, were rejected at the
  first token of the continued line ("Expected '=', found start of a new
  line", "Unexpected token 'Int' at top level") where GHC accepts every
  one of them. The parser had no layout algorithm: the lexer marks each
  line start with its indentation, and every parse site that could be
  continued skipped the mark by hand — nine such sites in five thousand
  lines decided layout, and every site never taught to skip rejected a
  legal continuation. Now Haskell 2010 §10.3 is one property of the
  parser's token stream: a `Layout` context names the innermost implicit
  block's column (the module's declarations, a class or instance body, a
  GADT's constructors, a type family's equations, a `where` or `let`
  group, a `do` block's statements, a `case`'s alternatives), and the
  token access (`peek`, `advance`, `at`, `expect`) reads a line start
  indented PAST that column as whitespace, so no parse site knows that a
  construct may span lines; a line start AT the column is the block's
  `;` and one LEFT of it the block's `}`, both read only by the block
  loops — and the `}` stays in the stream for the enclosing context to
  read as its own continuation, separator or closer, exactly as the
  report's `L` function re-reads `<n>`. The per-site skips, the
  checkpoint-and-skip probes, the second rule keyed to the expression's
  starting line (`expr_min_indent`) and the `current_indent` bookkeeping
  are gone. Consequences GHC shares: a token no item of a block begins
  with closes the block (the parse-error(t) rule) — so a clause guard
  aligned with the alternatives of the `case` it follows continues the
  clause, `in` aligned with its `let`'s bindings closes the group, and
  `+ 2` at a `do` block's statement column makes the whole `do` the left
  operand (GHC's type error `Num (IO ())`, not a parse error); `then` and
  `else` may stand at the statement column (§3.6's optional semicolons);
  every `{` suspends layout until its matching `}` (§10.3 pushes the
  context 0 on any brace, record or layout — the lexer cannot tell them
  apart), so a record construction, update or declaration body may put
  its `{`, `,` and `}` at or left of the enclosing block's column
  (`let r = R {` / `a = 1` / `, b = 2` / `}` with the commas under the
  `r`), while parentheses and brackets suspend nothing, so an operand
  continued at the enclosing block's column inside them is GHC's parse
  error; the module header stands outside every block; and the module's
  block opens at the first declaration's column. The sibling boundary
  did not move: `x = 1` then `+ 2` at x's column, a `where` binding's
  continuation at the binding column, a `where` or `deriving` or `=` at
  column 1 after a declaration are GHC's `parse error on input 't'` —
  now reported in that shape, with a note stating the rule and the
  column the line would have to clear. Two shapes the old per-site skips
  accepted are now rejected, as GHC rejects them: a `case` whose
  alternatives stand at the column of the `let` binding holding it
  (`let res = case x of` with `Just n -> n` under the `res`: the line is
  the next binding, so the case has no alternatives — GHC's `parse error
  on input '->'`, here `parse error on input 'Just'` with the rule in a
  note; indent the alternatives past the binding), and an operand
  continued at the enclosing block's column inside parentheses (`print
  (1 +` / `2)` with the `2` under the `print`). GHC-goldened case
  `layout_continuation_lines` (every multi-line shape above, in
  clauses, where groups, case alternatives, do blocks, data, newtype,
  GADT, class and instance declarations, list, tuple, section and record
  literals, record bodies at the block column); compile-error tests for
  the sibling boundary at the declaration, binding and statement
  columns, inside parentheses, for the smaller indent that closes a
  block, for the case at the binding column, and for an unclosed `{` at
  the end of the file (a parse error, never a block closed by
  indentation). Found by the 2026-10 fresh-eyes review (F11).
- **A continuation line that starts with `- N` continues the expression
  above it, and `let … in e` is an expression statement in a `do` block**
  (silent wrong output / wrong rejection). `let b = a` followed by a
  deeper line `- 3` was read as the application `a (-3)` and rejected with
  "Cannot unify 'Int' with 'a -> b'" where GHC computes `7`: the parser
  had a "negative literal" atom, `-N` taken as an argument whenever the
  token before the `-` was not an expression's last token, and on a
  continuation line that token is the line's layout marker, so the arm
  fired exactly in the one place it is wrong (on one line an argument
  position always follows an expression's last token, so `f -1` was
  already `f - 1`). Haskell has no negative literal — `-` is the prefix
  negation operator of the infix grammar (Haskell 2010 §3.4) — so the atom
  is gone and every `-` is read at the chain level: `x -3` is `x - 3`,
  `f -1` is `f - 1` (and `f (-1)` passes the number), `(- 3)` is negation,
  a continuation line starting with `-`, `+`, `*`, `.`, `$`, `>>=` or a
  backtick operator continues the infix expression, and `-1` stays a
  literal pattern in `case` alternatives and parenthesised arguments. In
  a `do` block, `let x = 1 :: Int in print x` as a statement was rejected
  with "The last statement in a 'do' block must be an expression, not
  'let'" (GHC prints `1`, then runs the next statement): the block parser
  committed to the let STATEMENT on the keyword and took the `in` for the
  block's end. Haskell 2010 §3.14 has both forms, and the token after the
  bindings decides: an `in` on the bindings' line or indented past the
  block's statements makes the let-expression statement (first, middle or
  last in the block, in `where`-bound and nested blocks and in non-IO
  monads alike; its names are not in scope after it), while an `in` at
  the statements' column is the parse error GHC reports (`parse error on
  input 'in'`, with a note that a do-`let` has no `in` and how to write
  either form), unless an enclosing let-expression is waiting for it —
  then it closes the block, which then ends in a `let` statement, the
  error GHC gives there too. GHC-goldened cases `prefix_minus_not_atom`
  (the negation table above) and `do_let_in_statement` (every position
  and nesting); compile-error tests for the `in` at the statement column
  and for `f -1` applied to a function (GHC's `No instance for Show (Int
  -> Int)` / `Num (Int -> Int)`). Found by the 2026-10 fresh-eyes review
  (F7, F8).
- **A constructor, function, lambda or partial application of any number
  of parameters, and a call of any number of arguments, emit Lua the
  host loads: a parameter list and an argument list are bounded like the
  locals and the nesting already were.** A Lua function may hold at most
  200 locals — its parameters among them — and a frame at most 250
  registers, and both counts followed the source shape: a record of 205
  fields compiled to a constructor `function(_p0, …, _p204)` that both
  hosts refused at load time (`too many local variables` / `function at
  line N has more than 200 local variables`; GHC prints `(204,0)` for
  `(f204 r, f0 r)`), as did a function or lambda of that many parameters
  and the closure a partial application of either built over its
  remaining positions; a function of 30 parameters and 175 `let`
  bindings failed the same way, because the emitter's local budget (180
  plain locals, then the `_v` spill table) counted the bindings but not
  the parameters, and a value-position `case` arm binding every field of
  such a record declared 206 plain locals, which a closure over them then
  captured as 206 upvalues with no room left to route. Now a function's
  parameters are its first budgeted locals (`bind_params`), so its body
  spills correspondingly earlier; a `case` closure budgets each arm's
  binders the same way (the count returns to the closure's entry state
  after every arm, and an arm that spills declares its own table); the
  IIFE-flattening pass counts the enclosing function's parameters in its
  budget; and a new Lua-level pass, the frame budget (`codegen/frame.rs`,
  before the upvalue budget), rewrites any function of more than 180
  parameters to take them as varargs and read each from a table by
  position (`function(...) local _va1 = {...}`; every mention of
  parameter k in the body becomes `_va1[k]` under Lua's scoping) and any
  call of more than 57 arguments to pass them through `__unpack({a1, …,
  aN}, 1, N)` — the items evaluate in the call's order and flush every
  fifty, the stated bounds keep nil arguments in place, and every emitted
  argument is single-valued, so the callee sees the same N values. A
  positional constructor past the budget is emitted directly as the
  vararg builder `function(...) return {tag, ...} end`. The thresholds
  are derived from the host limits and the existing budgets: 180 is the
  local budget itself, 57 is what a frame at that budget has registers
  for (`MAX_SLOTS` 240 less the 181 locals, the callee and its link); the
  packed call costs about 55 registers whatever its width. The test
  harness's tree measurement (`codegen/nesting.rs`) now checks the
  host's locals bound as well (199 active, parameters counted). A
  program within the budgets is emitted unchanged, except that a
  function at the spill limit now spills one binding per parameter
  earlier (four deliberate spill stress cases in the corpus). Found by
  the 2026-10 fresh-eyes review (O13). (GHC-goldened case `wide_record`
  — a 210-field record constructed, projected, partially applied, shown,
  compared, updated, matched by a clause and by a `case` arm binding
  every field, a 210-parameter function and lambda, and a 210-argument
  call from a function holding 180 locals; shape test
  `wide_parameter_lists_and_calls_stay_within_the_host_frame` at 300
  fields — past the register limit a direct call could meet — asserting
  every header names at most 180 parameters, every call passes at most 57
  arguments in registers, the constructor is the vararg builder, the
  module runs, and a five-field record keeps its positional constructor
  byte for byte.)

- **A long operator chain, `if … else if …` ladder or nested `case` chain
  emits Lua the host parser loads: the emitted nesting of every function
  is bounded, whatever the length of the source expression.** The Lua
  hosts refuse a chunk at load time when one expression nests past their
  parser's recursion budget (200 levels on both: PUC Lua's `C stack
  overflow`, LuaJIT's `chunk has too many syntax levels`) or when one
  function needs more register slots than a frame holds (LuaJIT's
  `function or expression too complex` at 250), and mata-ll emitted a
  body as one expression tree wherever the source was one: `[n] ++ … ++
  [n+64]` (65 operands), `(n < 1) && … && (n < 100)`, `succ . … . succ`
  (60), `succ $ … $ 0` (160 on LuaJIT), an `if … else if` ladder of 188
  arms and a `case` nested 250 deep in the fall-through branch each
  compiled to a module no host would load (GHC: `2080`, `True`, `60`,
  `160`, …). The expression-splitting pass that already cut arithmetic
  and `<>` chains could not reach these: it left a "cheap" operand in a
  lazy position inline (the right side of `&&`/`||`/`++`), never touched
  the operands of `$` and `.`, never cut a branch of an `if` or `case`
  (a binding extracted inside a branch stayed inside it, still nested in
  every outer arm), and measured raw TIR depth against a threshold that
  did not account for what each construct costs the host. The pass now
  estimates, per sub-expression, the syntax levels and register slots the
  emitter will spend (`Cost`, an upper bound per construct — a call
  argument that may be thunked, a native operator's parenthesized and
  forced operand, `++`'s and a cons cell's suspended tail, composition's
  invoked closure, `if`/`case`/`let` in value position as invoked
  closures, a flat list literal, a bind chain's statement sequence) and
  cuts any child over `LEVEL_BUDGET` (96 of the hosts' 200) or
  the slot budget (the frame's 232 less the clause's own binders, never
  below `TEMP_BUDGET` = 48) into a `let`
  binding, cheap or not: a binding is emitted eagerly only where that is
  unobservable (its body cannot bottom and runs no user code, or the
  body provably forces it first) and as a memoizing thunk otherwise, so
  the lazy operand of `&&`, `||` and `++`, the argument of a non-strict
  callee and an `if` branch keep their laziness and their short-circuit
  order exactly — a chunk of `q && r && …` runs only when the `&&`
  before it reached it. Bindings cut inside an `if` branch, a guard or a
  `case` branch float to the enclosing scope when they mention none of
  the branch's pattern variables (a thunk allocated on a path that never
  forces it is unobservable), which is what flattens a ladder into
  sibling bindings; `f $ x` is the application `f x` (its argument is a
  hoist point); a deep composition is let-bound as the closure it is
  (building one evaluates nothing); and a `>>` chain nested to the LEFT
  past the budget — `>>` is `infixl`, and each left operand ran as a
  nested runner closure — is re-associated to the right, which for the
  action monads (the only ones an InfixApp `>>` reaches codegen at) is
  the same sequence of actions. Every budget is derived from per-construct
  costs measured on Lua 5.5 and LuaJIT, tabulated in
  `codegen/nesting.rs`, which also measures the finished tree with the
  hosts' own rules in test builds and fails the compile on a violation,
  so the test corpus checks the bound on every program; a program whose
  expressions were within budget is emitted unchanged. Found by the
  2026-10 fresh-eyes review (O12; M14 is the same defect seen from the
  modules review). What remains is a chain of nested BINDERS: a do-block
  in a non-IO monad (`Maybe`, `Either`, a user monad) desugars to one
  lambda per statement, nested, and loads up to 63 statements (see
  CAVEATS). (GHC-goldened cases `deep_append_chain` — 130 operands with
  an `undefined` tail under `take` and an `error` operand past the ones
  consumed —, `deep_bool_chain` — 200 operands of `&&` and `||` with a
  raising operand after the deciding one and operands that are calls —,
  `deep_compose_chain` — 120, with `const 7 . …` applied to `undefined`
  —, `deep_dollar_chain` — 320 —, `deep_if_ladder` — 400 arms, total and
  called conditions, then-nested —, `deep_case_ladder` — 500 —,
  `deep_then_chain` — 300 —, `deep_mixed_chains`; shape test
  `chain_shapes_stay_under_the_host_nesting_budgets` at 1000 operands of
  twelve shapes.)
- **A derived `Ord` (and `Eq`) is linear in the constructor count, so a
  type with many constructors loads on LuaJIT; an enumeration's derived
  methods are each one constructor-index comparison.** `compare` of a
  `deriving (Ord)` type was emitted as one clause per constructor PAIR —
  `compare K0 K1 = LT`, `compare K0 K2 = LT`, … — and for an enumeration
  the four relational operators were four more such tables, so a
  66-constructor `data E = K0 | … | K65 deriving (Eq, Ord, Show)` compiled
  to a 9797-line module whose `compare` LuaJIT refused with `control
  structure too long` (64 constructors loaded, 66 did not; 300 made
  905 058 lines), and every comparison of two values walked the pair
  chain — quadratic in the constructor count — before it answered (GHC:
  `(False,GT,K60)` and a constant-time answer). H2010 §11.1 decides a
  pair of different constructors by declaration position alone, so the
  derived `compare` is now one clause per constructor for the
  same-constructor pairs (fields left to right, as before) plus ONE
  fall-through clause comparing the two constructor indices; an
  enumeration, whose same-constructor pairs are all `EQ`, gets a single
  index comparison for `compare`, each relational operator, `max`, `min`
  and `==`. The index is read in constant time from the value's runtime
  representation by a new backend primitive (`SpecKind::ConTag`): the
  value itself for an integer-tagged enumeration, slot 1 of a tagged sum
  value, and — for a `LuaDict` string enumeration, whose values are their
  tags — a per-type string-to-index table emitted only when a derived
  method of that type survives to codegen. Results are GHC's for every
  pair: the 66-constructor probe prints `(False,GT,K60)` on Lua 5.5 and
  LuaJIT, and 300 constructors with `Eq`, `Ord`, `Show`, `Enum` and
  `Bounded` compile to 4 462 lines and run on both hosts. The remaining
  derived methods are linear by construction (`show`, `fromEnum`,
  `toEnum`, `succ`, `pred`: one clause per constructor; the structural
  `==` of a type with fields: one clause per constructor and a
  fall-through) and meet LuaJIT's per-function limit only in the
  thousands of constructors (see CAVEATS). Found by the 2026-10
  fresh-eyes review (O10; M15 is the same defect seen from the modules
  review). (GHC-goldened cases `derive_ord_large_enum` — 100 constructors
  — and `derive_ord_large_sum` — 40 constructors of ten field shapes —
  self-asserting case `luadict_enum_ord`, shape test
  `derived_ord_eq_are_linear_in_the_constructor_count`.)
- **A prefix minus over a negative literal that arrives through inlining
  no longer prints `--`, so the emitted module loads.** `f x y = y - (-x)`
  called as `f (-5) n` compiled to `n - (--5)`: the call-site inliner
  substituted the already-folded literal `-5` for `x`, the constant
  folder had run before codegen and never saw the `negate (-5)` this
  made, and the Lua printer wrote its unary minus directly before the
  operand's own minus sign — `--` opens a Lua comment, the rest of the
  line was lost, and the file failed to load with `unexpected symbol
  near 'return'` on every host (GHC: `-2`). The same at `Number` (`m -
  (--2.5)`), at any arity and through nested negation. Two changes, one
  the invariant and one the optimization. The printer owns Lua's lexical
  rules: a `Neg` whose operand renders with a leading `-` — a negative
  literal token, a nested negation, preformatted text — is printed with
  a separating space (`- -5`) wherever a negation is rendered, the same
  way a statement that begins with `(` is pinned with `;`; no grouping is
  added. And the fold of prefix minus over a literal is one function
  (`fold::negate_literal`) the folder and the inliner share: the inliner
  applies it at a negation whose operand became a literal through the
  substitution, so `f (-5) n` is emitted as `n - 5`, with the folder's
  rules unchanged — `Int` wraps, `Number` negates in double, an
  overloaded literal at `minBound` stays a negation (an `Integer`
  promotes). Audited alongside: every binary operator prints with spaces
  (`x - -5` is legal Lua), strings are always quoted (no long bracket
  can be written, `[[` cannot arise), labels are their own line. Found
  by the 2026-10 fresh-eyes review (O8). (GHC-goldened case
  `negate_inlined_negative_literal`.)
- **`Data.Map`'s `Map` and `Data.Set`'s `Set` have `Eq` and `Ord`, as
  containers defines them; a "No instance" error no longer says that
  tuples, lists and `Maybe` have no `Ord`.** `compare a b` on two `M.Map
  Int String` was rejected with `No instance for 'Ord (HashMap Int
  String)'` and the note "mata-ll has no Ord instance for tuples, lists,
  or Maybe; compare their components individually" — and `a == b` with
  `No instance for 'Eq (HashMap Int String)'`, so a map could not be
  compared, sorted, searched for with `elem`, or be a field of a type
  that derives `Eq`. The note was false twice over: `Ord` IS structural
  over tuples, lists and `Maybe` (GHC's lexicographic order), and the
  type it was printed for was a map. containers has both instances —
  `(Eq k, Eq a) => Eq (Map k a)`: the same size and the same ascending
  entry list; `(Ord k, Ord v) => Ord (Map k v)`: `compare` of the
  ascending entry lists, the other six methods the class defaults over it
  — and so does mata-ll now, as two ordinary `instance` declarations in
  the Prelude over the primitive map type (`Map` and `Set` are aliases of
  it): `a == b = hmSize a == hmSize b && hmToList a == hmToList b` and
  `compare a b = compare (hmToList a) (hmToList b)`. `hmToList` is
  `toAscList` — every map carries its key order, the key type's own
  `compare` — so two maps with the same entries are equal whatever order
  they were built in or whichever version of one persistent store they
  are, a proper prefix is smaller, and the empty map is the smallest; the
  size test comes first, as in containers, so maps of different sizes are
  unequal without an entry being compared. A `Set` is a map to `True`,
  and its entry list compares as its element list does. Being ordinary
  instances with a context, they work wherever instances do: specialized
  at a concrete map type, through a dictionary (a class-polymorphic
  function past the specialization limit, an existential — where the
  instance is composed from the hidden key and value dictionaries), under
  lists, tuples, `Maybe`, `Either` and other maps, and in `deriving (Eq,
  Ord)` of a type with map fields; `sort`, `maximum`, `elem`, `lookup`
  over maps follow. What stays rejected is what GHC rejects — a key or
  value type without the class (`Ord (HashMap Int E)` "needs 'Ord E', and
  there is no instance 'Ord E'"), a polymorphic key or value the
  signature does not constrain — plus one documented deviation: a map or
  set is still not a KEY type (`Set (Set Int)`), keys being the
  `Hashable` types. The stale note is gone for every type it fired on (a
  list, a tuple, a `Maybe`, an `Either`, a map, a user type); in its
  place a failed instance says which demand failed, for the structural
  rule as it already did for an instance context and for every structural
  class alike: `No instance for 'Ord [(Int, E)]'` — "'Ord [(Int, E)]'
  needs 'Ord (Int, E)'; 'Ord (Int, E)' needs 'Ord E', and there is no
  instance 'Ord E'" (`context_failure_note` walks the structural demands
  of `entail_step` too). The monomorphizer's "No instance for '<' on type
  …" carried the same stale claim for tuples ("tuples have no Ord
  instance in mata-ll"); that hint is removed. (H8, Q32. GHC-goldened
  case `map_set_eq_ord`; rejections pinned in
  `map_eq_and_ord_need_the_element_instances`,
  `no_instance_note_names_the_component_that_lacks_it` and
  `map_and_set_are_not_key_types`.)

- **Every `STArray` access is bounds-checked, as GHC's is: an index
  outside `0 .. n-1` raises `Ix{Int}.index: Index (i) out of range
  ((0,n-1))`.** `runST (do arr <- newSTArray 3 7; writeSTArray arr 5 1; x
  <- readSTArray arr 4; n <- stArrayLength arr; pure (x == 0, n))`
  printed `(False,3)`: the write at index 5 of a 3-element array stored
  into the underlying Lua table and left a hole, and the read at index 4
  returned Lua's `nil` typed as an `Int` — unequal to every `Int`, and an
  "attempt to perform arithmetic on a nil value" wherever it was first
  added to. Neither raised. A hole also made the array's length a border
  Lua picks at will, so `stArrayLength` and `stArrayToList` of an array
  written past its end could answer for a different array than the one
  allocated. GHC's `STArray` checks every `readArray`/`writeArray`
  against the array's bounds and raises an `ErrorCall` naming the index
  and the bounds; mata-ll's array of size `n` is that array with the
  bounds `(0, n - 1)` and now raises the same text through the raise
  `error` uses, so `catch` and `try` receive it: reads, writes and
  `modifySTArray` (which leaves its function unapplied), negative
  indices, an empty array (`((0,-1))`), an array from
  `newSTArrayFromList`, and a negative size (an empty array that keeps
  the bounds it was given, `newSTArray (-3) x` reporting `((0,-4))`). The
  check is the array table's own: every array carries one metatable whose
  `__index` and `__newindex` raise, and Lua consults those only for a key
  the table does not hold — the constructors fill the slots before
  attaching it, an element is never `nil` and a store to an absent key
  raises instead of storing, so "absent key" is exactly "index out of
  range". An access in range therefore runs the instructions it ran
  before (the code the compiler emits is unchanged; the change is the
  runtime's), and no access form can go around the check: the read the
  codegen spells inline at a bind site (`local x = arr[i + 1]`), the
  fused helper calls and the first-class action closures all index the
  same table. Every array also records its size under the key `n`: the
  error takes the bounds from it, and the runtime helpers tell an array
  from the suspension of one by it (`arr.n == nil` is the thunk) instead
  of calling `__force` on a table that now has a metatable, which PUC
  Lua's `getmetatable` answers slowly. Measured on the tracker canary the
  change is within run-to-run noise on LuaJIT and on Lua 5.5, where a
  per-site test of the loaded value cost 3 to 14 percent on LuaJIT. In
  loops that do nothing but array accesses the cost shows: on LuaJIT a
  store-only or modify-only loop runs about 15 percent slower (half a
  nanosecond per iteration) and a read-read-write loop 7 percent; on Lua
  5.5 the same loops run 6 to 20 percent faster (the cheaper handle
  test) and a read-only loop 5 percent slower. The GHC oracle's twin of
  `STArray` was an `STRef` over a `Map`, whose out-of-range write grew
  the map — the same defect, invisible to the oracle; it is now GHC's
  own `Data.Array.ST` array, so the goldens pin GHC's bounds behaviour
  and message text. Review item L16. (GHC-goldened case
  `st_array_bounds`.)

- **An empty list is the empty array `{}` at every position of the FFI
  boundary, a map value included; `nil` on the host side is `Nothing`,
  `()` and `AnyNull` and nothing else.** `export mkMap :: Int -> HashMap
  String [Int]` with `mkMap n = hmFromList [("full", [n, n]), ("empty",
  [])]` handed the host `{full = {1, 1}}`: `type(m.empty)` was `nil`, and
  `M.sizeOf(m)` of an exported `sizeOf :: HashMap String [Int] -> Int`
  answered 1, where the map has 2 entries and the same empty list in a
  record field, a tuple slot, a list or under `Just` crossed as `{}`. The
  same loss met a map passed as an import's argument, returned by a
  mata-ll callback or handed to a host callback, and an echoing host
  returned a smaller map than it was given. Inside mata-ll Lua's `nil`
  represents three values — the empty list, `Nothing` and `()` — which
  only the type tells apart, and a HashMap stores such a value under a
  scalar key behind a sentinel (`t[k] = nil` being Lua's delete). The
  argument marshaller's map arm unboxed the sentinel and then tested `x
  ~= nil` before asking the value type's descriptor, so the list
  descriptor, which answers `{}` for the empty list, was never asked,
  and `t[k] = nil` dropped the key. Every arm now hands its nested value
  to the descriptor of that position's type whether or not the value is
  `nil`-represented; the type decides, and the decision is written down
  once: `ffi_nil_form` in the compiler (`Maybe`, `Any`, `()` have `nil`
  as a host form; a list, a map, a tuple, a record and a scalar never
  do) and a table in the SPEC ("`nil` at the FFI boundary: one
  convention") naming, per type, the host form outward and what a host
  `nil` is inward, and, per position, whether a value whose host form is
  `nil` keeps its place. The decoder follows the same predicate: a list
  whose element type has a `nil` host form is an array that may have
  holes and takes its length from its largest index, which it did for a
  `Maybe` element only — `[AnyInt 1, AnyNull, AnyInt 3]` went out as
  `{1, nil, 3}` and came back `[AnyInt 1]`; it comes back whole. What a
  Lua table cannot carry stays lost and is listed there: a trailing
  `Nothing`/`()`/`AnyNull` of a list, a map entry whose value is one,
  and `Just Nothing` (which reads back `Nothing`). Found by the 2026-10
  fresh-eyes review (HF2, the review's F2). (Case `ffi_nil_convention`,
  self-asserting on both hosts over a host chunk built with the standard
  `load`: one line per cell of direction/position × arm × shape — the
  host form of `[]`, `[[]]`, `Just []`, `("x", [])`, a record with empty
  fields, a map with a `[]` value, a map of maps with an empty one, the
  empty map and every arm at once, as an argument, an optional argument
  and a callback's result; the same host values received as a result
  under `LuaPure`/`LuaIO`/`LuaCatch`/`LuaTry`, a constant, an iterator
  step and a callback's argument; the echo through the host; the refused
  `nil`s; and the lost cells. Host-driven test
  `ffi_export_empty_list_is_an_array_in_every_position`: the same shapes
  as an export's function result, value, action result and argument, and
  through a host callback's arguments and result. No GHC twin: FFI
  declarations.)

- **A host result is received the same way under every FFI call form.**
  `sfind :: String -> String -> LuaPure ":find" (Maybe Int)` printed
  `Nothing` for a miss and died on a hit with `attempt to index a number
  value`: the method spelling of a pure call returned the host's raw
  value, so the 3 that `("hello"):find("l")` returns never became `Just
  3`, a list arrived as a raw table (`show: expected a list but got a raw
  table value`) and a record, map or nested tuple likewise — while
  `LuaPure "string.find"` and `LuaIO ":find"` of the same function
  decoded. A method-spelled tuple result (`LuaPure ":find" (Int, Int)`,
  `LuaIO ":byte" (Int, Int)`) emitted `:find(…)` with no receiver, Lua
  that does not load (`unexpected symbol near ':'`), taking the whole
  module with it. And `modfC :: Number -> LuaCatch "math.modf" (Either
  String (Number, Number))` raised `FFI result: declared (Number, Number)
  but the host returned the number 3; a tuple must arrive from the host
  as a Lua array`, as did the same payload under `LuaIOCatch` and
  `LuaTry`, where `LuaPure "math.modf" (Number, Number)` is `(3.0,0.75)`:
  the `pcall` and `(value, err)` wrappers kept one return value and
  handed it to the tuple decoder. Each call form had its own copy of the
  question "what does the host's answer become", and three of the copies
  had missed a case. There is now one: the typechecker records with every
  import the declared result count of one call (a top-level tuple is
  Lua's multiple return values, counted by arity; anything else is one
  value — taken from the declaration, since a type variable instantiated
  at a tuple is one opaque value), and codegen's `ffi_result` turns that
  count and the payload type's decode descriptor into the result, either
  inline where the compiled code holds the host value (`LuaPure`, `LuaIO`,
  both spellings, constant reads) or as the leading arguments of the
  runtime helper that makes the call (`LuaTry`, `LuaCatch`, `LuaIOCatch`,
  an iterator step, a host callback), all of which end in the runtime's
  one result function `__mll_ffi_ret`. The separate tuple-returning call
  kinds are gone; every host-call kind carries the count. The inline
  scalar paths are unchanged: a bare scalar result is the truncated call
  with nothing around it and a bare `Number` one multiply, in either
  spelling. Three conventions change with the rule, all toward what
  `LuaPure`/`LuaIO` already did (see Changed). A `nil` where `Number` is
  declared raises under every form but `LuaTry` (whose convention makes
  it the failure) — Lua's arithmetic error where the value is normalized
  inline, the decoder's `declared Number but the host returned nil` where
  the runtime makes the call — and is never a `Left`: `Left` is the host
  function's own failure, a successful result of the wrong shape is an
  integration error. The SPEC gains the rule as a table ("FFI results:
  one rule for every call form"). Found by the 2026-10 fresh-eyes review
  (HF1, the review's F1; HF3) and the Number-boundary work (Q37). (Case
  `ffi_result_forms`, self-asserting on both hosts over the standard
  library only: one line per cell of call form × result shape — scalar,
  Number, Maybe present/absent, list, top-level tuple, nested tuple,
  record, HashMap, unit — for `LuaPure`, `LuaIO`, `LuaTry`, `LuaCatch`,
  `LuaIOCatch` in both spellings, constant reads and iterator steps, with
  the failure payloads and the nil-Number and missing-tuple-value edges;
  host-defined tests `host_callback_results_cross_like_any_host_call`,
  `lua_iterator_steps_cross_like_any_host_call` and
  `guarded_tuple_results_are_the_calls_return_values`; the codegen-shape
  pin `ffi_method_form_takes_the_shared_result_path`. No GHC twin: FFI
  declarations.)

- **A map read whose key reads another version of the same map answers
  for the version it was asked about.** `M.lookup (2, M.size m2) m1` with
  `m1 = M.fromList [((1, 1), "a")]` and `m2 = M.insert (2, 2) "b" m1` was
  `Just "b"` and `M.member (2, M.size m2) m1` was `True` (GHC `Nothing`
  and `False`: `(2, 2)` is not in m1); the mirror shape `n2 = M.delete (2,
  2) n1; M.lookup (2, M.size n1) n2` was `Just "b"` (GHC `Nothing`), and
  `findWithDefault`, `insertWith`, `adjust` and `Data.Set.member` with
  such a key followed, since they go through the same lookup. Maps are
  diff+reroot handles over one shared store per version family, and
  reading an old version reroots that store onto it; the structural-key
  readers fetched the store first and encoded the key second, and
  encoding a structural key forces its components — a component that
  reads the sibling version rerooted the store the reader was already
  holding, so the index hit the other version's content. The readers now
  encode the key before they fetch the store, the order the writes always
  had, and the HashMap runtime states the rule every operation on a
  version obeys: everything that can run user code — forcing the handle,
  forcing the key and value, encoding the key — happens before the store
  is fetched, and nothing that can force a thunk stands between the fetch
  and the index. The scalar, Number-flavored and fused case-of-lookup
  readers already forced the key first and are unchanged. Found by the
  2026-10 fresh-eyes review (H1). (GHC-goldened case
  `hashmap_read_key_reroot`: tuple, list, Maybe and nested keys, scalar
  Int/String/Bool and Number keys, a `Hashable`-constrained body, an
  existential key in the dictionary-routed world, `Data.Set`, and the
  lookup-based Data.Map readers, each read in both directions; the
  `hashmap_enum_reroot` case gains the same shapes over the `hm*`
  builtins including the fused `case hmLookup k m of`; the backend
  fuzzer's map vocabulary gains the versioned-key probe — a read on one
  version of a family with a key computed from `hmSize` of another.)

- **`*>` and `<*` exist, as Applicative class methods with base's
  definitions and fixity, and `Data.Map.intersection`/`difference` take
  two value types, as containers' do.** `Just 1 *> Just 2` was "Unbound
  variable: (*>)" and `Just 1 <* Just 2` "Unbound variable: (<*)" (GHC
  `Just 2` and `Just 1`): the builtin Applicative class registered `pure`,
  `<*>` and `liftA2` only. Both are now methods of the class (`(*>) :: f
  a -> f b -> f b`, `(<*) :: f a -> f b -> f a`) with base's defaults —
  `a1 *> a2 = (id <$ a1) <*> a2`, `(<*) = liftA2 const` — so a user
  instance giving GHC's minimal definition gets them, one giving its own
  `*>` keeps it, and the dictionary of every Applicative instance carries
  them for a dictionary-passing body or an existential. The builtin
  instances are base's: `*>` is `thenIO` at IO, ST and LuaIO, and at
  Maybe and lists the same function as the Monad instance's `>>` (base
  defines `>>` as `*>` there); Either takes the default; `<*` is `liftA2
  const` everywhere. Both are `infixl 4` beside `<$>`, `<$` and `<*>`, so
  `Just 1 *> Just 2 <* Just 3` groups left and `m >> a *> b` is `m >> (a
  *> b)`, as under GHC. The MINIMAL formula is unchanged (`pure`, and
  `<*>` or `liftA2`). Separately, `M.intersection (M.fromList [(1, "a")])
  (M.fromList [(1, 0 :: Int)])` was "Cannot unify 'String' with 'Int'"
  and `M.difference` of a `Map Int String` and a `Map Int Bool` "Cannot
  unify 'String' with 'Bool'" (GHC `[(1,"a")]` and `[]`): both were typed
  `Map k v -> Map k v -> Map k v`, where containers has `Map k a -> Map k
  b -> Map k a` — the second map contributes only its keys, which the
  bodies already honoured. Found by the 2026-10 fresh-eyes review (M22;
  the queue's "`*>` / `<*` unbound"). (GHC-goldened case
  `applicative_sequencing_map_value_types`: both operators at `[]`,
  `Maybe`, `Either`, `IO` with its effects in order and `ST`, their
  fixity against `<$>`/`<*>`/`>>`, first-class uses, a user instance
  giving only `pure`/`<*>`, one giving only `pure`/`liftA2`, one giving
  its own `*>`, the dictionary route through an existential, and
  `intersection`/`difference` over three value types beside `Data.Set`'s
  one-type controls.)

- **`scanl`, `scanl1`, `intersperse`, `span`, `break` and `foldl'` are
  GHC's definitions clause for clause, so they demand exactly what GHC
  demands.** `scanl` matched the list before emitting the seed, so `take 1
  (scanl (+) 0 undefined)` raised (GHC `[0]`), `take 2 (scanl (+) 0 (1 :
  undefined))` raised (GHC `[0, 1]`), `take 1 (scanl1 (+) (1 :
  undefined))` raised (GHC `[1]`) and the knot `let ps = scanl (+) 1 ps in
  take 4 ps` overflowed the stack (GHC `[1, 2, 4, 8]`); it is now GHC's
  `scanl f q ls = q : case ls of ...` — the seed first, the list matched
  inside the suspended tail. `intersperse` had an `[x]` clause that
  matched the tail before producing `x`, so `take 1 (intersperse 0 (1 :
  undefined))` raised (GHC `[1]`); it is now GHC's `intersperse`/
  `prependToAll` pair. `span` was a pair of `takeWhile` and `dropWhile`:
  defined on an undefined list (`case span even undefined of (_, _) -> 1`
  printed `1`; GHC raises, because the list is matched and `p x` decided
  before the pair exists) and two traversals of the prefix, each running
  `p`. It now matches the list and decides `p x` first, as GHC's does, and
  walks one pass: the decisions are `map p xs`, shared by the prefix
  (one cell per satisfying element) and the remainder (a tail-recursive
  skip that returns the list's own suffix, as GHC's `otherwise = ([],
  xs)` does), so `p` runs once per element and both components, like the
  pair, demand the list's cells and `p` exactly where GHC's do; the
  literal `let (ys, zs) = span p xs'` shape would have nested one Lua
  frame per prefix element on the remainder (`snd (span (< 300000) [1 ..
  600000])` completes on both hosts). `break` is `span` of the negated
  predicate, unchanged. `foldl'` forced the RESULT of each application
  and never the incoming accumulator, so `foldl' (\_ x -> x) undefined
  [1]` printed `1` where GHC raises (GHC.List's `foldl'` is `z `seq` fn
  (k z v)`: the seed is forced whenever the list is non-empty, returned
  untouched on `[]`, and each application is forced by the step that
  receives it). The list instance, the Maybe and Either instances, the
  class default (Data.Foldable's `f' x k = \z -> z `seq` k (f z x)`, the
  same rule — confirmed against GHC 9.14.1: `foldl' (\_ x -> x) undefined
  (Just 1)` raises there too) and the type-erased runtime twin now all
  force the incoming accumulator; `sum`/`length`/`product`/`maximum`/
  `minimum` and the fused list pipelines compute the same values with no
  extra work (the forced parameter is already in WHNF at the recursive
  step, so the emitted loop lost a local rather than gaining a force).
  Found by the 2026-10 fresh-eyes review (L12, M12). (GHC-goldened case
  `list_definitions_laziness`, with the already-GHC-equal `unzip`/
  `unzip3`/`scanr`/`scanr1`/`partition` kept as controls; the backend
  fuzzer now carries `scanl`/`scanl1`/`intersperse`/`span`/`break` over
  finite lists.)
- **`maximum` and `minimum` are GHC's `foldl1' max` and `foldl1' min`: the
  Ord instance's own `max`/`min`, called as `max acc x`.** The Prelude
  folded with hand-written tests, `if y > m then y else m` and `if y < m
  then y else m`, which disagree with the class methods exactly where an
  Ord instance makes `max`/`min` differ from `>`/`<`: a tie kept the FIRST
  element where GHC's `max x y = if x <= y then y else x` keeps the last
  (`maximum [P 1 "a", P 1 "b", P 0 "c"]` printed `P 1 "a"` for an instance
  comparing the Int alone; GHC prints `P 1 "b"`), an instance's own
  `max`/`min` were never called (`maximum [M 1, M 2]` printed `M 2` under
  `max _ _ = M 99`; GHC prints `M 99`), at Number a NaN was skipped
  instead of deciding by position (`minimum [1.0, nan, 2.0]` printed `1.0`
  where GHC prints `2.0`, `minimum [nan, 1.0]` printed `NaN` where GHC
  prints `1.0`), and the sign of a zero went the other way (`maximum
  [0.0, -0.0]` printed `0.0`; GHC `-0.0`). The two folds are now `foldl'
  max x xs` and `foldl' min x xs` over the structure's elements — the
  class method, with the strict left fold's argument order, so the
  default `max`/`min` (through `compare` or `<=`, whichever the instance
  gives), a user's own definitions, lawless or not, and the Number
  `<=` on NaN and signed zeros all come out as under GHC. At Int, Number
  and String the specialization passes the runtime's `ord_max__T` /
  `ord_min__T` to the fold loop in place of a lambda, so the common paths
  are no slower (one force per operand, no closure). The empty-structure
  error text is unchanged: `maximum: empty structure` for every Foldable
  (GHC's list instance says `Prelude.maximum: empty list`; see HASKDIFF).
  Found by the 2026-10 fresh-eyes review (M6, N4). (GHC-goldened case
  `maximum_minimum_class_fold`; the backend fuzzer's `max`/`min`/
  `maximum`/`minimum` references now spell GHC's definitions through `<=`
  and a probe applies them to `Number` lists carrying `0 / 0`, `0.0` and
  `-0.0`.)

- **`sortBy` calls the comparator with the caller's argument order, and
  `sort`/`sortBy` are GHC's algorithm, so a comparator that is no total
  order orders as under GHC.** The Prelude's merge asked `cmp y x` and
  tested for LT, so every comparator ran with its arguments swapped:
  `sortBy (\_ _ -> GT) [1, 2, 3]` printed `[1,2,3]` where GHC prints
  `[3,2,1]`, `sortBy (\_ _ -> LT)` reversed its input, and a comparator
  answering LT on `<=` ordered equal keys backwards; with `import
  Data.List` in scope a second `sortBy` with the right argument order won
  through the flat namespace, so one program printed differently with and
  without the import. Both were bottom-up merge sorts of singleton runs,
  not base's, and a mergesort's permutation is independent of the
  algorithm only for a total order: `sort [3.0, 0.0, 0.0, 0.0, 1.0, nan,
  0.0]` printed `[0.0,0.0,0.0,0.0,1.0,3.0,NaN]` where GHC prints
  `[0.0,0.0,0.0,1.0,3.0,NaN,0.0]`. `sort` and `sortBy` are now GHC
  9.14.1's `Data.OldList` implementation (base 4.22: the natural
  mergesort of GHC issue #24280 — monotone-run detection, the fused
  three- and four-way merges, `sort = actualSort (>)`, `sortBy cmp =
  actualSort (\x y -> cmp x y == GT)`), ported clause for clause into the
  Prelude, which Data.List re-exports. `sort` goes through `(>)` as
  base's does, not through `compare`: at `Number` the two differ on a NaN
  (`>` is never true of one, `compare` says GT), so `sort` and `sortBy
  compare` of a NaN-bearing list print GHC's two different answers. Base's
  difference-list run collector is a consed accumulator reversed at the
  end (the same list from the same comparisons; the nested application
  would be one Lua call per element of an already sorted input) and its
  bang patterns are `seq`. Sorting got faster (`length (sort [300000,
  299999 .. 1])` 4.0s -> 0.4s on Lua 5.5, scrambled input 10.1s -> 4.4s)
  and no size that sorted before overflows now (10^5 and 3*10^5
  elements — sorted, reversed, scrambled, alternating — on both hosts).
  Found by the 2026-10 fresh-eyes review (M7, N8). (GHC-goldened cases
  `sort_ghc_algorithm` and `sort_ghc_algorithm_data_list`; the backend
  fuzzer sorts generated lists under lawful, flipped, never-EQ and
  constant comparators, and NaN-bearing `Number` lists, against a port of
  base's algorithm.)

- **The list-pipeline fusion fires for the `foldl'` consumer again: a
  `foldl' f z (map g (filter p [a .. b]))` — the `list_pipeline` benchmark
  among them — is one loop, not the lazy walk.** Every `foldl'` pipeline
  compiled to the unfused cons-cell walk while `sum` and `length` over the
  same chains fused: the benchmark ran at 212x of its handwritten twin on
  Lua 5.5 and 76x on LuaJIT where `bench/STATUS.md` records 8.6x and 1.4x,
  and every fusion test checked values only, so the regression was
  silent. `foldl'` is a `Foldable` method, and at list type mono
  dispatches it to the list instance's implementation and specializes
  that; the consumer recognizer in `fuse.rs` resolved the specialization
  to its origin and then matched that origin against a hand-copied
  spelling of the instance method's generated name, `foldl'_[a]`, which
  the checker never produced: it minted `foldl'_[]` when the match was
  written (2026-09-03, the commit that made `foldl'` a class method) and
  `foldl'·[]` since generated names took the middle-dot separator
  (2026-10-03). The fix removes the spelling: `ast::minted_parts` is the
  one reading of a generated name (its inverse of `minted`), and codegen's
  `fn_origin` resolves a call-head Var to its SOURCE name through the
  specialization origin and that reading, so a method's implementation at
  any instance reads as the method; every consumer, stage and source
  recognizer in `fuse.rs` asks it. Which instance a `foldl'` use was
  dispatched to is decided by the structure argument's type (a list),
  as an instance is decided by its head type — not by the name. Values
  were never wrong; the shape now is pinned (`local __mll_fu_hi` loops
  counted on the benchmark's exact shape, an operator fold, a lambda fold
  and a leaf source) so the next spelling change fails a test instead of
  the benchmark. `list_pipeline` is back at 9.5x / 1.4x (walls 0.010s /
  0.001s, the README's post-fusion numbers). Q44, found by the benchmark
  runs of the 2026-10 review. (GHC-goldened case
  `list_fusion_foldl_consumer`, codegen-shape test
  `foldl_consumer_fuses_through_the_method_origin`.)

- **`floor`, `ceiling`, `truncate` and `round` of a `Number` always yield
  an `Int`: GHC's exact value modulo 2^64 past 2^63, 0 for NaN and the
  infinities — and `round` of NaN or an infinity returns.** `floor (0/0)
  :: Int` printed `NaN`, `floor (1/0)` `Infinity`, `floor 1e300` a
  301-digit numeral, `floor 1e30 + 1` `1000000000000000019884624838656`
  (GHC: `5076964154930102273`), `ceiling 1e19` `10000000000000000000`
  (GHC: `-8446744073709551616`), `truncate 9.3e18` `9300000000000000000`
  (GHC: `-9146744073709551616`), and `round (1/0)`/`round (0/0)` never
  returned, allocating without bound on Lua 5.5 and dying with `table
  overflow` on LuaJIT. The Prelude bound `floor`/`ceiling` to Lua's
  `math.floor`/`math.ceil` typed `Int`; those return the integer only
  while it fits a 64-bit integer and the FLOAT otherwise, so an
  `Int`-typed value carried the float subtype (on LuaJIT: simply the
  double), and `round`'s `fromIntegral n` lifted that float through
  `fromInteger_Integer`, whose limb loop (`while n ~= 0`) never ends on
  NaN or an infinity. GHC's `floor :: Double -> Int` is `fromInteger .
  floor`: the exact integer below x reduced modulo 2^64 into `Int`'s
  range, and 0 for NaN and the infinities (decodeFloat's mantissa times
  2^972 is a multiple of 2^64) — the same answer from all four functions.
  The Prelude's `floor`/`ceiling` (and LMath's `floor`/`ceil` — the same
  declarations, so `import LMath` still shadows nothing — and the JSON
  library's `numFloor`) are now the runtime primitives
  `__mll_floor`/`__mll_ceil`: the native call plus two comparisons when
  the result fits (hot numeric code pays only that), otherwise 0 for a
  non-finite result and `math.fmod(r, 2^64)` moved into [-2^63, 2^63)
  for a finite one — exact without `//`, bit operations or a bignum,
  because a double of magnitude 2^63 or more is a multiple of its ulp
  (at least 2^11), C's fmod is exact, and a multiple of 2^11 below 2^64
  has at most 53 significant bits; `math.tointeger` then makes it the
  integer subtype. `round` computes its fractional part from the floored
  double (`x - floor_Number x`) instead of `fromIntegral` of the Int, so
  no Integer is built and a non-finite argument gives 0 (its fraction is
  NaN and fails both comparisons); half-to-even is unchanged, including
  the ties at 2^52 + 1/2. On LuaJIT an `Int` is a double, but every
  wrapped value is a multiple of 2^11 and so exact there: `floor 1e30`
  prints GHC's `5076964154930102272` on every host, and only arithmetic
  on it past 2^53 meets the documented limit (`floor 1e30 + 1` is
  absorbed). `fromInteger_Integer` now rejects a non-integral or
  non-finite argument with an internal error instead of looping — a
  second line of defense that only an FFI declaration typing a
  float-returning host function `Int` can reach. The backend fuzzer's
  roundings take operands at and past 2^63 and the quotients `1 / 0`,
  `(-1) / 0`, `0 / 0`, against a reference that decomposes the double
  bit-wise. Found by the 2026-10 fresh-eyes review (N12; the float-typed
  `floor`/`ceiling` result is Q35). (GHC-goldened cases
  `round_to_int_nonfinite` — identical lines on every host — and
  `round_to_int_wrap`, Int arithmetic on the wrapped values, Lua 5.3+.)
- **An `Int` range that reaches `maxBound` (or `minBound` downward)
  terminates, and `[x ..]` / `[x, y ..]` at `Int` end at the bound.**
  `length [maxBound - 2 .. maxBound :: Int]` never returned, `take 5` of
  that range printed `[9223372036854775805, 9223372036854775806,
  9223372036854775807, -9223372036854775808, -9223372036854775807]` (GHC:
  the first three), `[maxBound - 1 ..]` had no end and `[minBound + 2,
  minBound + 1 .. minBound]` walked past `minBound` forever; on LuaJIT
  every such range hung at once. The Prelude's `enumFromTo_Int` was
  `if n > m then [] else n : go (n + 1) m` — it formed `maxBound + 1`,
  which wraps to `minBound` on an integer host (so `n > m` never held) and
  is absorbed on a doubles-only host (`2^63 + 1 == 2^63`) — and
  `enumFrom_Int`/`enumFromThen_Int` had no bound at all; the fused range
  loop (`while i <= hi … i = i + 1`) had the same arithmetic by design.
  GHC.Enum's `Int` instance is transcribed now: `eftInt` emits `x` and
  stops on `x == y` *before* the increment, `efdtIntUp`/`efdtIntDn` stop
  on `x > y - delta` (`y - delta` cannot wrap once `y >= x2`), `enumFrom x`
  is `enumFromTo x maxBound`, and `enumFromThen x1 x2` runs to `maxBound`
  or `minBound` by its direction — so a range terminates for every pair of
  bounds and produces GHC's elements, including the wrapping-delta shapes
  (`[minBound, maxBound .. maxBound]` is `[minBound, maxBound]`, as in
  GHC). The fused loop takes the same shape (emptiness decided once before
  the loop, the equality exit after the body, before the increment — one
  comparison per element, as before). The `Integer`, derived, `Bool`,
  `Ordering`, `()` and `Number` ranges are unchanged. On LuaJIT the bounds
  themselves remain doubles (`maxBound - 2` is `2^63` there, so the range
  is one element), but every range terminates there too; a stepped range
  whose two leading elements collapse to one double is a zero-step range
  and infinite, as GHC's rule says of a zero step. The backend fuzzer's
  Int ranges now put operands within three of the bounds. Found by the
  2026-10 fresh-eyes review (N11). (GHC-goldened cases `enum_int_bounds`
  — Lua 5.3+ — and `enum_int_bounds_terminate`, which runs on every host.)
- **An integer literal beyond the `Int` range at type `Int` is GHC's
  `fromInteger n :: Int` — the value modulo 2^64.** `print
  ((-9223372036854775808) :: Int)` crashed at runtime ("attempt to
  perform arithmetic on a table value" on Lua 5.5, "attempt to compare
  table with number" on LuaJIT), as did `9223372036854775808 :: Int`,
  `18446744073709551617 :: Int` and every `negate`/`abs`/`+`/`==`/`show`
  over such a literal: a numeral past i64 reaches the monomorphizer as a
  decimal string (`TLiteral::BigInteger`), its literal lowering returned
  it raw at `Int` (the right answer for an in-range machine integer), and
  codegen hoisted the digits into the Integer literal pool, so an
  Int-typed value was a bignum table. GHC narrows (Haskell 2010 §6.4.1,
  the literal is `fromInteger n`; GHC's `Int` instance keeps the low 64
  bits and warns): `9223372036854775808` is `minBound`,
  `-9223372036854775809` is `maxBound`, `18446744073709551617` is `1`.
  The monomorphizer now lowers a `BigInteger` literal at `Int` to that
  machine integer at compile time (`integer_literal_as_int`) through the
  one wrap the literal-PATTERN path already used (`wrap_decimal_to_i64`,
  which HASKDIFF documented for patterns), so an expression and a pattern
  spelling the same numeral meet the same value; the folder's `Lit` arm
  is the second line of the same defense, and its `Int` folds (`+`, `-`,
  `*`, prefix negation) now wrap like the Lua 5.3+ runtime they stand in
  for (`negate minBound` folds to `minBound`, `9223372036854775807 + 1 ::
  Int` to `minBound`; at any other type an overflowing fold still
  declines). A dictionary-routed literal (`Num a => a` reached through an
  existential) already narrowed at runtime through `fromInteger_Int`.
  In-range literals compile byte-identically. On a doubles-only host the
  wrapped value is read as the nearest double, as every `Int` there is
  (`18446744073709551617 :: Int` is `1` on every host; `9223372036854775807`
  is 2^63 on LuaJIT). Not from the 2026-10 review list: found by the
  backend fuzzer once the N11 fix taught its Int ranges to put operands at
  `minBound + k` — index 510 of the batch spelled `(-9223372036854775808)
  :: Int`. (GHC-goldened cases `int_literal_wrap` — Lua 5.3+ — and
  `int_literal_wrap_window`, the in-window values on every host.)
- **An `Int` has no sign of zero on a doubles-only host either: a `-0.0`
  `Int` shows as `0` and converts to the `Number` `0.0`.** On LuaJIT an
  `Int` is a double, and `negate 0`, `0 * (-5)`, ``0 `div` (-5)``,
  `ceiling (-0.5)` and `truncate (-0.5)` compute -0.0 there (`math.ceil`
  returns it; Lua 5.3+ returns the integer 0). GHC's `Int` is an integer
  with one zero and every spelling prints `0`; mata-ll printed `-0`
  through every show route — `print (negate z)` with `z = length []`,
  `[negate z, 1]` as `[-0,1]`, a derived-Show field `rx = -0`, `Just
  (-0)`, `showsPrec 7` parenthesizing it as `(-0)`, a range `[negate z ..
  2]` as `[-0,1,2]`, a Data.Map key, `show (negate z) == "0"` as `False`
  — and the JSON library's Int encoder wrote `-0` (its `intToNum` was a
  bare `tonumber`, so `toJSON (negate 0 :: Int)` encoded as `-0`, alone,
  in a list, under `Maybe` and in a derived encoder; aeson writes `0`).
  The producers stay as they are (Int arithmetic is inlined and hot); the
  observers canonicalize through one runtime helper,
  `__mll_int_to_number` — `x + 0.0`: the sum of opposite-signed zeros is
  +0 under IEEE round-to-nearest and every other double is unchanged, and
  on Lua 5.3+ the same expression is the integer-to-float conversion,
  GHC's `int2Double` — which is now the JSON library's Int -> Number
  conversion and the double `__mll_show_integer` formats; the erased
  `show`'s number branch, which duplicated that formatter, calls it. The
  other observers already answered as GHC: `fromIntegral`/`toEnum` at
  Int -> Number lift through the Integer box (`1 / fromIntegral (truncate
  (-0.5))` was `Infinity`), `read "-0" :: Int` applies its sign as `0 -
  v`, the structural key encoder spells -0.0 as the key `0` and a Lua
  table indexes -0.0 and 0.0 as one slot, `==`/`compare`/`signum`/
  `toInteger`/`even` are sign-blind, and `%d` prints `0`. An Int crossing
  the FFI to the host stays the Lua number it is — a host-side `tostring`
  of such a value prints `-0` on LuaJIT (documented in CAVEATS under "Int
  overflow wraps silently"). Lua 5.3+ output is byte-identical: its Int is
  the integer subtype and never a -0.0. Found by the 2026-10 fresh-eyes
  review (N9, M10). (GHC-goldened case `int_sign_of_zero`, the same lines
  on both hosts; self-asserting `int_sign_of_zero_boundary` for the
  HashMap builtins and the JSON routes; the backend fuzzer's Int
  vocabulary has `negate`/`abs`/`signum`, `div`/`mod` by a negative
  literal and `truncate`/`ceiling`/`floor`/`round` of a literal — the
  -0.0 producers — oracled against GHC's definitions.)
- **`read` at `Int`, `Integer`, `Number`, `Bool` and `String` is GHC's
  grammar, read by one shared lexer.** The five readers were hand-written
  pattern sets that disagreed with GHC in both directions: `read
  "9223372036854775808" :: Int` came back as Lua's FLOAT past int64
  (`tonumber`), so `n + 1` printed `9223372036854775808` (GHC wraps like
  `fromInteger`: `-9223372036854775807`) and on Lua 5.4+ an `Int` carried
  the float subtype; `read "+5" :: Integer` and `read "(5" :: Integer`
  parsed (GHC: no parse — `+` is not a sign lexeme and the paren needs
  its mate) while `read "((42))"`, `read "- 42"`, `0x1F`/`0X1f`/`0o17`/
  `0b11` at `Int` and `Integer`, `NaN`/`Infinity`/`-Infinity`/`0x10`/
  `((2.5))`/`- 2.5` at `Number` and `((False))` at `Bool` were rejected
  (GHC parses every one); `read "\"hi\"" :: String` kept its quotes and
  `read "hi" :: String` succeeded — `read` at `String` was the identity.
  The runtime now has one reader (GHC.Read over Text.Read.Lex) that
  every instance goes through: surrounding white space, any depth of
  parentheses with white space inside, readNumber's optional `-` lexeme
  followed by white space and one number lexeme (decimal, `0x`/`0o`/
  `0b` in either case; a fraction only when the dot is followed by a
  digit and an exponent only when `e`/`E` and an optional sign are
  followed by one, so `.5`, `5.`, `1.e3`, `1e` and `1_000` stay no
  parse), the identifiers `NaN` and `Infinity` at `Number`, `True`/
  `False` at `Bool`, and a Haskell string literal at `String` with
  lexLitChar's whole escape set (`\n \t \\ \" \' \a \b \f \r \v`,
  decimal, `\x`/`\X` hex and `\o`/`\O` octal numerics, `\^@`..`\^_`,
  the named ASCII escapes with `\SOH` over `\SO`, `\&`, string gaps);
  anything else or anything left over is `Prelude.read: no parse`
  (raised at level 0 — the message is the diagnostic, as `head`'s is).
  `Int` folds the digits exactly and narrows like `fromInteger` (modulo
  2^64 on a 64-bit-integer host, where Lua's integer arithmetic wraps
  exactly like GHC's; the nearest double on LuaJIT, whose `Int` is one);
  a fraction or an exponent is no parse at `Int`/`Integer` (`read "1e3"
  :: Int` fails in GHC too); `Number` reads integral syntax through the
  exact Integer -> double conversion and a decimal with a fraction or
  exponent through numberToRangedRational's placement rule (`1e400` is
  `Infinity`, `1e-400` is `0.0`, `-1e-400` is `-0.0`, a zero mantissa is
  zero whatever its exponent) and then the host's correctly rounded
  converter over canonical text — bit for bit GHC's `fromRational` on
  the classic hard cases, 770-digit midpoints included — with the sign
  applied to the value (`-0` is `-0.0`). `read (show x) == x` holds at
  every one of the five types, escapes and negative numbers included;
  the backend fuzzer's vocabulary has `read (show e) :: T` at each
  scalar type as a standing probe. One documented byte-string deviation
  (HASKDIFF, "`read` is GHC's lexer, over bytes"): a numeric string
  escape above `\255` is no parse, since a byte has no cell for the Char
  GHC would read, and white space is `isSpace` over bytes (0xA0 counts,
  a UTF-8 Unicode space does not). Found by the 2026-10 fresh-eyes
  review (N7). (GHC-goldened cases `read_grammar` — accepted and
  rejected shapes at all five types through `catch`, the dictionary
  route, the round trips — and `read_int_wrap` for the int64 narrowing.)
- **`fromInteger` and `fromIntegral` of an `Integer` at `Number` are
  correctly rounded at every magnitude.** From four 2^24 limbs up (2^72)
  the runtime accumulated the limbs in doubles by Horner's rule, which
  rounds at each step once the sum passes 53 bits: `fromInteger (3 ^ 80)
  :: Number` printed `1.4780882941434591e38` (GHC
  `1.4780882941434593e38`), `2 ^ 95 + 2 ^ 42 + 1` printed
  `3.961408125713217e28` (GHC `…218e28`), and `2 ^ 80 + 2 ^ 27 + 1` —
  half an ulp above 2^80 plus the one bit that breaks the tie upward —
  printed `1.2089258196146292e24` (GHC `1.2089258196146294e24`), because
  the first rounding had already thrown the low limbs away. GHC's
  `integerToDouble` is the nearest double to the exact integer, ties to
  even, ±Infinity past the double's range, and the conversion is that now
  on both hosts: three limbs or fewer keep the Horner walk (its only
  rounding is the final addition, so it was already exact); wider values
  round the top four limbs — 73 bits or more — in one IEEE addition,
  then let the lower limbs act only where they can: they add less than a
  unit of that integer's lowest bit while its rounding midpoints are
  integers, so only an exact tie that went to even below the midpoint
  moves, one ulp up, when a lower limb is nonzero (the exact distance to
  the midpoint comes out of the same doubles by Sterbenz's lemma); the
  result is then scaled by exact power-of-two multiplications — no `//`,
  bitwise operators or `pow`, so LuaJIT and PUC Lua compute the same
  bits, at the old walk's cost. The same function serves the
  dictionary-routed `fromInteger`, the JSON library's `Integer` encoder
  and the type-directed literal-pattern compare; on a doubles-only host,
  whose `Int` is a double, `fromInteger` at `Int` past 2^53 is this
  conversion too (it rounded twice there as well). The backend fuzzer's
  vocabulary now has `fromIntegral :: Integer -> Number` over its
  multi-limb Integers, oracled against Rust's correctly rounded `i128 as
  f64`. Found by the 2026-10 fresh-eyes review (N6). (GHC-goldened case
  `integer_to_number_rounding`: every limb-count boundary, ties and
  near-ties up to 38 limbs, the overflow edge, negatives, the existential
  and literal-pattern routes.)
- **A stepped range with a zero step — `[x, x .. y]` at `Int` and
  `Integer` — walks in GHC's direction.** `take 3 [1, 1 .. 5 :: Int]`
  printed `[]` (GHC `[1,1,1]`), `take 3 [5, 5 .. 1 :: Int]` printed
  `[5,5,5]` (GHC `[]`), the same two inversions at `Integer`, and
  `[True, True .. False]` was `[True,True,…]` (GHC `[]`: the Bool
  instance walks the Int helper, as a derived instance does). The
  Prelude's `enumFromThenToHelper_Int` and `_Integer` chose the upward
  walk on `step > 0`, so a zero step took the downward branch and stopped
  on `x < limit` — the inversion. GHC.Enum chooses it on `x2 >= x1`
  (`efdtIntUp`; base's `enumDeltaToInteger` on `delta >= 0`): a zero step
  is an upward walk that never passes its limit, infinitely many `x` when
  `x <= y` and `[]` otherwise. Both helpers branch on `step >= 0` now;
  every nonzero step is unchanged (base's edge shapes `[1, 5 .. 3]` =
  `[1]`, `[5, 1 .. 3]` = `[5]`, `[3, 1 .. 5]` = `[]` held before and hold
  now), and the derived instances' `enumStep`, `Enum ()` and `Enum
  Number` already had GHC's rule. The backend fuzzer's vocabulary now has
  the Int and Integer ranges under a take budget, a third of the stepped
  ones with a zero step, oracled against base's `eftInt`, `efdtInt` and
  `enumDeltaToInteger`. Found by the 2026-10 fresh-eyes review (N5).
  (GHC-goldened case `enum_zero_step_range`.)
- **A `Number` is an IEEE double on every host — it never carries Lua's
  integer subtype, whose arithmetic wraps at 2^63.** On Lua 5.3+ an
  integer-syntax literal at `Number` was emitted as a bare integer numeral
  and folded in integer arithmetic, so `fact 25 :: Number` printed
  `7.034535277573964e18` (GHC `1.5511210043330986e25`), `(2 :: Number) ^
  64` printed `0.0`, `4611686018427387904 + 4611686018427387904` printed
  `-0.0e-324`, `(9007199254740993 :: Number) == 9007199254740992` was
  `False` (both literals round to one double), and `-0 :: Number` printed
  `0.0` on every host (the integer 0 has no sign to keep). A Number key
  read back from a map (`M.keys`, `M.toList`) came back as Lua's integer
  (Lua stores an integral float key as an integer), so `map negate (M.keys
  m)` lost the sign of zero and `k * k` wrapped. Every host→Number
  boundary leaked the subtype too: `tonumber`-typed FFI results (and so
  every JSON number), `string.len`/`os.time`-style results, a `LuaDict`
  record's Number field, a `LuaTry` payload, an exported function's
  Number argument, `fromInteger` of a literal through a `Num` dictionary.
  One invariant now, kept at every producer: the monomorphizer lowers an
  integer-syntax literal at `Number` to the double it denotes (GHC's
  `fromInteger` at Double: the nearest double, so the folder folds in f64,
  `-0` is `-0.0` and codegen spells every Number literal as a float); the
  folder normalizes any Number-typed literal the same way; `read` parses
  integer syntax through the float lexer (`read "-0"` is `-0.0`, as GHC);
  the dictionary-routed `fromInteger` normalizes; the FFI decoder gets a
  `num` leaf (a bare Number result is `(call) * 1.0` inline, a nested one is
  checked and normalized — written back into a validation-only record or
  tuple, so the host's own table then holds the double); a Number-keyed map
  carries a Number flavor (its writes stamp the handle, its enumerators and
  `show` hand keys back as doubles, the `Hashable Number` encoder has its
  own identity so a dictionary-routed body takes the same path); the JSON
  library's `JNum` is a double on every host, with Ints and integer syntax
  beyond 2^53 travelling as `JInt` (the window is no longer
  host-dependent), and `-0`/`-0.0` decode to `0.0` as aeson's Scientific
  does. The invariant is written down (COMPILER.md "A Number is a double")
  and checked: the WHNF-refutation build rebinds `show_Number` to a twin
  that refuses the integer subtype, and the backend fuzzer's vocabulary now
  has `Number` — integer-syntax literals (`-0`, 2^53+1, 2^62, 3037000500),
  `/`, `^`, `fromIntegral`, `sum`, Number map keys, GHC's `show` layout for
  doubles. Found by the 2026-10 fresh-eyes review (N1, H4).
  (GHC-goldened cases `number_double_invariant` and `number_map_keys`;
  self-asserting `number_host_boundary` for the FFI, map-builtin and JSON
  boundaries on both hosts.)
- **GHC's Prelude instances for `()`, `Number` and tuples that mata-ll
  lacked — `Enum ()`, `Bounded ()`, `Enum Number` and `Bounded (a, b, …)`
  up to the 15-tuple — exist now, with GHC's definitions** (`[() ..]`,
  `fromEnum ()`, `minBound :: ((), Bool)`, `[1.0, 1.5 .. 3.0]`,
  `succ 1.5`, `maxBound :: (Int, Bool)` were all "No instance for …",
  and the unannotated `print [1.5 .. 3]` was "Ambiguous type" because
  the `Number` default had no `Enum` instance to satisfy, where GHC
  defaults to Double and prints `[1.5,2.5,3.5]`.) `Enum Number` is
  base's `Enum Double` element for element: `succ`/`pred` add and
  subtract one, `toEnum` converts, `fromEnum` truncates toward zero,
  and the ranges are base's `numericEnumFrom` family — the k-th element
  is `n + k * step` (not repeated addition: `[0.1, 0.2 .. 1.0]` ends in
  `1.0`, the other way in `0.9999999999999999`), a bounded range keeps
  the elements up to the limit plus half a step (`[1.5 .. 3]` is
  `[1.5,2.5,3.5]`, `[1.0 .. 5.5]` reaches `6.0`), and a stepped one
  stops at `e3 + (e2 - e1) / 2` in the step's direction. `Enum ()` and
  `Bounded ()` are base's (index 0, `[() ..]` is `[()]`, the stepped
  forms the infinite list of units, `minBound = maxBound = ()`); the
  tuple instances are Prelude instance declarations (`(Bounded a,
  Bounded b) => Bounded (a, b)`), resolved through the same head-keyed
  registry as a user's, in the specialized world and through an
  existential's captured dictionary alike. The HASKDIFF now carries the
  Prelude instance table, so the gap between GHC's instances and
  mata-ll's is on record. Found by the 2026-10 fresh-eyes review (T18,
  Q28). (GHC-goldened cases `prelude_enum_bounded_instances` and
  `bounded_tuple_int`.)
- **A derived instance is checked as a written one is: its superclass
  instance and its fields' instances must exist, reported at the data
  declaration** (`data T = A | B deriving (Ord)` with no `Eq T` compiled
  and ran, where GHC says "No instance for (Eq T) arising from the
  superclasses of an instance declaration"; `data P = P A deriving (Eq)`
  with no `Eq A` was refused only by the monomorphizer at the derived
  method — "No instance for '==' on type 'A'" — naming neither the field
  nor the fix.) `derive.rs` registered a derived instance with no check
  at all. Every derived instance now records its obligations
  (`DerivedObligation`), and pass 4b decides them once every instance of
  the module is registered: the superclass requirement through the
  `entailed_under_givens` path `check_instance` takes (one shared
  `check_superclasses`), and for the structural derives — Show, Eq, Ord,
  a Bounded product — the class at every field type, under the derived
  context as the givens (H2010 §11: what does not simplify to a context
  constraint must hold outright). So a written `instance Eq T` below the
  data declaration, a field type whose own deriving clause comes later,
  a recursive type, a parameter and a phantom parameter all count, as
  in GHC. The message names the deriving clause, the constructor, the
  field type and the missing instance, and quotes GHC's wording in the
  note; a function-typed field says no instance can exist. Found by the
  2026-10 fresh-eyes review (T18). (compile_errors
  `deriving_ord_without_eq_is_rejected`,
  `deriving_over_field_without_instance_is_rejected`.)
- **A "No instance" or "Ambiguous type" from a class constraint is
  reported at the statement the constraint arose in**, not at the
  enclosing binding's head (every such error inside a do-block pointed at
  `main = do`, with the first line of the block as the excerpt, whatever
  statement it was — review N14.) A wanted constraint now carries the
  span of the innermost statement-boundary expression it was emitted
  under (`stmt_span`, maintained by the `Expr::Spanned` markers the
  parser puts on do-statements, let/where bodies and case/guard bodies),
  and `discharge_wanted_constraints` reports at it; the binding's span
  remains the location of a constraint outside any statement. The
  monomorphizer's own "No instance for '<method>' on type …" reports
  stay at the clause: TIR expressions carry no spans. (compile_errors
  `no_instance_is_reported_at_the_offending_statement`.)
- **A nullary class method read from a dictionary is a thunk-or-value,
  and the backend treats it as one** (`showBoth (Any x) = show (x, myMin
  \`asTypeOf\` x)` over an existential whose `MyBounded (a, b)` instance
  defines `myMin = (myMin, myMin)` crashed with "attempt to perform
  arithmetic on a function value"; the new Bounded tuple instances are
  the same shape through `minBound`.) The backend's WHNF and cheapness
  judgments (`is_cheap_with`, `expr_yields_whnf`) claimed every
  dictionary read WHNF on the ground that dictionaries are method tables
  of functions — true of a method with arguments, whose field is an
  emitted Lua function, not of a nullary one, whose field holds the
  method's CAF slot, a thunk until forced. A callee fed by such a read
  therefore had its parameter judged always-cheap, bound it bare and
  returned the raw thunk (`asTypeOf`), and the structural show indexed
  the thunk table as the tuple. The monomorphizer now marks every
  dictionary read with the class method's field arity
  (`DictAccess`/`DictMethod::nullary`, by the same `method_field_arity`
  rule that shapes a constructed dictionary's fields), and a nullary
  read is judged like a variable read: forced where WHNF is required,
  passed raw where it is not. Found writing the dictionary-world cases
  of the T18 entry above. (GHC-goldened case `dict_nullary_field_thunk`.)
- **A clause's GADT refinement is local to that clause, so a constrained
  GADT function may put its refining clause first** (`describe :: Show a
  => G a -> a -> String; describe GI x = "int " <> show (x + 1); describe
  GAny x = "any " <> show x` was rejected "Ambiguous type: nothing here
  determines the type 'a', so no 'Show' instance can be chosen for it",
  with a note claiming GHC rejects it the same way; GHC prints `int 42`,
  `any True`. The same two clauses in the other order compiled.) A
  signature variable was still flexible while a clause's patterns were
  checked, so the GADT pattern's `a ~ Int` was an ordinary binding `a :=
  Int` that outlived its clause: it narrowed the function's type to `G
  Int -> Int -> String` when the refining clause came first (the
  clause-merge keeps the first binding), and the next clause's `Show a`
  was then over a variable that type no longer mentioned. Now the
  signature is rigid for the whole clause, patterns included, and a
  constructor pattern on a signature index refines it exactly as in a
  case alternative — a given of that clause, applied to its view of the
  environment and its result type and then forgotten (GHC's rule: the
  equality scopes over the clause's right-hand side). The function keeps
  its declared type in both worlds, so the refining clause may come
  first, in the middle, or twice under two constraints; its body may use
  a method the signature does not give (`x + 1` under `Show a` alone is
  well-typed under `a ~ Int`), a guard, a where-helper over the refined
  parameter, and a parameter bound before the refining pattern reads as
  the refined type. The rigid patterns also close a hole the flexible
  reading left: a non-GADT pattern could narrow a signature variable
  (`f :: a -> Int; f (Just _) = 1`, `f True = 1`, and the same `case`
  over `a`, all compiled; GHC: "'a' is a rigid type variable") — the
  refining unifier refines an INDEX of the scrutinee type, never a
  scrutinee whose whole type is the variable. The ambiguity note now
  states the Haskell rule instead of asserting GHC's verdict. Found by
  the 2026-10 fresh-eyes review (T17). (GHC-goldened cases
  `gadt_clause_refinement_local` and, past the specialization cap and
  through an existential, `gadt_clause_refinement_dict`; the rejections
  pinned in `compile_errors`.)
- **Every builtin class carries GHC's default methods, so an instance
  that gives GHC's minimal complete definition is complete here too**
  (`instance Foldable Tree` defining `foldr` alone was rejected at the
  first `foldl` — "No instance for 'foldl' on type 'Tree'" — where GHC
  prints `[3,2,1]`; a `Num` instance giving `-` but not `negate` was
  rejected at `negate`, one giving `negate` but not `-` at `-`, where
  GHC accepts both through `negate x = 0 - x` and `x - y = x + negate
  y`). Foldable gave only `foldl'` a default, Num, Fractional, Integral
  and Enum none at all. Now every builtin class registers base's
  defaults — `foldl` over `foldr`; Num's and Fractional's mutual pairs;
  Integral's `quot`/`rem`/`div`/`mod`/`divMod` over `quotRem`; Enum's
  `succ`/`pred` and the four ranges over `toEnum`/`fromEnum` — and its
  `MINIMAL` formula, beside the method list, and the Prelude's `Monoid`
  gets base's `mempty = mconcat []` (minimal `mempty | mconcat`). An
  instance is judged at its declaration, as GHC's `-Wmissing-methods`
  judges it: a group of the minimal definition it leaves empty is a
  warning ("instance 'Num V' gives neither 'negate' nor '-': one of
  them is required (the other follows from it)"; "instance 'Foldable
  Tree' gives no 'foldr', and the class has no default for it"), the
  program compiles as under GHC, and a use of a method that has no
  default stays the compile error it was, now naming the instance that
  lacks it. A source class without the pragma gets GHC's rule (every
  method without a default is required). Alongside: a sibling method
  called from a body that stays polymorphic — the dictionary form of its
  own instance — at a type that WIDENS the method's arity (`foldr` at
  `b := acc -> acc` inside a continuation-passing `foldl`) resolved to
  the generic copy, whose parameter count is the declared one, so a
  `foldr`-only Foldable reached through an existential crashed in Lua
  ("attempt to call a table value"); such a use now takes the copy at
  its arrow count, as a plain function's does. Found by the 2026-10
  fresh-eyes review (T16, L17). (GHC-goldened cases
  `foldable_foldr_only`, `num_minimal_instance`,
  `fractional_integral_minimal`, `enum_minimal_instance`,
  `minimal_defaults_dictionary`, `monoid_mconcat_only`; the
  declaration warnings pinned in `compile_errors`.)
- **A class method's own context is part of the method's type, as in
  GHC** (`class Describe a where describeWith :: Show b => a -> b ->
  String` with `instance Describe Bool where describeWith _ b = show b`
  was rejected "No instance for 'Show b': … the signature does not
  require 'Show b'" at the instance body, and `class Container f where
  showAll :: Show a => f a -> [String]; showAll c = map show (toL c)`
  at the default body, where GHC compiles and runs them). The class
  declaration converted each method signature with the context
  discarded, so the method carried only its class's constraint: nothing
  reached the body as a given, and nothing was checked at a use. Now the
  signature's context — every `C tyvar` over the method's own variables
  — joins the class's constraint in the method's constraint list, the
  one list every consumer already read for the builtin `traverse ::
  (Traversable t, Applicative f) => …`: a use emits it at the
  instantiated type (`describeWith True Opaque` with no `Show Opaque` is
  "No instance for 'Show Opaque'" at the use, as GHC; a use nothing
  determines is ambiguous; a use under a caller's `Show b` is
  discharged by it; `Semigroup m` does not discharge `Monoid m`), an
  instance body or a default body may assume it of the method's own
  variables (`==` under `Ord b` through the superclass), and it travels
  through a constrained existential. The method's function at an
  instance is a constrained function whose context is the instance's
  followed by the method's own, so the monomorphizer treats it as one:
  past the specialization limit it goes dictionary-passing with the
  method's dictionaries instead of becoming a type-erased shared copy
  (which showed `T:1` for `T:Red` from the thirteenth `b` type on); its
  dictionary form takes them after the context's; a concrete-head
  instance with a monomorphic or nullary sibling method still has a
  dictionary form (the siblings are their own); a nullary method with a
  context of its own (`emptyOf :: Monoid m => f m`) is a closure over
  its dictionaries in a composed dictionary; and a context instance
  (`instance Container f => Container (Wrap f)`) used at a ground type
  through a dictionary is composed, so the context's dictionary is
  closed over before the method's own arrive. What the machinery cannot
  carry is rejected at the class declaration with the reason instead of
  silently dropped: a constraint on the class variable itself (`m :: Eq
  a => a -> Bool` — Haskell 2010 §4.1.3 forbids it; GHC admits it
  through ConstrainedClassMethods, on by default since GHC2021: a
  documented deviation, see HASKDIFF.md), a compound constraint argument
  (`Show (f a)`), a class not in scope, and a constraint on a variable
  the method's type does not mention (GHC: ambiguous). (The first two
  are accepted since Q26, above.) Found by the 2026-10 fresh-eyes
  review (T15).
- **An instance declaration's superclass requirement is decided by
  instance resolution under the instance's context, as GHC decides it**
  (`class Eq a => Container a` with `instance Eq a => Container [a]` or
  `instance Eq a => Container (Maybe a)`, and `class Show a => Pretty a`
  with `instance (Show a, Show b) => Pretty (a, b)` or `instance Show a =>
  Pretty [a]`, were rejected with "No instance of superclass 'Eq' for
  type '[a]'" where GHC compiles and runs them; conversely `instance Eq a
  => Container (Pairs a b)` over a `deriving (Eq)` type with two
  parameters, and `instance Pretty (Tree a)` with only a context-carrying
  `instance Show a => Show (Tree a)` in scope, were accepted where GHC
  reports "Could not deduce (Eq b)" / "No instance for (Show a) arising
  from the superclasses of an instance declaration"). The check was a
  registry lookup keyed by the instance's bare head: the Eq, Ord, Show
  and Hashable instances of lists, tuples and Maybe are structural —
  synthesized by the monomorphizer, never registered — so every instance
  over one of those heads of a class with a superclass was refused, and a
  bare head cannot tell a context that provides the superclass from one
  that does not. Now the check is Haskell 2010 §4.3.2: each superclass
  constraint at the instance head must be entailed by the instance's
  context together with the instances in scope (`entailed_under_givens`,
  the same instance-resolution rules a use site resolves by, with the one
  difference that a demand reaching a type variable is met only by the
  context or a superclass of a context class — `Ord a` provides `Eq a`,
  `Show a` does not — because an instance declaration has no enclosing
  context to discharge it later). Structural, builtin, written and
  derived witnesses, with or without contexts, nested to any depth, go
  through the one rule, and the witness may be declared after the
  instance that needs it. A rejection names the missing constraint and
  the fix: "instance 'Container [a]' needs 'Eq [a]' for its superclass
  'Eq', which needs 'Eq a', and the instance has no context: add 'Eq a'
  to the instance context"; a concrete head with no instance at all reads
  "… needs 'Eq T' for its superclass 'Eq', and there is no instance 'Eq
  T'". The accepted programs run as GHC: the superclass dictionary of a
  structural head is composed from the context's dictionaries, so a
  superclass method called through the subclass constraint (`x == y &&
  size x == size y` under `Container a`) is right at `[Int]`, `Maybe
  Bool` and `(Int, Bool)` whether specialized, past the specialization
  limit or at an existential type, and a HashMap keyed by a `Hashable k
  => Keyed k` instance's structural key encodes it as the key's own
  instance does. Found by the 2026-10 fresh-eyes review (T14).
  (GHC-goldened case `superclass_structural`; the rejections are pinned
  in `compile_errors.rs`.)
- **Every use of a class method emits that class's constraint; Enum,
  Bounded and the Functor/Applicative/Monad hierarchy are no exception**
  (`print (fromEnum (toEnum 65))` compiled and crashed with "attempt to
  call a nil value" where GHC reports an ambiguous type; `next :: a -> a;
  next x = succ x` and `bump :: m Int -> m Int; bump x = x >>= …` were
  accepted without the `Enum a` / `Monad m` context GHC requires; `bump
  (Some x) = show (succ x)` under `data Some = forall a. Show a => Some a`
  compiled and crashed where GHC cannot deduce `Enum a`; `applyBoth succ`
  and `applyBoth (\_ -> maxBound)` for a rank-2 `applyBoth` compiled and
  crashed where GHC finds no instance; `let act = fmap (+ 1) (pure 41)`
  bound by a later `r <- act` crashed; a let-bound `k x = return x` used
  at IO and Maybe crashed at the second use; an unused `let y = return 3`
  was accepted where GHC reports the ambiguous monad). The builtin
  registrations of these five classes listed no per-method constraint,
  so a use produced no wanted and the ambiguity check, the missing-
  context check and the skolem-evidence check never saw it; the leftover-
  constraint check also skipped every Functor/Applicative/Monad wanted
  on the stated ground that an unresolved monad variable "is IO by
  construction", which silenced the rigid `m` of `bump` as well. Now
  every builtin class method registers its class's constraint on the
  class variable (`return` with its own `Monad m` scheme), the monad
  classes go through the same three checks as `Show` or `Num` — what
  determines a variable is decided once, at the function boundary, by
  the binding's final type — and the monomorphism restriction counts the
  monad classes like every other (a class-polymorphic local stays
  monomorphic, HASKDIFF.md). Three things keep every previously accepted
  program compiling to the same Lua: an instance method body gets the
  class method's own constraints as givens (`instance Traversable []
  where traverse f xs = list_traverse f xs` uses an Applicative method
  at `f`, as GHC's instance bodies may); a let/where binding keeps
  monomorphic only the variables its pending constraints still need once
  reduced through the instances (`Monad (ST s)` needs nothing of `s`, so
  a where-bound ST helper under `runST` still generalizes over `s`), and
  a wanted over a variable the group did generalize is replaced by that
  residual; and an instance registered with an empty context satisfies
  the constraint at any spelling of its arguments. Defaulting is Haskell
  2010's: `succ 1` is `succ (1 :: Integer)`, `print maxBound` is
  ambiguous. `Bool` gained its `Enum` instance (`[False ..]`, `succ
  False`, `fromEnum True`, `[minBound .. maxBound] :: [Bool]`), with the
  derived instance's semantics; a method at a type without the instance
  is now "No instance for 'Enum T'", naming the class rather than the
  method. Found by the 2026-10 fresh-eyes review (T10). (GHC-goldened
  case `class_method_constraints`; the rejections are pinned in
  `compile_errors.rs`.)
- **A `forall`-quantified type unifies only with an alpha-equivalent
  `forall`; a polymorphic argument reaches a higher-rank parameter only
  through a direct application or `$`, as in GHC** (`map applyBoth [not]`
  for `applyBoth :: (forall a. a -> a) -> (Int, Bool)` compiled and crashed
  at run time with "attempt to perform arithmetic on a boolean value";
  `viaCompose = applyBoth . id`, `map applyBoth [id]`, `flip applyBoth`,
  `uncurry ($) (applyBoth, id)` and `runST . pure` compiled where GHC
  rejects them; `(\f -> applyBoth f) id` and a do-bound `f <- pure id;
  applyBoth f` compiled where GHC reports that the rigid `a` would escape
  its scope). The unifier stripped the quantifier and unified the body, so
  the bound variable bound like a flexible one wherever a rank-2 function
  type met an arrow through another function's type variable; rigidity was
  enforced only when the argument was applied directly. Now a `Forall`
  against anything but an alpha-equivalent `Forall` — a monotype or a
  flexible variable alike — is an error that says which routes are legal;
  `f $ x` is typed exactly like `f x` (its own rule, as GHC's), a lambda
  met by a rank-3 parameter type (`nest :: ((forall a. a -> a) -> Int) ->
  Int`, `nest (\f -> (f 3, f True))`) is checked against it so its binder
  gets the polymorphic type, the parameter's skolem may not escape into
  the type of any binding in scope, a variable whose type is itself
  quantified is instantiated at its occurrence, and `forall a b. T` parses
  (it is `forall a. forall b. T`). Every accepted program compiles to the
  same Lua as before. Found by the 2026-10 fresh-eyes review (T9).
  (GHC-goldened case `rank2_argument_routes`; the rejected routes are
  pinned in compile_errors.rs.)

- **An integer literal pattern matches exactly when GHC's definition
  matches, at every type, on every host** (`direct (M 3)` with `direct 0
  = "zero"` at a user `Num` type printed `other`; `f minBound` with `f
  (-9223372036854775808) = "min"` at `Int` printed `other`; on LuaJIT `n
  > (-9223372036854775807 - 1)` was `False`). Haskell 2010 §3.17.2
  defines the match as `scrutinee == fromInteger k` with the `Eq` and
  `Num` of the scrutinee's type; mata-ll compared every non-`Int`
  scrutinee through a runtime helper that knew only machine numbers and
  bignums, so a user type's `==` and `fromInteger` were never consulted
  (a derived `Eq` or a hand-written one alike, in a specialized body and
  in a dictionary-passing one), the only literal spelling of `minBound ::
  Int` — a literal past the i64 range — was compared as a bignum against
  a machine number (never true), and the constant-folded `minBound` was
  spelled `0x8000000000000000`, which a doubles-only host reads as +2^63.
  The comparison is now decided once, by the pattern's type: at `Int` a
  native `==` against the literal's exact 64-bit value, wrapped as GHC's
  `fromInteger` wraps an out-of-range literal (`9223372036854775808`
  matches `minBound`) and spelled so every host reads it exactly
  (`(-0x7fffffffffffffff - 1)` for the minimum, in expressions too); at
  `Number` a native `==` against the literal rounded to a double; at
  `Integer` the bignum compare against the literal interned once at load;
  at a user `Num` type the type's own `==` applied to the scrutinee and
  the literal converted by the type's `fromInteger` once per (literal,
  type) into a module-level constant; in a dictionary-passing body (a
  function used past the specialization cap, or applied to an
  existential's hidden value — including a literal in a field of the
  existential pattern itself) the `Eq` dictionary's `==` and the `Num`
  dictionary's `fromInteger`. The runtime type-directed compare remains
  only for a local binding left polymorphic, and is total in both
  directions. The typechecker now wants `Eq` as well as `Num` of the
  pattern's type, so `poly :: Num a => a -> String; poly 0 = …` is
  rejected as GHC rejects it, with a note saying the pattern compares
  with `==`. Found by the 2026-10 fresh-eyes review (T3, O4, O5).
  (GHC-goldened cases `lit_pat_typed_eq`, `lit_pat_int_bounds`,
  `lit_pat_int_bounds_wrap`.)
- **A section or partial application evaluates a captured operand once,
  however often it is applied** (`filter (< maximum xs) xs` computed
  `maximum xs` per element: 5 s for 3000 elements where GHC takes
  milliseconds). GHC desugars `(op e)` as `let y = e in \x -> x op y` and
  `(e op)` as `(op) e`, and a partial application `f e` binds `e` once;
  mata-ll spelled a section's operand inside its lambda, emitted an
  argument the callee is strict in inside a partial application's closure
  body (only a lazily passed argument's suspension was hoisted out), and
  emitted a composition's sides inside the composition's closure — so
  `add (slow n)`, `(slow n `div`)`, `(`div` slow n)`, `subtract (sum xs)`
  and `add (slow n) . (* 2)` re-ran the operand per application. A section
  over an operand that is work (anything but a literal, a variable, a
  constructor or native operator over such) is now its lambda under a
  `let` binding the operand, GHC's own desugaring, and every closure
  built around a captured argument — a partial application, a `$` whose
  result is still a function, a composition's side — binds an argument
  that is work once, at closure-build time, as a memoizing suspension the
  body reads (`__force` at a strict position, raw at a lazy one). Nothing
  is evaluated earlier than before: a section or partial application over
  a bottom operand is a function value until it is applied, and the
  operand is forced the first time an application reads it; a composition
  stays lazy in both sides. Fusion, the inliner and the strict IORef
  modify splice see through the section's `let` (the splice inlines the
  operand at its one use, so `modifyIORef' r (+ f x)` keeps its flat
  form). A point-free definition over a partial application (`inc = add
  (slow 10)`), which the N-ary convention pads to its arity, is emitted
  as the saturated call `add (slow 10) _eta0` it denotes instead of a
  closure built and applied per call; such a definition still evaluates
  its operand per call, as the padding dictates (documented in
  HASKDIFF.md). Found by the 2026-10 fresh-eyes review (O7). (GHC-goldened
  case `section_operand_shared`.)
- **The runtime list primitives force exactly what GHC's definitions
  force, in GHC's order** (`take` and `zipWith` raised bottoms GHC never
  touches; a knot through `take` overflowed the stack). `take`'s
  realized-spine walk — the iterative arm that builds the prefix of an
  already-evaluated list without a Lua frame per element — treated a cons
  cell whose tail is a suspension as realized and forced up to `n` tails
  while building, where GHC's `take n (x : xs) = x : take (n - 1) xs`
  forces nothing past the cell it returns: `head (take 2 (1 : ⊥))` raised
  where GHC prints 1, and the knot `xs = 1 : ys; ys = take 3 xs` re-entered
  its own thunk (a stack overflow) where GHC prints `[1,1,1,1]`. The walk
  now decides "realized" one cell at a time, by the tail field itself: an
  unevaluated thunk ends it there and the prefix so far gets a lazy tail
  that takes the remainder on demand, exactly like a lazy cell did
  already; a plain cell or an evaluated thunk is walked as before, so a
  prefix over a realized spine costs what it cost. `zipWith` forced its
  second list before testing the first for `[]`, and its per-element step
  forced both tails before testing the first's, where GHC's `go [] _ = []`
  comes first: `length (zipWith (+) [] ⊥)` raised where GHC prints 0, and
  `zipWith (+) [1] (2 : ⊥)` raised where GHC prints `[3]`. The entry and
  the step now force the first list first and touch the second only once
  the first is a cons; the demand row stops claiming the second list
  strict. In the same audit (`drop`, `splitAt`, `takeWhile`, `length`,
  `!!`, `replicate`, `last`, `init`, `zip`, `zip3`, `zipWith3`): `splitAt`
  was the Report's `(take n xs, drop n xs)`, a lazy pair, where GHC's
  definition is strict in `n` and, for `n > 0`, in the list to WHNF (`case
  splitAt ⊥ xs of (_, _) -> 0` raises in GHC); it is now GHC's definition,
  with the pair's parts as lazy as before (`head (fst (splitAt 3 (1 : ⊥)))`
  is 1). And the list operand of `xs !! n` was evaluated as a Lua call
  argument before the index, where GHC's `xs !! n | n < 0 = …` forces the
  index and its sign check first: `⊥ !! ⊥` raised the list's bottom. The
  list is now a lazy operand of the index call (a variable travels raw, an
  expression is suspended), which forces the index, checks the sign, and
  only then the list. The other primitives already match GHC's forcing
  order. Found by the 2026-10 fresh-eyes review (L11). (GHC-goldened case
  `list_primitives_force_like_ghc`: `take` over a parameter tail, `1 : ⊥`
  and `1 : 2 : ⊥` under `head`, `length`, `sum`, `foldl'` and `show`, a
  bottom budget, the `take` knot, `zipWith` with either list `[]` against
  a bottom, `[1]` against `2 : ⊥` under `show`, `length`, `sum`, a fused
  `take` and a `map`, the `fibs` knot and a knot through `zipWith`, `zip`,
  `zip3` and `zipWith3` at the same shapes, `drop`, `splitAt` under a pair
  match and under `fst`/`snd`, `!!` with a bottom index, `takeWhile`,
  `replicate`, `last` and `init`.)
- **A fused `take` decides on its budget before anything inside it is
  evaluated** (a spent budget over a bottom source raised). List-pipeline
  fusion emits `sum`/`length`/`foldl'` over `take`/`map`/`filter` chains
  as one loop, and the loop head checked every take's budget before
  advancing the source — but the source itself (a leaf list, or a range's
  two bounds) was bound ABOVE the loop, so `sum (take n (map g ⊥))` and
  `sum (take n [lo .. 5])` with a bottom `lo` raised at `n = 0` where the
  lazy `take 0 xs` is `[]` without touching `xs`, and GHC prints 0 (the
  unfused shapes already agreed with GHC). Each budget's exhaustion check
  is now emitted once at the budget's own position, immediately after the
  budget is evaluated and before any stage function, inner budget or
  source expression inside that take is bound: `take 0 ⊥` returns the
  seed, `take 0 (map g (take ⊥ ys))` never evaluates the inner budget,
  and a bottom budget still raises first (`take ⊥ xs`) — the evaluation
  order of the lazy pipeline. The per-iteration checks at the loop top
  and after a leaf's body are unchanged. In the same seam, a map or filter
  LAMBDA whose body is a `case` with an irrefutable first pattern
  (`\x -> case x of y -> 1`) was judged strict in its parameter — the
  lambda strictness gate counted the scrutinee as forced without asking
  whether the first pattern inspects it — so the fused loop forced every
  element and `sum (map (\x -> case x of y -> 1) [⊥, 2])` raised where
  GHC prints 2; a lambda calling a `let` binder or a sibling parameter
  that shadows a module function consulted that function's demand row.
  The gate now mirrors the rule the demand analyzer applies to named
  functions: a `case` forces its scrutinee only when the first branch's
  pattern scrutinizes it, and a call through a name the lambda itself
  binds is a call of an unknown local value. Found by the 2026-10
  fresh-eyes review (L10 a and b). (GHC-goldened case
  `fuse_take_budget_first`: bottom leaf variables and range bounds under
  `sum`, `length` and `foldl'`, nested takes with either budget spent, a
  take on each side of a filter, a `1 : ⊥` source at budgets 0 and 1,
  the same shapes unfused, and case-lambdas with an irrefutable, a
  wildcard and a scrutinizing first pattern over `[⊥, 2]`, fused and
  unfused.)
- **A Lua function literal never captures more enclosing locals than the
  host allows** (LuaJIT refused to load the program). A Lua closure keeps
  every enclosing local it mentions as an upvalue, LuaJIT's parser allows
  60 per function (`LJ_MAX_UPVAL`; PUC Lua allows 255), and nothing
  counted them: the emitter budgets locals per function (the `_v` spill
  table), thunk lifting takes a suspension out of its closure only up to
  four captures, and a lambda or a thunk over a `where` group, a `let`
  group or a `do` block of more than sixty bindings — or over fifty
  bindings plus the runtime helpers it calls, which are locals of the
  chunk — captured all of them, so `luajit` failed with "function at line
  N has more than 60 upvalues" where Lua 5.5 and GHC print the value; an
  inner lambda over three hundred bindings of two enclosing scopes failed
  on Lua 5.5 as well. A last pass over the finished Lua tree
  (`codegen/upvalues.rs`) now counts, per function, the distinct
  upvalues the host's parser will need — every name resolving to a local
  of an enclosing function or of the chunk, runtime helpers included,
  and the captures a nested function passes through — and a function
  over the budget of 50 has as many captures as needed routed through a
  table of the declaring scope: the variable is replaced by a slot of the
  table at its declaration, every assignment and every read, so it stays
  one shared cell (a thunk made before the bindings it reads are assigned,
  an in-place force, a loop update all write the slot the closure reads),
  the table is declared at the start of the innermost function body or
  loop body so a loop's locals stay fresh per iteration, a parameter is
  copied into its slot at entry, and a runtime helper is copied into the
  chunk's table with only the over-budget function's mentions rewritten.
  The table local is budgeted against the host's 200 active locals, not
  the emitter's 180 (the pass runs last, so the margin is its to spend):
  a function whose 300 where bindings spilled into `_v` still gets its
  table. A function the pass cannot bring under the budget — a capture
  mentioned by a host-level fragment in its scope, or no room for the
  table — is a compile error naming the function, the count and the
  captures, never a chunk the host refuses to load.
  Every program whose functions were under the budget emits byte-identical
  Lua (bench corpus, tracker, program corpus); one case of the test corpus
  whose `main` sat at exactly 60 upvalues is routed. Found by the 2026-10
  fresh-eyes review (O11).
  (GHC-goldened cases `upvalue_budget`, `upvalue_budget_shared`,
  `upvalue_budget_past_hosts`: a lambda over 70 where bindings, a do block
  of 64 binds under `mapM_`, a lazily consumed list of 64 where bindings,
  a lambda over 65 let bindings, a thunk over 70 let bindings declared
  after and before them, the 49/50 budget boundary; 61 ST let bindings
  with in-place forces, an inner lambda over 61 grandparent bindings, 50
  bindings plus show and string helpers, 55 parameters; 130 bindings and
  an inner lambda over 300 bindings of two scopes; `upvalue_budget_spilled`:
  an applied lambda, a mapped lambda and a thunk over 300 where/let
  bindings of one function.)
- **A pattern that forces its scrutinee forces it in the clause condition,
  at its left-to-right position, whether or not it tests or binds
  anything** (a silent value where GHC raises). Forcing rode on a
  pattern's tests and on its bindings: a multi-constructor tag, a
  literal, `Just` and `(:)` push a test that reads the forced scrutinee,
  and a bound field's path forces the containers it indexes through, but
  a tuple, a single-constructor record or a LuaDict record pushes no
  test, and a path nothing reads is never evaluated. A wildcard-only
  tuple or record under a test, and a tuple whose bindings sat behind a
  later failing column, were therefore never forced: `g (Just (_, _)) =
  5; g Nothing = 0` printed 5 for `g (Just ⊥)`, `f2 True _ _ = 1; f2 _
  (a, b) True = a; f2 _ _ _ = 0` printed 0 for `f2 False ⊥ False`, and `h
  (P _ _ : _)` on `[⊥]`, `k (_, (_, _))` on `(1, ⊥)` and `case (b, t) of
  (True, _) -> 1; (_, (_, _)) -> 2` on an undefined `t` all returned
  where GHC raises. One rule now, in the one condition builder every
  match emitter consumes (the clause chain, the guarded block and the
  value-position `case` — hence also a comprehension generator, a lambda
  pattern and a do-bind pattern): a forcing pattern that tests nothing
  beneath it contributes its force to the condition as an always-true
  conjunct — `__force(path)` itself, whose value is the table the pattern
  destructures — at its position in the chain; a pattern with a test
  beneath it is forced by that test, and a trailing force of a pattern
  that binds a variable is left to its binding statement, which runs
  next. The `and` chain alone therefore reproduces GHC's match order: a
  column failing to the left still short-circuits the forces to its
  right, a forcing pattern with no bindings diverges on ⊥, and a tuple
  nested under a later failing column is forced before that column is
  tried. The chain-split rebind no longer has to exclude a tuple or
  record column, so such a column scrutinized only by later clauses is
  forced once at the split. Newtype patterns (erased before codegen),
  `let`/`where` pattern bindings and an unforced `case` binder stay
  lazy, and a column already delivered in WHNF (entry-forced,
  site-forced, a where-local parameter, a chain-split rebind, a forced
  `case` scrutinee) gains no second force. The tracker and the program
  corpus are byte-identical; in the bench corpus only the derived JSON
  encoder's `((k, v) : [])` clause changes, forcing the head pair before
  it tests the tail (ratios unchanged); across the case corpus 14 files
  change by that shape alone, one where-local tuple column is now forced
  once at the chain split, and one single-constructor existential
  wildcard is forced before the `Just`/`Nothing` test beside it. Found
  by the 2026-10 fresh-eyes review (O6).
  (GHC-goldened case `pattern_forces_without_tests`: the five shapes of
  the report, wildcard-only tuple, record and newtype columns,
  tuple-in-Just, tuple-in-cons and record-in-tuple, an unused tuple
  binding, a tuple column left of a failing column with and without a
  failing column to its own left, the same in a where-local group, a
  guarded clause, a value-position case, a comprehension generator, a
  lambda, a do-bind and a `let`/`where` pattern binding.)
- **An operand the emitted code reads itself is delivered in WHNF by the
  emitter** (crash, and a silent wrong value, where GHC returns the right
  one). A bind-chain `v <- readSTArray arr i` is spelled inline at its
  site — `local v = arr[i + 1]` and a thunk arm — so the emitted code
  indexes the array and adds to the index itself. Both operands were
  built by the strict-position rule, which passes a bare variable raw on
  the contract that the CALLEE forces the position on every path; the
  inline read has no callee. An ordinary ST loop `sumArr arr i acc = do
  { n <- stArrayLength arr; if i >= n then pure acc else do { v <-
  readSTArray arr i; sumArr arr (i + 1) (acc + v) } }` passed its next
  index as a suspension and raised "attempt to perform arithmetic on a
  table value" where GHC prints the sum; a lazy handle (`let arr = pick
  (length [()] > 5) a a`) was indexed as the thunk table and the read
  returned its evaluated marker (`False` where GHC prints `True`); the
  same for an index from a lazy parameter, a lazy let, a record field or
  a list element. One rule now: an operand the emitted code reads itself
  is delivered in WHNF by the emitter (`site_forced_arg_ast`, raw where
  the emission already proves it, under one `__force` otherwise); the raw
  bare-variable shortcut stays for a callee that forces — the fused
  `__mll_st_*`/`__mll_ioref_*` runtime calls, the `__mll_st_read` helper
  the non-duplicable shapes keep, the fused `hmLookup` case's
  `__mll_hm_slot`, all of which force their operands themselves and are
  unchanged. A non-concrete LOCAL operand (the loop's handle on every
  iteration: an action builder's parameters have no run-time strictness
  row) is forced in place once (`arr = __force(arr)`) and read bare for
  the rest of its bind chain, rather than once per read; thunklift knows
  that assignment leaves the variable's value unchanged and keeps lifting
  suspensions over it. Every program whose reads had proven operands is
  byte-identical in those reads (an inlined index function's arithmetic
  is proven by the WHNF mirror of the previous entry); the tracker's
  mixer loop forces its handle once per channel-frame where it read it
  raw. Found by the 2026-10 fresh-eyes review (L9).
  (GHC-goldened case `st_inline_read_lazy_operands`: the loop with a lazy
  and with a `seq`-forced index, a lazy index from a let, a parameter, a
  record field, a list element and a list pattern, a lazy handle from an
  if, a case, a let, a function returning one of two handles and a lazy
  parameter, writeSTArray/modifySTArray and the IORef operations with the
  same lazy operands; case `hm_lookup_lazy_operands`: the fused lookup
  with a lazy key and a lazy map.)
- **The WHNF mirror claims an inlined call by its substituted body**
  (a redundant force; no observable change). `expr_yields_whnf`, the
  predicate that mirrors which emissions already yield WHNF, declined
  every call of an inline candidate — the call re-emits the candidate's
  body, so the result is not a function return, and the mirror had no
  way to judge the body — so a value-position consumer (an operator
  operand, a list index, a scrutinee, a strict primitive argument)
  wrapped the inlined emission in a `__force` it did not need:
  `boxStart r c = 3 * (r `div` 3) + c `div` 3` indexing a row became
  `__force((3 * …) + …)`, a one-line concatenation helper
  `__force(… .. …)`. The inliner's decision now lives in one gate
  (`inline_plan`: the arity and sharing check, the relocation check, the
  capture check, the substitution), read by the emitter and by the
  mirror alike, and the mirror's claim for a call the gate takes is the
  claim of the substituted body — by construction the expression the
  emitter emits, so the two cannot judge a site differently. The
  refutation build checks every retained claim at run time across the
  corpus. 146 of the 554 corpus programs lose forces (3,594 `__force`
  occurrences on the changed lines become 1,479; no suspension changes
  between its closure and carrier forms); the tracker's hot loops are
  byte-identical and the canary unchanged. Found while fixing the
  2026-10 review's L9.
- **A callee's strictness row applies to a call only when the call
  saturates the row** (crash where GHC returns a value). The demand
  analysis propagates strictness across calls: a call of a function with
  a known row demands the arguments in the row's strict positions. The
  row was zipped with whatever arguments the call supplied, with no check
  that the call saturates it — but a row says what the callee forces when
  it RUNS, and a partial application builds a closure and runs nothing:
  `g a b = a + b; f x = seq (g x) 1` was judged strict in `x`, the entry
  force (or the call site, through the shared convention row) evaluated
  `x`, and `f (error "boom")` raised where GHC prints 1. The same zip ran
  for a specialized call (`gn :: Num a => …` at `Int`), a dictionary-
  passing call, a class method, a where-local function's row and a
  where-local group's captured demand, and for the structured rows that
  decide strict `let`/`where` bindings. One predicate now gates every row
  consumer in the analysis — the boolean rows, the structured rows and
  the captured-demand sets alike, inside the one helper each family of
  call arms shares — so a row contributes only when the call supplies at
  least as many arguments as the row has positions; an over-saturated
  call still applies the row to its own positions, and the meet of
  same-named rows keeps the longer arity so the gate reads it. The code
  generator's partial-application closures were already lazy at build
  time (an argument in a strict position is evaluated inside the closure,
  when it is invoked); the bench, program and case corpora are
  byte-identical. The precision cost is a partial application the body
  saturates later (`case g x of k -> k 1`, `apply (g x)`): the analysis
  does not model call demands on function values, so such an argument
  now stays a thunk. Found by the 2026-10 fresh-eyes review (L8).
  (GHC-goldened case `partial_application_rows`: a partial application
  under `seq`, under `$!`, bound by `let` and `where`, stored in a data
  field, passed to a function that never calls it, returned from an
  eta-padded function, of a where-local and a let-bound function, of a
  specialized constrained function, of a class method, through
  dictionary passing from an existential, through a point-free
  composition; the saturated twin of each, an over-saturated call, a
  partial application whose argument another use demands.)
- **A clause's eta padding is applied by the clause's result alone**
  (crash). A function with fewer patterns than arrows and a function-valued
  body is emitted with padding parameters its clause result is applied to
  (the N-ary convention, G9). The padding travelled as emitter state that
  the first match emitted inside the clause consumed, and a clause's where
  group is emitted before its result: a where VALUE whose right-hand side
  is a guarded `case` applied the padding to every branch of that case —
  `f (a, b) = \x -> x + c where c = case a of n | n > 0 -> n * b |
  otherwise -> b` raised "attempt to call a number value" where GHC prints
  16, in a destructuring single clause and a multi-clause function alike
  (a plain-parameter clause was unaffected: it applies its result inline).
  The padding is now an argument of the match emitter, handed to the
  clause/guard result emission alone; nothing else emitted inside the
  clause — the where group, a nested `case` in the body, a lambda, a guard
  condition — can observe it, and the hand-written save/restore around
  where-local function groups and the sub-generator's clear are gone with
  the state they guarded. Every program without such a where value is
  byte-identical. The demand analysis's padded view of such a function
  padded only its plain clauses, so a guarded clause beside a plain one
  (`f (Just a) | a > 5 = \x -> x * a | otherwise = \x -> x + a; f
  Nothing = \x -> x`) was one pattern short in the analysis — a
  debug-build assertion, and in a release build a strictness row sized
  from whichever clause came first; the view now pads every clause and
  applies each guard result to the padding, as the emitter does. Found
  while fixing the where-group emission.
  (GHC-goldened case `eta_where_value`: a where value whose RHS is a
  guarded case, a plain case, an if, a lambda with a guarded case, a call
  of a where-local function with guards, a function-valued case applied in
  the body, a case used lazily, an action, under padding of one and two
  parameters, in a destructuring single clause, a multi-clause function, a
  guarded clause, a where-local group that is itself padded, an IO body; a
  nested case in the clause body; the same shapes without padding.)
- **A multi-clause function forces only the columns GHC's left-to-right
  match would force** (crash where GHC returns a value). Every column the
  FIRST clause scrutinized was forced at entry — or, when every call site
  was visible, by the call site — on the reasoning that the first clause
  is tried on every call. But a clause tries its columns left to right
  and is abandoned at the first column that fails, so a column to the
  right of a failing one is never forced: `f (x : _) (y : _) = x + y;
  f _ _ = 0` raised "boom" on `f [] (error "boom")` where GHC prints 0;
  `h 0 0 = 1; h _ _ = 2` raised on `h 1 undefined` (GHC 2); the
  Prelude's `zip3`, `zipWith3`, `(<*>)` and `liftA2` at `Maybe` and
  `Either` had the same shape (`length (zip3 [] [] undefined)` raised, GHC
  0; `Nothing <*> undefined` raised, GHC `Nothing`), and a where-local
  group followed the same rule. An entry force now stands on the first
  clause's columns only up to and including its first column that can
  fail (a variable, tuple, single-constructor record or newtype column
  cannot fail — it is matched or diverged on — so a force behind one
  stays); the demand row still proves a column every clause body forces;
  every other scrutinized column is forced inside the clause condition in
  column order, exactly as a column only a later clause scrutinizes
  already was, and bound raw. One predicate decides it for the module-
  level convention row — which the call sites read, so a site no longer
  evaluates such an argument either — and for where-local groups. The
  bench corpus is byte-identical; a function whose first clause has two or
  more columns that can fail forces the later ones per use inside the
  match instead of once at entry, and its call sites suspend those
  arguments. Found by the 2026-10 fresh-eyes review (L7). (GHC-goldened
  case `first_clause_column_order`: the report's four shapes, three
  columns with the refutable column first, middle and last and every pair
  of them, a literal column, a variable column scrutinized only by the
  second clause, a where-local group, a body-strict pair, a tuple column
  left of a cons, as- and nested patterns on the right, guards, an
  instance method, an IO body, `zip3`/`zipWith3`/`(<*>)` at `Maybe` and
  `Either`, a partial application.)
- **A binder's concreteness claim is a property of that binding alone**
  (silent wrong output and crashes). Codegen tracks which Lua locals are
  known to hold a value rather than a thunk by NAME, and a binder whose
  source was not a value left a same-named enclosing claim standing, so an
  inner binder named like a concrete outer one — a case or clause pattern
  variable under a strict parameter (`k x ys = … case ys of (x : _) -> if
  x == 7 …` printed `other` where GHC prints `seven`), a record matched
  with its own field names (`describe (P name age) = … age + 1` raised
  "attempt to perform arithmetic on a table value"), a comprehension
  generator, where-local clause or tuple-pattern lambda binder named like
  a top-level function, a nested where-group's parameter, a guarded
  `case` nested in another's branch — was read without its `__force`.
  Every binder is now introduced through one helper that withdraws any
  claim for the name, and each binding site states its own claim exactly
  where its source proves a value; the hand-written save/restore and
  remove dances that guarded a few sites are gone. The fused
  `case hmLookup … of Just v` emission also let its binder's claim outlive
  the branch. A concrete inner binder over a lazy outer name keeps its
  bare reads (its emission is byte-identical to a fresh name's); the
  bench, program and test corpora are byte-identical apart from the
  forces gained at inherited-name binders. Found by the 2026-10
  fresh-eyes review (L5). (GHC-goldened cases `shadow_concrete_binders`:
  case alternatives in value and action position, guarded cases, top-level
  and where-local clause patterns, do-let function groups, variable and
  pattern lambdas, let patterns and values, where values, do-binds and
  do-pattern binds, comprehension generators and lets, pattern guards,
  as- and nested patterns, fused `foldl'`/`sum`/`length` loops, each with
  binders named like a strict parameter, a top-level function, a record
  field selector, a where-bound function, a strict let and a do-bound
  variable; `shadow_lazy_outer`: the other direction, with the emission
  twin test in codegen_shape.rs.)
- **A clause's where group is emitted once, after the clause's pattern
  bindings** (crash and silent wrong output). A single-clause function
  with a destructuring pattern — a tuple, constructor, record, list,
  nested or as-pattern — emitted its `where` group twice: once in the
  function arm, before any pattern variable was a Lua local, and again
  in the clause-intro path after the bindings (the second copy was bare
  assignments, since the first had already declared the names). An eager
  where value in the first copy read the pattern variables as nil
  globals — `f (a, b) = a + b + c where c = a * 10` raised "attempt to
  perform arithmetic on a nil value"; a lazy value survived only because
  the second thunk overwrote the first; every
  where function was emitted and registered twice. The group now has one
  owner: the emitter that has just bound the clause's pattern variables
  (the clause-intro path for every destructuring or multi-clause clause,
  the all-simple arm for plain parameters, the value arms for a CAF or
  IO action). Emitted Lua is byte-identical for every program whose
  group was not double-emitted; for the others the first copy is gone.
  Found while fixing the 2026-10 review's L5. (GHC-goldened case
  `where_after_patterns`: tuple, constructor, record, list, nested and
  as-patterns with a strict, lazy, exact-first-force and shadowing where
  value, a where function reading a pattern variable and a mutually
  recursive pair; the same with guards, eta padding, a nested group, an
  IO body and a CAF.)
- **A first-class operator is the value of whatever the operator denotes**
  (silent wrong output and crashes). An operator in parentheses used as a
  value — `zipWith (^) xs ns`, `foldr (<+>) 0 xs`, `(=<<) f m` — was
  handed to codegen's operator-lambda fallback unless it was a class
  method, and that fallback emitted the spelling as a Lua binary operator:
  `(^)` became Lua's float power (`zipWith (^) [3 :: Int, 7] [39, 22]`
  printed `[4052555153018976256,…]` where GHC prints
  `[4052555153018976267,…]`, and `(^) 2 100 :: Integer` raised "attempt to
  perform arithmetic on a table value"), and a user operator or one of the
  Prelude's source-defined operators (`($!)`, `(=<<)`, `(<$)`) made the
  emitted Lua fail to load (`unexpected symbol near '+'`). The
  monomorphizer now decides every first-class operator in one place
  (`opfunc_value`): an ordinary function — a user operator, a Prelude
  source operator, an imported one — is the function itself at the
  instantiated type, so it specializes, widens its arity and takes the
  dictionary fallback exactly as the prefix spelling does; a class method
  is dispatched like an infix use; only the operators codegen lowers
  itself (`++`, `!!`, `:`, `$`, `.`, `>>=`, `>>`, the integer division
  wrappers, the Lua-native set) keep their lowering, and the operator
  lambda refuses any other spelling. Each lowered value also returns a
  value in WHNF: `foldr (++) [] [[1], []]` crashed in `__mll_head` because
  the first-class `(++)` returned the suspended next step itself when its
  left list was empty — GHC prints `[1]`. Found by the 2026-10 fresh-eyes
  review (M5, T8). (GHC-goldened case `first_class_operators`: `(^)` at
  Int, Number and Integer in prefix, first-class, `zipWith` and fold
  positions; `(++)` with empty and nested lists; `(:)`, `(!!)`, `($)`,
  `(.)`, `(>>=)`, `(>>)` at list, Maybe and IO; `($!)`, `(=<<)`, `(<$)`,
  `(<$>)`, `(<*>)`; a user operator through `foldr`, `zipWith`, `map`, a
  partial application, a data field and a returned function; a user
  class-method operator; an imported operator; a constrained operator at
  21 types, past the specialization cap, and at a widened arity.)
- **A `where`-bound function named `seq`, used in backtick form, keeps an
  operand it ignores unevaluated** (silent wrong output). `x \`seq\` y
  where seq _ b = b` applied to `error "boom"` raised where GHC returns
  `b`: the demand analyses recognize `seq` by spelling and guarded that
  with a shadow check that exempted a where-bound function (its own
  strictness row is the intended lookup), so the builtin's rule — force
  the first operand — was applied to the local. `seq` is now a claimed
  spelling like `div`, `mod`, `quot` and `rem` (`names::RUNTIME_RENAMES`):
  import resolution respells a local binder of that name, so after
  resolution `seq` denotes the primitive in every scope and no per-pass
  shadow check decides it. 2026-10 fresh-eyes review (O3, N2, N3): the
  `div`/`mod`/`quot`/`rem` shapes — a backtick local folded as the
  builtin, treated as strict in both operands, or an inlined body's
  builtin rerouted to a call-site local — were closed by the module
  resolver's respelling of claimed binders (the one-scope-per-module and
  one-Lua-name-per-name changes) and are pinned with the `seq` shapes in
  the GHC-goldened case `backtick_local_operators`.
- **A dictionary for a concrete type is decided after the specialization
  fixpoint, so it never names a method that later switched to dictionary
  passing** (crash). Past the cap a call site builds a dictionary table for
  each concrete type it passes (`print (Box v)` at 21 types under
  `instance Show a => Show (Box a)`); each table was built — and its
  method entries resolved to specializations — at the moment the call
  site was rewritten, and the 18th such table tripped the cap of the
  instance method itself, which purged those specializations and
  switched the method to dictionary passing. The purge rewrite then
  renamed the entries of the earlier tables to the method's original — by
  then its dictionary form, taking a context dictionary first — so every
  call through such a table had its arguments shifted by one ("attempt to
  index a nil value (local '_arg1')" on the first line; GHC prints all 21).
  A dictionary for a concrete type is now a placeholder until the
  monomorphizer's fixpoint is final, and every such dictionary is decided
  in one place from the final set of dictionary-passing functions: a
  static table where the instance method is specialized, the instance's
  composed dictionary form where it is dictionary-passing. The same name
  freeze broke the structural threads (a list, Maybe or tuple equality,
  show or compare carries its element function by name, which no call-site
  rewrite reaches): `[Box 1] == [Box 1]` after `==` at `Box` tripped handed
  the element where the dictionary was expected. A dictionary-passing
  method at a concrete type now resolves to a stub of that type — the name
  its specialization had or would have had, passing the dictionaries — and
  a purged copy keeps its name as that stub (or as itself, where it was
  already emitted), so a reference made before the trip stays right in
  every position. Found by the 2026-10 fresh-eyes review (T13).
- **A two-variable instance context reads each variable's own
  dictionary** (crash / silent wrong output). The dictionary form of
  `instance (Show a, Show b) => Show (Pair a b)` keyed its evidence by the
  variables as the instance head spells them, while the method's body
  carries the checker's own spellings (and a synthesized class-default
  method its instantiation's), so a use at `b` missed the table and fell to
  the first dictionary of the class: `show (Pair 1 "a")` through a
  dictionary showed `"a"` with `Int`'s show ("attempt to mod a 'string'
  with a 'number'"; GHC prints `Pair 1 "a"`). The dictionary form now names
  each constraint after the variable as the body spells it. Found while
  goldening T13.
- **A polymorphic function past the specialization cap keeps a copy per
  arrow shape, so a use that widens its arity still has code of its
  arity** (crash / silent wrong output). Past the cap — 17 specializations;
  the 18th distinct instantiation trips it — a constraint-free function
  fell back to its one generic copy and a constrained one to its one
  dictionary form, each emitted with the declared type's arrow count of
  parameters. A use that instantiates a result type variable to a function
  type (`apply (\x y -> x + y) 1 2` against `apply :: (a -> b) -> a -> b`)
  passes more arguments than that, and the body applies its function-typed
  parameter with fewer: `f x` called the two-parameter lambda with one
  argument ("attempt to perform arithmetic on a nil value"; GHC: `3`). The
  widening copies the shared prelude builtins always had (`const inc "x"
  3`) were purged with everything else at the trip. Now a widening use of a
  function past the cap gets a copy keyed by the use's arrow shape — one
  per shape, not per type, so the copies cannot climb toward the cap again:
  an ordinary specialization of a constraint-free function, a
  dictionary-passing copy of a constrained one (`applyS :: Show a => (a ->
  b) -> a -> b` at `b := Int -> Int`, used from `main` or from inside
  another dictionary-form body) — and the uses specialized before the trip
  are redirected to it rather than to the generic copy. A constraint-free
  function past the cap is no longer treated as dictionary-passing at all:
  its generic copy is an ordinary caller, so its calls into dictionary-form
  functions get their dictionaries (`wrap _ _ = describe 1` with both past
  the cap crashed with "attempt to index a number value (local
  '__dict1_Show')"). A dictionary-passing call reached from a specialized
  body matches its argument and result types with type families reduced
  (`from x :: Rep T` bound the instance's variables to the wrong pieces,
  and a `genericToJSON` past the cap failed to compile: "cannot build the
  'Datatype' dictionary for type 'T'"). What has no fallback —
  more than 17 distinct widening shapes of one function, which only a
  polymorphic recursion returning a function at every level produces — is a
  compile error naming the mechanism, instead of the generic copy silently
  taking arguments it has no parameters for. The documentation now states
  the cap as the code counts it: 17 copies are kept and the 18th distinct
  instantiation trips (the constant is 16; the trip counts strictly more).
  Found by the 2026-10 fresh-eyes review (T11). (GHC-goldened case
  `spec_limit_arity_widening`.)

- **A HashMap key is encoded by its type's `Hashable` evidence in every
  body, so a map written by a dictionary-passing body is read by a
  specialized one and the other way round** (silent wrong output /
  crash). A `Hashable`-constrained function the monomorphizer compiles
  with dictionary passing — the `Data.Map`/`Data.Set` wrappers once a
  program uses them at more than 17 key types, a function over an
  existential key — sent its `hm*` operations to a runtime family that
  guessed the key's flavor per call and encoded a table key with a
  TYPE-ERASED walk over its raw slots. That encoding agreed with the
  typed one (which a specialized body threads per key type) for tuples
  of scalars only: a cons cell became `(head,(tail…))`, `Just x` became
  `(x)`, `[]`, `Nothing` and a missing trailing slot were all nil. So
  `M.lookup (Just 7)` on a map a dictionary-form `M.insert` had written
  was `Nothing` (GHC: `Just "just"`), `M.member` was `False`, `M.delete`
  deleted nothing, `[5]` and `(1, Just 2)` keys missed the same way, and
  a list key with an unforced tail — every list literal of two or more
  elements, every `map`/range/`++` result — crashed with "bad argument
  #2 to 'format' (number expected, got function)", the generator slot
  of the lazy cons cell reaching the scalar encoder (H2, H3). `Hashable`
  now carries the key type's evidence as two compiler-internal methods
  (`__hashKey`, the encoder, and `__hashCompare`, the key order): the
  scalar instances map them to the runtime scalar encoder and the
  type's `compare`, the structural shapes compose them over the
  elements' dictionaries exactly as the `Eq`/`Ord`/`Show` dictionaries
  of a list, tuple or `Maybe` are composed, and an `hm*` operation at a
  key type that needs evidence takes the operation's dictionary form
  over the dictionary in scope (the parameter, a captured existential
  dictionary, or a composed one) — the same decision `dispatch_method`
  makes for a class method, now made once for `hm*` by `hm_op_use` in
  the main walk and the dictionary rewrite alike. The flavor is one rule
  in the runtime: the scalar encoder means the scalar store, byte for
  byte the path a specialized body takes; any other encoder means the
  encoded store with that typed encoder. Every write also stamps the
  key compare on the map handle, so `hmKeys`/`hmValues`/`hmToList` read
  the order off the map and need no evidence at all — `Data.Map.keys`
  needs none in GHC either, and an unconstrained wrapper past the
  limit enumerates a structural-key map correctly where the erased
  comparator could not. The type-erased encoder and the guessing runtime
  family are gone. A program's own `instance Hashable T` — accepted
  silently before, a method-less instance whose keys the runtime hashed
  by table identity — is now a compile-time error that names the key
  types and explains what the class is. GHC-goldened cases
  `hashmap_dict_form_writer` (dictionary-form `M.insert`, specialized
  readers, every key shape: scalars, lists literal and lazily built,
  nested lists, `Maybe`, nested `Maybe`, tuples, tuples of `Maybe`,
  lists of strings), `hashmap_dict_form_reader` (specialized writers,
  dictionary-form `M.lookup`/`M.member`/`M.delete`),
  `hashmap_dict_form_body` (a `Hashable k =>` body in dictionary form
  with composed `(k, Maybe k)` and `[k]` dictionaries, an existential
  key) and `hashset_dict_form` (`Data.Set` likewise), plus
  `hashmap_dict_form_builtins` (the `hm*` builtins themselves, pinned
  from a containers twin). Found by the 2026-10 fresh-eyes review (H2,
  H3).
- **A nested existential pattern binds each captured dictionary to its own
  constructor's hidden type** (silent wrong output / crash). The checker
  names every existential skolem after its constructor's type variable,
  and the monomorphizer found the skolem a constructor pattern's hidden
  dictionary binder answers for by scanning the sub-patterns for a skolem
  of that NAME, first occurrence wins; an existential pattern nested in
  one of the fields, over a same-named variable, contributed its own
  skolem first (`data A = forall a. Show a => A a`, `data B = forall a.
  Eq a => B A a a`, pattern `B (A y) p q`), so B's `Eq` dictionary was
  recorded for y's type, `p == q` found no evidence and fell to the
  type-erased comparison — `False` for two equal values (GHC: `True`),
  and `p < q` under an `Ord` context died with "attempt to compare two
  table values". The same pattern with the fields reordered (`C a a A`)
  was correct, because its own skolem came first. The checker now records
  the skolems it mints on the constructor pattern node (`TPattern::
  Constructor::skolems`, one (variable, id) pair per existential variable)
  and the monomorphizer binds each capture to the pattern's OWN skolem,
  in the main walk and in the dictionary rewrite passes alike; the
  name-based scan is gone. GHC-goldened case `existential_nested_dicts`
  (the nested existential before, after, between and twice beside the
  own fields; an own field under `Just`, a tuple and a nested
  existential's ordinary field; wildcard, as-pattern and parenthesized
  own fields; both contexts in one body; an existential inside an
  existential's field; the Ord superclass; a case alternative, a lambda
  and a dictionary-passing body). Found by the 2026-10 fresh-eyes review
  (T6).
- **Every form of a class-method use dispatches through evidence in the
  dictionary-passing fallback** (silent wrong output / crash / rejection).
  A function the monomorphizer compiles with dictionary passing (past the
  specialization limit, polymorphically recursive, or called at an
  existential type) had a second implementation of method dispatch, and
  each syntactic form of a method use had its own copy of the decision;
  each copy missed cases, so a use whose class-variable binding still
  contained a type variable or an existential skolem fell to a
  type-erased or native lowering. Structural operators over a polymorphic
  element — `[x] == [y]`, `(x, 1) == (y, 1)`, `Just x == Just y`, `[x] <
  [y]` — resolved to the shape's implementation with Lua's `==` for the
  element (`eqL 20 () (W 2) (W 4)` printed `False` for GHC's `True`; `[x]
  < [y]` printed `True` for `False`), inside such a body and at an
  existential type alike, while the named forms `compare [x] [y]`,
  `compare (Just x) (Just y)` and `max`/`min` were rejected ("cannot build
  the 'Ord' dictionary for type '[a]'") because only Eq and Show had
  composed dictionaries for the container shapes; a first-class operator
  (`zipWith (==) xs ys`, `foldr (+) 0 xs`, `map (+ 1)`) kept the native
  Lua operator (`[False,False]` for `[True,False]`; "attempt to perform
  arithmetic on a table value" at a user Num type); prefix negation `-x`
  was emitted as Lua's unary minus (the same crash; `W (W (-5))` through
  `instance Num a => Num (W a)`); a numeric literal at an existential type
  stayed a machine number (`show (x + 1)` on a packed Integer: "attempt
  to get length of a number value"); and an operator whose class variable
  sits in the right operand (`2 *. x` for `(*.) :: Int -> a -> a`) was
  never rewritten (nil call), because the rewrite tested the left
  operand's type. One decision, `dispatch_method`, now serves every form
  in both passes — a named use, an infix operator on either operand, a
  first-class operator or section, prefix negation, an overloaded
  literal: a fully concrete binding (or one whose instance demands
  nothing of its variable parts, `ST s`, `Either e`) lowers natively or
  to its specialization exactly as before; any other binding goes through
  evidence — the dictionary parameter, the captured existential
  dictionary, or a dictionary composed from them — wherever evidence is
  in scope, and the Ord container shapes (list, Maybe, tuple) now have
  the same composed dictionary Eq and Show had (`compare` threaded
  through the runtime helpers, the operators and `max`/`min` as GHC's
  defaults over it). Two dictionary gaps found by the earlier items in
  this round are closed with it: the builtin IO/LuaIO/ST Monad
  dictionary had no `>>=`/`>>` (their bind is codegen's inline chain;
  `twice :: Monad m => …` at IO past the limit died with "attempt to call
  a nil value (field '_usr_gt__gt__eq_')"), so a dictionary entry for them
  is now the first-class operator's value; and a `Traversable t =>` body
  at list or Maybe called the undefined name `list_traverse`, because
  `traverse` carries a constraint of its own (`Applicative f`) whose
  dictionary nobody passed — a method's own constraints now give its
  dictionary entry leading dictionary parameters (the instance's
  dictionary form takes them after the context's), and every
  dictionary-routed use applies the entry to the dictionaries for the
  method's own variables at that use. A unit test checks that every
  method implementation a builtin instance registers is a definition.
  GHC-goldened case `dict_dispatch_forms` (each form on the specialized
  path, under polymorphic recursion and at an existential type; nested
  shapes; Monad at IO, ST, Maybe and list; Traversable and Foldable at
  list and Maybe; `mapM` under both). SPEC.md and COMPILER.md describe
  the decision; HASKDIFF.md's fallback gaps drop the forms. Found by the
  2026-10 fresh-eyes review (T5, X1, X2, L14).
- **A derived instance of a parameterized type has a dictionary form, and
  a phantom parameter demands no instance** (silent wrong output / crash
  / rejection). `deriving` registered its instance without a context,
  and only the solver knew the rule "every type argument needs the
  class"; the monomorphizer composes a dictionary from a parameterized
  instance only when it has a context, so a derived `Show (Box a)` fell
  to the generic derived function whose field methods are the
  type-erased runtime ones. Past the specialization limit every direct
  caller got that function: `show (Box Red)` printed `Box 1` at 18 list
  depths (GHC: `Box Red`, `Box [Red]`, …), and with 20 unrelated element
  types `Box ()` printed `Box Nothing`, `Box LT` printed `Box 1`, `Box
  (Left 1)` printed `Box (1,1)`, `Box (Box Green)` printed `Box (2)`.
  Inside a dictionary-passing body (past the limit, polymorphically
  recursive, or called at an existential type) `show (Box x)` at a type
  with a written Show printed `Box (2)` for GHC's `Box W2!`, `compare
  (Box x) (Box y)` crashed on a nil `compare`, and `showDeep` over `Deep
  (Box a)` printed `Box (3)` for `Box (Box 3)`. The same missing context
  rejected `data Tagged t = Tagged Int deriving (Show, Eq, Ord)` at
  `Tagged Meters` with "No instance for 'Show (Tagged Meters)'", which
  GHC accepts (the derived context covers only the parameters that occur
  in field types). Every derive now records GHC's derived context (`C a`
  for each type parameter that occurs in a field type, nothing for a
  phantom one; empty for Enum, Functor and Generic) on the instance and
  as its method functions' declared context — the one rule, read by the
  solver like a written context and by the monomorphizer to build the
  instance's dictionary form, the same path `instance Show a => Show
  (Box a)` takes. Two consequences of the same change: the derived
  relational operators and `max`/`min` call the class method `compare`
  (GHC's default bodies) instead of the mangled `compare` function by
  name, so the dictionary form reads it from the composed dictionary; and
  a derived `Bounded` of a single-constructor product is typed at the
  applied type (`P a`, not the bare `P`), so `minBound :: P Bool` is `P
  False False` (it printed `P Nothing Nothing`). GHC-goldened case
  `derived_dictform` (18 depths and 20 element types through derived
  Show, Eq and Ord past the limit; show/compare/max/min of a derived type
  in a dictionary-passing body, at an existential type and under
  polymorphic recursion; nested derived types, fields under a list and a
  Maybe, a record, a phantom parameter, a derived Bounded product, a
  parameterized derived enumeration). SPEC.md's polymorphic-recursion
  section, HASKDIFF.md's fallback gaps and COMPILER.md describe the
  registration. Found by the 2026-10 fresh-eyes review (T2).
- **A superclass method used under a subclass constraint reads its
  dictionary in the dictionary-passing fallback** (silent wrong output /
  crash). A function the monomorphizer compiles with dictionary passing
  (past the specialization limit, polymorphically recursive, or called
  at an existential type) took one dictionary per DECLARED constraint.
  The typechecker discharges `Eq a` from a declared `Ord a` by
  entailment, which leaves no runtime evidence, so `x == y` in `same ::
  Ord a => a -> a -> Bool` reached codegen as a raw operator — Lua's
  `==`, table identity: `same` at 18 list depths printed `True` then
  seventeen `False`s (GHC: eighteen `True`s), `same (W 2) (W 4)` with a
  `mod 2` equality printed `False` once an existential call put it in
  the fallback, `show x` under `class Show a => Named a` fell to the
  type-erased runtime show (`(7)` for `W 7`), and `fmap`/`pure` under
  `Monad m` crashed ("attempt to call a nil value"). Every constraint
  list a dictionary convention is built from is now the superclass
  closure of the declared context, computed by one function
  (`superclass_closure`): a dictionary-passing function's parameters
  (`Ord a` takes `__dict1_Ord, __dict2_Eq`; `Monad m` takes Monad,
  Applicative, Functor), the dictionary arguments at every call site, a
  context instance's dictionary form (`instance Ord a => Ord (Box a)`
  using `==` closes over the `Eq a` dictionary too), and a constrained
  existential constructor's hidden fields (which already expanded
  superclasses, now through the same function). A superclass that is
  also declared explicitly keeps its first position, so `(Eq a, Ord a)`
  and `(Ord a, Eq a)` each take exactly one `Eq` and one `Ord`
  dictionary. GHC-goldened case `dict_superclass_closure` (Eq under Ord
  past the limit and at an existential type, Show under a user class,
  a two-level user chain, two superclasses, explicit duplicates in both
  orders, the builtin containers' Eq, Functor/Applicative under Monad,
  the Eq step inside a context instance's dictionary form, the Integral
  and Fractional chains). SPEC.md, HASKDIFF.md and COMPILER.md describe
  the convention. Found by the 2026-10 fresh-eyes review (T1).
- **Two constraints of one class get two dictionary parameters in the
  dictionary-passing fallback** (silent wrong output / crash). A
  function the monomorphizer compiles with dictionary passing (past the
  specialization limit, polymorphically recursive, or called at an
  existential type) took one dictionary parameter per constraint, each
  named `__dict_` plus the class: under `(Show a, Show b)` both were
  `__dict_Show`, the second shadowed the first in Lua, and both `show`s
  read the second dictionary — `both 20 () A B` printed `B/B` for GHC's
  `A/B`, and `both 20 () (1 :: Int) "s"` crashed ("attempt to get length
  of a number value") applying the String `show` to the Int. The
  parameter is now named by the constraint's position and class
  (`__dict1_Show`, `__dict2_Show`), and one function of the
  monomorphizer mints every such name, for a dictionary-passing
  function and for the dictionary form of a context instance's methods
  alike (the two had their own spellings before). The per-class
  fallback a method use takes when its variable name no longer matches
  the signature's now picks the FIRST constraint of the class instead
  of whichever the hash map kept. GHC-goldened case
  `dict_two_constraints_one_class` (two and three constraints of one
  class, two classes on one variable, a nested-only variable,
  constraints declared in the opposite order to the parameters). Found
  by the 2026-10 fresh-eyes review (T4).
- **A binder named like a class method stays the binder in the
  dictionary form of an instance method** (crash). The dictionary-form
  copy of a context instance's method (`instance Describe a => Describe
  (Box a)`, built when a dictionary-passing function uses the class at
  `Box a`) was rewritten with a scope-blind walk, so a clause parameter
  spelled like a method of the class — `describe (Box label other) =
  describe label <> …` under a class with a `label` method — was
  rewritten into a dictionary access of that method: "attempt to index a
  function value (local '_arg0')" as soon as `deep 2 (5 :: Int)` reached
  the dictionary form, where the specialized `describe (Box 1 2)` was
  right. The rewrite now walks the clause with its binders in scope
  (clause patterns, where-bound names and their parameters, let,
  lambda and case binders), the discipline the dictionary-passing
  function rewrite already followed. GHC-goldened case
  `dictform_method_named_binders` (every binder site named after a
  method, through the dictionary form and the specialized form). Found
  by the 2026-10 fresh-eyes review (T12).
- **The loop-invariant closure hoist takes the literal's parens with
  it** (internal compiler error under the test harness; a redundant
  paren in emitted Lua otherwise). A dictionary built and used at once
  inside a tail loop — `(function(__cd1) return { show = … } end)(d)
  .show(xs)`, the `[a]` dictionary of a dictionary-passing function
  recursing over `[a]` — hoists as a loop-invariant closure, and the
  hoist replaced only the function literal inside the parens the
  emitter had put around it, leaving `(_h0)(d).show(xs)`. The paren
  pass runs before the hoist, so the paren survived; the harness's
  idempotence refutation reported it as a compiler bug on
  `dict_two_constraints_one_class`. The hoist now replaces the
  parenthesized literal as a whole (a parenthesized name is redundant in
  every position). Unit test `parenthesized_literal_hoists_without_its_paren`.
  Found while goldening T4.
- **A GADT constructor pattern refines its index in a case alternative,
  so pattern guards on a GADT match typecheck** (rejected valid program).
  `ev :: E a -> a; ev (I n) | Just m <- Just n, m > 0 = m; ev (I n) =
  negate n; ev (B b) = b` failed with "Cannot match 'a' with 'Bool': a
  rigid type variable …" where GHC gives 3, 3, True; the same clauses
  with a boolean guard compiled. The refinement a GADT pattern
  introduces (`a ~ Int` under `I n`) existed only for a top-level CLAUSE
  pattern, checked while the signature's variable is still flexible; a
  `case` over the same value inside the body saw the variable rigid and
  rejected the constructor outright — `ev e = case e of { I n -> n; B b
  -> b }` was a type error too — and the pattern-guard lowering
  re-matches the clause patterns in exactly such cases, with the rest of
  the alternatives in let-bound join points whose inferred type lost the
  refinement. Matching a constructor now refines the scrutinee's rigid
  index for its branch wherever the pattern stands (a case alternative,
  a clause pattern, a pattern nested under an existential: `f (Box (I
  n)) = n + 1` for `Box :: E a -> Box`), the equality applying to that
  branch's view of the environment and result type and to nothing
  outside it; the checker propagates the expected type into if/case
  branches, let bodies and the join points, so the refinement reaches
  every alternative of a guarded GADT clause. Other alternatives still
  see every constructor (exhaustiveness at a rigid index is unchanged)
  and the function keeps its declared type. A case whose result type is
  only INFERRED (an unannotated where/let binding) still takes the first
  refined branch's concrete type and rejects a second index — GHC's
  solver recovers the type from a later use, mata-ll's cannot — with a
  note that says what to write (HASKDIFF.md, "GADT matches need their
  result type where they are checked"). One message moved with the
  checking: an existential's value returned from a case checked against
  a concrete result type (`useCase :: Foo -> Int; useCase f = case f of
  Foo x -> x`) is now the rigid mismatch GHC reports ("Cannot match 'a'
  with 'Int'", with the note naming the constructor that hides `a`); the
  "escapes its scope" diagnostic remains for a leak into an inferred
  type. GHC-goldened cases
  `gadt_pattern_guards` (pattern guards next to boolean guards and
  `otherwise`, a where binding used from a pattern guard, a guard
  matching a GADT inside an existential, a case alternative with a
  pattern guard over a GADT scrutinee, a pair constructor refining a
  tuple result) and `gadt_case_refinement`; compile-error test for the
  inferred-result shape. Found by the 2026-10 fresh-eyes review (F6).
- **A failable do-bind pattern calls the monad's `fail`, as under GHC**
  (silent wrong output / crash). `Just x <- xs` in the list monad raised
  "Pattern match failure in do expression" for a `Nothing` element where
  GHC drops it (`[1,3]` for `[Just 1, Nothing, Just 3]`); the same bind in
  Maybe raised where GHC yields `Nothing`. The desugarer's fall-through
  arm was a literal `error` whatever the block's monad. It is now the
  Prelude's `fail`, a method of the new `MonadFail` class (`class Monad m
  => MonadFail m where fail :: String -> m a`, with the GHC instances:
  `[]` drops, `Maybe` is `Nothing`, `IO`/`LuaIO` raise), reached as a
  wired-in reference like the `>>=` of the block, so the block's monad
  decides what a mismatch means. A monad without an instance — `Either`,
  `ST`, a user monad — now rejects the bind at compile time ("No instance
  for 'MonadFail (Either String)'", with a note that says where the
  constraint comes from), exactly as GHC does; a user `instance MonadFail`
  works in that monad's do-blocks. Only a FAILABLE pattern asks for the
  instance (GHC's `isIrrefutableHsPat`): variables, wildcards, tuples,
  unit, as-patterns and a constructor pattern of a single-constructor type
  or a newtype (with irrefutable arguments) add nothing, so `(a, b) <- e`
  and `W x <- e` compile in every monad. The IO failure carries GHC's
  text, `user error (Pattern match failure in 'do' block at
  FILE:LINE:COL-COL)` (the pattern's span, with the file name the compiler
  was given), raised when the action runs and catchable with `try`/`catch`
  like any `error`. `fail` is also an ordinary Prelude function
  (`fail "boom" :: IO a`); `MonadFail` and `fail` are therefore Prelude
  names now (HASKDIFF.md, "Do-bind failure is MonadFail"). GHC-goldened
  cases `monadfail_list_maybe`, `monadfail_user_instance`,
  `monadfail_irrefutable_binds`, `monadfail_io_try`; compile-error tests
  for Either, ST, a user monad without an instance and a `Monad m`
  signature. Found by the 2026-10 fresh-eyes review (F3).
- **A local function has all its equations, in `let` as in `where`**
  (silent wrong output). A multi-equation function in a `let` or a
  do-`let` kept only its LAST equation: `let f 0 = "zero"; f _ =
  "other"` answered `other` for `f 0`, `let g True = "yes"; g False =
  "no" in g True` raised "Non-exhaustive patterns in g", and a recursive
  `let go 0 acc = acc; go n acc = go (n-1) (acc+n)` looped forever. GHC
  gives `zero`, `yes` and the sum. Each equation was its own value
  binding (one lambda with its own match-failure fallback), nothing
  grouped the equations of one name, and the let group's inference
  registered the name once per equation, so the last one won. Every
  local binding group — `where`, let-expression, do-`let`, guard and
  comprehension `let` — now takes one representation: equations are
  grouped by name per Haskell 2010 §4.4.3.1 (adjacent, first takes
  arguments), typed at one shared type and compiled as one clause
  matrix, the where block's path; let-bound functions get the same
  strictness rows and direct calls where-bound ones have.
- **A guarded `where` (or `let`) equation falls through to the next
  equation** (crash). `go x | x > 10 = "big"; go 0 = "zero"; go _ =
  "other"` raised "non-exhaustive guards" for `go 0`: a guarded local
  equation was lowered on its own, with the error as its fall-through,
  before the following equations were read. Guards in local equations
  now fall through exactly like top-level clauses (the join-point
  lowering pattern-guard clause groups use), and only past the last
  equation to the match-failure error. A local equation also takes its
  own `where` block, scoping over its guards and body, as in Haskell.
- **A `where`-bound FUNCTION is usable from a pattern guard** (rejected
  valid program). `f m | Just x <- m = go x | otherwise = 0 where go y =
  y + 1` failed with "Unbound variable: y": the pattern-guard lowering
  placed the clause's where bindings in a `let`, whose pipeline ignored
  a binding's parameters and typed `go` as the VALUE `y + 1`. The let
  pipeline now handles parameters (the shared representation above).
- **A name bound twice in one local group is rejected** (breaking for
  programs that relied on it), as GHC does ("Conflicting definitions
  for 'x'", both locations named): `let x = 1; x = 2 in x` and `where y
  = 10; y = 20` used to compile and take the last binding, and so did
  the equations of one function separated by another binding (the first
  equations were dropped). Equations of one local function must also
  take the same number of arguments ("Equations for 'f' have different
  numbers of arguments"). The top-level rule, applied to local groups.
- **Library traversals of long lists run in bounded Lua stack** (crash).
  `mapM (\x -> pure (x + 1)) [1 .. 5000]` overflowed the stack on LuaJIT
  (about 1.5e5 elements on Lua 5.5), and so did `sequence`, `traverse`
  and `forM` in IO, Maybe and Either; `mapM_`/`sequence_` in Maybe and
  Either; `and`, `or`, `any`, `all`, `elem` and `notElem` from about
  1.5e4 elements on LuaJIT; `concat`, `concatMap`, `foldMap` and
  `mconcat` over long runs of empty fragments, which made a filtering
  list comprehension (`[x | x <- xs, p x]`) overflow; walking the result
  of `unzip`, `unzip3`, `partition`, `scanr` or `scanr1`; and
  `Data.Set.fromList`/`union` from about 1.2e4 elements. GHC completes
  all of them. Each was a recursion that grew the Lua stack per element:
  a foldr step returning its suspended rest forces it from inside the
  step, a right-nested `liftA2` runs the rest of the list inside each
  step, and a strict match on a recursive result recurses to the end of
  the list. They are now self tail calls over the structure's list view
  (`and`/`or`/`any`/`all`/`elem`, `concat`, `mapM_`), GHC's lazy
  definitions (`unzip`, `unzip3`, `scanr`, `scanr1`; `partition` as the
  two filters of the list tagged with its decisions), `mconcat` of the
  mapped list (`foldMap`; the list `mconcat` is `concat`), the runtime's
  map builder and a strict left fold (`Data.Set`), and, for the list
  `traverse`, a new `Applicative` method `list_traverse` that is GHC's
  `foldr`/`liftA2` definition by default and an accumulating loop at IO,
  LuaIO, ST, Maybe and Either. Laziness and short-circuiting are GHC's:
  infinite lists, bottoms in unvisited positions, effect order, and a
  user applicative's lazy traversal (`take 3 (runIdentity (traverse
  Identity [1 ..]))`) are unchanged or now match. Everything named
  completes at 1e6 elements on Lua 5.5 and LuaJIT. (`reverse` is now a
  name the Prelude's own functions use, so a module that defines its own
  `reverse` must hide the Prelude's, as for `map` or `foldr`.)

- **The runtime calls a function it is handed at the arity the function
  was compiled at** (crash). A function stored in an IORef could not be
  modified: `modifyIORef r (\h -> \x -> h x * 2)` on an `IORef (Int ->
  Int)` stopped with `attempt to perform arithmetic on a nil value`, as
  did `modifyIORef'`, a named modifier (`modifyIORef r twiceF`), and a
  ByteString fold or FFI callback whose accumulator is a function
  (`bsFoldl (\g b x -> …) id bs`, `foldHost xs (\x g y -> …) id`).
  Compiled functions take every argument their type has in one call; the
  runtime's definitions exist once and call the function they are handed
  with the arguments of its declared type, one for `modifyIORef`'s `a ->
  a`, so at `a = Int -> Int` the second parameter was nil. The code
  generator now wraps such a function in a currying adapter wherever it
  reaches the runtime — a saturated or partial call, `$`, `.`, a
  first-class reference such as `flip modifyIORef f r` or `flip map xs
  f`, an eta-reduced definition (`bump = modifyIORef`), a fused
  do-statement, an FFI callback — as it already did for the direct
  argument of `map` and `zipWith`. The runtime's function-typed
  parameters and the arity it calls each with are one table
  (`RUNTIME_CALLBACKS` in `intrinsics.rs`), checked against the builtin
  signatures by a unit test. `bsFoldl` applied to more arguments than it
  takes (a function accumulator applied to its argument in the same call)
  now applies its result to the rest, as every other runtime function
  does. (GHC-goldened case `runtime_callback_arity`; cases
  `bytestring_fold_function_accumulator` and FFI
  `outgoing_callback_function_accumulator`.)
- **A looping IO or ST action runs whole every time it is run** (silent
  miscompile). A self-recursive IO/ST function with pattern dispatch
  (`countdown 0 = …; countdown n = do { print n; countdown (n - 1) }`)
  compiles to one action closure running a loop, and that loop kept its
  state in the builder's parameters, shared by every run of the closure.
  The first run left them at their final values, so a second run started
  there: `twice (countdown 2)` printed `2 1 done done` instead of `2 1
  done 2 1 done`, an ST loop run twice under `runST` filled its array
  once, an action read back from an IORef, a list under `sequence_` or
  `mapM_`, or a `let` binding ran its loop only the first time, a retry
  after a raise mid-loop resumed at the failing step, and a run nested
  inside the action's own run started from the outer run's position. The
  loop state is now local to each run of the closure, initialised from
  the arguments the action was built with. Measured cost: none on the
  benchmark suite and the perf canary. (GHC-goldened case
  `ioloop_rerun`.)
- **`try` and `catch` are ordinary functions: every spelling catches**
  (silent miscompile). Only the saturated prefix forms `try act` and
  `catch act h` worked: `try $ act`, ``act `catch` h``, `catch act $ \m ->
  …`, `mapM try acts`, `try . f`, a partial application, a section, or a
  user wrapper (`orElse = catch`) handed the runtime a raw action value it
  called as a Lua function (`Left "attempt to call a table value"`), and
  the backtick form evaluated the action before `catch` was entered, so
  the error escaped the handler; `catch (pure 1) $ \_ -> pure 3` gave 3.
  The runtime's `try`/`catch` now take any action value and evaluate and
  run it inside the protected call, as GHC's `catch#` does (`catch (error
  "x") h` is caught); the handler runs outside it, and a bottom the action
  returns unforced still escapes, as in GHC. The prefix special case in
  the code generator is gone. The export wrapper runs an action-typed
  export's result by its type with the same runner.
  (GHC-goldened case `try_catch_first_class`; FFI case
  `ffi_try_catch_values`.)
- **An infix application of a function is that application** (silent
  miscompile, crash). A backtick application ``a `f` b`` and a
  user-defined operator `a <+> b` evaluated both operands before the call
  and always passed exactly two arguments: ``1 `k` error "boom"`` raised
  where `k` ignores its second argument, and a three-parameter function
  in backticks, ``(n `add3` 2) 3``, crashed with a nil argument. Both
  are now emitted as the application `f a b`, with the operands weighed
  like any argument and the callee's arity honoured. The builtin lowerings
  of `div`, `mod`, `quot`, `rem` and `seq` and the native Lua operators
  are unchanged. (GHC-goldened case `infix_application`.)
- **An IO action is a value: evaluating it never performs it, and every
  run performs it again** (silent miscompile). An application at IO type
  in a value position — a function argument, a constructor, record, list
  or tuple field, a `pure`/`return` payload, an IORef contents, a `seq` or
  `$!` operand — performed its effect when the expression was evaluated,
  and the result was memoized: `twice (print n)` printed once,
  `swap a b = b >> a` applied to two computed actions ran them in argument
  order, `sequence_ acts` run twice performed the list once, an action
  written to an IORef, stored in a record or bound by `a <- pure (print
  n)` ran once however often it was run, and `print n \`seq\` …` printed.
  A function value passed to a higher-order function (`map print xs`, a
  partial application, a lambda, a `where`-bound function, a class
  method) had the same defect. The cause was the calling convention: a
  single-clause IO function's Lua function performed when called, and
  every Lua function value standing for it was that function. Such a
  function now compiles to two: the PERFORMER, called only by a saturated
  call in a do-block statement or bind (so the hot path keeps its direct
  call and Lua tail calls), and the ACTION BUILDER, which the function's
  name denotes everywhere else and which returns the action closure over
  its unevaluated arguments. A LuaTry import in value position is an
  action closure too. GHC's sharing follows: the arguments of an action
  value are evaluated at most once however often it runs. Measured cost:
  none on the benchmark suite and the perf canary; a `mapM_ (\i -> step
  r i)` loop over a single-clause IO function allocates one action
  closure more per element (about 15% slower on that microbenchmark).
  (GHC-goldened case `action_value_positions`; FFI case
  `ffi_action_values`.)
- **No two names of a program share a Lua name, and no name of a
  program is taken for one of the compiler's** (silent miscompiles,
  load failures, one rejection). The mapping from mata-ll names to Lua
  names was many-to-one, and the compiler minted its own definitions in
  the program's namespace:
  - Distinct local binders and constructors whose Lua spellings met
    became one variable: `y'` and `y_prime` in one scope, `end` and
    `end_`, a parameter `not_` next to the builtin `not` (whose Lua name
    is `not_`), `error_` next to `error`, constructors `A'` and
    `A_prime` (`print (A' 1)` printed `A_prime 1`).
  - A user function or variable spelled like a generated instance
    method, a structural instance, a specialization or a function of
    the runtime library replaced it or was replaced by it:
    `show_Color` defined next to a derived `Show Color` made `print Red`
    use the user's function; a top-level `show_Int` was constant-folded
    as the builtin; a parameter named `show_Int` captured `show` at
    `Int` (one shape emitted Lua that does not load); `eq_LInt`,
    `show_LInt`, `ord_compare__Shape`, `showsPrec_Shape` and a
    specialization name such as `count_IntTLIntTInt` were taken over the
    same way. Locals named like Lua globals the emitted code calls
    (`select`, `type`, `pairs`, …) are kept off those names as well.
  - Two operators whose spellings differ only in `-` and `.` (`<->`,
    `<.>`) were rejected as colliding.

  The Lua name of a name is now injective by construction: a prime is
  `_prime` and a Lua reserved word, Lua global or runtime name gains
  trailing underscores as before, but a name that already contains the
  text `_prime` or would land on another name's spelling is escaped
  whole (`y_prime` is `__usr_y__prime`), and every operator character
  has its own word (`<->` is `_usr_lt__minus__gt_`). Generated
  definitions are named with a separator no source name can contain,
  and the names of the runtime library and of the builtin instances'
  implementations are claimed: an entry-module declaration of such a
  name gets a qualified internal name and a local binder a reserved
  one, as for the wired-in names. Emitted Lua changes only for local
  variables named like a Lua global (`next` is `next_`, `table` is
  `table_`), like a runtime function, or with `_prime` in the name, and
  for the dictionary field of the `-` method. GHC-goldened cases
  `names_local_binders`, `names_constructors_fields`,
  `names_generated`, `names_operators`, `names_modules`;
  self-asserting cases `names_lua_globals`, `names_generic_metadata`.
- **A bare name means what the module that wrote it has in scope** (five
  silent miscompiles). Imports were merged into one namespace keyed by
  bare names, so one name could stand for the declarations of several
  modules, and which one a reference reached was decided by merge order
  instead of by the referring module's imports:
  - Two modules defining one name at one type collapsed into the later
    definition, for the whole program. A root `step` replaced the `step`
    a transitively imported module uses internally (`100` where GHC
    prints `3`); with `import A` and `import B` both defining `helper`,
    A's functions called B's; an imported module's own `takeWhile` became
    the one the Prelude's `span` runs on; `import Data.List` swapped the
    `sortBy` underneath the Prelude's `sort`.
  - `import A (f)` next to `import B hiding (f)` called B's `f`. At
    different types the same clash was a type error located inside the
    imported file (`import Stack (Stack, empty, push, size)` next to
    `import qualified Data.Map as M`).
  - `Q.helper` under `import qualified A as Q` named the `helper` of a
    module A imports, not A's own.
  - An alias reached the private names of an unrelated module that
    happens to be NAMED like the alias, and of two modules imported under
    one alias that both define a name, `X.name` meant the first import's.

  Every module now has its own scope: its own declarations, then what
  its imports make visible, then the Prelude. Each imported module's
  declarations get a canonical name of their own, and each module's
  references are bound once, in that module's scope, whatever the rest
  of the program defines. Two modules may define the same function at
  the same or at different types; a reference to a name two imports both
  provide is an "Ambiguous occurrence" error where it is used, as in
  GHC; `Alias.name` names exactly what the modules under that alias
  export. The Prelude's own code always means the Prelude's definitions.
  GHC-goldened cases `scope_root_shadows_import`,
  `scope_same_name_imports`, `scope_import_lists{,_swapped}`,
  `scope_alias_surface`, `scope_prelude_names`,
  `scope_list_next_to_alias`.
- **A local name spelled like a name an import list leaves out is
  accepted.** `area size keys = size * keys` and `let values = …` next to
  `import Data.Map (Map)` were rejected with "'size' is not exported by
  its module", as were a module's own record fields and class methods of
  such a name: the hidden-name test ran on every variable before its
  binder was looked up. A local binder, and a module's own declaration,
  now come first. Case `scope_local_names` (GHC-goldened).
- **Two modules may declare a type of one name**, and a program may
  declare a type named like a Prelude type. Two imported modules each
  with a `data Config` were "Multiple declarations of type 'Config'"
  even when the root named neither; a root `data Ordering = Small | Big`
  replaced the Prelude's type inside the Prelude, so `compare 1 2`
  printed `Small`. Type names are scoped per module like values. Cases
  `scope_same_type_name_imports`, `scope_own_type_names` (GHC-goldened).
- **Constructors, record fields, classes and class methods are scoped per
  module like functions and types** (rejections of valid programs and
  silent miscompiles). They were program-wide names:
  - Two modules could not keep a private constructor, field or class of
    one name: `data T = Leaf | Node T Int T` in one and
    `data L = Nil | Node Int L` in another were "Duplicate data
    constructor 'Node'"; a private field `name` in two modules was a
    "Duplicate record field"; two private `class Pretty` with an
    `instance Pretty Int` each were a "Duplicate instance"; a private
    `class Shape` next to the root's own `class Shape` merged into one
    class and failed with a type error inside the imported file.
  - A record field or class method named like a Prelude function
    replaced the Prelude's for the whole program: a field `error` or
    `either` in an imported module broke the Prelude's own code, a
    class method `concatMap` declared after
    `import Prelude hiding (concatMap)` was not the one a use named.
  - `import Prelude hiding (Bool(..))` with a `data Bool = False | True`
    of the module's own kept `True` and `False` the builtin literals
    ("Cannot unify 'Bool' with 'Main.Bool'").
  - Import and export lists did not select constructors, fields or
    methods: `import A (f)` brought all of A's constructors into scope,
    `module A (T)` exported T's constructors, and a qualified-only import
    left its constructors visible unqualified.
  - A record field selection `r.x` was the application `x r`, so a local
    variable `x` captured it (`let px = 100 in p.px + px` was a type
    error); it now selects the field `x` in scope, unqualified or through
    an alias (`p.px` under `import qualified Geo as G`).

  Every constructor, field, class and method now has a canonical name of
  its module, and every reference — in expressions and patterns, record
  construction, update and selection, instance heads, class contexts,
  `deriving` clauses, import and export lists, qualified names — is bound
  in the scope of the module that wrote it, as in GHC: `T(..)` and `C(..)`
  carry the constructors, fields and methods, a bare `T` or `C` does not,
  `hiding (T(..))` hides them, and two imports offering one name make a
  bare use ambiguous. Instances stay global. What the program shows at
  run time is the source spelling: `show`, JSON tags and keys, LuaDict
  keys and enum strings, Generic `conName`/`selName`/`datatypeName`.
  Emitted Lua is unchanged for programs that compiled before, except
  the names of dictionary parameters of classes declared in imported
  modules. A record field or class method may carry a name of the
  runtime library (`show_Int`), like a function; one named like a
  Prelude function follows the rules of a function of that name. GHC-goldened cases `entities_constructors`,
  `entities_classes`, `entities_fields`, `entities_prelude_names`,
  `entities_import_lists`, `superclass`; self-asserting case
  `entities_runtime_spellings`.
- **An operator groups by the fixity of what it denotes, not of its
  spelling** (silent miscompiles). Fixity declarations were collected
  from the tokens of every module an import chain reaches and applied to
  the operator's spelling, before any name was resolved. A module's own
  `|>` therefore grouped under the `infixl 1 |>` of a module two imports
  away that does not even export it (`1 + 2 |> (* 10)` gave `30`, GHC
  `21`); an operator private to an imported module, left out by an
  import list or `hiding`, or reachable only through a `qualified`
  import, lent its fixity to the importer's own operator of that
  spelling (`10 <+> 3 <+> 2` gave `9`, GHC `5`); and a local binder used
  in backticks took the fixity of a top-level or Prelude function of the
  same name (``f minus = 10 `minus` 3 `minus` 2`` under a top-level
  ``infixr 5 `minus` ``). A fixity now belongs to the declaration: the
  parser reads an infix expression as a flat chain, and module
  resolution groups it once every operator in it is bound to the entity
  it denotes in that module's scope — a local binder (`infixl 9`), the
  module's own operator (its own declaration, or `infixl 9` without
  one), an imported one (the fixity its defining module declared,
  through re-exports too), or the Prelude's. The same holds for type
  operators and for the operand rule of sections. An operator two
  imports both provide is the "Ambiguous occurrence" error, with no
  grouping picked first. Emitted Lua is unchanged for every program
  whose operators were already grouped as GHC groups them.
  GHC-goldened cases `fixity_own_operator`, `fixity_not_imported`,
  `fixity_qualified_only`, `fixity_local_binders`, `fixity_class_method`,
  `fixity_reexport`, `fixity_prelude_spelling`, `fixity_type_operators`.
- **`notElem` is `infix 4`**, as in GHC. It had no fixity declaration, so
  ``3 `notElem` [1, 2] ++ [3]`` grouped as ``(3 `notElem` [1, 2]) ++ [3]``
  and was a type error. The fixities of the operators the compiler
  provides (`+`, `==`, `:`, `$`, `>>=`, …) were a table in the parser
  next to the Prelude's declarations for the rest; they are all
  declared in the Prelude source now, and the GHC-goldened case
  `fixity_table` pins precedence and associativity of every one of them.
- **What syntax stands for means the Prelude's functions, whatever the
  module defines** (silent miscompile). A list comprehension is
  desugared to `concatMap`, a range to an `enumFrom…` method, a partial
  pattern or a guard chain without a final alternative to `error`, a
  comma between guard conditions to `&&` — and those were ordinary
  references, bound like the ones the program writes. A module with a
  `concatMap` of its own ran its comprehensions through it
  (`[x * 10 | x <- [1, 2, 3]]` gave `[30,20,10]` next to a `concatMap`
  that reverses; GHC `[10,20,30]`), as did a module that imports one;
  an own `error`, `enumFromTo` or `(&&)` took over partial matches,
  ranges and guard commas the same way; and a parameter, `let`, `where`
  or pattern variable of such a name captured them too
  (`f error m = (\(Just x) -> error x) m` and
  `g concatMap xs = [concatMap x | x <- xs]` were type errors, a
  refutable `do` bind under a parameter `error` likewise). A reference
  the compiler writes is now marked as the compiler's, and module
  resolution binds it to the Prelude's entity without a scope lookup. A
  local binder spelled like one of these functions gets a reserved
  spelling in the compiled program (`__local_error`), because the later
  stages tell a local from a top-level name by spelling; that also
  covers the `>>=` and `error` that `do` desugaring writes after
  resolution. Diagnostics show the binder as written.
  `import Prelude hiding (concatMap)` hides the name from the module's
  own code and from nothing else; the exemption that kept six such names
  visible to written references is gone. `[M ..]` with an import alias
  `M` is no longer read as the qualified name `M.enumFrom`. Emitted Lua
  is unchanged for every program without such a binder, with one
  exception: the parameters of a tuple-constructor section `(,)` are
  spelled `__tcon0`, `__tcon1`, … (they were `_tup0`, …, the one
  compiler-made binder a program could write). GHC-goldened cases
  `desugar_own_definitions`, `desugar_local_binders`,
  `desugar_imported_names`, `desugar_module_own_names`,
  `desugar_qualified_prelude`.
- **`import Prelude` forms scope the Prelude instead of loading it a
  second time.** `import Prelude hiding (lookup)`, `import Prelude
  (print, (+))` and `import qualified Prelude as P` declare which Prelude
  names the module sees (Haskell 2010 §5.6.1); a hidden name is out of
  scope, and the module may define it itself — at any type, including a
  name the Prelude's own functions use. The qualified and list forms
  used to fail with a cascade of duplicate-declaration errors.
- **Alias-qualified references to Prelude names a library module
  re-exports resolve** (`import qualified Data.List as L` → `L.span`,
  `L.map`; `import qualified Data.Maybe as M` → `M.maybe`;
  `import qualified Control.Monad as C` → `C.sequence_`), as under GHC.
  The alias table knew only the names a module's own declarations provide,
  so an export-list entry naming a Prelude function was reachable bare but
  not through the alias: `L.span` never resolved, and `M.maybe` went
  unbound the moment `maybe` moved into the Prelude. Case
  `qualified_prelude_reexports` (GHC-goldened).
- **A record field named after a Prelude function or builtin is rejected
  up front** with the same "already provided by the Prelude and cannot be
  redefined" report top-level definitions get, naming the field and its
  type. The checker registers field accessors before the Prelude's
  signatures, so the Prelude name silently won and the program failed at
  the field's use site with a unification error that blamed nothing the
  user wrote (`data R = R { either :: Int }`; `either (R 1)` → "Cannot
  unify 'a -> b' with 'R'"). Case `lua_keywords` (whose `until` field the
  new Prelude `until` broke) now uses `nil` and is GHC-goldened.
- **A name declared twice in one module is rejected** (breaking for
  programs that relied on it), as in GHC ("Multiple declarations",
  "Duplicate type signatures", "Conflicting definitions"), with both
  locations named. Until now the later declaration silently replaced
  the earlier one. The dangerous form was a function whose equations are
  separated by another declaration — or by its own type signature —
  where the first group of equations was dropped without a word
  (`f 0 = 100`, then `g`, then `f n = n`: `f 0` was `0`). Equations now
  group as in Haskell 2010 §4.4.3.1: they follow each other
  directly and the first takes arguments, so `k = 1` followed by
  `k = 2` is two definitions as well (the pair used to merge into one
  function that crashed when called). The same rule covers the equations
  of a method inside a class or instance body. Also rejected, each
  previously accepted: two type signatures for one name; a function
  named like a record field or a class method of the same module; a
  class declaring one method twice; two classes, a class and a type, or
  a type family and any other type under one name; two fixity
  declarations for one operator; a field named twice in one constructor;
  and a field that two constructors of one type declare at different
  types (the selector took the last constructor's type and failed at
  runtime on the others). The check runs per source file, so a
  duplicate inside an imported module is reported for that module, and
  a module still may define a private helper under a name another
  module also uses. In the REPL, whose inputs accumulate into one
  module, a second definition of a name is this error (`/drop` and
  `/clear` remove earlier declarations). Cases `declaration_boundaries`
  and `private_helper_names` (GHC-goldened).
- **A type signature next to an `export` declaration of the same name
  is a duplicate-signature error** (breaking for programs that wrote
  both). `export f :: T` is the type signature of `f`, but the
  declared-twice check above did not count it as one, so `f :: Int ->
  Int` next to `export f :: Int -> String` compiled and the later of the
  two lines silently won: the definition was checked at one type while
  the Lua wrapper marshalled by the export's. The pair is now rejected
  in either order and also when the two types agree, with both
  locations named and a note that the export declaration already is the
  signature; so are two `export` declarations for one name, and an
  `export` next to an FFI import or an `intrinsic` signature of the
  name. One declaration carries a name's signature: plain, FFI import,
  `intrinsic` or `export`. To migrate, delete the plain signature and
  keep the `export` line.
- **Non-linear patterns are rejected**, as in GHC ("Conflicting
  definitions for 'x'"), with both occurrences located. A variable bound
  twice by the patterns of one function equation, lambda, case
  alternative, `<-` statement, list-comprehension generator, pattern
  guard or pattern binding used to compile, the later occurrence
  winning: `same x x = True` answered `same 1 2` with `True`, and
  `case (1, 2) of (a, a) -> a` gave `2`.

- **Module re-exports** (Haskell 2010 §5.2). An export list may carry
  `module X` entries: `module M (module M, …)` exports every own
  declaration (the self re-export idiom), and `module M (module X, f)`
  with `import X` passes X's names on to M's importers (the umbrella
  idiom), through chains and through a qualified alias (`import X` +
  `import qualified X as Q` + `module Q`). Re-exporting a module that is
  neither the module itself nor an import is a compile error; a `module
  Q` entry covering only a qualified import exports nothing, per the
  standard's in-scope-unqualified requirement, and warns. Cases
  `module_reexport{,_chain,_alias}.mll`.

### Changed

- **A local binding group that is not closed is not generalized**
  (breaking for a program that used such a binding at two types; Q23).
  `f x = (g 1, g True) where g y = (x, y)` compiled; GHC rejects it
  whenever `GADTs` or `TypeFamilies` are on (`MonoLocalBinds`), which
  they always are here and in the oracle's pragmas, and mata-ll now
  follows it: a `let`/`where` group without signatures that mentions a
  parameter of the enclosing function, a pattern- or `<-`-bound
  variable, or a local binding whose type is still open keeps one type.
  The same rule gives a helper in `ST` that mentions such a variable one
  `s`, so `runST (go 0)` over it is refused ("would escape"), as in GHC.
  A type signature on the binding generalizes it in both cases. See the
  entry under Fixed, "A local binding group is typed the way the report
  says", for the whole rule.
- **A field list in record braces cannot end in a comma** (breaking for
  a program that wrote one; Q95). `data P = P { px :: Int, py :: Int,
  }`, `P { px = 1, py = 2, }` and `r { px = 1, }` compiled; a record
  pattern's trailing comma was already an error. Haskell 2010's lists
  are `item1 , … , itemn` and GHC rejects all of these with "parse error
  on input '}'". So do the five readers now, through one check
  (`Parser::no_trailing_comma`), at the `}`, with a note that says to
  remove the comma. No program of the test corpus, the examples, the
  experiments or the libraries had one.
- **A module header ends in `where`** (breaking for a module that left
  it out). `module M (f)` followed by declarations was accepted — the
  parser took the `where` if it was there. Haskell 2010 §5.1 has no
  such form and GHC reports the token that stands where the `where`
  has to be ("parse error on input 'f'"), or the end of the file. The
  same error now, with a note giving the header's form. No program of
  the corpus, the examples, the experiments or the libraries lacked it.
- **Two items of a block on one line need their `;`** (breaking for a
  program that relied on the gap). A block's item loop went on to the
  next item whenever the token after an item could begin one, without
  asking for a separator: `f x = x +++ 1 where a +++ b = a + b infixl 6
  +++` and `class C a where c :: a -> Int infixl 6 +++` compiled, the
  fixity declaration read as a second item. A laid-out block now ends
  in front of such a token (the parse-error rule) and the token is the
  enclosing construct's: GHC's "parse error on input 'infixl'", at
  GHC's position. No program of the corpus, the examples, the
  experiments or the libraries changed its reading.

- **A local function is coverage-checked like a top-level one, and an
  incomplete one is rejected** (breaking for a program with a local
  function that leaves a constructor out; decision D10, made by the user
  on 2026-12-01). Every function definition is now under the one
  coverage check, whatever binds it: a top-level function, an instance
  method, a class default — as before — and a function of a `where`
  group, a `let` or a do-block `let`, at any depth of nesting (inside
  another local function, a case alternative's `where`, a lambda, a
  guard's or a comprehension's `let`, an instance method), with guards
  or without, with a signature or without. The postures are the
  top-level ones: equations that leave a constructor out are a compile
  error naming the missing patterns; a number or string literal no
  equation lists is the warning "literal patterns in 'go' have no
  catch-all"; guards that may all fail are accepted. The list of
  missing patterns is GHC's for the definition (`-Wincomplete-patterns`,
  "In an equation for 'go'"), compared string by string over the
  constructs GHC warns about, with the documented differences of every
  match (guards, strings: HASKDIFF, "Incomplete matches"). So

  ```haskell
  total :: [Int] -> Int
  total xs = go xs
    where
      go [x] = x
      go (x : rest) = x + go rest
  ```

  no longer compiles:

  ```
  Type error: Non-exhaustive patterns in 'go': missing patterns for []
    at 4:5, in the where-binding 'go' (definition of 'total')
  ```

  Before, a local function's equations were not checked (CAVEATS
  listed it among the gaps): the program compiled and `go []` raised
  `Non-exhaustive patterns in function go` at run time, where GHC warns
  at compile time exactly as for a top-level function. To rewrite:
  add the equation the error names, as one would to silence GHC's
  warning — the result for that value, or `go [] = error "…"` where it
  cannot arrive (the text of the old run-time failure was
  `Non-exhaustive patterns in function <name>`). Pattern PARAMETERS on
  local bindings stay supported, refutable ones included; only leaving
  a constructor out is rejected. What stays outside the check, as
  documented: a lambda over a pattern and a pattern binding (GHC's
  `-Wincomplete-uni-patterns`), a do-bind pattern (`fail`) and a
  comprehension generator (a filter). New diagnostics for programs that
  compiled before: besides the error, the literal-gap warning for a
  local function such as `where go 0 = …; go 1 = …`. Mechanism:
  `Checker::local_function_coverage` (typechecker/infer.rs) hands the
  equations of each function of a local group to `report_coverage`,
  the entry the top-level check uses; it is called by the two places
  that infer a local group, `check_clause_in` (`where`) and
  `infer_let_group` (every `let`). A local function need not declare
  its type, so the check runs when the whole group is inferred and
  reads the columns' types off the function's type as inference has it
  then (its signature, or its pre-registered variable under the group's
  substitution): a column with a constructor pattern has that
  constructor's type, a GADT index included, and a column of variables
  matches every value whatever its type, so a function polymorphic in
  a column is judged without it. The one lowering ahead of the checker
  that still hid written patterns — `lower_local_equations`, which
  collapses a local group from its first guarded equation that is not
  the last into one equation over fresh variables — now writes
  `Pattern::Lowered` like the top-level lowering, so the check reads
  the patterns the program wrote. What had to be completed: the
  Prelude's `foldr1`, whose local `go [x]; go (x : xs)` lacked `[]` and
  now has base's third equation (`go [] = errorEmptyList "foldr1"`,
  the text `Prelude.foldr1: empty list` its caller already raised — the
  equation is not reachable through `foldr1`), and
  `experiments/rectype.mll`. The tests that pinned "accepted, fails at
  run time" for a constructor gap pin the rejection:
  `local_binding_pattern_parameter_is_supported` keeps its accepting
  half with the definition completed, `cases/let_pattern_params.mll`
  completes its refutable local function (golden regenerated), and
  `cases/do_pattern_bind_failure.mll` reaches the local function's
  run-time failure through a guard that refuses, which is still
  accepted; `cases/function_match_failure.mll` pins that text for
  literal gaps and guards as before. New: `cases/local_function_coverage.mll`
  (GHC-goldened) and the `local_function_*` tests of compile_errors.rs.

- **A type that would need a `nil` where a Lua table has no place for
  one is rejected at the declaration, not refused by the marshaller at
  run time** (breaking for a program that hands such a type to Lua;
  review item U12, decided by the user on 2026-12-01). Two positions
  cannot hold a `nil`: a map VALUE (assigning `nil` to a table key
  removes the key) and a `Maybe` PAYLOAD (`Just` of a value that is
  `nil` for Lua is `nil`, the value `Nothing` is). A signature whose
  type puts a value there whose Lua form can be `nil` — `Maybe a`,
  `()`, `Any`, a newtype over one of them, or the threaded state of a
  fold — is now a compile error in every position whose values go OUT
  to Lua: an import's argument (an optional parameter included), what a
  mata-ll callback returns to the host, an export's result, an exported
  value or action, and what an export passes to a host callback; at
  every depth of the type and under every call form. For a type
  variable an import leaves to its uses the rule is applied at each
  use. So `HashMap String (Maybe Int)`, `HashMap k ()`, `HashMap k
  Any`, `Maybe (Maybe a)`, `Maybe ()` and `Maybe Any` no longer compile
  there:

  ```
  FFI import 'put': argument 2 has type 'HashMap String (Maybe Int)',
  which cannot cross out to Lua from mata-ll (an argument to the host) —
  the map type 'HashMap String (Maybe Int)' has values of type 'Maybe
  Int', whose Lua form can be nil, and a Lua table cannot hold nil as a
  value: an entry with such a value would be lost.
  ```

  Before, such a signature compiled, values that happened to have a
  host form crossed, and the marshaller raised `a value of type … cannot
  cross to Lua` when an entry holding `Nothing` or a `Just Nothing`
  arrived — a failure that depended on the data. To rewrite: for a map,
  declare a list of pairs (`[(k, Maybe a)]`: a list keeps a `nil`
  element, its array carries its length in `n`), a map to a `LuaDict`
  record with a `Maybe` field, a map to a list, `HashMap k a` with the
  absent entries left out, or `HashMap k Bool` / the list of keys for a
  set; for a nested optional, one `Maybe` level, a default value, or a
  `LuaDict` record with a `Maybe` field or an explicit tag as the
  payload. INWARD the same types stay accepted — an import's result, a
  constant, an iterator step, an argument of a mata-ll callback, an
  export's argument, a host callback's result: a host table has no
  `nil` entry, so every value of a `HashMap k (Maybe a)` arrives as a
  `Just` (and `HashMap k ()` is the table's key set), and at `Maybe
  (Maybe a)` a host `nil` is `Nothing` and any other value `Just (Just
  x)`; no host value is lost or read two ways. A signature that echoes
  such a type is rejected for its outward half. A list element, a tuple
  slot, a record field and a direct argument keep a `nil`-formed value
  as before. Mechanism: `boundary::Cx::form` asks `nil_form` of the
  slot's type in the outward direction and returns `Why::NilMapValue` /
  `Why::NilPayload`; the declaration check and the use check report it
  with the map or `Maybe` type, the slot's type, the reason and the
  rewrites; the form's `nil_value` / `nil_payload` flags, the `x` field
  of the `maybe`, `just` and `hashmap` descriptors and the marshaller's
  two refusals (`__mll_ffi_just_nil` and the map arm's error) are gone,
  being unreachable. A module that marshals anything is a little smaller
  for it: the refusals' message text had named `Just`, `map` and
  `__mll_ffi_describe`, which kept those runtime definitions in the
  output of programs that never use them. (The outward and echo cells
  of `cases/ffi_nil_convention.mll` and `cases/ffi_boundary_forms.mll`
  that pinned the run-time refusal are compile-error tests,
  `ffi_nil_slot_*` in compile_errors.rs; the cases gained the rewrites
  and the inward cells.)

- **An `STArray` cannot be grown by writing past its end, and a read
  past its end raises** (breaking for a program that relied on either).
  `writeSTArray arr i x` with `i` outside `0 .. n-1` used to store into
  the underlying Lua table — a program could treat an array as growable,
  or allocate `newSTArray 0 x` and fill it by index — and `readSTArray`
  of a slot never written returned `nil`. Both now raise GHC's
  `Ix{Int}.index: Index (i) out of range ((0,n-1))`, as does
  `modifySTArray`. Allocate the size the program needs (`newSTArray n
  x`), or build the larger array with `newSTArrayFromList`. Programs
  whose every access is in range are unaffected. (Review item L16; see
  the Fixed entry.)

- **A HashMap entry whose value is the empty list reaches the host as a
  key holding `{}`** (visible to a host that relied on the key being
  absent). Until now the entry left mata-ll as `nil` and the host saw no
  such key — as an import's argument, an export's result or value, the
  result of a mata-ll callback and an argument of a host callback alike.
  A host that tested `m[k] == nil` to mean "no items" now finds an empty
  table there (`next(m[k]) == nil`, `#m[k] == 0`), as it already did for
  an empty list in a record field, a tuple or another list; a host that
  iterates the values with `ipairs` needs no change. A map whose value
  type is `nil` for Lua at some value (`Maybe a`, `()`, `Any`) is no
  longer handed out at all (see the entry above). In the other direction
  a host array declared `[Any]` or `[()]` with a `nil` between two
  values is now read to its largest index, as `[Maybe a]` was; it used
  to end wherever `#` put the border.

- **A declared tuple is the host call's return values wherever a host
  function's call result is received** (breaking for a host that relied
  on the old per-form conventions). Three positions used to differ from
  `LuaPure`/`LuaIO` and now follow them. The success payload of
  `LuaTry`/`LuaCatch`/`LuaIOCatch`: a function returning ONE positional
  table for `Either String (a, b)` was accepted and now reports its table
  as element 1 of the tuple; return the values (`return a, b`). The
  result of a callback the host hands to an exported function (`(Int ->
  LuaIO s (a, b))`): likewise. A `LuaIterator` step: the declared element
  type counts the step's values — a tuple element takes the first n, so a
  step yielding `k, nil` for `[(String, Maybe Int)]` is `(k, Nothing)`
  where it was a decode error, and one positional table per step is no
  longer a tuple; any other element takes the step's first value, where
  several values used to be packed into a table whatever the element type
  (a two-capture `gmatch` at `[String]` produced tables typed `String`;
  at `[[String]]` it happened to decode as the list of captures and now
  needs the tuple type `[(String, String)]`).

- **The per-pass shadow checks for a local named `div`, `mod`, `quot`,
  `rem` or `seq` are retired.** The emitter's backtick-operator arm, its
  `let … in seq` and prefix-`seq` lowerings and the demand analyses' `seq`
  rules each asked whether a local binder shadowed the spelling before
  applying the builtin's rule; import resolution respells such a binder
  (`modules.rs` `Rename::local`), so the spelling is never a local at
  those stages. The checks that guard a program's own names against a
  same-named local — the folder's CAF and function masking, the inliners'
  relocation and operator gates, the demand analyses' unknown-callee rule
  for a backtick local (`` a `f` b `` under a parameter `f`) — are
  unchanged.
- **Import and export lists select constructors, record fields and class
  methods as in Haskell 2010** (breaking for programs that relied on the
  old program-wide names). `module A (T)` exports the type without its
  constructors and fields, `module A (C)` the class without its methods;
  write `T(..)`, `C(..)` or an explicit `T(C1, f)`. An import list brings
  a type's constructors and fields with `T(..)` or a member list `T(C1,
  f)`, and a class's methods with `C(..)` or by naming them; a
  constructor cannot be
  imported by itself ("module 'A' does not export 'C1' by itself: 'C1' is
  a data constructor of 'T'"). A qualified-only import keeps its
  constructors qualified (`Q.Circle`). A module's own declaration of a
  constructor named like the Prelude's no longer replaces it in the
  Prelude's own code, and a class declared in the entry module under the
  name of a Prelude class (`class Eq`) is a class of its own: `deriving
  (Eq)` then names it, and fails, as in GHC — hide the Prelude's class
  first to use the name.
- **A fixity declaration for an operator its module does not define is
  rejected** (breaking for programs that wrote one), as in GHC ("The
  fixity signature … lacks an accompanying binding"). `infixl 6 +` in a
  user module, a declaration for an imported operator, or one for a
  name defined nowhere used to be accepted and applied to the spelling;
  under the rule above it has no operator to attach to. An operator
  keeps the fixity its defining module gave it in every module that
  uses it; to migrate, delete the declaration (or move it next to the
  operator's definition).
- **A module's own operator spelled like a Prelude operator no longer
  inherits the Prelude's fixity** (breaking for programs that relied on
  it; GHC's rule). A module that defines its own `+`, `<>`-like or
  `elem`-like function (with `import Prelude hiding`, or under the
  shadowing rules) and uses it infix gets that operator's own
  declaration, and `infixl 9` without one, where the spelling used to
  supply `infixl 6` and so on: `a + b * c` over such a `+` now groups as
  `(a + b) * c`. To migrate, declare the fixity next to the definition
  (`infixl 6 +`).
- **Errors in the grouping of an infix expression are reported after
  the module's imports are resolved**, since the grouping needs them.
  The messages and positions are the same, except that a chain error
  at a backtick operator now points at the operator's opening backtick
  rather than at the token after it; a program with both a syntax error
  and a grouping error reports the syntax error first.
- **Name clashes between imports are reported where the name is used,
  not at the import** (the per-module scopes above; GHC's rule). Two
  unqualified imports that both provide a name no longer make the
  program fail with "importing 'B' unqualified conflicts with …": the
  program compiles until the name is written bare, and that use is the
  "Ambiguous occurrence" error. A module's own definition wins over an
  imported one of the same name without a `hiding` clause (GHC calls the
  use ambiguous). One import-time check remains, for every module of the
  program: an unqualified import that provides a Prelude name at a
  DIFFERENT type is still rejected, with the qualified import spelled
  out (`import Data.Map` unqualified); at the same type the import's
  definition shadows the Prelude's in the importing module only.
- **A module sees only what it declares or imports** (breaking for
  programs that relied on the leak). With one namespace for the whole
  program, a module could use a function of a module it never imported —
  as long as some other module of the program imported it — or a
  function of the entry module. That reference is now "Unbound variable"
  in the file that wrote it, as in GHC; add the missing import.
- **Redefining a Prelude name at another type always compiles.** The
  entry module's definition has its own canonical name, so it cannot
  disturb the Prelude: `replicate :: Int -> String -> String` used to be
  rejected because the Prelude's own `replicate` body no longer
  type-checked against it. Still rejected in the entry module, unless
  the name is hidden with `import Prelude hiding (…)`: a name the
  Prelude's own functions use, a definition at the Prelude's own type,
  and a record field named like a Prelude function.
- **`Alias.name` names exactly what the aliased module exports.** A
  declaration of a module the aliased module imports but does not pass
  on is not reachable through the alias, and a qualified name written
  with a module's full name instead of the declared alias
  (`Data.Map.Map` under `import qualified Data.Map as M`) no longer
  resolves by coincidence. A qualified reference that resolves to a
  Prelude function, a record field or a class method cannot be written
  under a local binding of that same plain name (`f maybe = M.maybe …`);
  that used to be captured by the local silently and is now an error
  naming the deviation.
- **`export` names the Lua host's key, not the internal name.** An
  exported declaration follows import lists, `hiding` and export lists
  like any other; the key in the returned table is the name the
  declaration has in its own module. Two modules exporting one name is
  a compile error (one silently replaced the other).
- **Diagnostics.** A hidden name's error carries a note saying whether
  the import list leaves it out or the imported module keeps it back. A
  type is shown module-qualified (`A.Config`) only when another type of
  the program shares its name. An unqualified import that conflicts with
  the Prelude inside an imported module names that module and its file.
- **Emitted Lua**: byte-identical for a program without imports. In a
  program with imports the numbering of the function slots may differ
  (FFI declarations are emitted in the order of their canonical names).

- **An export list now gates transitive names** (Haskell 2010 §5.2,
  breaking). When a module carries a header export list, names from ITS
  imports no longer leak through to its importers unless the list passes
  them on — via a `module X` re-export or by naming the entity. The gate
  is per-import-edge, like a `hiding` clause: importing the origin
  module directly still makes the name visible. Modules WITHOUT an
  export list are unchanged (their imports still pass through). Code
  that relied on the leak imports the origin module explicitly — which
  is the same fix GHC would demand. Derived JSON codecs are unaffected:
  a gated module's `deriving (ToJSON, FromJSON)` resolves the JSON
  combinators in the defining module's scope (by canonical name), not
  the root's, so the root does not need `import JSON`. Case
  `gated_json_derive.mll`.
- **Import lists are checked against the export list** (breaking).
  `import A (f)` when A carries an export list that does not offer `f`
  is now a compile error — "module 'A' does not export 'f'" — exactly
  GHC's behavior (verified against runghc 9.14.1); previously the
  explicit request made the name visible past A's export list. The
  offered surface is A's listed entities, everything its `module X`
  re-exports pass on, plus constructors, record fields, and class
  methods (global names that travel with their type or class). Hiding
  an unoffered name (`import A hiding (f)`) warns instead of erroring,
  matching GHC's `-Wdodgy-imports`. Imports of modules without an
  export list are unchecked, as before. Modules without a list are
  unchanged.

## [0.1.8] - 2026-09-09

### Added

- **`fromIntegral`** (GHC parity): `fromIntegral :: (Integral a, Num b)
  => a -> b`, GHC's `fromInteger . toInteger`, over `Int`/`Integer`/
  `Number` sources and targets. Case `from_integral.mll` (GHC-goldened).

- **Pattern guards and `let` qualifiers in guards** (Haskell 2010 §3.13).
  A guard is now a full qualifier list: boolean tests, pattern guards
  (`| Just v <- M.lookup k m, v > 100 = …` — binding `v` for the rest of
  the guard and the body, falling through to the next guard or the next
  equation on mismatch) and `let` bindings, in function clauses, case
  alternatives, `where` bindings, and instance/class-default methods.
  Both forms used to be parse errors with rewrite hints. The parser
  lowers a binding-qualifier chain to lazily `let`-bound join points —
  nothing is evaluated twice (a pattern guard's scrutinee in particular),
  untaken alternatives are never evaluated, and clause fall-through is
  preserved by merging the equations from the first pattern-guard clause
  on into one join-point spine. All-boolean chains still fold to `&&`
  exactly as before, and nothing downstream of the parser changed. Case
  `pattern_guards.mll` (GHC-goldened, byte-identical).

- **`floor`, `ceiling`, `truncate`, `round`** in the Prelude, with GHC's
  names and semantics — `truncate` toward zero, `round` half to even —
  typed `Number -> Int` (the RealFrac generalization stays deferred with
  the tower's upper rungs; see CAVEATS). `LMath.floor`/`LMath.ceil` are
  unchanged, and `floor` is the same primitive in both, so `import LMath`
  programs keep compiling. Case `rounding.mll` (GHC-goldened; ties,
  negatives, and integral doubles past 2^52).

- **`<>` concatenates lists** (GHC parity). `[a]` is a `Semigroup` with
  `(<>) = (++)`, so `xs <> ys` now compiles and concatenates at concrete
  list types, matching GHC. It previously errored with a note directing
  the user to `++`; `++` still works and is unchanged, and `<>` on
  `String` is likewise unchanged.

- **The differential program corpus** (`mll-tests/tests/programs/`,
  see its README): twenty-five whole programs in the subset mata-ll
  and GHC share — a JSON parser, a Sudoku solver, an expression
  interpreter and a mini Lisp, a hand-rolled State monad, Dijkstra
  over a leftist heap, Huffman coding, Conway's Life, dynamic
  programming over lazy tables, IORef/STArray algorithms, a typeclass
  tower, and more — each run under real GHC, in-process under `cargo
  test`, and under Lua 5.4/5.5/LuaJIT, with the outputs compared
  byte for byte. The corpus admits no exclusions (the golden generator
  and the registry test both refuse one), so it doubles as the 0.2
  compatibility corpus. Programs may `import LString`; the GHC twin
  resolves it to `tests/ghc-golden/LString.hs`, a `[Char]` port with
  Lua's index rules. The first run found the six defects fixed below.

- **GHC's defaults for user Functor/Applicative/Monad instances.** An
  instance writes `fmap`, `pure` with `<*>` or `liftA2`, and `>>=`, as
  under GHC: `<$>` defaults to `fmap`, `<*>` and `liftA2` to each other,
  `>>` to `>>=`, `return` to `pure`. `f <$> m` on a user Functor used to
  be "No instance for '<$>'", and a Monad instance had to spell out
  `>>` and `return`.

- **`subtract`** in the Prelude (GHC's section-friendly `(-)`).

- **GHC's Eq and Show class shapes.** `/=` is a method of the builtin
  `Eq` class and `showsPrec` a method of `Show`, each pair defaulting
  through the other exactly as in base, so an instance may define
  either one (`/=` alone used to be rejected as "not a method";
  `showsPrec` did not exist). The Prelude gains `ShowS`, `shows`,
  `showString` and `showParen`. A derived `Show` shows a positional
  field, and `Just` its payload, at precedence 11 through the field
  type's own `showsPrec`: a hand-written precedence-aware instance
  decides its own parentheses, and a `show`-only instance is never
  parenthesized — `Just Raw 3`, as under GHC (it used to be
  parenthesized by inspecting the string). `showList` is deliberately
  absent (see HASKDIFF).

- **Type signatures on `where`, `let` and do-`let` bindings.** A
  binding group may carry signature lines (`h :: Bool -> String`,
  `twice, thrice :: Int -> Int`), before or after the equations they
  name, for value, function, multi-equation and guarded bindings alike;
  they used to die in the parser with "Expected '=', found '::'". The
  body is checked against the signature with its variables rigid, as a
  top-level body is: a less general body is "Type signature for the
  local binding 'h' doesn't match", a class use the signature does not
  provide is "No instance for 'Num a'", a body that ties the local
  variable to the enclosing definition is rejected, and a signature
  without a binding or a duplicate signature is a parse error — GHC's
  four rejections. A local signature's variables are the binding's own
  (GHC without ScopedTypeVariables), so `tag :: a -> String` under `f
  :: Show a => a -> String` is a new `a` and `tag` is polymorphic; an
  unconstrained polymorphic local signature generalizes. A
  class-constrained local signature is rejected with a note (HASKDIFF:
  local bindings stay monomorphic in class-constrained variables).
  Pinned by `cases/local_signatures.mll` against the GHC golden and by
  `local_signature_rejections`.

- **One module through several import forms at once.** `import Data.Map
  (Map)` next to `import qualified Data.Map as M`, or two aliases of one
  module, now name the SAME declarations: module resolution keeps one
  canonical copy per origin module and resolves every alias to it, so the
  type is one type and its instances are declared once. Before, each
  alias spliced in a prefixed COPY of the module, which duplicated the
  constructors ("Duplicate data constructor"), made `T` and `M.T`
  different types, and declared an instance on a builtin type once per
  form. Only the names an import form makes visible enter the flat
  namespace (the collision check used to reject `import Data.Map (Map)`
  over `null`); the rest are renamed out of the way and stay reachable
  through the alias, while a bare `filter` or `null` keeps its Prelude
  meaning. Qualified constructors (`M.Rect 1 2`, in expressions, record
  construction and patterns), class methods and record fields resolve
  through an alias as in GHC.
- **`Monad (Either e)`** — base's instance (`Right` binds, `Left`
  short-circuits), so do-notation, `>>=`/`>>`, `mapM`/`traverse`/
  `sequence`/`forM` and the `Control.Monad` combinators work over
  `Either e` as under GHC. `Either e` already had Functor, Applicative,
  Foldable and Traversable; `>>=` on it was "No instance".
- **Prelude `lookup`** — GHC's association-list lookup, `Eq a => a ->
  [(a, b)] -> Maybe b`, which did not exist (only Data.Map's qualified
  one did).
- **`Data.IORef`** — GHC's plain mutable IO cell: `newIORef`, `readIORef`,
  `writeIORef`, `modifyIORef`, `modifyIORef'`, with GHC's exact laziness
  (writes don't force the value; `modifyIORef` stores the unevaluated
  `f old`; `modifyIORef'` forces to WHNF) and `instance Eq (IORef a)` as
  pointer identity. Polymorphic in the element, not region-scoped; in
  run-once do-block position the operations compile to bare Lua table
  reads/writes. The `atomicModifyIORef`/`mkWeakIORef` family is
  deliberately absent (single-threaded host, no weak-reference hook) —
  see HASKDIFF.

- **A speed-of-light benchmark suite** (`bench/`): idiomatic workloads,
  each timed against a handwritten-Lua twin that must print
  byte-identical output; the mll/twin ratio per workload ranks
  optimization work (baseline in `bench/README.md`). The original
  hm_churn mislabeled itself — measured, 81% of its wall time was a
  million lookups against a static map — so it split into `hm_lookup`
  (the read hammer) and a rebuilt `hm_churn` that actually churns
  (interleaved persistent insert/delete): the split surfaced that
  value-semantics write turnover really costs ~800x the mutating twin,
  a number the old blend hid at 47x.

### Fixed

- **`-0.0` and an FFI-leaked integer-subtype `Number` split structural map
  keys.** The structural-key encoder spelled `-0.0` as `"n-0"` next to
  `0.0`'s `"n0"`, and Lua's integer subtype `2` (from `tonumber`, the math
  library, or any FFI result) as `"i2"` next to the float `2.0`'s `"n2"` —
  two map entries for values `==` says (and GHC treats as) one key, with
  lookups landing on either. The encoder now encodes by numeric value: an
  integral float encodes as the equal integer, and `-0.0` as `0` (on
  LuaJIT's single number type, `-0.0` normalizes by hand). The scalar
  store always agreed via Lua's own key normalization. Cases
  `negative_zero_keys.mll` (GHC-goldened; scalar + tuple/list/Maybe keys,
  both insertion orders, `Data.Map` and `Data.Set`) and
  `int_subtype_keys.mll` (self-asserting; the subtype is Lua-only). One
  measured residual is pinned as the first entry in DIVERGENCES.md: a
  scalar key whose last write was `-0.0` *shows* as `0.0` (GHC keeps the
  written spelling); size/lookup/member/delete and all structural shapes
  match GHC.

- **Layout continuation lines the parser refused.** A data declaration
  whose `=` and `|` start on the following lines (`data T\n    = A\n
  | B`), and a case alternative whose guard chain starts on the line
  after its pattern (`Just a\n    | a < 0 -> …`), were parse errors
  ("Expected '=' / '->', found start of a new line"). A guard chain now
  also stops at a `|` that is indented no deeper than the alternatives'
  column, so the enclosing clause's own `| otherwise = …` after a
  guarded alternative is parsed as the clause's guard rather than
  swallowed as one more alternative guard. Found by the program corpus.

- **Foldable/Monad-generic calls inside `runST (do …)`.** `forM_`,
  `when` and the other `Monad m =>` functions failed with "No instance
  for 'Monad (ST s)'": the builtin ST instances were registered without
  a context, so the structural fallback demanded `Monad s` of the
  rank-2 state token. They now declare the empty context, like
  `Either e`'s. Found by the program corpus.

- **A curried lambda behind a newtype kept its type's arity.** After
  newtype erasure and inlining, `\_ -> pure ()` in a `State s` monad is
  `\_ -> (\s -> ((), s))` at type `a -> State s ()` — one arrow. The
  emitter flattened it into a two-parameter Lua function, so the bind's
  `f a` returned a bare pair and the next state step crashed with
  "attempt to call a table value". Lambda flattening now stops at the
  type's arrow count. Found by the program corpus (`state_monad.mll`).

- **A polymorphic function used with a dead type variable no longer
  runs a sibling's specialization (miscompile).** With `f :: Show a =>
  a -> b -> String; f x _ = show x`, a use such as `f (1 :: Int) []`
  leaves `b` uninstantiated — a DEAD variable, unconstrained and never
  reaching the body. Monomorphization treated the use as "cannot
  specialize" and pointed it at the lexically-smallest specialization
  of `f` that happened to exist, whatever its type: the Number copy
  printed `1.0`, the String copy died with "attempt to get length of a
  number value", and with no sibling the generic copy's type-erased
  `show` printed a derived `T 1` as `(1)`. A use whose residual
  variables are all dead now specializes at the canonicalized use type
  exactly as a concrete use does (the route arity-widening uses already
  took), and the sibling fallback is gone: a use with a LIVE residual
  variable resolves to the enclosing specialization or stays on the
  generic copy, never on an arbitrary sibling. Pinned by
  `cases/dead_var_specialization.mll` against the GHC golden.
- **The type-erased runtime `foldl` is lazy in its accumulator, like
  the compiled `[]` instance and GHC.** It applied `f` eagerly per
  element, so `foldl (\_ x -> x `seq` 1) 0 [undefined, []]` raised
  `Prelude.undefined` through a generic copy (the one the dead-variable
  bug above kept alive) where GHC prints `1`. Each step now suspends
  `f acc x` and the chain is forced once at the end, so the two twins
  share one strictness. Pinned by `cases/foldl_lazy_accumulator.mll`
  against the GHC golden.
- **A NaN key no longer crashes `hmInsert`/`hmFromList` with "table
  index is NaN".** Lua refuses NaN as a table index, and the scalar
  HashMap path indexed the store by the raw key; a structural key
  carrying a NaN encoded to the fixed string `nnan`, so every NaN was
  one key and `hmLookup (nan, 1)` FOUND an earlier `(nan, 1)` where
  `Data.Map` (`compare nan _ = GT`, `nan == nan = False`) answers
  Nothing. A NaN key now lands under a fresh per-insert box (a fresh
  encoding token for structural keys): the size grows, nothing ever
  matches the entry, `keys`/`toList` hand the NaN back, and NaN-bearing
  keys enumerate after the ordinary ones in insertion order — GHC's
  order when the NaN keys come last (HASKDIFF records where GHC's
  history-dependent tree order differs). A map holding a NaN key is
  refused at the FFI boundary with a plain error (a Lua host table
  cannot hold it). Pinned by `cases/nan_map_keys.mll` (Data.Map and
  Data.Set) against the GHC golden.
- **STArray stores are lazy, like GHC's boxed arrays.** `newSTArray`,
  `writeSTArray` and `newSTArrayFromList` used to evaluate the stored
  value, so `writeSTArray arr i (error …)` raised even when the slot
  was never read, where GHC is silent. A slot now holds the value as
  given; `readSTArray` forces the slot it returns (the one remaining
  read-side difference is documented in HASKDIFF), and `modifySTArray`
  stores its result evaluated to WHNF.
- **A hand-written `Eq` instance inside a list, `Maybe` or tuple was a
  Lua syntax error.** The structural `==` embeds the element's method
  by its compiler name, and a user instance's operator method (`==_T`)
  was spliced in unsanitized (`__mll_list_eq(==_T, …)`), so `[T] == [T]`
  with an `instance Eq T` failed to load. Every specialization payload
  name now goes through the same sanitizer as a reference.
- **A single-clause function with a constructor pattern, fewer patterns
  than arrows and a function-valued body returned the function
  unapplied** (`addTo (Box n) = (+ n)`; `addTo (Box 3) 4` printed a
  function value): the destructuring emitter declared its eta padding
  but never consumed it — the third shape of the N-ary convention bug
  fixed for multi-clause and where-local functions earlier.

### Changed

- **The type-erased container-show shims are deleted.** `show_List_`,
  `show_Maybe` and their `showsPrec` twins (each a bare `return show(x)`)
  are gone from the runtime and the known-name seeds: since constrained
  existentials compose a real Show dictionary, no well-typed program
  reached them. The verifier keeps the names on its deny-list, so a
  compiler regression that resolved to one again would fail loudly at
  compile time instead of calling nil at run time.

- **One table per mirrored family inside the compiler.** The ST array
  and IORef intrinsics are one table (`intrinsics.rs`: source name,
  action-closure name, fused name, strictness mask) read by demand
  analysis, name sanitization, the fused emitter, the known-name seeds
  and the strictness harness; the runtime renames are a table the
  known-name seeds derive from; the show family is read off the runtime
  text; the per-operand strictness the expression-splitting pass uses is
  codegen's own statement of its operator lowering; and the action
  emitter and its WHNF claim are two exhaustive matches over one
  classifier. A test pins every runtime name any compiler table mentions
  to a binding in the runtime text — its first run found `eq_Ordering`
  seeded as a runtime value that does not exist. One visible effect: a
  parenthesised `(readSTArray arr i)` in a do-block now takes the fused
  direct call like the bare spelling (the claim already treated the
  parens as transparent; the emitter did not).

- **Stamp refutation after every optimisation pass.** Test builds refute
  the annotation engine after each engine-carrying Lua pass, over the
  tree that pass left, instead of only over the final tree — an
  over-claim a later structured rewrite erased is now reported, prefixed
  with the pass it followed.

- **lua-compat refuses a stale compiler binary.** The corpus script,
  which prefers `target/release/mll`, exits with an error when that
  binary is older than the compiler sources (`MLL_ALLOW_STALE=1`
  overrides).

- **ST array reads are spelled inline, and a read settles its slot.** A
  do-block `x <- readSTArray arr i` compiles to the slot load and a thunk
  test at its site (`__mll_st_settle` is the arm a stored suspension
  takes: forced, written back into the slot, returned) instead of a call
  to the `__mll_st_read` helper, which now serves only an index the
  emitted operand cannot duplicate (a `div` call). Same values, same
  laziness (a stored bottom is still silent until read); one call fewer
  per read on every VM, and the LuaJIT tracker canary no longer runs in
  two modes: the helper's hot-function trace was specialized to whichever
  slot type — number or suspension — its recording call happened to
  load, and the other type left the trace on every read for the rest of
  the run, decided per process by the hotcount hash under ASLR (8x or
  6.6x realtime). Thunklift now settles a declared name once every
  assignment to it has passed, a preceding branch's included, so a
  suspension over such a binding still lifts to a carrier.


- **Closure-free thunks for the multi-binding `let` shape, and four
  captures.** A `let` with several bindings is emitted as forward-declared
  locals assigned in order, and the thunk-lift pass declined every
  suspension capturing one of them (a forward-declared name is
  reassigned after its declaration, and value capture must equal the
  closure's variable capture). A name declared in the block being
  walked and assigned exactly once, at that block level, before the
  suspension, is now recognized as settled — its value is final — so
  those suspensions lift to the table carriers LuaJIT traces through
  (a `__thunk(function() … end)` closure aborts the trace). The carrier
  family grew to four captures (`__mll_tk4`). Measured on the tracker
  canary, whose lazy array stores (above) had turned three hot bindings
  into closures: 6.2-6.6x → 7.2x realtime on LuaJIT.
- **A conditional whose guard establishes its divisor nonzero is
  evaluated eagerly in a lazy position.** `if … && le > ls then x mod
  (le - ls) else …` cannot trap (two Ints that compare unequal differ by
  a nonzero amount, wrapping included), so it is as safe to evaluate at
  binding time as a literal divisor; `a /= 0`, `0 < a` and `a > 0`
  establish `a` nonzero the same way. A `>=` guard establishes nothing
  and that shape stays suspended (pinned: an undemanded `x mod (a - b)`
  with `a == b` never runs). Tracker canary: 7.2x → 7.6x realtime.

- **Exact-first-force let/where eagerization: hot bindings with
  EXPENSIVE right-hand sides stop allocating thunks.** The strict-let
  rule used to require a structurally cheap RHS even for a provably
  demanded binding, because eagerly running an expensive RHS past other
  computation could surface a different bottom than (unoptimized) GHC —
  so the persistent-map churn loop built a thunk per derived map
  version and forced it one line later. The new analysis
  (`exact_demanded_bindings`) proves the stronger property that makes
  eager evaluation EXACT, not just eventually-equivalent: the group
  body's evaluation forces the binding before anything else can bottom,
  walking case/if scrutinees and the strict argument positions of
  entry-forcing runtime callees (`demand::ENTRY_FORCED`, a stronger
  contract than the strictness rows — a row says "forced during the
  run", the mask says "forced before any of the callee's own work" —
  with every sibling argument bottom-free-to-force), chaining through
  sibling RHSes and aliases. Bindings on the chain emit as direct eager
  assignments in all three let emitters (value position, where groups,
  and the do-block chain clause bodies route through). hm_churn's loop
  went from two thunk allocations + forces per iteration to two direct
  calls (56x -> 30x over the mutating twin on Lua 5.5, 44x -> 12x on
  LuaJIT), and ioref_loop halved on PUC (30.5x -> 15.5x). A
  contract test pins `ENTRY_FORCED` inside the strictness rows, and
  `exact_let_eager`/`exact_let_eager_hm` pin the semantics — including
  that off-chain bindings still never run.

- **HashMap runtime ops inline their entry fast paths.** The
  scalar-key check is gated on `type(k) == "table"` (a scalar key skips
  the helper call), argument forces are gated on the thunk metatable
  (`__force`'s own first test, so semantics are identical and the
  strictness rows still hold — a thunked argument is still forced), and
  the write bodies (`hmInsert`/`hmDelete`, both key flavors) read the
  newest-version store behind one inline `m.t` check instead of an
  unconditional reroot call — the shape `hmLookup` always had. Together
  with the eagerization and the fused-lookup slot this puts the churn
  loop's per-iteration cost at: two runtime calls, two handle
  allocations (a persistent version IS a fresh handle), three table
  ops.

- **Int literal patterns compare natively.** A numeric literal pattern
  is Num-polymorphic, so every match went through the type-directed
  `__mll_lit_eq` helper (the scrutinee may be a boxed Integer). The TIR
  literal pattern now carries its checked type, and a pattern resolved
  to machine `Int` emits a native `==` — one call per iteration gone
  from every counting loop's base case (`go 0 acc = …`); unresolved,
  defaulted (Integer), `Number`, and `i64::MIN` patterns keep the
  helper. Pinned byte-exact against GHC in `lit_pat_native_eq`
  (negative literals, big-Integer magnitudes beyond double precision,
  nested tuple/cons/Just positions over lazy fields, a defaulted local).

- **Fused pipelines inline small stage and fold bodies — the loop IS
  the handwritten one.** When a `map`/`filter` stage or the fold
  function of a fused pipeline is a small pure function (a module or
  where-bound single-clause definition with a cheap body, a lambda, a
  section), its body is emitted in place of the per-element call with
  the parameters substituted by the loop locals:
  `foldl' step 0 (filter odd (map (* 3) [1 .. n]))` with a where-bound
  `step a x = (a + x) \`mod\` p` now compiles to
  `a = (a + x0) % p` under `if x0 % 2 ~= 0`-style native tests — zero
  per-element calls, exactly the twin. The fusion strictness gates are
  computed on the original function values, unchanged; only the call's
  emission is replaced by the same body. Relocation is gated: a body
  referencing any local at its definition, or a name locally shadowed
  at the fusion site, keeps the closure call (pinned by the shadow trap
  in `cases/list_fusion_inline.mll`, byte-exact against GHC).
  list_pipeline drops from 29x to 8.1x the handwritten twin on Lua 5.5
  (wall 0.038s -> 0.010s) and from 2.1x to 1.4x on LuaJIT. Three
  general improvements feed the same rewrite and help all code:
  Prelude `odd` is a direct definition (`n \`rem\` 2 /= 0`,
  extensionally identical to `not . even`), saturated Prelude `not`
  emits natively (`(operand == false)` — the operand is typed `Bool`,
  on which that comparison IS Lua's `not`), and the cheapness
  predicates now recognize `rem`/`quot` and saturated primitive
  typeclass-method applications (`x > 5` reaches codegen as
  `ord_gt__Int x 5`) as the operator expressions they emit as.

- **Integer division of multi-limb operands is schoolbook (Knuth
  Algorithm D), replacing the bit-by-bit binary loop.** The magnitude
  divide now runs O(#dividend-limbs × #divisor-limbs) limb steps
  instead of O(dividend-bits) shift-subtract rounds, with a dedicated
  single-limb short-division path; every intermediate stays below 2^49,
  so the routine is exact on integer-Lua and doubles-only hosts alike.
  Dividing a ~9600-bit number by a ~4800-bit one is 16x faster on
  Lua 5.5 and 45x on LuaJIT (the gap grows with operand size), and
  decimal `show` of large Integers — repeated division — speeds up with
  it. Small-operand division keeps its native fast path unchanged.
  Pinned by `cases/integer_bigdiv.mll`: a byte-exact GHC (GMP) golden
  over every algorithm path — one-limb divisors, top-heavy divisors
  whose quotient estimate clamps, the add-back shape (2^95 over
  2^71+1), exact multiples and their ±1 neighbors — across all four
  sign combinations, with the divMod/quotRem and remainder-sign laws
  asserted per pair; the algorithm core was additionally verified
  against Python bignum on 6738 magnitude pairs (481 of them through
  the rare add-back branch) on both VMs.

- **Generated code allocates less and forces less on hot paths.** Four
  measurement-driven codegen changes, semantics unchanged (all pinned by
  the strictness-contract harness and the GHC goldens): references to
  runtime-provided functions are no longer defensively `__force`d (they
  can never be thunks); the strict-accumulator shape
  `let z = e in z `seq` rest` binds `z` eagerly instead of allocating a
  thunk it forces on the next line — this also removes the closure birth
  that aborted LuaJIT traces in strict folds; the boxed-Integer runtime
  ops carry per-argument strictness rows, so their call sites pass raw
  expressions instead of argument thunks; and Integer literals intern
  into the existing `__mll_biglit` constant pool instead of re-running
  `fromInteger` at every evaluation. A second batch continues the same
  program: a bare variable in a strict argument position passes raw (the
  callee's pinned force does the work — the call-site force was a
  duplicate); `map`/`filter`/`zipWith` force their function argument
  once per call instead of once per element and read the head of a
  just-forced cell directly; and `mod` by a nonzero integer literal
  emits native `%` (identical floor semantics, no trap possible)
  instead of the `__mll_mod` helper call. Measured on the bench suite
  across both batches (Lua 5.5 wall time): list_pipeline −22%,
  integer_arith −18%, arith_loop −13%, ioref_loop −10%; LuaJIT's
  integer_arith −37%.

- **Strict parameters take a site-forced calling convention.** When a
  parameter is forced on every path through its function and every
  delivery of an argument into it is a visible, position-covering call
  site — the function never escapes as a value, no partial application
  or `$`/`.` closure forwards into the position, and the function is
  not exported to the Lua host — the entry `__force` moves to the call
  sites, which pass raw when the emission proves WHNF-ness and force
  otherwise. One analysis (`analyze_param_conventions`) decides each
  parameter's convention and both ends read it, so callee and call
  sites cannot drift; in WHNF-refutation builds the callee re-checks
  the claim at entry with `__assert_whnf`, so the corpus second pass
  exercises the whole contract. On top of this, `expr_yields_whnf` now
  claims the WHNF-return invariant for direct applications of known
  module functions (declined for newtype-typed and action results — a
  newtype constructor is transparent, so such a result can be a raw
  thunk — and for inline candidates), which lets those call results
  flow into strict positions with no force at all. Together the two
  changes cut the generics_json encode path from 566 to 68 `__force`
  calls per record. Bench (Lua 5.5 wall time): arith_loop −84%
  (19.5x → 3.1x speed-of-light ratio), generics_json −55%
  (144x → 61x), list_pipeline and integer_arith −5% each; the tracker
  canary improves ~9% under LuaJIT (5.3x → 5.8x realtime). The scan
  also learned two escape channels it was blind to: a specialization
  payload's embedded functions (an element eq/show/compare threaded
  through a runtime helper, a dictionary method table) and
  user-operator infix call sites.

- **IO self-loops over IORefs run closure-free.** Two changes: the IO
  self-loop conversion's repeat-safe vocabulary now admits
  `__mll_lit_eq` (the numeric-literal pattern comparison — one
  idempotent force plus a pure compare), whose absence declined the
  conversion for every `go r 0 = …` loop; and a discarded
  `modifyIORef' r (\v -> e)` statement splices the lambda body into
  the read-compute-write sequence instead of allocating the argument
  closure — the loop's last per-iteration allocation. ioref_loop under
  LuaJIT drops from 22x to **1.1x** the handwritten twin (the trace
  compiles end to end; 27x before the round), and Lua 5.5 from 90x to
  31x (−66% wall). Pinned by the GHC-goldened ioref cases, which hit
  the spliced path throughout.

- **`mconcat` is a `Monoid` class method, and the `String` instance
  overrides it with a linear builder.** The class now carries `mconcat`
  with GHC's default (`foldr mappend mempty`), exactly as in base —
  a GHC-parity improvement in itself — and `instance Monoid String`
  overrides it with a `table.concat` builder: the right-nested fold
  copies the whole suffix at every step (O(total bytes²) for a flat
  concatenation), the builder collects the forced elements and joins
  once. Result and forcing behavior are identical to the default
  (String is WHNF-atomic; the spine walk is the demand either way),
  pinned byte-exact against GHC by the `mconcat_method` case and the
  strictness-contract probe. string_build drops 43% on Lua 5.5
  (11.8x → 6.9x speed-of-light) and 37% under LuaJIT; the tracker
  canary improves to 6.0x realtime. A flat `mconcat` over thousands of
  strings also no longer risks LuaJIT's fixed C stack — the builder is
  iterative where the fold recursed per element.

- **The scalar-key HashMap operations carry strictness rows, and a
  nonzero-literal divisor no longer counts as trapping.** Every
  `hashmap_*` body (and its dynamic/encoded twins) forces every
  argument on every path, so `hmInsert`/`hmLookup`/… now have
  per-argument strictness rows (probed by the strictness-contract
  harness like the Integer core), and the eager-argument judgment
  learned that `div`/`mod`/`quot`/`rem` by a nonzero integer literal
  cannot trap (the family's one failure is the zero divisor) —
  mirroring the emission rule that already lowers such `mod` to native
  `%`. Together these stop the hm_churn lookup loop allocating a key
  thunk per iteration and let the insert/delete accumulators run
  eagerly. hm_churn: −78% under LuaJIT (36x → 7.7x speed-of-light; the
  loop now traces) and −25% on Lua 5.5 (55x → 45x); the tracker canary
  reaches 6.2x realtime.

- **Thunks are closure-free.** A suspension used to be
  `__thunk(function() … end)` — one fresh closure per thunk, and closure
  creation (FNEW) is the one bytecode LuaJIT cannot trace through, so
  every lazy allocation aborted the surrounding trace. A new pass
  (thunklift, pass 0 of the optimization pipeline) lifts an eligible
  thunk body to a module-level function created once and rewrites the
  site to a plain table carrying the captured values
  (`__mll_tk2(__mll_tkf[k], x, y)`); lazy-cons tails get an even lighter
  metatable-free carrier (`__mll_gen*`, flavor marked in the cell's
  `__lazy` flag), and the runtime's own list producers (map, filter,
  zipWith, take, append) use it too. Eligibility is where value capture
  provably equals Lua's reference capture: every free local of the body
  is single-assignment and read-only (recursive-let forward references
  and loop-carried parameters keep the closure form), bodies are
  Raw-free, and captures cap at three. The WHNF-refutation corpus pass
  exercises the new `__force` dispatch end to end. LuaJIT wall times:
  list_pipeline −56% (131x → 62x speed-of-light), string_build −50%,
  generics_json −28%, and the tracker canary jumps 6.2x → 8.1x
  realtime; PUC Lua is neutral (the lighter carriers exist precisely to
  keep it so).

- **`case hmLookup k m of Just v -> …; Nothing -> …` fuses to a raw
  slot read.** hashmap_lookup allocates a `Just` cell per hit for a
  value that shape tears apart on the next line — a million such
  allocations in the hm_lookup benchmark. When the scrutinee is a
  direct call of the Prelude `hmLookup` (scalar keys; structural and
  polymorphic keys were already rewritten to generated wrappers) and
  the branches are exactly unguarded `Just`-of-variable-or-wildcard
  and `Nothing`, the case emits a nil test on the raw slot instead,
  unwrapping the stored-nil sentinel in the Just branch exactly as the
  lookup would have. Pinned by hm_lookup_case_fused (hit, miss,
  stored-nil binding, both branch orders, wildcard, and a guarded
  shape that must keep the general path). hm_lookup drops 32% on
  Lua 5.5 (44x → 28x speed-of-light); LuaJIT is unchanged (its traces
  already sank the allocation).

- **List-pipeline fusion.** `foldl' f z` over chains of `map`/`filter`
  stages ending in a range (`[a .. b]` at `Int`) or any list expression
  compiles to ONE loop with no intermediate lists — the deforestation
  the handwritten twin does by hand. It fires when the fold function is
  a named function provably strict in both parameters (its demand row);
  then everything the loop computes eagerly is exactly what the lazy
  pipeline forced, elements flow in the same order, and a filter guards
  only the stages outside it. Mono specializations resolve through a
  new `TFunction::spec_origin` (the mangled `foldl'_IntT…` carries its
  source name), so identity is never parsed out of a spelling. Pinned
  byte-exact against GHC by `list_pipeline_fused` (range and leaf
  sources, stage nesting on both sides of a filter, empty sources, seed
  and argument-order checks). list_pipeline: Lua 5.5 −83% (0.213s →
  0.036s, 162x → 27x speed-of-light), LuaJIT −97% (0.031s → 0.001s —
  2x, the handwritten twin's speed).

- **The boxed-Integer ops take small-magnitude fast paths.** When both
  operands fit two limbs (< 2^48), add/sub/mul/divmod compute natively
  and box the result, skipping the limb walks — divmod's bit-by-bit
  long division was the dominant cost of every small-value `mod`. The
  representation is unchanged (an Integer is the same always-boxed
  table; this is not the rejected type-erased small-int fast path), and
  every bound stays inside the 2^53 double-exact range with explicit
  rounding slack. A GHC-goldened boundary matrix
  (`integer_smallpath_bounds`) straddles the limb and exactness edges
  with both signs and pins byte-exact agreement with GMP. The
  integer_arith benchmark drops another 5.1x on Lua 5.5 (1.72s →
  0.34s; 2.10s → 0.34s for the round) and 4x under LuaJIT.

- **HashMaps are persistent diff+reroot tables.** A map value is now a
  handle onto one mutable Lua store per version family
  (Conchon–Filliâtre persistent hash tables): a write mutates the store
  in place and flips the old handle into a diff recording the previous
  value, so linear derivation — each new map built from the last, the
  shape accumulation folds produce — costs O(1) per write instead of
  copying the whole table, and reads on the newest version stay one raw
  index behind a root check. Reading an *old* version reroots (replays
  the diff chain, reversing it); a chain longer than the map is
  materialized into a fresh store instead, so ping-ponging reads between
  far-apart versions degrade to the old copy-per-op cost rather than
  thrashing. Observationally nothing changes — every version keeps
  answering as an independent value (pinned by `hashmap_versions` across
  read orders, forks, overwrites, stored-`Nothing`, structural keys, and
  the materialize path, and probed by the grown fuzzer below); `hmSize`
  is now O(1) from the handle's maintained count. Bench: hm_churn wall
  time drops ~13x on Lua 5.5 and ~40x under LuaJIT (803x/834x → 56x/44x
  speed-of-light), and hm_lookup *improves* to 23x/1.2x (from 28x/7.4x)
  — under LuaJIT the persistent map now reads at near-native-table
  speed.

- **The backend fuzzer holds map versions.** `HashMap` is a first-class
  type in the fuzz fragment: maps are let-bound, forked, derived
  through insert/delete chains, and read again *after* later versions
  exist — in both read orders, against the reference evaluator's
  independent map values — rather than only built and observed inline.
  The versioned vocabulary ran green against the old copy-on-write
  runtime first, so it was a trustworthy oracle for the representation
  change, and 2000 programs pass against the new one.

- **List fusion grew consumers, a stage, and fold-function forms.**
  `sum` (at Int/Number — native `+`, GHC's left-associated walk) and
  `length` (a pure count: map stages with no filter outside them are
  dropped, exactly the demand lazy `length` exerts, and elements are
  extracted unforced unless a filter's strict predicate demands them)
  now fuse like `foldl'`; a `take` stage fuses with its budget counter
  decremented at the stage's pipeline position and checked before the
  source advances — a spent budget stops the loop before the next cell
  is pulled or forced, exactly where laziness stopped, including the
  cell *after* the element that spends the last budget. The fold
  function may now be a first-class operator (`foldl' (+) 0 …` becomes a
  native in-place step, no call), a lambda or section (a conservative
  syntactic walk proves the body forces its parameters), or a partial
  application (the named row's tail covers the remaining parameters).
  Everything the loop consumes natively — range bounds, take budgets, a
  native step's initial accumulator — is delivered WHNF, and a native
  step forces elements produced by lambda map stages (their result can
  be a raw captured thunk). GHC-goldened across all of it
  (`list_fusion_growth`, 24 pinned lines including bottoms the loop must
  not touch).

- **The demand analyzer sees definitions as emitted.** Two growth items
  with effect beyond fusion: clauses with fewer patterns than their type
  has arrows are analyzed in their eta-padded form (the padded parameter
  applied to the body — codegen's N-ary emission), so point-free
  definitions (`odd = not . even`) finally carry real strictness rows;
  and `(f . g) x` propagates demand through the composition when both
  sides are provably strict unary values. `rem`/`quot` joined the
  strict-operator table (they were missing — `even`'s row was lazy).
  Rows feed the site-forced calling convention everywhere, so these
  widen that optimization too; bench rows and the tracker canary are
  unchanged (7.9x).

### Fixed

- **The call-site inliner no longer captures a body's free names under
  a site local (miscompile).** `addP x = x + p` with a computed module
  constant `p`, called under `let p = 100`, inlined to `x + p` reading
  the LOCAL `p` — the wrong value, and a crash when the local's type
  differed (the pinned shape: the let-bound `p` defaults to Integer,
  a table fed into native arithmetic). Found by reasoning from the
  fused-pipeline inliner's relocation gate, confirmed against runghc;
  the same free-variable gate now declines the inline and the ordinary
  call resolves the module constant. Pinned by
  `cases/inline_shadowed_free_var.mll` against the GHC golden.

- **`show` of an Integer no longer leaks Lua's float subtype as a
  trailing `.0`.** Integer limbs may carry the float subtype on 5.3+
  hosts (carry propagation and machine-number decomposition divide with
  `/`), and `__int_tostring` printed its top decimal group with
  `tostring` — so a float-typed limb reaching a value with a single
  decimal group printed `6.0`. Reachable on the committed runtime
  (`(16777217 - 16777211) :: Integer` printed `6.0` via the
  small-magnitude subtraction fast path) and surfaced by the fuzzer the
  moment the new short division handed a big dividend's limbs to a
  small remainder. The top group is now formatted with `%d` like every
  other group (each group is < 10^7, exact on every host). Pinned by
  `cases/integer_show_subtype.mll` against the GHC golden.

- **The runtime generics have GHC's laziness in their function
  argument and heads.** Day-one behavior, surfaced while auditing the
  fusion gates: `map` applied `f` per cell at SPINE demand (heads were
  computed eagerly, one demand-level early) and `map`/`filter`/`zipWith`
  forced `f` itself once per call — so `length (map ⊥ xs)` crashed where
  GHC prints the length, and `filter (const False) (map (\_ -> ⊥) xs)`
  crashed where GHC folds nothing. Now `map`/`zipWith` build each head
  as a call-by-need suspension of `f x` (the closure-free `__mll_tk`
  carriers; applied once per demanded head, shared thereafter) and never
  force `f` themselves; `filter` forces its predicate only when an
  element exists to test; the type-erased `foldr`/`foldl` fallbacks
  force `f` only when there is a structure to fold. Demand rows and the
  strictness-contract probes updated to match (`map` is Lazy in `f`;
  `filter` is the mask's second deliberate under-claim). The fused
  pipelines absorb the cost where it would matter — every bench row and
  the tracker canary (7.9x) are unchanged, and fused `length` now drops
  undemanded map stages without evaluating their function expressions
  at all, exactly the lazy demand. Pinned GHC-goldened
  (`lazy_generics_parity`: nine shapes whose errors must stay
  untouched, including head-sharing under a double fold).

- **Fused pipelines no longer force what laziness would not have.** The
  round-1 list fusion gated only the FOLD function's strictness; a lazy
  map or filter function (`map (\_ -> 1)`, `filter (\_ -> False)`) left
  elements undemanded in the lazy pipeline that the fused loop computed
  eagerly — `foldl' step 0 (map (\_ -> 1) [error "boom"])` crashed where
  GHC prints the fold of ones (found by predicting the divergence, then
  confirming against runghc). Every stage function is now gated exactly
  like the fold's: a named row, an operator at native scalars, or a
  provably strict lambda — anything unproven declines to the general
  path, whose demand behavior is the reference.

- **A zero-arg `LuaPure` declaration now decodes its result.** A
  host-value read (`props :: LuaPure "system_properties" (HashMap
  String String)`) compiled to a bare global access with no boundary
  conversion, so a raw host table leaked into pure code as if it were
  the internal representation: a host array declared `[Int]` arrived
  as a Lua array instead of a cons list, a bare value declared
  `Maybe a` was never wrapped in `Just`, and a keyed table declared
  `HashMap` stopped working the moment the map representation changed.
  The constant read now runs through the same result decoder as every
  FFI call (scalars still pass through bare). Caught by the proprietary
  acceptance suite; pinned by `ffi_constant_values_decoded`.

- **A partial application no longer defeats the always-cheap parameter
  judgment.** The whole-program call-site analysis lets a function skip
  its entry `__force` when every visible call site passes a cheap
  (never-thunked) argument — but a partial application only covers its
  own spine positions, and the closure it builds forwards the remaining
  parameters raw. One full call with cheap arguments plus one partial
  application could therefore grant always-cheap on a position the
  partial application later fed a thunk, and the callee then inspected
  the thunk table as a value (`pb == "q"` was false for a thunk of
  `"q"` — a wrong answer, not a crash). Call sites now mark every
  position beyond their own spine as potentially thunked; the hidden
  extra positions behind `$`/`.` get the same closure. Pinned by
  `partial_app_uncovered_param` (GHC-goldened).

- **Nil-represented values (`Nothing`, `[]`, `()`) stored under scalar
  `HashMap` keys no longer vanish.** `t[k] = nil` is Lua's delete, so
  `hmFromList [(7, Nothing)]` had size 0 and lookups missed. The scalar
  path now boxes nil values behind a runtime sentinel on every write and
  unwraps on every read, on both FFI marshalling directions too.
  Structural (encoded) keys were unaffected. Found by the grown backend
  fuzzer on its first run.

## [0.1.7] - 2026-08-28

### Added

- **as-patterns.** `name@(Just y)`, `all@(x : rest)` — the full Haskell
  form, in every pattern position.

- **The remaining Haskell `newtype` declaration forms** — record syntax
  (with the brace allowed on the next line), and the same strictness and
  representation guarantees as the positional form.

- **Hexadecimal, octal and binary integer literals, and numeric
  underscores.** `0xFF`, `0o755`, `0b1010`, `1_000_000` — GHC's grammar.

- **A round of surface-syntax parity.** Multi-line import lists; operator
  names as import/`hiding` items; the infix definition form inside class
  and instance bodies (`a <+> b = …`); tuple-pattern bindings in `where`
  blocks; comma-separated pattern-guard qualifiers; implicit `do`/`case`
  blocks close on `,` `]` `}` and `then`/`else`/`of`/`in`/`where`, as
  GHC's layout rule closes them.

- **First-class `($)` and `(.)`.** The bare sections are real functions
  now — `($) (+) 1 2`, `foldr (.) id fs` — with `($)` forwarding the flat
  call protocol and `(.)` building the composed closure; `(&&)`/`(||)`
  as sections keep their short-circuit behavior.

- **`deriving (Generic)` gives `as` renames a meaning.** The derived
  metadata reflects a field's or constructor's *effective* external name
  (`selName`/`conName` return the `as "…"` rename when present), so a
  type deriving only `Generic` may carry renames — the hook for writing
  generic codecs against wire names instead of source names.

- **`deriving (Bounded)`** for enums and single-constructor products,
  plus `Bounded Int`/`Bool`; `Either` derives `Eq` and `Ord`; `Ord Bool`.

- **GADT-syntax constructors work with the derive machinery.** Vanilla
  constructors declared in GADT syntax are accepted by the stock derives
  and by `Generic`/`ToJSON`/`FromJSON`/`LuaDict`; genuinely existential
  or index-refined heads are rejected with the reason.

- **A compiler warnings channel.** `CompileResult` now carries warnings
  (the CLI and the wasm playground print them). First residents: a
  literal pattern match without a catch-all warns with a witness
  (`(not one of 1, 2)`) — on by default, where GHC needs
  `-Wincomplete-patterns`, and the message says so — and a data
  constructor colliding with an import alias warns at the import.

- **The REPL runs IO actions.** An expression of type `IO a` executes
  (declarations and pure values keep printing); the REPL embeds Lua 5.4
  matching the `mll` runner, truncates long output at a character
  boundary, and survives closed stdout and non-UTF-8 stdin.

- **An embedding surface for the `mllc` crate.** `with_compiler_stack`
  (the calibrated-stack prerequisite) and `GIT_COMMIT` are exported, and
  the crate-level docs state the embedding contract and the
  whole-program compilation model.

### Changed

- **`max` and `min` are `Ord` class methods**, overridable per instance,
  as in GHC.

- **Exhaustiveness checking is a Maranget-style usefulness matrix.** All
  columns at once, tuple components, nested constructor arguments, `Bool`
  as a two-constructor domain, and real witnesses (`Just False`,
  `(False, G)`) in the error. Deliberately permissive where coverage is
  undecidable (guarded rows count as covering; non-Bool literals match
  anything for the hard error — the new warning handles the literal
  residue).

- **`head`/`tail` on `[]` carry GHC's messages** —
  `Prelude.head: empty list`, verbatim, with no position prefix.

- **Nothing of the runtime reaches `_G`.** The callback wrappers became
  locals; embedding hosts see a clean global table.

- **Optimizer additions.** Loop-invariant closure hoisting (pass 7);
  cross-binding constant propagation with literal beta-reduction and
  compile-time `show` of `Int`/`Bool` literals; partial applications
  share their thunked captures; iterator lists allocate nothing per
  single-value step; the prelude chunk index is built once per process.

- **Sharper rejections and diagnostics.** Import cycles are reported as
  the actual chain; duplicate type-name declarations, a class method
  declared by two classes, a record field declared by two types, and
  partially applied type aliases are rejected instead of misbehaving
  later; a character literal gets the no-`Char` explanation; a
  missing-context diagnostic names the source variable; an unterminated
  `{-` is an error; every `note:` is a structured note.

### Fixed

- **Multi-clause functions returning functions no longer drop or ignore
  arguments.** The N-ary calling convention declares eta-padding
  parameters for a function whose type has more arrows than its clauses
  bind — but a multi-clause or guarded function never *consumed* the
  padding (`pick True h = h` at four arrows returned `h` unapplied), and
  `where`/`let`-local functions were never padded at all (extra
  arguments in a saturated call were silently discarded). Clause results
  now apply the padding they declared, and local functions get the same
  padding as top-level ones.

- **The dictionary-passing fallback (past the 16-specialisation cap) had
  a cluster of wrong-code and wrong-rejection paths, all closed.** A
  local binder that shadowed a dict-passing global was rewritten as if
  it were the global (Lua "arithmetic on a table value", or a cascade of
  30+ spurious errors); `/=` dispatched through the wrong method;
  list/`Maybe`/tuple `Eq` needed structural dictionaries that were never
  synthesized; a class variable only in result position lost its
  dictionary at some arities; nullary class methods died in the
  dictform; under-applied uses weren't saturated. And a first-class-dict
  error in *dead* generic code no longer rejects the program — the
  diagnosis defers to DCE reachability.

- **An action-typed value binding re-performs.** `let step = putStrLn "x"`
  used twice runs twice — the binding is re-performable, not a memoized
  first run.

- **A round of laziness repairs.** Record-update fields and the
  scrutinee of an irrefutable-first `case` bind lazily; `$` applications
  are no longer treated as cheap to force; a `where`-local of one value
  binding no longer leaks into later bindings; a CAF whose body can trap
  (division, partial match) is thunked instead of evaluated at module
  load; demand analysis respects shadowing (a rebound name no longer
  inherits the outer binding's strictness).

- **Local binders shadow every rewrite.** A local named like a top-level
  function, a runtime special name, or a fast-path callee is just a
  local, in every compiler pass; user `_`/`__`-prefixed names live in a
  namespace disjoint from compiler temporaries.

- **Prelude/runtime GHC parity.** `sortBy` is a stable merge sort;
  `foldl'` seqs the accumulator it passes; `drop` returns the list for
  `n <= 0`; `(!!)` raises on a negative index; `read` validates its
  input; `abs`/`signum` match GHC's signed-zero and NaN edges;
  ByteString accessors are bounds-checked and `bsXor` truncates to the
  shorter operand; `quot`/`rem` get GHC's `infixl 7` fixity; `Integer`
  comparisons coerce plain-number operands.

- **Library fixes.** `Data.Map` `intersection`/`difference` probe the
  second map per entry instead of scanning a keys list (linear, not
  quadratic); `Regex` rejects dangling quantifiers and unknown
  alphanumeric escapes, and a negated character class matches newline;
  `LMath` gains a portable `frexp` and `logBase` takes GHC's argument
  order; `Control.Monad`'s `void`/`join` are `Monad`-polymorphic.

- **Module-system fixes.** Diamond imports merge each module's
  declarations once (no more spurious "Duplicate instance" from a shared
  ancestor); repeated imports of one module merge like GHC's; qualified
  import prefixes reach instance heads and bodies, class defaults, and
  backtick operators.

- **Parser fixes.** A `-` after a record-update brace is subtraction; a
  bare negative literal is not a pattern atom; an operator continuation
  must out-indent its block column; dash runs followed by a symbol
  character lex as operators; block-comment-only lines are whitespace to
  layout; an empty `where` no longer swallows the declarations after it;
  a `do` block must end in an expression statement, reported at the
  offending line.

- **Typechecker fixes.** Composed self-referential substitutions can no
  longer hang inference; GADT exhaustiveness demands a *reachable*
  constructor, not merely a unifiable one, and universals the header
  doesn't name are quantified; operator sections and unary minus emit
  their class constraints; ascription type variables are rigid; every
  equation of a function must bind the same number of arguments (GHC's
  rule); `LuaIO` tuple results are multi-return again.

- **Linear types:** `(!!)` is not a consume-once operator, and a later
  guard's condition is a skippable path — both no longer reject valid
  programs.

- **A tail call from one IO function to another runs in constant
  stack.** An IO function that performs at call time and ends by
  calling a *different* such function (`ping n = … pong (n - 1)`,
  `main = … putStrLn s`, sed's line loop through its helper) forwarded
  the callee through the runner's argument position — one pinned Lua
  frame per crossing, a stack overflow past ~250 000 mutual-recursion
  levels. Only a call to the function *itself* had been emitted as a
  bare Lua tail call. The compiler now classifies every such
  "direct-perform" function module-wide before emitting any body, so a
  saturated tail call to any of them — defined earlier or later in the
  file — is a bare `return callee(...)`, which Lua's tail-call
  elimination reclaims. Same effects, same forcing (the forwarding
  runner was the identity on these results); 2e6-deep `ping`↔`pong`
  now completes on PUC Lua and LuaJIT.

- **A thunked top-level binding referenced before its own definition is
  now forced.** The module layout forward-declares every top-level name
  and seeded them all as "concrete" (safe to read without `__force`);
  a value binding emitted as a thunk only cleared that claim at its own
  emission, so any reference in an earlier-emitted body read the raw
  thunk table. In a strict position that is silently wrong on every
  host — an `if` on a False Bool CAF defined after its user took the
  True branch (a thunk table is truthy). The seeding now predicts each
  slot's shape with the same rules the emission uses (kept in sync by a
  debug assertion), so thunked slots keep their force everywhere. Found
  on LuaJIT, where it made `hasIntegerSubtype` — False there, defined
  below its users — read as True inside the JSON module, mis-routing
  the new `Integer` codecs.

- **An `Integer`-typed literal between 2^53 and 2^63 is exact on
  doubles-only hosts.** Such a literal was emitted as a bare Lua
  numeral and read back by the host, so LuaJIT rounded it before the
  bignum ever saw it (`9223372036854775807 :: Integer` became 2^63).
  A literal bound for a real `fromInteger` now routes through the
  exact `__mll_biglit` decimal pool past 2^53, on every host; machine
  `Int`/`Number` literals keep their documented host representation.

### Removed

- **The `performloop` optimization pass, and its `MLL_OPT_DISABLE`
  name.** It looped the older `return __mll_run_tail(self(...))`
  self-recursion shape, which the emitter stopped producing when
  self tails became bare (0.1.6): two corpus sweeps with the pass
  disabled were byte-identical to the enabled output. Its shape is
  now a plain Lua tail call that the `tailloop` pass loops.
  `MLL_OPT_DISABLE=performloop` is an unknown-pass warning from here
  on; the known names are `parens`, `dead`, `iife`, `force`,
  `tailloop`, `ioloop`.

## [0.1.6] - 2026-08-05

### Changed

- **Orphan instances are rejected only in the main module.** An
  imported module — the stdlib and user libraries — may declare
  instances for classes and types it does not define (the `JSON` module
  now carries `ToJSON`/`FromJSON` instances for `Int`, `[a]`, …).
  mata-ll compiles the whole program together, so there is no
  cross-build incoherence for the rule to guard against in library
  code; the check still catches a rogue instance in the program's own
  module.

- **Direct-perform IO recursion runs in constant stack and stops forcing
  `pure` payloads on the way out — with no loop pass needed.** A
  single-clause IO function's body IS its action ("direct-perform"), but
  every action terminal used to funnel into
  `return __mll_run_tail(...)`: a recursive call sat in the runner's
  ARGUMENT position (one pinned Lua frame per level, stack overflow near
  1e6 depth on shapes the loop passes declined), and each unwinding
  frame re-applied the runner, whose `__force` evaluated a thunk `pure`
  payload GHC never forces (`r <- f 0 undefined` raised where GHC binds
  the bottom unforced). Two emission changes close both at the source:
  `case` action terminals now flatten to statements exactly like `if`
  (guards included), so each branch's `pure e` takes the pure-box
  convention; and a saturated tail call to the function itself emits
  bare — `return self(...)`, the exact form Lua's tail-call elimination
  reclaims the frame for. A 2e6-deep run with every loop pass disabled
  completes in constant stack on PUC Lua and LuaJIT (pinned). The
  tailloop pass now claims these bare self-tails (same loops as before),
  and the performloop pass converts nothing on new output — it stays as
  a backstop. Non-exhaustive `case` expressions in flattened positions
  now raise GHC's `Non-exhaustive patterns` error instead of silently
  yielding `nil`.

- **A first-class `pure e` protects an unsafe payload with the pure box.**
  The higher-order emission (`fmap f (return e)`, an inlined
  `id (pure undefined)`) built `function() return <payload> end` with the
  payload always bare; when that closure reached a forwarding runner, the
  raw payload thunk escaped to a consumer that forced it — raising where
  GHC binds the bottom unforced (pinned: first_class_pure_bottom). The
  payload now takes the same escape decision as an escaping `pure`
  terminal: provably-safe values stay bare, anything a runner could
  wrongly force or call crosses in a `__mll_pure` box stripped by exactly
  one consuming unbox.

- **`undefined` is no longer treated as an already-evaluated value.** The
  module-level "these prelude names are plain functions, never thunks"
  concreteness seed wrongly listed `undefined` — which the runtime binds
  to a THUNK that raises when forced. The claim let `pure undefined`
  escape bare (the consumer's runner then forced it, raising where GHC
  9.14.1 prints the program's real output; pinned: case_pure_bottom,
  if_pure_bottom) and let bindings read it force-free. `undefined` now
  gets the ordinary lazy treatment: referenced freely, raising only when
  demanded.

- **`mllc::CompileOptions` gains `disable_opt_passes`** — the
  `MLL_OPT_DISABLE` pass-skip list as a per-compile option (the
  environment variable still works and is overridden when the option is
  set). Lets embedders and the test suite pin unoptimized emission
  without mutating process-global state.

- **Eta-expanded point-free definitions shed a runtime `__force` call —
  and usually the closure behind it.** A definition like `f = foldr g z`
  (fewer clause parameters than the type has arrows) compiled to
  `return __force(<closure>)(_eta0)`: the `__force` was a no-op on the
  already-evaluated closure, kept only because its call parentheses
  provided the grouping Lua's grammar demands before `(args)`. The
  emission now writes the grouping parens directly, and the existing
  immediate-call collapse then inlines the application — the body
  becomes `local _pa0 = _eta0; return foldr(g, z, _pa0)`, dropping one
  runtime call plus one closure allocation per invocation of each
  eta-expanded function. Behavior is byte-identical on every affected
  program; 24 of 428 corpus files change, all in exactly this shape.

- **Self-recursive IO functions compile to loops.** The IO emission
  builds an action closure per recursive step (`countdown n = do …;
  countdown (n - 1)` allocated a fresh closure, two calls and a runner
  dispatch each iteration); such functions now run their self-loop
  inside one closure as a `while` loop. Build-time semantics are
  unchanged — the pattern-match dispatch still runs when the action is
  built, so `seq (f undefined) ()` raises exactly as GHC does (pinned
  against real GHC) — as are effect order, laziness and sharing (fresh
  per-iteration locals for captures). The tracker benchmark's full-song
  decode drops from 107 s to 76 s under LuaJIT with byte-identical
  output; a plain IO counting loop runs ~1.5× faster. Functions where
  safety cannot be proven keep the call form; disable with
  `MLL_OPT_DISABLE=ioloop` for diagnostics.

- **Self-tail-recursive functions compile to loops.** A function whose
  recursive calls are self tail calls (`go (n - 1) b (a + b)` in result
  position) now emits a `while true` loop with one simultaneous
  parameter update per tail call instead of a recursive call — Lua's
  proper tail calls already kept the stack flat, but loops trace where
  tail recursion does not: a recursion-heavy microbenchmark runs 3.4×
  faster under LuaJIT (~4–5% under PUC Lua). Closures and thunks created
  in the body capture fresh per-iteration locals, so sharing and
  laziness behave exactly as under recursion. Functions where the
  conversion cannot be proven safe (varargs, rebound names, FFI text
  mentioning a parameter) keep the call form; disable with
  `MLL_OPT_DISABLE=tailloop` for diagnostics.

- **Generated Lua sheds provably redundant `__force` calls.** The code
  generator now carries operational annotations (value shape and effect
  facts) on the emitted Lua tree, and a peephole collapses `__force(e)`
  to `e` wherever `e` is proven already-evaluated — forces of literals
  substituted by the inliner, of aliases of already-forced locals, of
  fresh table constructors, and of cons cells in discard position.
  Behavior is identical; the redundant runtime calls simply disappear.
  The annotation engine (codegen/annot.rs) holds an annotation-write
  monopoly — passes request rewrites and justify result stamps — and a
  stamp-refutation check re-derives every annotation from scratch in
  test builds. Optimization passes are individually disableable via
  `MLL_OPT_DISABLE=parens,dead,iife,force` (diagnostic use only;
  defaults unchanged).

- **Breaking: an exported result of list type now hands a Lua host an empty
  table for the empty list, not `nil`.** mata-ll represents `[]` as `nil`
  internally, and the export edge used to let that representation leak: a
  top-level `[a]` result (or `[a]` value export) crossed as `nil` — even
  though the same empty list crossed as `{}` everywhere else (FFI call
  arguments at every nesting depth, callback results, and even one level
  deeper in the export's own result, e.g. a `Just []`). The declared export
  type has distinguished `[]` from `Nothing` since results became
  type-directed; the boundary now uses it: `[]` is a fresh `{}` a host can
  `ipairs` without a nil check, and `Nothing` stays `nil`. A host that
  nil-checked a list result to detect emptiness must switch to `#t == 0`
  (`next(t) == nil`).

- **Breaking: only types with a DESIGNED FFI shape may cross the boundary, in
  both directions.** The marshallability check previously accepted "any data
  type iff every field marshals", so a plain user ADT — and prelude `Either`
  (outside `LuaTry`/`LuaIOCatch`), `Ordering`, and `ExitValue` — crossed as
  mata-ll's internal `{tag, fields…}` table, a shape with no meaning to a Lua
  host. Such a type is now REJECTED at compile time even when its fields would
  each marshal. The allowed set is the designed shapes: scalars, `()`,
  `LuaUserData`, `[a]`, tuples, `HashMap`, `Maybe a`, `Any`, a `LuaDict` record,
  a NEWTYPE over a marshallable type (transparent — the value IS its field, so
  `newtype FileHandle = FileHandle LuaUserData` and the whole `LIO` file API
  keep crossing), and `Either String a` as a `LuaTry`/`LuaIOCatch` result (the
  `pcall` wrapper builds its tags). The check is now also SYMMETRIC: FFI imports
  (`LuaPure`/`LuaIO`/`LuaTry`/`LuaIOCatch`, which call into Lua) are validated
  like exports — arguments cross out, the result comes in, outgoing callbacks
  are checked with directions swapped, and the polymorphic threaded-state fold
  variable stays allowed. The error names the culprit sub-type, the position and
  the direction, with a `note:` explaining the tagged-table leak and pointing at
  a `LuaDict` record / `Any` / a scalar-or-list encoding. To carry a plain ADT
  across, wrap its data in a `LuaDict` record or a newtype.
- **`[a]`-vs-`String` type errors now explain the opaque-String design.**
  mata-ll's `String` is deliberately opaque — it IS the Lua string, a byte
  array, not `[Char]` — so list operations (`++`, `map`, `length`,
  `intercalate`) do not apply to it. The mismatch error for that shape (both
  directions) previously stated the two types and stopped; it now says why:
  that `String` is not a list by design, that `<>` concatenates `String`s and a
  list of `String`s folds with `<>`/`mconcat`, and it points at HASKDIFF.md
  ("Strings and ByteStrings") for the rationale. Error-path only: nothing that
  typechecked before changes, and the note fires specifically for the
  `[a]`-vs-`String` shape.
- **All published and internal Rust crates forbid `unsafe` code.** `mllc`,
  `mll`, `mll-tests`, and `mll-repl` now set `unsafe_code = "forbid"` — the
  crates contained no unsafe code, and `forbid` (not `deny`) locks that in as
  a verifiable guarantee that a stray `#[allow]` cannot reopen.
- **Breaking: sections enforce GHC's operand-precedence rule (Haskell 2010
  §3.5).** A section operand that is itself an infix expression must bind
  tighter than the section operator; previously mata-ll accepted `(== a || b)`
  and read it as `(== (a || b))` — a grouping GHC rejects outright, because
  the section's expansion `x == a || b` groups as `(x == a) || b`. Both
  directions now reject exactly as GHC does — `(== a || b)`, `(a + b *)`,
  `(+ a + b)`, `(a ++ b ++)`, `(-a *)`, and the backtick forms — with declared
  fixities participating and prefix minus counting as an infixl 6 operand.
  The error states the rule, both fixities, the meaning the section cannot
  have, and how the unparenthesized expansion groups, with a note showing the
  parenthesized operand that keeps the intended meaning. The legal
  same-precedence chains work — and left sections with compound operands,
  which previously failed to parse at all (`(2 * 3 +)` died with `Expected
  expression, found RightParen`), now parse: an infixl operand chains in a
  left section (`(2 + 3 +)`), an infixr operand in a right section
  (`(++ a ++ b)`), and a negated operand joins an infixl 6 left section
  (`(-1 +)`, and `(-1 <>)`-style forms that were previously rejected).
  Verified accept/reject-identical against GHC 9.14.1 on every shape;
  corpus-checked — no existing program changes acceptance. Covered by
  `section_operand_precedence_matches_ghc` plus GHC-goldened cases in
  `operator_sections.mll` and `operator_fixity.mll`.

### Added

- **`deriving (Generic)` and `Data.Generics` — datatype-generic
  programming.** A concrete type deriving `Generic` gets a structural
  sum-of-products representation: the compiler extends the closed `Rep`
  type family with one equation per derive, synthesises the
  `from`/`to` conversions, and reflects datatype/constructor/field
  metadata (`datatypeName`, `datatypeConCount`, `conName`, `conArity`,
  `conIsRecord`, `selName` — effective external names, `as` renames
  applied). A generic function is an ordinary typeclass over the
  representation combinators (`U1`, `K1`, `:+:`, `:*:`, `D1`/`C1`/`S1`),
  written once and resolved by monomorphization at each concrete type.
  Deviations from `GHC.Generics` are surface-level and documented in
  HASKDIFF (module name, three distinct metadata wrappers instead of a
  tagged `M1`, combinators of kind `Type`, no `V1`). For generic
  producers, `Data.Generics` also exports `gProxy` and per-layer proxy
  re-typers.

- **`genericToJSON` and `genericFromJSON` in the `JSON` module.** A
  generic encoder and decoder over the `Generic` representation whose
  wire format AND error messages agree byte-for-byte with the derived
  native codecs — usable on any `deriving (Generic)` type, and the
  substrate's proof of fidelity (pinned by integration tests). The
  module now also carries `ToJSON`/`FromJSON` instances for the
  primitive leaf types (`Int`, `Number`, `String`, `Bool`, `Json`,
  `[a]`, `Maybe a`), and the `FromJSON` class gained a defaulted
  `fromJSONField` method (the `Maybe` instance overrides it, so
  missing-key/null optionality is a property of the field lookup).

- **Infix type operators.** `:`-leading symbolic names are type
  constructors, in declarations (`data (:+:) a b = L1 a | R1 b`) and in
  use (`f :+: g`), grouping by their declared fixity — the notation the
  generic representation is written in.

- **Breaking: arbitrary-precision `Integer`, and it is the numeric
  default.** 0.1.5 removed the misnamed wrapping `Integer`, leaving
  `Int` (64-bit, wrapping) as the only integer type; this release
  restores GHC's model with a real bignum. Unannotated numeric literals
  default to `Integer` — defaulting is `(Integer, Number)`, matching
  GHC's `(Integer, Double)` — and `Int` stays the explicit machine-word
  type. `fromInteger` takes an `Integer` (was `Int`), and `toInteger`
  returns to `Integral`. The runtime implementation is portable
  base-2^24 limbs — exact on both Lua 5.3+ (native integers) and LuaJIT
  (doubles) — with the full `Num`/`Real`/`Integral`/`Enum`/`Eq`/`Ord`/
  `Show`/`Read` instance set and GHC's `divMod`/`quotRem` sign rules.
  Literals past `maxBound :: Int` work in expressions and in patterns;
  each distinct big literal is pooled into a module-level table and
  parsed once at load, not at every use. Byte-identical to GHC on the
  oracle cases. Breaking because defaulted arithmetic that previously
  wrapped at 64 bits now computes the exact result.

- **`ToJSON`/`FromJSON` cover `Integer` — exactly, at any magnitude.**
  Encoding emits the bare decimal digits aeson emits; decoding is exact
  from integer-syntax JSON of any length. `Json` gains a `JInt Integer`
  constructor carrying integer syntax beyond the host number's exact
  window (the full 64-bit range with Lua's integer subtype, 2^53 on a
  doubles-only host), so parseJSON/encodeJSON never lose digits; inside
  the window numbers stay ordinary `JNum`s, so encode/parse round-trips
  a `Json` value unchanged. The native derives, the generic codecs'
  leaves, and the new `toJSONInteger`/`fromJSONInteger` combinators all
  agree byte-for-byte; a `jInteger` accessor reads the exact value.
  Float/exponent syntax is held as a host double and decodes to
  `Integer` only within the 64-bit range — aeson, which parses every
  number exactly, also accepts e.g. `1e30`; spell big integers in
  digits.

- **The `(^)` exponentiation operator.** `(^) :: Num a => a -> Int -> a`,
  `infixr 8`, exponentiation by squaring over `Num` multiplication — so
  it is exact at `Integer` (`2 ^ 100` matches GHC byte-for-byte), and a
  negative exponent is an error. Lua's own `^` is float power and is
  deliberately not used.

- **`pOpen` in `LIO`.** `pOpen :: String -> String ->
  LuaTry "io.popen" (Either String FileHandle)` — run a command and read
  from or write to it through the existing `FileHandle` methods.

- **`schema2mll`, a JSON Schema → mata-ll type generator.** A standalone
  utility written in pure mata-ll (`utilities/schema2mll.mll`): it reads a
  JSON Schema on stdin and emits a data type deriving `FromJSON`/`ToJSON` on
  stdout. Objects map to records, non-required fields to `Maybe`, arrays to
  lists, nested objects to their own named records, `$ref`/`definitions`/
  `$defs` to named types, and free-form objects to the `Json` passthrough.
  Field labels are the JSON keys verbatim, so the derived codecs round-trip.
  The reverse direction (schema from type) is deferred to the planned Generics
  substrate rather than added as a one-off native derive.
- **Full GHC `read`-side string-escape parity — the last input-syntax gap.**
  The lexer accepted only `\n \t \r \\ \" \0`; string literals now decode the
  whole Haskell 2010 §2.6 escape grammar: the shorthand control escapes `\a`
  `\b` `\f` `\v` alongside the existing ones; decimal, octal (`\o37`), and hex
  (`\xff`) numeric escapes with maximal munch; the full named-control table
  `\NUL`..`\US` plus `\SP` and `\DEL`, longest-match so `\SOH` wins over `\SO`
  followed by `H`; the `\&` zero-width separator (`"\137\&0"` is two bytes,
  `"\SO\&H"` disambiguates the name); and the `\<whitespace>\` string gap,
  newlines included. The decoder's control-name table is kept byte-for-byte
  identical to the runtime's show-side table, so `read . show == id` holds
  through both halves. This also corrects a silent misdecode: `\0` was not
  maximal-munch, so GHC source `"\05"` (one character, code 5) decoded to the
  two characters `['\0','5']` — a wrong value, not a rejection. One deliberate,
  documented deviation, forced by mata-ll's byte-string model (`String` is the
  Lua string, a byte array — HASKDIFF.md, "Strings and ByteStrings"): a numeric
  escape above 255, which GHC accepts up to `\1114111` as a Unicode code point,
  has no single-byte representation and is a hard lexer error carrying a
  `note:` explaining why — never a silent wrong value. Generated Lua stays
  byte-identical for all existing programs. Covered by `string_escapes.mll`
  (every new escape, maximal munch, `\&`, string gaps, and the `read . show`
  round-trip, asserted against the Report's byte values) and the out-of-range
  rejection test.
- **Scientific-notation numeric literals.** `1.0e-2`, `1e5`, `2.5E+3`, and
  `6.022e23` now lex as float literals (Haskell 2010 §2.5: `(e|E) [+|-]
  decimal`, lowercase or uppercase `e`, optional sign, ≥1 digit). As in GHC a
  bare-mantissa exponent like `1e5` is `Fractional` — a float, not an `Int` —
  and types through the existing `NumLit` path (defaulting to `Number`).
  Maximal munch requires an exponent digit, so `1e` still lexes as `1` then the
  identifier `e`, and `1..3` stays a range. Previously `1.0e-2` lexed as the
  application `1.0 e - 2` (`Unbound variable: e`); the asymmetry that `show`
  emitted exponent notation (`1.2345678e7`) the lexer could not read back is
  closed — `read . show` now round-trips on such values. Covered in
  `num_polymorphic.mll`, pinned against GHC by the differential oracle.
- **`let` qualifiers in list comprehensions.** `[ y | x <- xs, let y = f x,
  p y ]` now parses: the `let` binds are visible in the comprehension body and
  every later qualifier, desugaring to `let binds in <rest>` exactly as GHC
  specifies. Bindings use the full let-binding grammar — simple, function
  (`let g a = ...`), and tuple-pattern binds, multiple layout-separated
  bindings in one `let`, and mutual recursion — because the qualifier shares the
  same `parse_let_binds` routine as a `let`-expression (extracted so the two
  cannot drift). Multi-line qualifiers work too (the bar/comma/`]` layout change
  below). Previously any `let` qualifier failed, parsed as a guard expression
  that then demanded `in` (`Expected In, found ...`). Covered by single-line,
  multi-line, chained, and multiple-binding cases in `list_comprehensions.mll`,
  pinned against GHC by the differential oracle.
- **List brackets are layout-insensitive: comprehensions, list literals, and
  ranges may span multiple lines.** A comprehension bar, a range `..`, a
  separating comma, or the closing `]` can now sit on a continuation line, so
  the GHC-idiomatic multi-line form parses:
  `[ (x, y)` / `| x <- xs` / `, y <- ys` / `, x < y` / `]`. Previously any
  newline before the `|` (or before a qualifier's comma, or the closing `]`)
  aborted with `Expected RightBracket, found Pipe`, forcing the whole
  comprehension onto one line. Inside `[ ]` newlines and indentation are now
  uniformly insignificant, matching how the parser already treated commas in a
  multi-line list literal. Accept-only change: nothing that parsed before parses
  differently. Covered by multi-line cases in `list_comprehensions.mll`, pinned
  against GHC by the differential oracle.
- **Parenthesized `( )` expressions are layout-insensitive too.** The closing
  `)`, a tuple comma, or a `::` ascription may sit on a continuation line, so
  `( a` / `+ b` / `)`, a multi-line tuple, and `( e` / `:: T )` all parse. The
  interior was already layout-free after the `(`; `continue_infix` stops at the
  newline, so the close-side decisions (`)`, comma, `::`) now skip newlines and
  indentation the same way. Previously a newline before the close aborted with
  `Expected RightParen`. Accept-only change; covered by multi-line cases in
  `tuples.mll`, pinned against GHC by the differential oracle.
- **`Any` converts to and from plain Lua scalars at the FFI boundary.** The
  dynamic `Any` type (`AnyString`/`AnyInt`/`AnyNumber`/`AnyBool`/`AnyNull`)
  no longer crosses the boundary as its raw constructor table. A host scalar
  coming IN is tagged by its Lua type — a string becomes `AnyString`, an
  integer-valued number `AnyInt`, a fractional number `AnyNumber`, a boolean
  `AnyBool`, and `nil` `AnyNull`; an `Any` going OUT is untagged to its bare
  scalar (`AnyNull` becomes `nil`), so the host only ever sees a plain
  string/number/boolean/nil. The conversion descends into containers like every
  other marshalled type, so `[Any]`, `(Int, Any)`, and a record/`HashMap` with
  an `Any` field round-trip through the host unchanged. A value that is neither a
  scalar nor `nil` (a table, function, or userdata) cannot cross as `Any` and
  fails at the boundary with a localized error, since `Any` models only scalar
  Lua values.

### Fixed

- **Past the 16-specialisation guard, polymorphic functions and
  instance methods now switch to WORKING dictionary passing.** The
  guard against runaway specialisation (polymorphic recursion) used to
  leave an instance method past the cap pointing at its raw polymorphic
  original — whose unresolved method references were `nil` at runtime —
  so a generic function applied to more than ~16 types died with an
  opaque nil call. Now an instance method past the guard is purged to
  dictionary passing like a top-level function; dictionaries for
  parameterized instances are composed recursively from the instance's
  context; the rewrite runs to a fixpoint (sibling constrained calls
  pass dictionaries and mark their callees; bodies are re-monomorphized
  from their pristine polymorphic copies so no one type's specialisation
  gets welded into a shared body); and dead-code elimination parses the
  dictionary strings format-structurally, so a live function whose
  mangled name contains `:` (a type-operator instance) is no longer
  dropped. Correct at any number of types; the guard remains a
  performance boundary only.

- **Dictionary-passing call sites pass value arguments lazily.** They
  were emitted eagerly, which evaluated a possibly-bottom argument the
  callee never demands — `g (f x)` with `f _ = error …` and `g`
  ignoring its argument raised where GHC returns. Value arguments now
  take the same lazy call protocol as ordinary calls.

- **`fromInteger` to `Int` is exact through the full 64-bit range.** The
  machine-value reconstruction accumulated in float arithmetic (bignum
  limbs can carry Lua's float subtype: carry propagation divides with
  `/`, float division), so `fromInteger (toInteger (maxBound :: Int))`
  rounded to 2^63 — off by one. It now re-anchors each limb as an
  integer and accumulates in integer arithmetic: exact through int64,
  and past 2^64 it wraps exactly like GHC's `Integer`-to-`Int`
  narrowing. Conversion to `Number` keeps float accumulation, so a huge
  `Integer` approximates to the nearest double, as GHC's `fromInteger`
  to `Double` does.

- **A function body can no longer narrow its signature's type
  variables.** `f :: a -> Int; f x = x` and
  `g :: Monad m => m (); g = putStrLn "hi"` both compiled: signature
  variables were freshened to flexible unification variables, so a
  clause body could silently pin one to a concrete type — the first
  example handed runtime a `String` typed as `Int` (a Lua "add string to
  number" crash waiting to happen). GHC rejects both, and mata-ll now
  does too: signature variables are rigid (skolemized) while the body is
  checked, with the signature's declared context as the usable
  instances. GADT index refinement still narrows them legitimately, and
  the rigid-mismatch error names the signature the variable came from.

- **A higher-rank argument must really be polymorphic.**
  `apply2 :: (forall a. a -> a) -> …` applied to `\x -> x + 1` compiled,
  and `apply2` using its argument at both `Int` and `Bool` ran
  `True + 1` at runtime. The `Num` constraint on the sealed argument was
  deferred to a caller that cannot exist; it is now reported as
  unsatisfiable, with a note explaining the argument must work for every
  type.

- **Four inference bugs that `Int`'s eager evaluation had masked** —
  found while making `Integer` the default: record-update values unify
  against the field's type instead of defaulting alone; a shadowed
  `do`-`let` binding gets a fresh local, so a lazy thunk no longer
  observes the rebinding; prefix minus and operator-section values
  dispatch at the operand's type; `where` bindings are inferred against
  the running substitution.

- **Self-recursive IO functions that perform as they run no longer
  overflow the Lua stack.** An IO function without pattern dispatch runs
  its effects when called and recurses through the forwarding runner
  (`loop n = do { …; loop (n - 1) }` behind an `if` or `case`); the self
  call sat in the runner's argument position — not a Lua tail call — so
  every step pinned one interpreter frame and the program crashed with
  `stack overflow` at roughly a million iterations on PUC Lua and LuaJIT
  both. sed-style line loops, REPLs and game loops are exactly this
  shape. Such functions now compile to a `while` loop (one simultaneous
  parameter update per recursive step, fresh per-iteration locals for
  captures) and run in constant stack at any depth; effect order, effect
  count and laziness are unchanged — each loop iteration runs exactly
  what one call ran. The conversion also restores a piece of GHC parity
  the recursive shape broke: the runner was re-applied once per pinned
  frame on the way out, and the re-application forced a `pure` result's
  thunk, so `r <- f 1 undefined` raised where GHC binds the bottom
  unforced (pinned against real GHC). Functions where the conversion
  cannot be proven safe keep the call form — and, with it, the old
  depth limit; disable with `MLL_OPT_DISABLE=performloop` for
  diagnostics.

- **Every compiler front-end now runs `compile` on the calibrated 2 GiB
  stack.** The compiler's nesting-depth limit is calibrated against
  `mllc::COMPILER_STACK_SIZE` — every caller of `mllc::compile` must
  provide a thread of that size, and the depth guard then turns any
  too-deep input into a clean diagnostic instead of a crash. The REPL's
  `:lua` command and its startup baseline compiled on the calling thread
  instead, so a deeply nested `:lua` input could abort the whole REPL
  session where `mll` itself compiles the same program fine; both now go
  through a calibrated helper. The test harness had the same gap in ~180
  direct `mllc::compile` call sites (the CI debug build overflowed on an
  8-line example whose inference frames grew with the do-block indexing
  work above); every harness compile is now routed through one wrapper on
  the calibrated stack. The stack-size documentation carries fresh
  measurements: a debug build burns ~70 KB of stack per inference level,
  and the deepest expression spine the limit admits compiles with at
  least a 4× margin.

- **Compiling a long do-block now scales linearly in its length, not
  quadratically.** Found by the parser fuzzer's deep probes: every do-`let`
  statement re-walked state proportional to everything before it — the
  whole type environment (each generalization re-collected every scheme's
  free variables; each substitution step re-cloned every binding), the
  accumulated substitution (each composition re-walked the whole map, and
  the unifier moved a chained type's representative every statement,
  re-pointing every image), and the remaining statements (the demand
  analyzer re-walked the rest of the chain per `let` for its eagerization
  seed). Each walk is now indexed or incremental: the environment caches
  per-scheme free-variable footprints with aggregate counts and reverse
  indexes, substitutions accumulate through a reverse-indexed composer,
  variable-variable unification binds the younger variable (keeping
  representatives stable), the nested-`let` spine is inferred iteratively,
  and the demand analyzer computes all suffix seeds in one backward pass.
  Measured on do-blocks of 500/1000/2000/3000 chained `let`s (debug
  build): 2.0 s / 6.0 s / 20.6 s / 43.6 s before, 0.10 s / 0.14 s /
  0.24 s / 0.36 s after; release build 0.48 s / 1.19 s / 3.65 s / 7.61 s
  before, 0.03 s / 0.04 s / 0.06 s / 0.10 s after. Real programs compile
  4–6× faster (tracker 0.39 s → 0.06 s, the zpool reader 0.64 s →
  0.13 s, Ed25519 0.51 s → 0.07 s, release). Emitted Lua is
  byte-identical across the corpus, except one `show` call site in the
  zpool reader that now resolves to the exact type-directed `show_Int`
  instead of the last-resort runtime-dispatch `show` — the stable
  representative lets monomorphization see the `Int` it previously lost;
  same output at runtime.

- **The call-site inliner no longer duplicates argument work.** Inlining a
  small helper substitutes the call-site argument expression into the
  helper's body — and previously did so at EVERY occurrence of the
  parameter, so `sq x = x * x` applied to `nfib 30` emitted and evaluated
  the call twice (measured 2× wall time). Pure code, so values and ⊥ were
  unaffected, but GHC's inliner never loses sharing this way, and the
  "shares like GHC" contract (HASKDIFF.md) had this corner open. The
  inliner now applies GHC's rule: an argument may be substituted at
  several occurrences (or under a lambda, which can run it per call) only
  when re-emitting it duplicates no work — a literal, or a variable, whose
  second force returns the memoized thunk value. A non-trivial argument is
  substituted only where its parameter is emitted at most once, counting
  `if`/`case` alternatives at their maximum since only one branch runs;
  any other call site falls back to the ordinary call, which evaluates (or
  thunks) the argument exactly once. Trivial-argument sites — the hot
  paths the inliner exists for, including the whole tracker decode — emit
  byte-identically to before.
- **Type errors point at the offending statement, not the clause head.**
  Previously every type error in a multi-line body was reported at the
  function's first line, because the expression AST carried no source spans
  below the clause. The parser now marks statement boundaries — let/where
  binding bodies, do-statements, case-branch and guard bodies, and `if`
  branches — with a transparent `Expr::Spanned` marker (erased when lowering to
  typed IR), and the checker attributes an error to the innermost such marker it
  was inside. So `c = a <> "oops"` in a `let` reports at the `c` line, and a
  mismatched case/`if` branch reports at that branch. Errors that surface only
  when reconciling a whole binding against its uses, and deferred class-instance
  errors ("No instance for …"), still fall back to the clause head.
- **A constrained FFI import is no longer rejected as undefined.** A body-less
  FFI signature carrying a class context — e.g.
  `dbQuery :: LuaDict b => Db -> (a -> [b] -> a) -> … -> LuaIO ":query_array" a`,
  where the constraint bounds a marshalled argument — was misread as an ordinary
  signature with no accompanying definition, because the FFI-import detector
  stopped at the `=>` qualifier. It now peels the context (and any `forall`) to
  find the trailing `LuaIO`/`LuaPure`/… form, matching type reduction.

## [0.1.5] - 2026-07-23

### Changed

- **Breaking: the integer type is `Int`, not `Integer`.** mata-ll's integer is
  Lua's 64-bit signed integer — it wraps on overflow, exactly like GHC's `Int`
  — so it now carries that name instead of `Integer` (GHC's arbitrary-precision
  type), which mata-ll never implemented. Naming a wrapping type `Integer` was a
  silent soundness deviation against the GHC oracle; this closes it. `Integer`
  written in a type is now a compile error with a `note:` pointing at `Int`;
  `toInteger` is likewise gone (its result would be the absent `Integer`), while
  `fromInteger` stays; and an integer literal past `maxBound :: Int` is a hard
  compile error (GHC only warns, via `-Woverflowed-literals`). Numeric
  defaulting is now `default (Int, Number)`. The `Int`/`Integer` alias that made
  both spellings interchangeable is removed — no back door. Migration is
  mechanical: replace `Integer` with `Int` (and `AnyInteger` →`AnyInt`,
  `toJSONInteger`/`fromJSONInteger` → `toJSONInt`/`fromJSONInt`). Generated Lua
  and runtime behavior are unchanged — only the type's name and the three new
  rejections differ.

- **Breaking: `show` output now matches GHC exactly.** The three measured
  divergences recorded in `DIVERGENCES.md` are converged:
  - `show` of `String` quotes and escapes by GHC's rules: `show "hi"` is
    `"\"hi\""`, control characters take their GHC names (`\NUL`, `\ESC`),
    `\n`/`\t`/`\a`-style shorthands apply, bytes above `\DEL` escape
    numerically, and GHC's `\&` rule breaks the two ambiguous
    juxtapositions (a numeric escape before a digit, `\SO` before `H`).
  - List and tuple separators are `,` with no space (`show [1,2]` is
    `"[1,2]"`, `show (1,2)` is `"(1,2)"`), as in GHC. Record constructors
    show in GHC's record syntax — `P {px = 1, py = "s"}`, fields at
    precedence 0 — instead of positionally.
  - `Number` (`Double`) show is a faithful port of GHC's Burger-Dybvig
    `floatToDigits` plus `showFloat`'s layout: shortest identifying digits,
    positional inside `[0.1, 10^7)` with a mandatory `.0` (`show 3.0` is
    `"3.0"`), `d.ddde<exp>` outside (`show 0.01` is `"1.0e-2"`,
    `show 12345678.0` is `"1.2345678e7"`), and GHC's `NaN`/`Infinity`/
    `-0.0` spellings. Not a printf probe: GHC's stopping bounds are strict
    and its tie rounds up, which differs from correctly-rounding shortest
    printers in half-ulp boundary cases; the port is verified
    byte-identical to GHC 9.14.1 over a 100k random-bit-pattern corpus on
    Lua 5.5 and LuaJIT.
  Negative numbers and negative specials parenthesize at argument
  precedence exactly as GHC: `show (Just (-1))` is `"Just (-1)"`,
  `MkN (-Infinity)` parenthesizes, `MkN NaN` does not. With this,
  `DIVERGENCES.md` carries no pinned runtime divergences; the nineteen
  formerly divergent cases are ordinary GHC-goldened oracle cases now.

- **Breaking: `LuaIterator`'s result must now be written as an explicit
  list.** `LuaIterator "string.gmatch" [String]` names the result list
  directly; the old bare-element shorthand (`LuaIterator "string.gmatch"
  String`, implicitly wrapped to `[String]`) is rejected at parse time with an
  error showing the required shape. The shorthand made the argument ambiguous
  once list elements were supported: `[[Integer]]` means "an iterator yielding
  `[Integer]`", so a bare `[Integer]` argument could not also mean "yielding
  `Integer`". Only the surface syntax changes; the reduction and the generated
  code are unchanged for signatures already written as lists.
- **Cons tails are extracted lazily — GHC one-cell strictness.** Extracting a
  list tail no longer forces the next spine cell to WHNF, so spine walkers
  stop exactly where GHC does: `mapM_ print (1 : error "boom")` prints `1`
  before raising, and `take 2 (1 : 2 : error "boom")` is `[1, 2]` instead of
  an error.
- **IO sequencing is stack-safe at chain terminals; `mapM_` streams large
  lists.** Consuming a large list with `mapM_` previously overflowed the Lua
  stack at around 14k elements (LuaJIT) and pinned the realized spine for the
  whole walk. Each sequencing step is now a proper Lua tail call through the
  runtime's forwarding runner, so the walk runs in constant stack and consumed
  cells become garbage as the cursor advances — measured flat at about 73 KB
  (LuaJIT) / 55 KB (Lua 5.5) over a million elements.
- **Generated output is fully deterministic.** The last source of run-to-run
  variation — emission order of dictionary-form functions (and with it
  `__mll_fn` slot numbering) in the monomorphizer's dictionary-passing
  fallback, which followed `HashSet`/`HashMap` iteration order — is now
  sorted. Compiling the same source twice yields byte-identical Lua, guarded
  by the `codegen_is_deterministic` test.
- **Internal: the code generator is a module directory and emission is
  AST-based.** `mllc/src/codegen.rs` was restructured into
  `mllc/src/codegen/` (fifteen Rust modules plus `runtime.lua`), and the
  string-streaming emitter was replaced: generators build a
  `lua::Expr`/`lua::Stmt` tree (`codegen/lua.rs`) that is printed once, so
  malformed statements are unrepresentable by construction. Output was
  verified byte-identical across the whole corpus during the conversion.
- **Performance: demand analysis reaches further.** Strictness rows for
  runtime-implemented Prelude functions and for `where`-bound local functions,
  captured-variable demand propagation from local functions, strict derived
  `Eq`/`Ord` instances, weighed `$` arguments, aliased bare-variable
  `let`/`where` bindings, and unthunked saturated constructor arguments —
  each removes thunk allocations the previous analysis kept.

- **Breaking: `LuaTry`'s result must now be written as `(Either String a)`,
  matching `LuaCatch`/`LuaIOCatch`.** `LuaTry "io.open" (Either String
  FileHandle)` reduces to `IO (Either String FileHandle)` — the same reduction
  as before, but the `Either String` the binding produces is now explicit in
  the signature instead of implicitly wrapped around a bare payload. The old
  form (`LuaTry "io.open" FileHandle`) is rejected at parse time with an error
  explaining the required shape. Only the surface syntax changes: the generated
  Lua, the `(val, err)` decode (a nil value still becomes `Left`), and the
  reduced type are all identical. The bundled libraries are migrated
  (`Prelude.ffi_getLine`, `LIO.ffi_readLine`/`fOpen`,
  `LOS.getenv`/`remove`/`rename`).

### Added

- **Parser fuzzing.** A deterministic, fully offline fuzz pass
  (`mll-tests/tests/parser_fuzz.rs`) generates random-but-structured .mll
  modules — operator chains over randomly declared fixities, backtick
  operators, sections, prefix minus, layout continuations, and nesting
  probes straddling `MAX_NESTING_DEPTH` — and asserts the parser accepts
  or rejects cleanly: no panics, no aborts, no hangs (a watchdog enforces
  a per-input timeout). Inputs derive from a fixed seed through SplitMix64,
  so any failure reproduces from the seed and index alone. A 2,000-input
  smoke batch runs on every `cargo test`; a 100,000-input batch is
  available behind `--ignored`.
- **AST optimization pipeline over the emitted Lua.** A pass pipeline
  (`codegen/opt.rs`) now runs on the finished statement tree before printing;
  runtime behavior is unchanged (the GHC differential goldens, the laziness
  contract cases, and the full corpus pass on Lua 5.5 and LuaJIT), while the
  output gets smaller and faster:
  - *Paren normalization.* Redundant grouping parens are dropped exactly where
    the enclosing position proves them so; `return (f(x))` becomes the proper
    tail call `return f(x)` for provably single-return callees and in thunk
    bodies. Parens around possibly multi-returning host calls are kept — there
    the paren is Lua's truncation operator.
  - *Dead-branch cleanup.* The `otherwise` guard arm becomes `else`,
    complementary two-arm chains collapse to if/else, and statements after a
    diverging statement are dropped. With the new exhaustive-match emission
    (below), dead `error("Non-exhaustive patterns")` fall-offs in the test
    corpus went from 790 to 296.
  - *IIFE flattening.* Value- and return-position `case`/`let` closures splice
    into the enclosing block (corpus IIFE count 3153 → 2468), budgeted against
    Lua's 200-local limit and declining on any name collision.
  - *Force-of-known-WHNF locals.* `__force(x)` of a single-assignment local
    whose one value is WHNF by construction rewrites to `x`.
- **Exhaustive constructor matches emit `else`.** When a guard-free clause
  chain covers every constructor of the scrutinized type, the last clause is
  emitted as `else` and the unreachable non-exhaustive error is dropped.
- **Fewer redundant forces.** Where-bound function-group names and
  `_warg`/`_arg` entry rebinds are marked concrete, so their uses are no
  longer re-forced (`__force(go)(…)` → `go(…)`); guard chains that provably
  force a parameter on every path now force it once at entry instead of at
  every use. Guard conditions also render at the correct indentation (they
  were previously printed relative to column 0). Tracker benchmark: ~9%
  faster on LuaJIT (median 11.6 s → 10.6 s for the 47 s reference decode).
- **Single-result FFI wrappers truncate.** A foreign import whose declared
  result is a single value now truncates a multi-returning host call
  (`return (math.modf(x))`) instead of forwarding stray extra values — the
  declared type is the contract.
- **`even` and `odd` in the Prelude (GHC parity).** GHC's exact signatures
  (`even, odd :: Integral a => a -> Bool`) and semantics, including
  negatives. HASKDIFF.md's closing example `take 10 (filter even [1 ..])`
  now compiles and runs as documented. Pinned against real GHC in the
  differential oracle (`even_odd.mll`); unused, the definitions are removed
  by dead-code elimination, so existing programs compile byte-identical.
- **Record braces may open on a following line.** Record construction and
  record update now use the same cross-line continuation rule as application
  arguments: the `{ … }` may sit on the next line when indented strictly past
  the enclosing layout block's column, and chained updates may break the line
  between braces — matching GHC's postfix grammar. A brace at do-statement or
  sibling-binding indent is never captured. The accepted forms are pinned
  against real GHC in the differential oracle
  (`record_brace_next_line.mll`).
- **GHC as a differential oracle for the parity corpus.**
  `mll-tests/regenerate-ghc-goldens.sh` runs a mechanical GHC twin of every
  eligible test case (via the shared shim
  `mll-tests/tests/ghc-golden/MllShim.hs`) and pins GHC's stdout as committed
  goldens; the `ghc_oracle_*` tests diff mata-ll's runtime output against them
  byte-exactly on every run (CI needs no GHC). Known divergences are pinned
  and enumerated in `mll-tests/tests/ghc-golden/DIVERGENCES.md` — all reduce
  to three `show` behaviours (unquoted `String` show, `", "` list/tuple
  separators, `Number` via `%.14g`) — and both a silent drift and a silent
  fix fail the suite.
- **`LIOLinear`: linear (`%1`) file-handle IO.** A resource-safe file-writing
  module in the style of linear-base's `System.IO.Resource`: a `WHandle`
  wraps the FFI file handle at `%1`, so the usage checker proves each handle
  is written and closed exactly once. Operations consume and return the
  handle (`hPut` threads it; `hClose` ends the chain); `withOutFile` brackets
  open/close with a `%1` callback, and `openOut` opens a handle directly.
- **`getLine :: IO String` in the Prelude — GHC parity.** Available with no
  import, exactly as in GHC: reads one line from stdin without the trailing
  newline. At end of input it raises the clean, catchable error
  `Prelude.getLine: end of input` (mata-ll's analog of GHC throwing an
  `isEOFError` exception; mata-ll errors are strings, so there is no typed
  predicate) — where a raw `io.read` binding would have let a Lua `nil` escape
  into a `String` and crash later with "attempt to concatenate a nil value".
  Internally built on a `LuaTry "io.read"` binding (`ffi_getLine`), whose
  bare-nil EOF becomes `Left`.
- **`LIO.readLine` no longer crashes at end of input.** `readLine` (still in
  `LIO`, still requires `import LIO`) now presents as `IO String` and receives
  the same hardening as `getLine`: at end of input it raises the clean,
  catchable error `LIO.readLine: end of input` instead of letting `io.read()`'s
  nil escape into a `String` and crash downstream with "attempt to concatenate
  a nil value". A normal line is still returned without the trailing newline
  (`io.read`'s default "l" format — unchanged). Internally built on
  `ffi_readLine :: LuaTry "io.read" (Either String String)`, exactly like the Prelude's
  `getLine`. (Its former declared type was `LuaIO "io.read" String`, which
  reduces to `IO String`, so no caller-visible type change — only the EOF
  behavior changes, from a raw Lua crash to a catchable error.)
  `LIO.readStdin` (the format-argument variant) is unchanged: `io.read(fmt)`'s
  nil is format-dependent ("n" also returns nil for an unparseable number), so
  it needs its own decision.
- **FFI value/constant exports.** An `export` may now be a plain value, not only
  a function or an IO/LuaIO action: `export answer :: Integer` (with `answer =
  42`) is marshalled to Lua directly as `exports.answer = 42`, and a record
  crosses as a keyed table, a tuple as a positional table, an ADT/`Maybe`/list
  by the same result contract a function's return value uses. Previously every
  export was wrapped in a calling wrapper, so a value export emitted
  `__force(42)(…)` and crashed at the boundary. Function and IO/LuaIO-action
  exports are byte-identical to before.
- **Export signatures are checked for FFI marshallability.** An `export` whose
  argument or result uses a type that cannot cross the Lua boundary is now
  rejected at compile time, with an error naming the binder, the offending type,
  the position (argument N / result), and the crossing direction. Rejected: a
  bare polymorphic type variable, a class-constrained type (a dictionary cannot
  cross), a region-scoped `ST`/`STArray`/`STRef` handle, an `IO`/`LuaIO` action
  in argument position, and a callback (function) anywhere but as a DIRECT
  top-level argument — nested in a container, in result position, or as a
  callback's own argument, all of which the code generator can only pass opaque.
  A top-level callback argument stays fully supported (its arguments cross out,
  its `LuaIO` result decoded back in). The whitelist is derived from exactly
  what the marshaller round-trips, replacing a silent, undefined-at-the-boundary
  conversion with a clear rejection; every previously valid export (the
  `ffi_export_*` suite) still compiles unchanged.

- **Numeric typeclass hierarchy — `Num`, `Fractional`, `Real`, `Integral` — with
  polymorphic numeric literals, to GHC parity.** The arithmetic operators are
  now class methods with GHC's exact signatures: `Num` (`+`, `-`, `*`, `negate`,
  `abs`, `signum`, `fromInteger`), `Num a => Fractional` (`/`, `recip`,
  `fromRational`), `(Num a, Ord a) => Real`, and `(Real a, Enum a) => Integral`
  (`quot`, `rem`, `div`, `mod`, `quotRem`, `divMod`, `toInteger`). `Integer` is
  `Num`/`Real`/`Integral`, `Number` is `Num`/`Real`/`Fractional` (as GHC,
  `Integer` is not `Fractional` and `Number` is not `Integral`). You can now
  write ordinary polymorphic numeric code (`sum :: Num a => [a] -> a`,
  `average :: Fractional a => [a] -> a`) and give a user type a hand-written
  `Num` instance (e.g. modular arithmetic on a `newtype`). Integer literals are
  `Num a => a` and decimal literals `Fractional a => a` (via `fromInteger`/
  `fromRational`), resolved by GHC's `default (Integer, Number)` rule when
  otherwise unconstrained. `quot`/`rem` truncate toward zero and `div`/`mod`
  floor, with GHC's exact negative-number remainder signs. `sum`/`product` are
  generalised from `Integer` to `(Foldable t, Num a) => t a -> a`. **Concrete
  `Integer`/`Number` arithmetic is unchanged in the generated Lua** — the
  classes are erased at concrete types (bare Lua operators and the existing
  `div`/`mod` strict cores, no dictionary), verified byte-identical on the
  example corpus and the tracker benchmark. Two deliberate deviations, both
  because mata-ll has no `Rational` type: `fromRational` takes a `Number`, and
  `Real` has no `toRational`. `Floating`/`RealFrac` remain functions, not yet
  classes.
- **Linear types (`%1`), matching GHC's `LinearTypes`.** A function arrow may
  carry a multiplicity: `a %1 -> b` promises its argument is consumed *exactly
  once*, while `a -> b` (= `a %Many -> b`) stays unrestricted. A `%1` value used
  zero times — dropped, left in a `let`/`where` binding that is never forced,
  consumed in only some branches of a `case`/`if`/guard group, partly matched
  by a wildcard, discarded as a non-`()` action result, or consumed inside a
  Maybe bind's continuation (skipped on `Nothing`) — is a compile error, as is
  using it more than once. This catches the double-free / leak class of
  resource bug: e.g. a file handle closed exactly once across the FFI. A scalar
  (`Integer`/`Number`/`Bool`/`String`) derived from a `%1` value — destructured
  from a match, `<-`-bound, or held in a `let`/`where` binding — is tracked
  **exactly once like every other alias**, in strict parity with GHC (which has
  no Movable-style scalar exemption); only a `()`-typed derived result is exempt
  (the run-for-effect idiom). Diagnostics name the variable and explain both
  failure directions (leak vs. double-free) in plain language.
- **Multiplicity polymorphism.** A function may be generic over a multiplicity:
  `apply :: (a %m -> b) -> a %m -> b` lets each caller choose `m`, so a linear
  value threads through helpers, local `where`/`let` functions, and IO/ST/Maybe
  binds without losing its exactly-once guarantee.
- **Dead-code elimination now prunes unused data constructors, not just
  unreachable functions.** A constructor is live only if a kept function
  constructs it (a `Con`/`Var` reference) or matches it in a pattern — DCE now
  walks clause, `case`-branch and `let`/`where` binding patterns to find those
  matches. A data definition none of whose constructors is live is dropped from
  emission at whole-definition granularity, so constructor tags never shift.
  Dropped definitions keep their *metadata* (constructor tags, `LuaDict` string
  tags and field keys, FFI-decoder field types), because a value of a dropped
  type can still flow through live code without being constructed or matched
  there — canonically a `LuaDict` record built by the Lua host and read only
  through field accessors — so only the constructor *function* is elided, never
  the layout information. Effect: the four Prelude datatypes with constructor
  slots (`ExitValue`, `Any`, `Either`, `Ordering` — 12 runtime slots) no longer
  ship in programs that never touch them. Output-shrinking only; behavior
  unchanged. Tests: constructor_dce_unused_data_adds_nothing,
  constructor_dce_keeps_metadata_for_flow_through_types.
- Multiplicities are checked only — they **erase** entirely after type checking,
  so the emitted Lua is byte-identical with or without annotations.
- Boundary (documented in HASKDIFF/SPEC/CAVEATS): the usage checker's
  approximations are all in the *reject* direction — the Lua side of a `%1` FFI
  signature is trusted, and a wildcard over a tainted scalar scrutinee, a
  non-`()` result discard, and a record update on a tainted record over-reject
  conservatively — with a single *accept*-direction relaxation that is sound
  under the lazy runtime: an unannotated `let`/`where` binding that is never
  forced charges zero uses (its thunk truly never runs), where GHC's rule
  charges the right-hand side unconditionally. There is no scalar-memoization
  accept-gap. Tests: linear_affine_basic.mll, linear_mult_poly.mll, and the
  linear_rejects_* / erasure suites in run_mll.rs.

### Fixed

- **Prefix minus follows GHC's grammar.** Prefix minus now has the fixity
  of binary subtraction (`infixl 6`), with GHC's exact consequences:
  `a + -b`, `a - -b`, `a * -b`, and ``a `div` -b`` are parse errors (the
  error explains the rule and suggests `a + (-b)`), the same rejection
  applies inside right sections (`(+ -2)`), and `-a <> b` is rejected
  because `infixr 6` defines no grouping against the negation. Groupings
  changed to GHC's: `-a * b` is now `negate (a * b)` and ``-a `div` b`` is
  ``negate (a `div` b)`` — observably different from the previous
  `(-a) `div` b` for odd negatives — while `-a + b` stays `negate a + b`.
  A parenthesized `(-a op b)` follows the same grammar instead of negating
  the whole body: `(-a + b)` was previously `negate (a + b)`, which is
  simply the wrong value. Previously all the rejected forms were silently
  accepted with groupings GHC refuses. A `Number` literal with a whole
  value (`10.0`, `1.0`) was emitted as a bare integer spelling, which Lua
  5.3+ reads as a native integer — so Double-typed arithmetic silently ran
  on wrapping 64-bit integers (`10.0^20`-style products wrapped past 2^63)
  and `negate 0.0` lost the sign of zero. Number literals now always carry
  the float marker (`10.0`, `1e20`) in the generated Lua, in expressions
  and patterns both.
- **A non-lambda bind as the final do-statement now typechecks.** With at
  least one statement before it, a final `step 1 >>= print` (or
  `a >> print 9`, or a chain) was rejected — "Cannot unify 'IO a' with
  'b -> IO ()'" — even though the same expression typechecked at top level
  and in non-final statement position. The do-chain flattener treated the
  operator's right operand as the chain's next statement, so `print`'s
  function type was unified with the do-block's monad (and `>>`'s second
  argument against a synthetic continuation arrow). A non-lambda right
  operand now ends the flattened spine: the whole expression is the chain's
  terminal, typed by the ordinary infix rule. Ill-typed finals keep GHC's
  rejection: a final `IO Integer` statement in an `IO ()` do-block fails
  with the same Integer-vs-() mismatch as GHC. This defect predates the
  fixity fix (it reproduces on builds where `>>=` was still
  right-associative); the `infixl 1` change only made the shape common.
- First-class `>>=`/`>>` no longer crash or miscompile. `m >>= f` with a
  non-lambda continuation (`step 1 >>= print`) executed the chain and then
  raised "attempt to call a nil value": the generated code called the result
  of `f x` as if it were an action closure, but applying an IO-typed function
  already performs the action and returns its result. The application now
  flows through the runtime's forwarding runner, which returns a plain result
  as-is, forwards a pure box, and calls a first-class action closure — so
  non-lambda continuations, chains (`a >>= f >>= g`), and continuations
  ending in `return` all behave as in GHC. Passing the operators themselves
  as values (`apply2 (>>=)`, `thenOp (>>)`) emitted `_a >>= _b` verbatim into
  the Lua output — a Lua syntax error; they now build proper deferred action
  closures. Both shapes were unreachable while `>>=` was wrongly
  right-associative and became ordinary code with the `infixl 1` fixity fix.
- **Standalone programs run `main` even when invoked with command-line
  arguments.** The entry-point stub decided "loaded via `require`?" by testing
  whether the chunk's first vararg was nil — but a standalone interpreter
  (`lua prog.lua x`) passes the CLI arguments as varargs, so any argument
  made the program look like a required module and `main` silently did not
  run. The stub now compares the first vararg against `arg[1]`, which
  distinguishes the two invocation styles reliably.
- Non-associative operators no longer chain. `a == b == c` is now a parse
  error, exactly as in GHC: `==` is `infix 4`, so the expression has no defined
  grouping (the error suggests parenthesizing one side, or `&&` for a
  three-way comparison). The full GHC precedence-parsing rule is enforced — a
  chain of same-precedence operators is rejected when any of them is
  non-associative or when their associativities disagree (an `infixl` next to
  an `infixr` at the same level). Previously every precedence-4 operator
  parsed left-associatively and such chains were silently accepted with a
  grouping GHC would refuse.
- Fixity now travels with an import, as in GHC. An operator imported from
  another module keeps the fixity its defining module declared — `infixr 6 -.`
  in the exporting module groups `10 -. 3 -. 2` rightward at the import site,
  and an imported `infix 4` operator is non-associative there too. Previously
  imported operators silently fell back to the `infixl 9` default. A fixity
  declaration also now governs its whole module, including uses that precede
  it textually (Haskell scoping), instead of applying only from its line down.
- The Prelude's fixity interface now matches GHC and reaches user code:
  `infixl 4 <$>, <*>` apply in every module (previously only inside the
  Prelude itself), and `div`, `mod`, `elem`, and `seq` carry their GHC
  fixities (`infixl 7`, `infix 4`, `infixr 0`). This corrects real groupings:
  ``5 * 2 `div` 4`` is now `(5 * 2) `div` 4` = 2 as in GHC, previously
  ``5 * (2 `div` 4)`` = 0. `>>=` and `>>` are now `infixl 1` as in GHC
  (previously right-associative). Fixity declarations additionally accept
  GHC's full form: backtick-quoted names (``infixl 7 `div` ``), comma lists
  (`infixl 7 *, /`), and a precedence outside 0-9 is rejected.
- A parenthesized operator in a module export list — `module M ((-.)) where`,
  the GHC form — now parses. It was previously skipped as an unknown token,
  corrupting the export list and failing on the rest of the header.

## [0.1.4] - 2026-07-17

### Changed

- **`LuaIterator`'s type argument now names the RESULT list, and each yielded
  element is decoded.** A list argument `LuaIterator "f" [E]` reduces to `[E]`
  (the iterator yields one `E` per step) rather than the old `[[E]]`; a bare
  element type `T` remains the `[T]` shorthand, so existing scalar-argument
  bindings (`LuaIterator "string.gmatch" String -> [String]`) are unchanged.
  Each yielded value is now decoded as the element type through the same
  `__mll_ffi_decode` path as any other FFI result, so a structured element
  (chiefly a list — `LuaIterator "f" [[Integer]]`, whose host yields Lua
  arrays) becomes a proper cons list instead of a raw Lua table; before, such
  a value surfaced later as `show: expected a list but got a raw … value`.
  Scalar/opaque elements need no decode and keep their exact old codegen.
  Fixes the `examples/iterator/` example. Regression test:
  `lua_iterator_type_argument_is_the_result_list_and_elements_decode`.

### Added

- **Promoted data types now have real kinds (DataKinds).** A parameterless,
  non-GADT data type promotes to a kind named after it: `data Nat = Z | S Nat`
  gives the kind `Nat`, with `'Z :: Nat` and `'S :: Nat -> Nat` (each field
  type promoted — a field that is itself a promotable type contributes its
  kind); the builtin `Bool` promotes too (`'True`/`'False :: Bool`). An index
  variable's kind is inferred from promoted constructors in GADT return types
  (`n : Nat` from `VNil :: Vec 'Z a`) and type-family patterns
  (`Plus :: Nat -> Nat -> Nat`), replacing the previous approximation that
  classified every promoted constructor at kind `Type`. Consequences: an index
  at the wrong promoted kind is a clear error — `Vec 'True Integer` reports
  *"Vec needs an argument of kind Nat, but 'True has kind Bool"* — and a
  natural-number family applied to a `Bool` tag (`Plus 'True 'Z`) is rejected;
  a promoted data type stays usable as an ordinary value type (type/kind
  duality). Type-family REDUCTION is unchanged (it still matches promoted
  constructors structurally); only argument/result kinds are now checked. New
  kind `Kind::Promoted`. Honest limits (documented in HASKDIFF/SPEC/CAVEATS):
  only parameterless, non-GADT data types promote to a real kind (others keep
  the `Type` approximation — a precise promotion would need kind polymorphism,
  which mata-ll does not have); and, with no kind-signature syntax, a non-GADT
  phantom parameter's kind defaults to `Type`, so a promoted tag must be pinned
  through a GADT constructor return type (as `Vec`/`Light`/`Input` do — GHC
  requires a kind signature in the same case). Tests: promoted_nat_kind.mll
  plus promoted_kind_rejects_* / _type_family_argument_is_checked /
  _well_kinded_index_accepted / _non_gadt_phantom_tag_rejected_but_gadt_pins_it
  / promoted_type_still_usable_as_a_value_type.
- **Closed type families now reduce during unification, symbolically.**
  Previously a family only reduced on ground/concrete arguments (at
  AST-to-`Ty` conversion) and the unifier treated a family application as
  opaque, so length arithmetic failed (`Plus 'Z m` would not become `m`, and
  the occurs check spuriously fired on `m occurs in Plus 'Z m`). The unifier
  now reduces closed-family applications to normal form on both sides before
  matching — including when arguments contain type variables — so a
  length-indexed `vappend :: Vec n a -> Vec m a -> Vec (Plus n m) a`
  type-checks, runs with correct lengths, and keeps length mismatches a
  compile error. A family application stuck on an unknown variable is left
  irreducible and deferred (not an occurs-check failure); families are NOT
  assumed injective (`F a ~ F b` does not give `a ~ b`, and two distinct
  stuck applications do not unify); and a non-terminating family
  (`Loop x = Loop x`) is reported as "type family did not terminate" rather
  than looping (the reduction is a fuel-bounded, iterative normalizer shared
  by the eager and unification paths, so it cannot overflow the stack — which
  the old recursive concrete reduction did). Eager concrete reduction (the
  `Id`-style case) and the FFI type families (`LuaIO`, …) are unchanged. This
  is step 1 of type-level naturals; a real promoted `Nat` kind is future
  work (`'Z`/`'S` are still classified at kind `Type`). New diagnostic:
  `TypeFamilyDivergence`. Tests: type_family_arithmetic.mll plus
  type_family_concrete_reduction_still_works / _length_mismatch_rejected /
  _head_of_empty_append_rejected / _non_injectivity_not_assumed /
  _divergence_errors_not_hangs.
- **A full kind system.** Kinds (`Type`, `Symbol`, and arrow kinds like
  `Type -> Type`) are now inferred for everything declared at the type level
  and every written type is kind-checked. A `data`/`newtype` parameter's kind
  comes from its use in the fields (`data Wrap f = Wrap (f Integer)` infers
  `Wrap : (Type -> Type) -> Type`; mutually recursive declarations are solved
  together); a class variable's kind comes from the method signatures
  (`foldr :: (a -> b -> b) -> b -> t a -> b` forces `t : Type -> Type`) and
  from superclass agreement; constraints fix kinds too (`Foldable t => t ->
  Integer` is now a kind error). Unconstrained kinds default to `Type`
  (Haskell-2010 defaulting); there are no kind annotations and no kind
  polymorphism. Checked positions: type signatures, export signatures, data
  fields (per-constructor scope, so existential variables must be used
  consistently), newtype bodies, alias bodies, class method signatures,
  instance heads AND instance contexts, type-family equations, and expression
  ascriptions. An instance head must have exactly the class variable's kind:
  `instance Foldable []` (the new bare-`[]` type syntax, kind `Type -> Type`)
  is well-formed, while `instance Foldable [a]`, `instance Foldable Integer`
  and `instance Show Maybe` are compile-time kind errors with plain-language
  explanations (the `[a]`-for-`[]` trap gets a targeted note). Breaking only
  for programs that were silently ill-kinded before (e.g. applying a
  `Type`-kinded alias, or a bare unsaturated constructor in a field). Tests:
  kinds_hkt.mll plus the kind_error_* / bare_list_constructor_* /
  higher_kinded_* suites.
- The bare list constructor `[]` is now valid type syntax (kind
  `Type -> Type`), so instance heads can name it: `instance Foldable []`.
- The builtin `Foldable`, `Traversable`, `Semigroup` and `Monoid` instances
  for `[]`/`Maybe`/`Either` (Foldable/Traversable) and `String`/`[a]`
  (Semigroup/Monoid) moved out of the compiler's Rust tables into ordinary
  `instance … where …` declarations in `lib/Prelude.mll`, now that the kind
  system can check their heads. The Prelude is exempt from the
  orphan-instance rule (it is the home module of the builtin classes and
  types, so its instances are never orphans — GHC's rule). No user-visible
  change. The list `Semigroup`/`Monoid` bodies use the ordinary `(++)`
  operator; the `String` bodies call the runtime string-concatenation
  primitive `semigroup_String` (Lua `..`), now exposed to source because a
  mata-ll `String` is opaque and has no `(++)`. The now-unused
  `semigroup_List` runtime helper was removed. The `Semigroup`/`Monoid`
  *class declarations themselves* also moved to `lib/Prelude.mll` (see the
  source-class constraint-synthesis entry below, which is what let the
  classes move while keeping `mempty`'s ambiguity check). `mappend` still
  works on lists, and the `(<>)` operator on a concrete list is still a
  compile error directing to `(++)` (the divergence lives in the
  monomorphizer's dispatch, independent of where the instance is declared).
  Tests: monoid_instances.mll (constructed-value append/mempty/foldMap) plus
  the list_semigroup_operator_still_rejected / mappend_on_lists_still_works /
  mempty_ambiguity_preserved suite.
- **Source-defined classes now get the same class-constraint synthesis the
  builtin classes had.** `register_class` synthesizes, for each method that
  mentions the class variable, the constraint `ClassName classVar` (the same
  `method_constraints` mechanism the builtins registered by hand for
  `show`/`==`/`mempty`/…). A use of a class method therefore emits a wanted
  the solver must discharge to a concrete instance. The payoff: a
  return-position-only method whose type variable nothing determines — e.g. a
  user `class Default a where def :: a`, used without an annotation — is now
  a compile-time **ambiguity** error with the usual "add a type annotation"
  guidance, instead of silently compiling and crashing at runtime with
  "attempt to call a nil value". A use at a concrete instance-less type is a
  compile-time "No instance" error. Scoped precisely so nothing over-
  constrains: the constraint is emitted only when the method's signature
  mentions the class variable, and the existing discharge machinery
  (`binder_types` / signature variables) still leaves it satisfied whenever an
  argument determines the variable — so `op :: t a -> Integer` resolves
  silently, exactly as before. This is what enabled the `Semigroup`/`Monoid`
  class declarations to move to the Prelude (above). It also fixed a latent
  gap in `has_instance` that this newly exercised: a user
  `instance C (Maybe a)` for a non-structural class `C` is now recognized
  (the `Maybe` shortcut previously ignored the instance registry, unlike the
  `[a]` path). Tests: source_class_nullary.mll plus
  source_class_nullary_ambiguity_rejected /
  source_class_method_resolves_when_determined.
- `Foldable` and `Traversable` typeclasses, with instances for lists, `Maybe`
  and `Either` (folding/traversing `Right`), plus the `Monoid` class
  (superclass `Semigroup`; methods `mempty`/`mappend`; `String` and `[a]`
  instances) behind `foldMap`. `foldr` and `foldl` are now Foldable class
  methods rather than list-only Prelude functions, and `length`, `null`,
  `elem`, `sum` and `product` are generic over Foldable (`sum`/`product`
  remain fixed at `Integer` — there is still no `Num` class). New Prelude
  functions: `maximum`, `minimum`, `foldMap`, `mempty`, `mappend`,
  `traverse`, `sequenceA` and `liftA2`; new stdlib modules `Data.Foldable`
  (home of `toList`, which stays out of the Prelude exactly like GHC's) and
  `Data.Traversable` (re-exports). User types join all three classes with
  ordinary `instance` declarations (`instance Foldable Tree where …`), and
  the generic functions dispatch through them. Laziness is preserved:
  `null`/`elem` still short-circuit on infinite lists, and type-erased
  generic contexts fall back to new runtime `foldr`/`foldl` implementations
  (the same role `map` plays for `fmap`). `liftA2` is a real Applicative
  method (as in GHC) because a `<$>`/`<*>` chain routes a function-valued
  intermediate through the applicative, which the type-erased IO runtime
  cannot represent; `traverse` is built on `liftA2` so it works at `IO`.
  Tuples have no Foldable/Traversable instance (mata-ll has no
  partially-applied tuple constructor). Deviations from GHC are documented
  in HASKDIFF.md. Tests: foldable, traversable, foldable_user_instance,
  lib_data_foldable.
- Redefining a Prelude function whose type became Foldable-generic at its old
  monomorphic list type (e.g. `sum :: [Integer] -> Integer`) is now the
  documented user-wins redefinition case rather than a same-type duplicate,
  and compiles. Exact-type duplicates are still rejected. Tests:
  prelude_same_type_duplicate_definition_rejected (now probed with
  `reverse`), prelude_foldable_generic_allows_monomorphic_redefinition.

### Fixed

- **Type-soundness hole closed: unpacking an existential constructor now
  skolemizes the hidden type variable.** Previously
  `coerce (MkShowBox x _) = x` type-checked with ANY declared return type
  — an unchecked coercion deferring the type confusion to a Lua runtime
  crash — and GADT-syntax existentials leaked identically. Each pattern
  match now mints a fresh rigid skolem for every existential variable: it
  unifies only with itself, and an occurrence in any type that outlives
  the match (the function's own type, a `case` result, a `where`-function's
  type) is rejected as an escape. Every diagnostic mentioning a skolem
  carries a note naming the constructor that hid the type and what its
  declared context guarantees. Constructor contexts
  (`data Showable = forall a. Show a => Showable a`, and GADT
  `MkBox :: Show a => a -> Box`) are enforced in both directions: packing
  proves the instance at the concrete type, unpacking provides exactly the
  declared classes (plus superclasses) on the skolem and nothing more. The
  record back doors are closed the way GHC closes them: a field whose type
  mentions the hidden variable has no selector function and cannot be
  record-updated (both get targeted errors; construction, positional
  matching, and other fields' selectors are unaffected). A malformed
  constructor context (unknown class, constraint on a non-existential
  variable, non-variable constraint argument) is now reported at the data
  declaration instead of being silently dropped. Breaking only for
  programs that exploited the hole. Tests: existential_constraints.mll
  (constrained/GADT/record existentials run end-to-end) and the
  existential_unpacking_skolemizes / existential_skolem_cannot_escape /
  existential_constraints_enforced_both_ways /
  existential_record_fields_have_no_selector_or_update error-path tests.

- Constraint discharge no longer applies the structural element rule to
  higher-kinded instances: a wanted like `Functor (Either String)` — the
  class variable bound to a partially-applied constructor — was wrongly
  rejected with "No instance for 'Functor (Either String)'" because the
  built-in instance's empty context fell back to requiring `Functor String`.
  Built-in higher-kinded instances now carry an explicit empty context, and
  a registered non-structural list-head instance (e.g. `Monoid [a]`) is
  consulted instead of being unconditionally rejected.

- Every compiled module now carries compiler provenance: `__MLLC_VERSION` (the
  `mllc` crate version) and `__MLLC_COMMIT` (the full git commit the compiler
  was built from). Both are emitted as top-level `local`s so they are present
  in every generated file, and are surfaced through the module's export table
  when it has one, so a Lua host can read them as properties of the required
  module (`require("M").__MLLC_VERSION`). The commit is captured at build time
  by a new `mllc` build script (`git rev-parse HEAD`), degrading to `"unknown"`
  when git or the `.git` directory is absent (e.g. a packaged tarball build),
  so the build never fails.
- Compiling a module with neither a `main` nor any `export` declaration now
  emits a warning instead of silently producing a Lua file with no runnable or
  callable code (dead-code elimination is rooted at exactly `main` and the
  exports, so such a module compiles to an empty shell). The warning's notes
  call out the classic mixup: a `module M (foo) where` header export list
  controls only which names other `.mll` modules may import — as documented,
  it does not export anything to the Lua host, which is exclusively the
  `export` keyword's job. Warnings are carried on a new
  `CompileResult.warnings` field; the `mll` CLI prints them to stderr and the
  wasm playground shows them as a leading comment block. The compile still
  succeeds and the file is still written.

### Fixed

- A `<-`-bound result of a user-defined action is no longer assumed to be an
  already-forced value. The non-strict `return`/`pure` fix (0.1.3) made a
  user action whose body ends in `pure <expr>` yield its result as an
  unevaluated thunk, but the bind site still marked the bound variable
  "concrete" (readable without forcing) for every non-`return` action — so a
  strict use of the variable compiled to a force-free read of a thunk table
  and crashed at runtime ("attempt to perform arithmetic on a table value"):

      v <- stHelper arr n      -- stHelper ends in `pure (g x * 2)`
      return (v + 1)           -- emitted bare `v + 1` over a thunk: crash

  The WHNF claim now mirrors the code generator's emission arms exactly and
  defaults to *not proven*: it is kept only for shapes whose emitted result is
  provably forced (`pure` of a provably-total value, literal/constructor/tuple
  actions, FFI calls, fused ST intrinsics), and dropped for calls to
  user-defined actions, whose uses then force normally (an idempotent, cheap
  probe). Relatedly, `runST` now forces the state thread's result to WHNF —
  in GHC, demanding `runST m` *is* demanding the returned value — so a
  suspended terminal `pure e` can no longer escape the ST boundary as a raw
  thunk and reach force-free consumers like `show` (which rendered the thunk's
  internal table as a spurious tuple). Structured laziness is unchanged: WHNF
  of a tuple/cons/constructor does not touch its fields, and `return ⊥` stays
  inert until demanded. Test: action_result_whnf.
- The tracker example no longer retains a whole pattern of per-frame sample
  thunks: `mixFrames` now concatenates each tick's accumulated PCM strictly
  (`seq`, GHC's `return $!`) instead of returning the concat as a lazy thunk.
  With the now-correct non-strict `return` (0.1.3), the previous code kept
  every per-frame cons cell and arithmetic thunk alive until the chunk was
  finally written — the classic lazy-accumulator space leak (GHC behaves
  identically on the same code) — inflating peak heap from ~20 MB to ~4.3 GB
  on the CI benchmark. Decoded output is byte-identical and peak heap is back
  to ~15 MB. (A separate speed regression that also shipped in 0.1.3 — the
  thunked mixer that got JIT-blacklisted — is addressed by the demand-analysis
  and redundant-force work under Performance below, not by this fix.)
- **Every Lua string literal is now escaped through one canonical routine.**
  String escaping had been hand-written in three places and only the expression
  path (`gen_literal`) was correct: a string literal used in a *pattern* was
  emitted with no escaping at all, and a `LuaDict` record `as` key escaped only
  the quote and backslash. A quote, newline, or other control character in a
  string pattern (`f "a\"b" = …`) or an `as` key (`field as "a\nb"`) therefore
  produced generated Lua that would not even load. The expression path, the
  pattern-literal path, `lua_key_string`, and the two FFI decode-descriptor
  field-name sites now all route through a single `lua_quoted_string`, which
  also emits control characters as three-digit `\ddd` escapes so a short escape
  can never silently merge with a following digit (`"\01"` is now `"\0"`
  followed by `"1"`, not the single byte `\1`). Regression tests:
  `string_pattern_literal_with_quote_and_newline_is_escaped`,
  `luadict_as_key_with_control_chars_is_escaped`.
- **FFI target names are validated as well-formed Lua callees.** An FFI target
  string (`LuaPure`/`LuaIO`/`LuaIterator`/`LuaTry`/`LuaCatch`/`LuaIOCatch`) is
  emitted verbatim as the thing being called in the generated Lua, so a
  malformed name such as `LuaPure "a b" Int` produced `a b(...)` — broken Lua
  that fails to load — instead of a clear error. The target is now checked once
  at the declaration (`validate_ffi_callee`), accepting exactly the well-formed
  callee shapes — a bare name, a dotted path (`math.floor`), an indexed path
  (`handlers[1].run`), and a trailing or bare `:method` — and rejecting anything
  else with a compile-time diagnostic that names the offending string and lists
  the valid forms. The legitimate dotted and method forms are unaffected.
  Regression tests: `ffi_target_with_space_is_rejected_at_compile_time`,
  `ffi_target_other_malformed_forms_are_rejected`,
  `ffi_target_dotted_and_method_forms_still_work`,
  `ffi_target_indexed_and_trailing_method_forms_compile`.
- **Deeply nested input yields a clean error instead of crashing the compiler.**
  The parser, the typechecker, and codegen all recursed on the native stack with
  no depth bound, so pathologically nested input — thousands of nested parens, a
  long operator spine (`1+1+1+…`), a deep signature or pattern — aborted the
  whole process with a stack overflow. The compiler thread now runs on a large
  shared stack (`COMPILER_STACK_SIZE`) and every recursive-descent traversal
  that could overflow carries a depth guard (`MAX_NESTING_DEPTH`): the parser's
  expression/type/pattern productions, `ast_type_to_ty`, `infer_expr` /
  `check_expr_typed`, and codegen's `gen_expr` walk. Stack size and the depth
  limit are sized together, so input past the limit reports a plain "nested too
  deeply" diagnostic while realistic code — including a 1000-plus-element list
  literal — still compiles. The test harness and REPL compile on the same stack
  size so the limit behaves identically there. Regression tests:
  `deeply_nested_parens_yield_clean_depth_error`,
  `deeply_nested_types_yield_clean_depth_error`,
  `operator_spine_past_limit_yields_clean_depth_error`,
  `thousand_element_list_literal_still_compiles_and_runs`.
- **Type-alias expansion is bounded by size, so a doubling alias tower no longer
  hangs the compiler.** A self-doubling tower (`type Pi a = P(i-1) (P(i-1) a)`)
  expands to a type whose *size* is exponential in the number of levels while
  its *depth* stays small — so the recursion-depth guard above never saw it, and
  the compiler ground through the exponential expansion for a long time (it had
  previously masked itself as a stack overflow, and became a hang once the stack
  grew). Type-alias expansion is now charged fuel by the size of each expanded
  body — mirroring the closed-type-family reducer's size-charged fuel — and
  reports a clean "type alias expansion did not terminate" diagnostic once the
  per-signature budget is exhausted; the same guard catches a self-referential
  alias (`type A = [A]`). Ordinary multi-level alias use charges only a few
  hundred units and is unaffected. Regression test:
  `doubling_alias_tower_yields_clean_size_error`.

### Performance

- **The tracker recovers the JIT multiplier it lost in 0.1.3.** Two changes in
  0.1.3 — thunking the audio mixer's per-frame results (the non-strict-argument
  work) and routing `div`/`mod` through a runtime wrapper — made the mixer's hot
  loop allocate closures each iteration, which LuaJIT cannot compile: the trace
  aborted on `NYI: bytecode FNEW`, the loop was blacklisted, and the whole inner
  mixer fell back to the interpreter, losing roughly the entire ~4× JIT speedup.
  Decoding `HongKong_Music.it` had regressed to **338 s wall (2.50× real-time),
  78 MB peak RSS**. Two fixes restore it: (1) per-field demand analysis — a
  greatest-fixpoint, branch-aware pass that keeps a provably-demanded binding
  eager instead of thunked, so the mixer's arithmetic no longer builds closures
  (338 s → 120 s); and (2) a WHNF-emission predicate that is the single source of
  truth for "this expression is already forced", suppressing redundant `__force`
  wraps at every strict site (120 s → **102 s / 0.76× real-time / 15 MB**). That
  matches the pre-regression eager build (101 s) and the decoded output stays
  byte-identical (`cdd386f6985dca3561fe1a2689231c78`) throughout. The demand
  pass and the WHNF predicate are general codegen improvements, not
  tracker-specific. See `experiments/tracker/PERF-REGRESSION.md` (the
  directory has since moved from `examples/` to `experiments/`).

## [0.1.3] - 2026-07-14

### Added

- FFI-result shape mismatches now fail with a clear, localized runtime error.
  The type-directed decoder that runs on every value crossing the Lua FFI
  boundary checks the declared shape as it decodes: a record missing a declared
  field, a wrong-typed field or element, a scalar where a list/record/tuple was
  declared, or a missing multi-return value now raises
  `FFI result: declared T but the host returned X`, naming the position (e.g.
  `field 'certPort' of record Cert`, `element 2 of the tuple declared
  (String, Integer)`) and the host function whose result was being decoded —
  instead of surfacing later as an arbitrary Lua error (nil index, arithmetic
  on nil) deep in user code. Multi-return tuple results are now decoded like
  every other FFI result, so structured elements (lists, Maybe, records) are
  converted correctly there too. Valid host values are never rejected: bare
  scalar results stay check-free (the hot path), and a mata-ll value
  round-tripping through the host unchanged — such as the lazy tuple state of
  an outgoing-callback fold — passes through untouched, preserving its
  laziness.
- `mll -v` / `mll --version` prints a short MIT license summary, the crate
  version, and the git commit the binary was built from, then exits (no source
  file required). The commit hash is captured at build time by a build script
  via `git rev-parse --short HEAD`, degrading to `unknown` when git or the
  `.git` directory is absent (e.g. a packaged tarball build), so the build never
  fails. The flag is lowercase `-v`; clap's default uppercase `-V` version flag
  is disabled.

### Fixed

- The FFI argument marshaller is now a complete structural dual of the result
  decoder, closing a class of bugs where a container type the decoder converts
  was not converted on the way out. The concrete gap: a `HashMap` with
  structured values (`HashMap String [Integer]`, `HashMap String (Maybe X)`,
  `HashMap String Record`, nested maps) passed to a host had its values left
  unmarshalled — each reached the host as a raw cons cell / `Just` wrapper /
  lazy field instead of a plain array / bare value / dict, so a host iterating
  `pairs(m)` saw `getmetatable(v) ~= nil`. HashMap values are now marshalled by
  the value type at any nesting (keys, being scalars already usable as Lua keys,
  are kept, matching the decoder and `__mll_to_lua`). This is a long-standing
  gap, not a regression — `HashMap` was never in the argument marshaller, so no
  released version marshalled a structured map value. The marshaller now covers
  every container the decoder descends into — list, tuple, `LuaDict` record,
  `HashMap`, `Maybe` — so encode-then-decode is identity at every depth
  (regression test `ffi_arg_marshal_roundtrips_all_containers` echoes each
  container and nesting through a host and asserts identity). Two further
  correctness fixes were made in the same pass: (1) the marshaller is now
  **non-destructive** — a converted container is rebuilt into a fresh Lua value
  instead of mutating the mata-ll value in place, so a value passed to a host
  and then reused in mata-ll code is no longer corrupted (previously the reused
  value found a Lua array where a cons list was expected and crashed in `show`);
  (2) an opaque value (type variable, `LuaUserData`, function, plain ADT) is still
  left raw, so the fold-state opaque round-trip (`examples/ffi_fold`) is intact.
  Test: ffi_hashmap_structured_values_marshalled.
- List-typed FFI arguments crossing OUT to a Lua host are now marshalled into
  plain Lua arrays. A list passed to a host function — on its own
  (`f [1,2,3]`), nested inside a `LuaDict` record field, or nested inside
  another list — reached the host as a raw mata-ll cons cell (head at `[1]`,
  the spine's tail thunk at `[2]`) instead of a 1-based array, so the host read
  `arr[1]` as the first element but `arr[2]` as the tail function and any use of
  it failed (`attempt to perform arithmetic on a function value`). The argument
  marshaller only descended into tuples and `Maybe`, skipping lists and records
  entirely, so any list crossing to a host was affected. The argument-direction
  marshaller is now the dual of the result decoder: a list becomes an array
  with its elements forced and
  recursively marshalled, and a tuple's or record's lazy fields are forced in
  place (with nested lists converted), at every depth. Opaque arguments — a
  polymorphic type variable, `LuaUserData`, a function, a plain ADT — still pass
  through raw with a shallow force, so a fold's threaded state (including a
  tuple state) round-trips untouched exactly as before.
  This also repairs a regression within the 0.1.x line: a `String` that is
  *built* rather than written as a literal — decoded from JSON, or produced by
  any `[Char]` list operation — is a cons structure, not a native Lua string.
  Passing such a `String` as an FFI argument worked in 0.1.2 but, after cons
  heads were made lazy during this cycle, it began reaching the host as a raw
  cons table, so a host reading e.g. `params.hostname` got a table and failed
  with `error converting Lua table to String`. The marshaller now collapses a
  declared-`String` argument to a native Lua string regardless of how it was
  constructed. (A `String` *literal* is already native, which is why the earlier
  literal-only tests never caught this.) Tests:
  ffi_list_argument_marshalled_to_array,
  ffi_json_decoded_string_argument_is_native_string; example: examples/ffi.
- A `Maybe` field inside a `LuaDict` record crossing OUT to a Lua host is now
  unwrapped. `Just x` reached the host as the raw `{x}` wrapper table (a
  metatable-tagged one-element table) instead of the bare value, so a host
  reading e.g. `params.port + 1` failed with `attempt to perform arithmetic on
  a table value`; `Nothing` likewise did not become an absent (`nil`) field.
  This is a long-standing gap — a `Maybe` field never marshalled correctly: in
  0.1.2 the argument marshaller did not descend into records at all, and after
  records/lists were handled this cycle it still descended into the `Just`
  wrapper without stripping it, so no released version handed the host a bare
  value. The structural marshaller now unwraps a `Maybe` reached through a
  record field, list element, or tuple field — `Just x` becomes the bare `x`
  recursively marshalled by `x`'s type (`Just 443` → `443`, `Just [1,2,3]` → a
  real array, `Just "s"` → a native string), and `Nothing` becomes `nil` —
  exactly inverting the result decoder and matching `__mll_to_lua`, so a record
  with a `Maybe` field round-trips through a host unchanged. The separate
  top-level *optional positional argument* feature (a `Maybe` FFI parameter that
  `Nothing` omits) is unaffected: that path still keeps the wrapper until it is
  consumed positionally and only marshals the payload. Test:
  ffi_maybe_field_marshalled_and_roundtrips.
- `return`/`pure` are now non-strict, matching GHC and the eagerness contract:
  a returned value is left unforced until it is demanded. Previously the IO
  bind/`return` path forced the value to WHNF eagerly, so `_ <- return (error
  "x")`, a bare `return (error "x")` do-block statement, and `fmap f (return ⊥)`
  all raised where GHC leaves the value untouched. `return`/`pure` now emit their
  argument through the same eagerness weighing used for call arguments — a
  provably-total value stays eager (`return 0` is still a bare `0`, no thunk),
  while a possibly-⊥ value is suspended and raises only when forced; a `<-`-bound
  returned value is forced at its use site rather than at the bind. One
  user-visible consequence, also matching GHC: a bottom returned *inside* `try`
  is no longer caught unless it is forced there — use `` e `seq` pure () `` (GHC's
  `evaluate`) to demand a pure value inside the tried action. Structured laziness
  is unchanged (a returned tuple keeps its field laziness; the Maybe monad stays
  lazy). Test: return_non_strict.
- Prefix and partially applied `div`/`mod` now work, not just the backtick
  forms. `div 7 2`, `map (div 10) xs`, and any first-class or higher-order use
  (`foldr div z xs`, passing `div` to another function) previously type-checked
  and then crashed at runtime with "attempt to call a nil value" — they compiled
  to a call of a Lua global `div`/`mod` that does not exist; only ``a `div` b``
  and its backtick section worked. `div`/`mod` are now reified as first-class
  functions the same way `seq` was this cycle: a prefix, partial, or first-class
  occurrence resolves to a runtime wrapper (`__mll_div_fn`/`__mll_mod_fn`) that
  forces both arguments to WHNF and then runs the existing strict core, so the
  result is identical to the backtick form in every shape — floor semantics on
  negative operands and the divide-by-zero error included, and safe when a caller
  hands the operator unforced (thunk) arguments (`map` over a lazy list). The
  inline backtick `` a `div` b `` is unchanged: it stays on the bare strict core
  with pre-forced operands, so the arithmetic hot path (e.g. the tracker mixer)
  is byte-identical and carries no extra force. Test: div_mod_prefix_forms.
- Redefining a name the Prelude or a builtin provides (`error`, `map`, `sum`,
  …) at the top level is now reported once, clearly, at the user's own
  definition site: `'error' is already provided by the Prelude and cannot be
  redefined`, with a `note:` explaining that mata-ll compiles the Prelude and
  the program into one flat namespace (so a top-level definition does not
  shadow the Prelude name as it would in GHC) and why the specific collision
  is rejected. Previously the collision surfaced as unification errors at
  Prelude-internal source lines, blaming functions the user never wrote
  (`in clause 2 of 'assert'` at `15:8` for a redefined `error`) — or worse:
  redefining a Prelude function at its exact type (`sum`) hung the compiler,
  and redefining a name the Prelude uses internally at a compatible type
  (`map`) compiled silently and corrupted Prelude behavior (`<*>` on lists).
  Rejected are exactly the collisions that cannot work: names the Prelude's
  own implementation depends on, same-type duplicates of Prelude definitions,
  and (as a safety net) any redefinition that makes the Prelude itself fail to
  type-check — reported as the redefinition, with the Prelude-internal errors
  suppressed. Benign GHC-style shadowing keeps compiling as before: a builtin
  no Prelude code depends on (`head`) or a Prelude function redefined at a
  genuinely different type (a monomorphic `replicate` for FFI export). When
  the CLI knows the source file name, the error location is rendered as
  `at file.mll:2:1` to make clear it is in the user's file.

- `head`, `tail` chains, and `(!!)` return the element again instead of leaking
  an internal thunk (a regression introduced by the unreleased lazy-cons-heads
  change in this cycle; v0.1.2 behaves correctly, so no released version is
  affected). The lazy-cons-heads change stores an unevaluated thunk in
  the head slot of a cons cell; the runtime's `head` and list-index primitives
  returned that slot raw, violating the WHNF-return invariant every compiled
  function obeys (a function never returns an unforced thunk). A call site
  that wrapped the result in its own thunk — `print (head (tail xs))` thunks
  the print argument — then held a thunk inside a thunk, and the one-level
  `__force` handed the inner thunk out as if it were the value: `show` printed
  `(function: 0x…, False)` and arithmetic crashed with "attempt to perform
  arithmetic on a table value". `head` and `(!!)` now force the element they
  return (they are value-consumers under the head-consumption contract).
  Laziness is unchanged: only the returned element is forced —
  `head [1, error "boom"]` is still `1`, `length [error "boom"]` is still `1`,
  and infinite/self-referential lists still work. Test: lazy_head_projection.
- The constant folder now agrees with the runtime (and Haskell) on `div` and
  `mod` with negative operands. Both use floor semantics — the quotient rounds
  toward negative infinity, the remainder takes the sign of the divisor — but
  the folder used Rust's Euclidean `div_euclid`/`rem_euclid`, so a constant
  ``7 `div` (-2)`` folded to `-3` while the same expression on runtime values
  computed `-4` (and ``7 `mod` (-2)`` folded to `1` instead of `-1`): one
  expression, two answers, depending on whether the operands were literals.
  Test: div_mod_fold_runtime.
- `div` no longer runs through float division. It was emitted as
  `math.floor(a / b)`, so ``1 `div` 0`` yielded `inf` — a float silently
  flowing on as an Integer — and quotients past 2^53 were wrong (float
  mantissa: ``4611686018427387905 `div` 3`` came out 85 too small). `div` and
  `mod` now go through runtime helpers that raise a plain-language
  "divide by zero" error on a zero divisor on every host, and use Lua 5.3+'s
  native integer floor division (`//`, probed via `load` so the generated file
  still parses on Lua 5.1/LuaJIT), which is exact over the full 64-bit range.
  On LuaJIT every number is already a double — including the literals — so
  exactness past 2^53 is a documented host limitation (CAVEATS.md), not
  something division can recover there. Tracker benchmark timing is unchanged
  and its decoded output byte-identical. Test: div_exact_and_zero.
- An operator in type position is now rejected with a clear parse error instead
  of being silently parsed as the unit type. `f :: (+) -> Integer` previously
  compiled — the `(+)` was read as `()`, so the signature meant something
  entirely different from what was written and `f ()` ran without complaint.
  The parser now explains that `(+)` names a function (a value) and that a type
  must be built from type names, type variables, lists, tuples, and `->`, with
  a `note:` on the GHC deviation (mata-ll has no TypeOperators).
- Non-strict semantics for arguments the callee does not demand. An argument in
  a position the callee never forces is no longer evaluated, so
  `g _ = 42; g (error "boom")` returns `42` instead of raising, and a discarded
  `g (100 `div` 0)` no longer traps. The previous "cheap argument" heuristic
  could eagerly force a possibly-bottom value — a bare variable, arithmetic over
  lazy variables, a saturated inlinable call, or a trapping `div`/`mod`/`%` —
  even in a position whose value is never used.
- Non-strict semantics now hold through function composition, list elements,
  and tuple fields. `(g . h) (error "boom")` no longer forces the error when `g`
  is non-strict, and a bottom stored in a list element or a tuple field is not
  forced until it is consumed: `length [error "boom"]` is `1`,
  `map g [error "boom"]` does not run the element, and `fst (1, error "boom")`
  is `1` / `snd (error "boom", 2)` is `2`. A cons head and a tuple field are
  suspended at construction and forced only at the point of consumption
  (arithmetic, `fst`/`snd`, a nested pattern, `show`, equality, the FFI
  boundary, …); infinite lists, lazy tails, and self-referential lists are
  unaffected. The eagerness contract now covers tuple fields and every cons-head
  construction site (list literals, both `:` arms, and self-referential lists).
  A tuple (like any constructor) is still built to WHNF eagerly — only a
  possibly-⊥ *field* is suspended — so cheap/total fields stay eager and no
  thunk wraps the always-total construction. This does carry a measured cost on
  the tuple-threaded ST hot loop of the tracker benchmark (~211s → ~331s wall on
  the dev machine, byte-identical output), dominated by suspending a state-tuple
  field whose variable is already forced on the taken path but not provably so
  at construction; recovering it needs per-field (product) demand analysis. This
  is the same correctness-over-throughput tradeoff as the ST-closure change.
- Deep tail recursion no longer overflows the stack. Recursive calls in tail
  position — direct or through `if`/`case`/`let`, and mutual recursion — now
  compile to Lua's native proper tail calls and run in constant stack. (A
  parenthesised or otherwise wrapped tail call previously defeated Lua's
  tail-call optimization.)
- `seq` now works in every application form, not just prefix. The backtick infix
  (``a `seq` b``), partial application (`seq a`), and first-class/higher-order
  uses (`foldr seq z xs`, `map (seq x) ys`) previously compiled to a call of a
  nonexistent global `seq` and crashed at runtime with "attempt to call a nil
  value"; only the curried prefix `seq a b` worked. All forms now share the same
  semantics — force the first argument to WHNF, then yield the second (forced to
  WHNF only, so its subparts stay lazy; a bottom in the first argument raises, a
  bottom in the second is not forced until the result is demanded). The prefix
  and backtick forms are lowered inline so a `seq`-strict tail-recursive second
  operand stays a proper tail call (constant stack); the other forms route
  through a runtime `__mll_seq` primitive with identical behaviour.

### Changed

- Argument and binding evaluation is now decided by a soundness-first weighing:
  **bottom is never evaluated eagerly.** An expression is evaluated eagerly
  only when the consumer is proven to force it (demand analysis) or it is
  provably total (a literal, an already-forced variable, a constructor/tuple of
  such, non-trapping arithmetic over such). See the normative "eagerness
  contract" in `doc/articles/SPEC.md`. This trades some throughput for correct
  non-strict semantics — the earlier speed came from eagerly forcing values
  that might be bottom; most of the loop throughput is recovered by the stronger
  strictness analysis below.
- Strictness analysis is now a greatest fixed point (seeded optimistically and
  shrunk to consistency), so self- and mutually-recursive parameters — notably
  tail accumulators such as `loop n acc = loop (n-1) (acc+n)` — are recognized
  as strict and no longer build a thunk chain. Runtime primitives that are
  strict by construction (the ByteString operations; the ST-array read/write/
  modify operations in their array and index arguments, with the stored value
  kept lazy) are seeded directly.

## [0.1.2] - 2026-07-12

### Fixed

- Instance-evidence resolution.
- Cheap-eagerness let-binding.
- Nested-`Just` forcing.
- Unified diagnostics.
- Constructor shadowing.
- SPEC-audit bugs B1-B5: instance contexts, FFI `Maybe` optional arguments,
  exit codegen, section composition, and `fmap`-over-`pure` in do-chains.
- `Show (Either a b)`.
- Curried let/where-bound lambda application.

### Added

- Per-constructor `as "tag"` JSON renaming.
- `LuaDict` for all-nullary enums: a string-tagged Lua boundary, with
  declaration-order `Ord`/`Enum`/`Bounded`/`Show`.

### Docs

- SPEC audit-and-fix pass.
- `LuaDict`-enum documentation across the user manual, SPEC, and HASKDIFF.

## [0.1.1] - 2026-07-10

### Fixed

- Generalized `mapM_`/`forM_`/`sequence_`.
- First-class `()`.
- Field-wise derived `Ord`, plus derived `Eq` on parameterized ADTs.

## [0.1.0] - 2026-07-10

- First crates.io release of `mllc` and `mata-ll`.
