-- Every form of import declaration and of import and export item, used:
-- an item list with one item of each kind (and a name written twice), an
-- item list on a qualified import (the alias names what the list admits),
-- an alias on an unqualified import with a `hiding` list and with an item
-- list (the names come into scope bare and under the alias), a `hiding`
-- list naming a constructor by itself, and a module whose export list
-- passes names on through `module X` of an alias and through qualified
-- names.

import ItemDefs (Shape(Circle), Colour(..), Point(MkPoint, px), py, Sized(size), Named(..), (+++), (:+:)((:+:)), twice, twice)
import qualified ItemDefs as Q (thrice, Shape(Square))
import ItemDefs as A hiding (twice, Green, Sized(..))
import ItemDefs as B (tokenText)
import qualified ItemPass as P

area :: Shape -> Int
area (Circle r) = 3 * r * r
area (Q.Square s) = s * s
area _ = 0

main :: IO ()
main = do
    print (area (Circle 2), area (Q.Square 3), area (P.Square 4))
    print (size (Circle 5), size (A.Square 6))
    print (Red, Green, A.Red, name Green)
    print (px (MkPoint 1 2), py (MkPoint 1 2), A.px (A.MkPoint 7 8))
    print (1 +++ 2, 3 A.+++ 4, 5 P.+++ 6)
    print ((1 :: Int) :+: "x")
    print (twice 4, Q.thrice 4, thrice 5, A.thrice 6, P.twice 7)
    putStrLn (tokenText (P.mkToken "tok"))
    putStrLn (B.tokenText (A.mkToken "tok2"))
    print (P.Red == Red, P.passOwn)
