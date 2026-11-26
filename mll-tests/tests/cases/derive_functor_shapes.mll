-- U16 (2026-10 fresh-eyes review): `deriving (Functor)` refused every type
-- variable under a function argument and said GHC refuses it too. GHC
-- maps a field by its shape — a tuple by a case, a function by mapping
-- its result forwards and its argument backwards, a type constructor
-- through its own fmap — and the direction flips at each function
-- argument, so `(a -> Int) -> Int` is mapped forwards again; only the
-- bare variable in a backwards position has no mapping. Shapes: a
-- function result, two arguments, a continuation, a tuple and an Either,
-- a second parameter and recursion, a strict field, a record, infix
-- constructors, a consumer inside a tuple, inside a list and of a Maybe
-- under a consumer.

data F1 a = F1 (Int -> a) deriving (Functor)
data F2 a = F2 (Int -> Int -> a) (Maybe a) [a] deriving (Functor)
data F3 a = F3 ((a -> Int) -> a) deriving (Functor)
data F4 a = F4 (Int, a, [a]) (Either Int a) deriving (Functor, Show)
data F5 b a = F5 b a | F5b (F5 b a) deriving (Functor, Show)
data F6 a = F6 !a | F6n deriving (Functor, Show)
data F7 a = F7 { f7a :: a, f7b :: Int } deriving (Functor, Show)
data F8 a = a :*: a | Int `F8t` a deriving (Functor, Show)
data F10 a = F10 ((Int, a -> Int) -> Int) deriving (Functor)
data F11 a = F11 ([a -> Int] -> Int) deriving (Functor)

main :: IO ()
main = do
  case fmap (+ 1) (F1 (\x -> x * 2)) of F1 g -> print (g 5 :: Int)
  case fmap (+ 1) (F2 (\x y -> x * y) (Just 3) [1, 2]) of F2 g m l -> print (g 5 6 :: Int, m, l)
  case fmap show (F3 (\k -> k 7 + (1 :: Int))) of F3 g -> putStrLn (g (\s -> 3))
  print (fmap (+ 1) (F4 (1, 2, [3, 4]) (Right 5)) :: F4 Int)
  print (fmap show (F5b (F5 "b" (1 :: Int))))
  print (fmap (+ 1) (F6 (1 :: Int)), fmap (+ 1) (F6n :: F6 Int))
  print (fmap show (F7 { f7a = 1 :: Int, f7b = 2 }))
  print (fmap show ((1 :: Int) :*: 2), fmap show (3 `F8t` (4 :: Int)))
  case fmap show (F10 (\(n, h) -> n + h (5 :: Int))) of F10 g -> print (g (1, \s -> 2))
  case fmap show (F11 (\hs -> sum (map (\h -> h (5 :: Int)) hs))) of F11 g -> print (g [\s -> 2, \s -> 3])
