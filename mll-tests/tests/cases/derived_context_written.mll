-- A derived context is inferred through WRITTEN instances too: a field
-- `X a` whose `Show (X a)`, `Eq (X a)` and `Bounded (X a)` ask nothing of
-- `a` gives the derived instances of `T a` and `B a` an empty context.

data X a = X a
instance Show (X a) where
  show _ = "X"
instance Eq (X a) where
  (==) _ _ = True
data T a = T (X a) Int deriving (Show, Eq)
data B a = B (X a) deriving (Bounded)
instance Bounded (X a) where
  minBound = undefined
  maxBound = undefined
main :: IO ()
main = do
  print (T (X id) 1)
  print (T (X id) 1 == T (X negate) 1)
  case (minBound :: B (Int -> Int)) of B _ -> putStrLn "b"
