-- Helper for list_item_forms: an export list that passes imports on by
-- every form — `module D` for an unqualified import with an alias and an
-- item list (what that import admits), qualified names of a qualified
-- import (a value, an operator, a type with one constructor), an own name.
module ItemPass (module D, Q.twice, (Q.+++), Q.Colour(Red), passOwn) where

import ItemDefs as D (Shape(..), mkToken, Token)
import qualified ItemDefs as Q

passOwn :: Int
passOwn = Q.thrice 1 Q.+++ 4
