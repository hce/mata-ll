-- Record patterns `C { f = p }` and `C {}` (Haskell 2010 section 3.17.1,
-- `apat -> qcon { fpat1, ..., fpatk }`) in every pattern position: function
-- heads (several arguments, no parentheses), case alternatives, lambdas,
-- let/where pattern bindings, do-binds, list-comprehension generators,
-- nested under constructors, tuples and lists, under `!`, `~` and `@`, as
-- operands of a constructor-operator chain and of an infix definition head.
-- Fields in any order, literal and nested sub-patterns, puns `C { f }`,
-- `C {}` on record, positional, nullary, operator and Prelude constructors,
-- a newtype record, and a refutable record pattern in a do-bind in IO and
-- in Maybe. (F12d)
data P = P { px :: Int, py :: Int } deriving (Show, Eq)

data Shape
  = Circle { name :: String, radius :: Int }
  | Rect { name :: String, w :: Int, h :: Int }
  | Dot
  deriving Show

newtype Wrap = Wrap { unwrap :: Int } deriving Show

infixr 5 :+
data V = Int :+ V | V { vx :: Int, vy :: Int } | End deriving Show

data Op = (:%) { num :: Int, den :: Int } deriving Show

data Line = Line { from :: P, to :: P } deriving Show

data Plain = Plain Int String | Other deriving Show

infixl 6 |+|

swapP :: P -> P
swapP P { px = a, py = b } = P { px = b, py = a }

area :: Shape -> Int
area Circle { radius = r } = 3 * r * r
area Rect { h = b, w = a } = a * b
area Dot {} = 0

label :: Shape -> String
label s = case s of
  Circle { name = n } -> "circle " <> n
  Rect { h = 0 } -> "flat"
  Rect { name = n, w = 1 } -> "thin " <> n
  Rect {} -> "rect"
  Dot -> "dot"

isJust' :: Maybe a -> Bool
isJust' Just {} = True
isJust' Nothing {} = False

isCons :: [a] -> Bool
isCons ((:) {}) = True
isCons _ = False

kind :: Plain -> String
kind Plain {} = "plain"
kind Other {} = "other"

truth :: Bool -> Int
truth True {} = 1
truth False {} = 0

origin :: Maybe P -> Bool
origin (Just P { px = 0, py = 0 }) = True
origin _ = False

add3 :: P -> Int -> P -> Int
add3 P { px = a } n P { py = b } = a + n + b

sumX :: [P] -> Int
sumX ps = sum [x | P { px = x } <- ps]

radii :: [Shape] -> [Int]
radii ss = [r | Circle { radius = r } <- ss]

both :: P -> (P, Int)
both whole@P { py = y } = (whole, y)

lazyX :: P -> Int
lazyX ~P { px = x } = 7

lazyUse :: Bool -> P -> Int
lazyUse use ~P { px = x, py = y } = if use then x + y else 0

strictY :: P -> Int
strictY !P { py = y } = y

vsum :: V -> Int
vsum (a :+ rest) = a + vsum rest
vsum V { vy = y, vx = x } = x - y
vsum End = 0

heads :: V -> Int
heads (a :+ b :+ V { vx = c }) = a + b + c
heads (_ :+ V {}) = -1
heads _ = -2

opParts :: Op -> (Int, Int)
opParts (:%) { den = d, num = n } = (n, d)

opAny :: Op -> Bool
opAny (:%) {} = True

(|+|) :: P -> P -> P
P { px = a, py = b } |+| P { px = c, py = d } = P (a + c) (b + d)

len2 :: Line -> Int
len2 Line { from = P { px = x1, py = y1 }, to = P { px = x2, py = y2 } } =
  (x2 - x1) * (x2 - x1) + (y2 - y1) * (y2 - y1)

punned :: P -> Int
punned P { px, py } = px * 10 + py

punMixed :: Shape -> String
punMixed Rect { name, w = 2 } = name <> "!"
punMixed Circle { name } = name
punMixed _ = "?"

pairs :: (P, [P]) -> Int
pairs (P { px = a }, [P { py = b }, P { px = c, py = d }]) = a + b + c + d
pairs (P { py = a }, _) = a

classify :: Shape -> String
classify s = go s
  where
    go Rect { w = a, h = b }
      | a == b = "square"
      | a > b = "wide"
    go Rect { name = n } = "tall " <> n
    go Circle { radius = r } | r > 10 = "big"
    go _ = "small"

firstX :: [Maybe P] -> Maybe Int
firstX ms = do
  Just P { px = x } <- pick ms
  return x
  where
    pick [] = Nothing
    pick (m : _) = Just m

unwrapAll :: [Wrap] -> [Int]
unwrapAll ws = map (\Wrap { unwrap = u } -> u) ws

main :: IO ()
main = do
  print (swapP (P 1 2), px (P 3 4), py P { px = 5, py = 6 })
  print (map area [Circle "c" 2, Rect "r" 3 4, Dot])
  print (map label [Circle "c" 2, Rect "a" 3 0, Rect "b" 1 5, Rect "d" 2 2, Dot])
  print (Rect { name = "q", w = 1, h = 2 })
  print (isJust' (Just 1), isJust' (Nothing :: Maybe Int))
  print (isCons [1, 2], isCons ([] :: [Int]))
  print (kind (Plain 1 "s"), kind Other, truth True, truth False)
  print (origin (Just (P 0 0)), origin (Just (P 0 1)), origin Nothing)
  print (add3 (P 1 2) 10 (P 3 4))
  print (sumX [P 1 2, P 10 20], radii [Circle "a" 1, Dot, Rect "r" 1 1, Circle "b" 5])
  print (both (P 8 9))
  print (lazyX undefined, lazyUse False undefined, lazyUse True (P 3 4))
  print (strictY (P 1 2))
  print (vsum (4 :+ 5 :+ End), vsum (V 9 2), vsum (1 :+ V 7 3))
  print (heads (1 :+ 2 :+ V 3 4), heads (1 :+ V 3 4), heads End)
  print (opParts ((:%) 3 4), opAny ((:%) { num = 1, den = 2 }))
  print (P 1 2 |+| P 10 20)
  print (len2 (Line (P 0 0) (P 3 4)))
  print (punned (P 4 2), punMixed (Rect "two" 2 9), punMixed (Circle "ring" 1), punMixed Dot)
  print (pairs (P 1 0, [P 0 2, P 3 4]), pairs (P 0 7, []))
  print (map classify [Rect "a" 2 2, Rect "b" 3 1, Rect "c" 1 3, Circle "d" 11, Circle "e" 1, Dot])
  print (firstX [Just (P 5 6)], firstX [Nothing], firstX [])
  print (unwrapAll [Wrap 1, Wrap 2])
  let P { px = lx } = P 11 12
      Wrap { unwrap = u } = Wrap 13
      Line { to = P { py = deep } } = Line (P 0 0) (P 1 99)
  print (lx, u, deep)
  print ((\P { py = q } -> q) (P 14 15))
  Just P { px = m } <- return (Just (P 16 17))
  print m
  P { px, py = yy } <- return (P 18 19)
  print (px + yy)
  print (case (P 1 2, Dot) of { (P { px = 1 }, Dot {}) -> "hit"; _ -> "miss" })
  print (whereBound (P 20 21))
  where
    whereBound p = a + b
      where
        P { px = a, py = b } = p
