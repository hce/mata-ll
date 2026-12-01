-- Helper for the export-list tests: a list whose items name nothing in
-- four different ways (a constructor the type does not have, a value, a
-- method the class does not have, a module that is not imported), next to
-- valid items and duplicates.
module ExportBadItems (T(Nope), U(..), V(A, A), f, f, nothere, C(m, zz), module Q, T) where

data T = T1 | T2

data U = U1

data V = A | B

class C a where
    m :: a -> Int

f :: Int -> Int
f x = x
