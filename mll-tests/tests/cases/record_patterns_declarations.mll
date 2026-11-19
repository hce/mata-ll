-- Record patterns where a declaration binds them: instance methods and class
-- default methods, a top-level pattern binding, local function equations in
-- a `let`, a lambda of several record patterns, a generator over a tuple of
-- them; and on constructors that are not plain records: an existential
-- record constructor (pattern, update of its ordinary field), `C {}` on
-- GADT-syntax constructors and on `True`/`False`. Pattern guards over record
-- patterns, a strict `let` of one, and record patterns in the do-binds of a
-- monad without failure (`Either`): a pattern on a type's only constructor
-- cannot fail. (F12d)
data P = P { px :: Int, py :: Int } deriving (Show, Eq)

data E = forall a. Show a => E { shown :: a, weight :: Int }

data G a where
  GI :: Int -> G Int
  GB :: Bool -> Bool -> G Bool

class Area a where
  area :: a -> Int
  area _ = 0
  twice :: a -> Int

instance Area P where
  area P { px = a, py = b } = a * b
  twice P { px } = 2 * px

class Named a where
  nameOf :: a -> String
  both :: a -> P -> String
  both x P { px = 0 } = nameOf x <> " at origin column"
  both x P {} = nameOf x

instance Named Bool where
  nameOf True {} = "yes"
  nameOf False {} = "no"

topA :: Int
topB :: Int
P { px = topA, py = topB } = P 100 200

wOf :: E -> Int
wOf E { weight = k } = k

showE :: E -> String
showE E { shown = s } = show s

heavier :: E -> E
heavier e = e { weight = weight e + 1 }

gkind :: G a -> String
gkind GI {} = "int"
gkind GB {} = "bool"

unit :: () -> Int
unit () = 1

tup :: (P, P) -> Int
tup (P { px = a }, P { py = b }) = a + b

data Shape = Circle { name :: String, radius :: Int } | Rect { name :: String, w :: Int, h :: Int } | Dot deriving Show
newtype W = W { unW :: Int }

viaGuard :: Maybe Shape -> Int
viaGuard m
  | Just Circle { radius = r } <- m = r
  | Just Rect { w, h } <- m, w == h = w * h
  | Just Rect {} <- m = -1
  | otherwise = 0

inEither :: Either String P -> Either String Int
inEither e = do
  P { px = a, py = b } <- e
  W { unW = k } <- Right (W 3)
  return (a + b + k)

strictLet :: P -> Int
strictLet p =
  let !P { px = a } = p
  in a + 1

nested :: [(String, Shape)] -> [String]
nested xs = [k <> ":" <> n | (k, Rect { name = n, h = 1 }) <- xs]

main :: IO ()
main = do
  print (area (P 3 4), twice (P 3 4), both True (P 0 1), both False (P 1 1))
  print (topA, topB)
  print (wOf (E "s" 3), showE (E [1, 2] 0), wOf (heavier (E True 9)))
  print (gkind (GI 1), gkind (GB True False))
  print (tup (P 1 2, P 3 4))
  let go P { px = 0 } acc = acc
      go P { px = n, py = m } acc = go (P (n - 1) m) (acc + m)
  print (go (P 3 5) 0)
  print [a + b | (P { px = a }, Just P { py = b }) <- [(P 1 2, Just (P 3 4)), (P 5 6, Nothing)]]
  print (let f = \P { px = a } P { py = b } -> a - b in f (P 9 0) (P 0 4))
  print (map viaGuard [Just (Circle "c" 4), Just (Rect "r" 3 3), Just (Rect "r" 3 4), Just Dot, Nothing])
  print (inEither (Right (P 1 2)), inEither (Left "no"))
  print (strictLet (P 5 6))
  print (nested [("a", Rect "x" 2 1), ("b", Dot), ("c", Rect "y" 2 2), ("d", Rect "z" 0 1)])
