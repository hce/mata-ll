-- Helper for backslash_operators_import: operators whose names contain a
-- backslash, exported with their fixities, one of them a class method.
module SlashOps ((\\), (/\), (\/), (<\>), Join((\./))) where

infix 5 \\
infixr 3 /\
infixr 2 \/
infixl 6 <\>
infixr 5 \./

(\\) :: [Int] -> [Int] -> [Int]
xs \\ ys = filter (\x -> not (elem x ys)) xs

(/\) :: Bool -> Bool -> Bool
a /\ b = a && b

(\/) :: Bool -> Bool -> Bool
a \/ b = a || b

(<\>) :: Int -> Int -> Int
a <\> b = a - b

class Join a where
  (\./) :: a -> a -> a

instance Join Int where
  a \./ b = a * 10 + b

instance Join Bool where
  (\./) = (\/)
