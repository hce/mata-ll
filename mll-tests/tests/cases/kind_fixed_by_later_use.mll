-- A parameter its own declaration leaves at no particular kind takes the
-- kind another declaration uses it at (review U21): kinds are solved for
-- all declarations of the program together. `Tagged`'s parameter is a
-- `Color` because the synonym `Warm` indexes it with `'Red`, `P`'s is
-- `Type -> Type` because a field of `Q` applies `P` to `Maybe`, `Wrap`'s
-- follows from a family equation, and the method-less class `Mark` is a
-- class of type constructors because its subclass `Shaped` uses the
-- variable at `t Int`. GHC accepts each of these by making the parameter
-- kind-polymorphic; here it has the one kind the program uses.
data Color = Red | Blue

data Tagged a = Tagged Int

type Warm = Tagged 'Red

data P a = P

data Q = Q (P Maybe) Int

data Wrap f = Wrap

type family Inside t where
  Inside (Wrap Maybe) = Int
  Inside (Wrap []) = String

class Mark t

class Mark t => Shaped t where
  shape :: t Int -> Int

instance Mark Maybe

instance Shaped Maybe where
  shape (Just n) = n
  shape Nothing = 0

instance Mark []

instance Shaped [] where
  shape xs = length xs

warm :: Warm -> Int
warm (Tagged n) = n

held :: Q -> Int
held (Q P n) = n

inside :: Inside (Wrap Maybe)
inside = 5

label :: Wrap [] -> Inside (Wrap [])
label Wrap = "list"

main :: IO ()
main = do
  print (warm (Tagged 3))
  print (held (Q P 4))
  print (inside + 1)
  putStrLn (label Wrap)
  print (shape (Just 6))
  print (shape [7, 8, 9])
