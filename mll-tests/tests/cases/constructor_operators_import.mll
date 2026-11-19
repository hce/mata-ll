-- Constructor operators across modules: imported through `T(..)`, through a
-- listed constructor `T((:&))` and through a type operator `(:+:)(..)`, used
-- unqualified and qualified (`C.:+`, `` `C.Node` ``) in expressions, patterns
-- and sections, grouped by the DEFINING module's fixities, and shown by the
-- derived Show of the defining module with those fixities. (F12c)
import ConOpDefs (Expr(..), Pair((:&)), Tree(..), (:+:)(..), mk, total)
import qualified ConOpDefs as C

infixl 9 :+++
data Own = Int :+++ Int deriving Show

swap :: Pair a b -> Pair b a
swap (a :& b) = b :& a

depth :: Tree -> Int
depth Leaf = 0
depth (l `Node` r) = 1 + max (depth l) (depth r)

qeval :: C.Expr -> Int
qeval (C.Lit n) = n
qeval (a C.:+ b C.:* c) = qeval a + qeval b * qeval c
qeval (a C.:+ b) = qeval a + qeval b
qeval (a C.:* b) = qeval a * qeval b

qdepth :: C.Tree -> Int
qdepth C.Leaf = 0
qdepth (l `C.Node` r) = 1 + qdepth l + qdepth r

sumT :: Int :+: Int -> Int
sumT (L a) = a
sumT (a :+: b) = a + b

main :: IO ()
main = do
  print (Lit 1 :+ Lit 2 :* Lit 3)
  print (total (Lit 1 :+ Lit 2 :* Lit 3), qeval (C.Lit 1 C.:+ C.Lit 2 C.:* C.Lit 3))
  print (C.Lit 1 C.:* C.Lit 2 C.:+ C.Lit 3)
  print (Just (Lit 1 :+ Lit (-2)), [Lit 1 :* (Lit 2 :+ Lit 3)])
  print (1 :& "x" :& True, swap (1 :& "x"))
  print (Leaf `Node` Leaf `Node` Leaf, depth (Leaf `Node` (Leaf `Node` Leaf)))
  print (C.Leaf `C.Node` C.Leaf, qdepth (C.Leaf `C.Node` C.Leaf `C.Node` C.Leaf))
  print (1 :+: 2 :: Int :+: Int, sumT (3 :+: 4), sumT (L 9))
  print (mk 3, Just (mk 4))
  print (map (C.:+ C.Lit 0) [C.Lit 1], map (C.Lit 9 C.:*) [C.Lit 2], zipWith (C.:&) [1] [2])
  print (1 :+++ 2, Lit 1 :+ Lit 2 == Lit 1 :+ Lit 2, Lit 1 :+ Lit 2 < Lit 1 :* Lit 2)
  print ((C.:&) 1 2, (`C.Node` C.Leaf) C.Leaf)
