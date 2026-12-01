-- A type constructor or a type variable in backticks is an infix operator
-- in a type, as a function in backticks is one in an expression: in a
-- signature (top-level and local), a data field, an instance head, a type
-- synonym, a type family equation and the head of a `data` or `type`
-- declaration. It groups by its declared fixity (default infixl 9), with
-- the grouping of every other infix chain. The backtick was a parse
-- error (Q93).

infixr 5 `Pair`
data a `Pair` b = MkPair a b deriving Show

infixr 6 `Or`
data Or a b = L a | R b deriving Show

type a `Fn` b = a -> b

class Describe a where
  describe :: a -> String

instance Describe (a `Pair` b) where
  describe _ = "pair"

instance Describe (a `Or` b) where
  describe _ = "or"

type family Swap t where
  Swap (a `Pair` b) = b `Pair` a

data Rec = Rec { fld :: Int `Either` Bool, other :: [Int `Pair` Bool] }

f :: Int `Either` Bool -> Int
f (Left n) = n
f (Right _) = 0

rightNested :: Int `Pair` Bool `Pair` String -> String
rightNested (MkPair _ (MkPair _ s)) = s

leftNested :: Int `Either` Bool `Either` String -> Int
leftNested (Left (Left n)) = n
leftNested _ = 0

tighter :: Int `Or` Bool `Pair` String -> Int
tighter (MkPair (L n) _) = n
tighter (MkPair (R _) _) = 0

succFn :: Int `Fn` Int
succFn x = x + 1

variable :: (a `f` b) -> (a `f` b)
variable x = x

swap :: a `Pair` b -> Swap (a `Pair` b)
swap (MkPair a b) = MkPair b a

local :: Int -> Int
local n = go (Left n)
  where
    go :: Int `Either` Bool -> Int
    go e = f e

main :: IO ()
main = do
  print (f (Left 1))
  putStrLn (rightNested (MkPair 1 (MkPair True "s")))
  print (leftNested (Left (Left 2)))
  print (tighter (MkPair (L 4) "x"))
  print (succFn 1)
  print (variable (MkPair 1 2))
  print (swap (MkPair 1 "a"))
  putStrLn (describe (MkPair 1 2))
  putStrLn (describe (L 1 :: Int `Or` Bool))
  print (f (fld (Rec (Left 9) [])))
  print (local 3)
  print ((Left 5 :: Int `Either` Bool) == Left 5)
