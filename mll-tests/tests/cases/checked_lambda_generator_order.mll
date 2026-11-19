-- The forms whose typing follows GHC's order of checking (F13): a lambda
-- against a known function type is checked binder by binder, with the
-- body against the result type; a list comprehension's generator is typed
-- before the qualifiers after it; a list literal's elements are typed one
-- by one. Each computes what it computed before: the order decides where
-- an error is reported, not what a correct program means.
data Shape = Circle Int | Rect Int Int

data Cell = Empty | Full { cx :: Int, cy :: Int } | Mark { cx :: Int }

area :: Shape -> Int
area = \s -> case s of
  Circle r -> 3 * r * r
  Rect w h -> w * h

swap :: (Int, Bool) -> (Bool, Int)
swap = \(a, b) -> (b, a)

unJust :: Maybe Int -> Int -> Int
unJust = \(Just q) d -> q + d

choose :: Bool -> Int -> Int -> Int
choose flag =
  if flag
    then \a _ -> a
    else \_ b -> b

curried :: Int -> Int -> Int -> Int
curried a = \b -> \c -> a * 100 + b * 10 + c

viaLet :: Int -> Int -> Int
viaLet n =
  let k = n + 1
  in \m -> k * m

apply :: (Int -> Int) -> Int -> Int
apply f x = f x

twiceOn :: (a -> a) -> a -> a
twiceOn f = \x -> f (f x)

pairs :: [Int] -> [(Int, Int)]
pairs xs = [(x, y) | x <- xs, let y = x * x, y > 3, odd x]

justs :: [Maybe Int] -> [Int]
justs ms = [n + 1 | Just n <- ms, n > 0]

triangle :: Int -> [(Int, Int)]
triangle n = [(i, j) | i <- [1 .. n], j <- [i .. n], i + j == n + 1]

nested :: [[Int]] -> [Int]
nested xss = [x * k | xs <- xss, let k = length xs, x <- xs, even (x + k)]

defaulted :: [Int]
defaulted = [x * 2 | x <- [1, 2, 3], x /= 2]

shapes :: [Shape]
shapes = [Circle 1, Rect 2 3, Circle 2]

bump :: Cell -> Cell
bump c = c { cx = 7 }

showCell :: Cell -> String
showCell Empty = "Empty"
showCell (Full x y) = "Full " <> show x <> " " <> show y
showCell (Mark x) = "Mark " <> show x

main :: IO ()
main = do
  print (map area shapes)
  print (swap (1, True))
  print (unJust (Just 4) 5)
  print (choose True 1 2, choose False 1 2)
  print (curried 1 2 3)
  print (viaLet 2 5)
  print (apply (\x -> x + 1) 41)
  print (twiceOn (\x -> x * 3) (2 :: Int))
  print (pairs [1, 2, 3, 4, 5])
  print (justs [Just 1, Nothing, Just 0, Just 5])
  print (triangle 4)
  print (nested [[1, 2, 3], [4, 5], []])
  print defaulted
  putStrLn (showCell (bump (Full 1 2)))
  putStrLn (showCell (bump (Mark 3)))
  rest <- return [n | n <- [10, 20, 30 :: Int], n > 15]
  print rest
