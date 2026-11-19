-- Record patterns on types reached only through a qualified import: the
-- constructor and every field label are written with the alias, `R.P { R.px
-- = a }`, in patterns, construction and update; `R.C {}` matches any value of
-- the constructor; a pun on a qualified label binds the field's own name.
-- (F12d, Q69)
import qualified RecDefs as R

swapP :: R.P -> R.P
swapP R.P { R.px = a, R.py = b } = R.P { R.px = b, R.py = a }

area :: R.Shape -> Int
area R.Circle { R.radius = r } = 3 * r * r
area R.Rect { R.h = b, R.w = a } = a * b
area R.Dot {} = 0

getV :: R.S -> Int
getV R.A { R.v = x } = x
getV R.B { R.v } = v
getV R.C { R.v = x, R.n = k } = x + k

isRect :: R.Shape -> Bool
isRect R.Rect {} = True
isRect _ = False

main :: IO ()
main = do
  print (swapP (R.P 1 2), swapP R.origin)
  print (map area [R.Circle "c" 2, R.Rect "r" 3 4, R.Dot], map isRect [R.Circle "c" 2, R.Rect "r" 3 4])
  print (map getV [R.A 1, R.B "b" 2, R.C "c" 10 3])
  print ((R.Rect "r" 3 4) { R.w = 30 }, (R.B "b" 2) { R.v = 20 }, R.v (R.C "c" 0 7))
  print (R.W { R.unW = 1 }, (\R.W { R.unW = n } -> n) (R.W 2), (R.W 3) { R.unW = 4 })
  print (case 5 R.:+ 6 of { (R.:+) { R.im = i } -> i })
  let px = 40
      py = 2
  print (R.P { R.px, R.py })
