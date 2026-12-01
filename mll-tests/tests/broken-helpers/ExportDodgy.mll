-- Helper for the export-list tests: a list that compiles and earns every
-- warning an export list can — the same entity named twice (a value, a
-- type, a constructor inside one item, a `module X` entry, an entity next
-- to the `module X` entry that covers it), `T(..)` on types without
-- members in scope (a synonym, a type imported without its constructors),
-- and a `module X` entry for a qualified-only import. `module ItemDefs`
-- next to `module D` passes the same entities on twice and is silent.
module ExportDodgy (f, f, T, T(..), V(A, A), module ExportDodgy, module ExportDodgy, g, S(..), Token(..), module Q, module ItemDefs, module D) where

import ItemDefs (Token, twice)
import ItemDefs as D (twice)
import qualified ScopeLeft as Q

data T = T1 | T2

data V = A | B

type S = Int

f :: Int -> Int
f x = x

g :: Int -> Int
g x = x
