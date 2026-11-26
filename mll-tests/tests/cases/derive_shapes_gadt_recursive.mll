-- Derives over GADT-syntax declarations with plain constructors, a
-- recursive type through a list, mutually recursive types and a type of
-- two parameters: Show, Eq, Ord, Bounded and Functor.

data G a where
  GA :: a -> Int -> G a
  GB :: [a] -> G a
  deriving (Show, Eq, Ord, Functor)
data GP a where
  GP :: a -> Bool -> GP a
  deriving (Show, Bounded)
data Rose a = Rose a [Rose a] deriving (Show, Eq, Ord, Functor)
data Ev a = Ev a (Od a) | EvN deriving (Show, Eq, Functor)
data Od a = Od a (Ev a) deriving (Show, Eq, Functor)
data Tw a b = Tw a b deriving (Show, Eq, Ord, Bounded, Functor)
main :: IO ()
main = do
  print (fmap (+ 1) (GA 1 2), fmap show (GB [1, 2]), GA 1 2 < GB [], minBound :: GP Bool)
  print (fmap (* 2) (Rose 1 [Rose 2 [], Rose 3 [Rose 4 []]]))
  print (fmap show (Ev 1 (Od 2 EvN)), Ev 1 (Od 2 EvN) == Ev 1 (Od 3 EvN))
  print (fmap not (Tw "a" True), minBound :: Tw Bool Ordering, maxBound :: Tw () Bool)
