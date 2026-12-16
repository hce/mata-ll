# mllc

The compiler library for **mata-ll** — a typed subset of Haskell that compiles
to a single, self-contained Lua file with no external dependencies.

`mllc` takes mata-ll source and produces Lua source. Its standard library
(Prelude, `Data.Map`, `Data.List`, `Control.Monad`, `ByteString`, `JSON`, …) is
bundled into the crate, so the compiler needs no files on disk at runtime.

```rust
use std::path::Path;

let lua = mllc::compile("main :: IO ()\nmain = putStrLn \"hi\"\n", Path::new("."), &[])
    .expect("compile")
    .lua_code;
```

For the command-line compiler and runner, install the [`mata-ll`](https://crates.io/crates/mata-ll)
crate (which provides the `mll` command).

## Changelog

Latest release — 0.1.9:

- Haskell 2010 surface: records by constructor (patterns, construction,
  update), infix constructors and constructor operators, strictness
  annotations and lazy patterns, explicit braces and semicolons for
  every block, `where` on case alternatives, empty data declarations
  and empty `case`, qualified operators, pattern bindings in every
  declaration group, module re-exports, and export and import lists
  checked item by item.
- Types as GHC checks them: local binding groups in dependency order
  with MonoLocalBinds generalization, signature and method contexts at
  any type as givens, GADT matches that give their constructor
  contexts and refinements, deferred type-family equalities, kind
  errors at the declaration, and derived instances that are the ones
  GHC derives.
- Library: `Prelude`, `Data.List`, `Data.Maybe`, `Data.Foldable`,
  `Data.Traversable`, `Control.Monad`, `Data.IORef`, `Data.Map` and
  `Data.Set` carry GHC's export sets at GHC's types; the classes have
  GHC's method sets, defaults and minimal definitions (`Foldable` with
  `foldMap | foldr`, `Traversable` with `traverse | sequenceA`), and
  maps, sets, tuples, `Maybe`, `Either`, `Ordering` and `IO` have the
  instances base and containers give them. Tables generated from the
  installed GHC hold the library to it.
- Modules: every name is scoped by what its module declares or
  imports — constructors, fields, classes and methods included — and
  no two names of a program share a Lua name.
- Correctness: an independent review round and its fix round closed
  wrong results in evaluation order and strictness, dictionary passing
  past the specialization cap, `Int`/`Integer`/`Number` boundaries,
  `read`, HashMap keys and the FFI boundary; `STArray` accesses are
  bounds-checked; diagnostics carry a position and name what the
  program wrote.
- Breaking: as in GHC, non-linear patterns, duplicate declarations, a
  module header without `where`, and a local helper without a
  signature that is used at two types and mentions an enclosing
  parameter are rejected; `show` of a map prints `fromList [...]`;
  `Set a` is a type of its own and no longer a `HashMap a Bool`.

See [CHANGELOG.md](https://github.com/hce/mata-ll/blob/main/CHANGELOG.md) for the
full history.

- Website: <https://matall.org>
- Source: <https://github.com/hce/mata-ll>

Licensed under the MIT License.
