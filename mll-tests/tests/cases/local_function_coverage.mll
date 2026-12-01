-- D10: a local function is a function definition like a top-level one, so
-- its equations are under the coverage check. This case holds COMPLETE
-- local functions of every kind of group the check now reads — `where`,
-- `let`, do-`let`, a `where` inside a local function, a class default and
-- an instance method, a group the parser collapses because a guard chain
-- falls through to a later equation — and pins that they compile and
-- evaluate as GHC evaluates them. The Prelude's own local function of this
-- kind, `foldr1`'s `go`, is completed as base's is.

data Shape = Circle Int | Rect Int Int | Dot

data Tok = Num Int | Plus | Minus

area :: Shape -> Int
area s = go s
  where
    go (Circle r) = 3 * r * r
    go (Rect w h) = w * h
    go Dot = 0

classify :: Maybe Int -> Int -> String
classify m k = pick m k
  where
    pick (Just n) _ | n > k = "above"
                    | n < k = "below"
    pick (Just _) 0 = "zero"
    pick Nothing j | j > 0 = "none-pos"
    pick _ _ = "other"

evalToks :: [Tok] -> Int
evalToks ts =
  let step acc (Num n : rest) = step (acc + n) rest
      step acc (Plus : Num n : rest) = step (acc + n) rest
      step acc (Minus : Num n : rest) = step (acc - n) rest
      step acc (_ : rest) = step acc rest
      step acc [] = acc
  in step 0 ts

nested :: Either Int Bool -> [Int] -> Int
nested e xs = outer e
  where
    outer (Left n) = inner xs
      where
        inner [] = n
        inner (y : ys) | Just z <- half y = z + inner ys
                       | otherwise = inner ys
    outer (Right b) =
      let flag True = 1
          flag False = 0
      in flag b
    half v | even v = Just (v `div` 2)
           | otherwise = Nothing

class Describe a where
  describe :: a -> String
  describe _ = word True
    where
      word True = "default"
      word False = "never"

instance Describe Bool where
  describe b =
    let yn True = "yes"
        yn False = "no"
    in yn b

instance Describe Shape

pairUp :: [a] -> [(a, a)]
pairUp xs = go xs
  where
    go (a : b : rest) = (a, b) : go rest
    go [_] = []
    go [] = []

main :: IO ()
main = do
  let label (Circle _) = "circle"
      label (Rect _ _) = "rect"
      label Dot = "dot"
  mapM_ (putStrLn . label) [Circle 1, Rect 2 3, Dot]
  print (map area [Circle 1, Rect 2 3, Dot])
  mapM_ putStrLn
    [ classify (Just 9) 5, classify (Just 1) 5, classify (Just 5) 5
    , classify (Just 0) 0, classify Nothing 3, classify Nothing 0 ]
  print (evalToks [Num 1, Plus, Num 2, Minus, Num 10, Plus])
  print (nested (Left 100) [2, 3, 8], nested (Right True) [], nested (Right False) [])
  putStrLn (describe True)
  putStrLn (describe False)
  putStrLn (describe Dot)
  print (pairUp [1, 2, 3, 4, 5 :: Int])
  print (foldr1 (-) [10, 3, 2 :: Int])
  print (foldr1 max [4 :: Int])

-- expect: circle
-- expect: rect
-- expect: dot
-- expect: [3,6,0]
-- expect: above
-- expect: below
-- expect: other
-- expect: zero
-- expect: none-pos
-- expect: other
-- expect: -7
-- expect: (105,1,0)
-- expect: yes
-- expect: no
-- expect: default
-- expect: [(1,2),(3,4)]
-- expect: 9
-- expect: 4
