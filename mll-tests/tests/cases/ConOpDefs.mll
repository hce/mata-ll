-- Helper for constructor_operators_import and constructor_operators_qualified:
-- constructor operators with fixities, exported through their types (all
-- constructors, a listed one, a type operator with a constructor of the same
-- spelling), and one whose type is exported without it.
module ConOpDefs (Expr(..), Pair((:&)), Tree(..), (:+:)(..), Hidden, mk, total, (|>)) where

infixl 6 :+
infixl 7 :*
infixr 5 :&
infixl 5 `Node`
infixr 5 :+:
infixl 1 |>

data Expr = Lit Int | Expr :+ Expr | Expr :* Expr deriving (Show, Eq, Ord)

data Pair a b = a :& b deriving (Show, Eq)

data Tree = Leaf | Tree `Node` Tree deriving (Show, Eq)

data a :+: b = L a | a :+: b deriving Show

data Hidden = Int :? Int deriving Show

mk :: Int -> Hidden
mk n = n :? n

total :: Expr -> Int
total (Lit n) = n
total (a :+ b) = total a + total b
total (a :* b) = total a * total b

(|>) :: a -> (a -> b) -> b
x |> f = f x
