-- A module's own constructor operator next to another module's of the same
-- spelling: `:+` here is infixr 2, ConOpDefs' `:+` is infixl 6, and each
-- occurrence — bare or qualified, in an expression, a pattern or a derived
-- Show — is its own constructor with its own fixity. (F12c)
import qualified ConOpDefs as C
import ConOpDefs (Tree(Leaf))

infixr 2 :+
data A = AL Int | A :+ A deriving (Show, Eq)

data Pair = Int :& Int deriving Show

(.+) :: Int -> Int -> Int
a .+ b = a + b

sumA :: A -> Int
sumA (AL n) = n
sumA (a :+ b) = sumA a .+ sumA b

both :: A -> C.Expr -> Int
both (a :+ _) (x C.:+ _) = sumA a + C.total x
both _ _ = 0

main :: IO ()
main = do
  print (AL 1 :+ AL 2 :+ AL 3)
  print (C.Lit 1 C.:+ C.Lit 2 C.:+ C.Lit 3)
  print (1 :& 2, 1 C.:& 2)
  print (both (AL 1 :+ AL 2) (C.Lit 5 C.:+ C.Lit 6), sumA (AL 1 :+ AL 2 :+ AL 3))
  print (Leaf, Leaf `C.Node` Leaf)
  print (showsPrec 3 (AL 1 :+ AL 2) "", showsPrec 7 (C.Lit 1 C.:+ C.Lit 2) "")
