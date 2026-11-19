-- Field declarations that share a signature, `C { a, b :: T }` (Haskell 2010
-- section 4.2.1, `fielddecl -> vars :: (type | ! atype)`): every field of the
-- list gets the type and the strictness flag, in the order written. Derived
-- Show, Eq and Ord follow the declaration order left to right; a strict
-- signature makes each of its fields strict and leaves the others lazy;
-- several lists in one constructor, a list in each constructor of a type, a
-- polymorphic and a function-typed list, and a constructor operator with
-- record syntax. The evaluation of the strict fields is pinned by the
-- runtime test shared_strict_fields_are_each_evaluated. (F12e)
data P = P { px, py :: Int } deriving (Show, Eq, Ord)

data Shape
  = Circle { name :: String, radius :: Int }
  | Rect { name :: String, w, h :: !Int }
  | Tri { a, b, c :: Int, name :: String }
  deriving (Show, Eq, Ord)

data Mix a = Mix { lo, hi :: a, labels, notes :: [String], count :: !Int } deriving (Show, Eq)

data Fns = Fns { inc, dbl :: Int -> Int }

data Lazy3 = Lazy3 { l1, l2 :: Int, s1, s2 :: !Int }

infix 6 :+
data Cx = (:+) { re, im :: Int } deriving (Show, Eq, Ord)

perimeter :: Shape -> Int
perimeter Circle { radius = r } = 6 * r
perimeter Rect { w = x, h = y } = 2 * (x + y)
perimeter Tri { a = x, b = y, c = z } = x + y + z

strictSum :: Lazy3 -> Int
strictSum Lazy3 { s1 = x, s2 = y } = x + y

conj :: Cx -> Cx
conj (r :+ i) = r :+ negate i

main :: IO ()
main = do
  print (P 1 2, P { py = 4, px = 3 }, px (P 5 6), py (P 5 6))
  print (P 1 2 == P 1 2, P 1 2 < P 1 3, P 2 0 > P 1 9, compare (P 1 2) (P 1 2))
  print [Circle "c" 1, Rect "r" 2 3, Tri 3 4 5 "t"]
  print (Rect { h = 3, name = "r", w = 2 }, Tri { name = "t", c = 5, a = 3, b = 4 })
  print (map perimeter [Circle "c" 1, Rect "r" 2 3, Tri 3 4 5 "t"])
  print (map name [Circle "c" 1, Rect "r" 2 3, Tri 3 4 5 "t"], w (Rect "r" 2 3), h (Rect "r" 2 3), b (Tri 3 4 5 "t"))
  print (Rect "r" 2 3 < Rect "r" 2 4, Tri 1 2 3 "x" < Tri 1 2 4 "a", Circle "z" 9 < Rect "a" 0 0)
  print ((Rect "r" 2 3) { h = 30 }, (Tri 3 4 5 "t") { b = 40, name = "u" })
  print (Mix { lo = 1, hi = 2, labels = ["a"], notes = [], count = 3 })
  print (Mix "l" "h" [] ["n"] 0 == Mix "l" "h" [] ["n"] 0, hi (Mix 1.5 2.5 [] [] 0), notes (Mix 0 0 ["x"] ["y", "z"] 1))
  let fs = Fns { inc = (+ 1), dbl = (* 2) }
  print (inc fs 10, dbl fs 10, (dbl fs . inc fs) 1)
  print (strictSum (Lazy3 undefined undefined 3 4), l1 (Lazy3 7 undefined 1 2))
  print (3 :+ 4, (:+) { im = 2, re = 1 }, re (5 :+ 6), im (5 :+ 6), conj (1 :+ 2))
  print ((1 :+ 2) { im = 9 }, 1 :+ 2 < 1 :+ 3, (1 :+ 2) == (:+) 1 2)
