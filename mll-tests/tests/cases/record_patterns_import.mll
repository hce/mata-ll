-- Record patterns, construction, update and selectors on types of another
-- module: imported with all constructors and fields `T(..)`, with an explicit
-- member list of constructors and fields `Shape(Circle, Rect, name, radius,
-- w)`, and through an alias next to the unqualified import (`D.P { D.px = a
-- }`, a qualified field label; `D.P { px = a }`). The local module declares
-- a record of its own whose field is spelled like a local variable. (F12d,
-- Q69)
import RecDefs (P(..), Shape(Circle, Rect, name, radius, w), S(..), W(..), Cx(..), origin, describe)
import qualified RecDefs as D

data Own = Own { label :: String, at :: P } deriving Show

swapP :: P -> P
swapP P { px = a, py = b } = P { px = b, py = a }

area :: Shape -> Int
area Circle { radius = r } = 3 * r * r
area Rect { w = a, D.h = b } = a * b
area D.Dot {} = 0

rename :: String -> Shape -> Shape
rename n s = case s of
  D.Dot -> s
  _ -> s { name = n }

getV :: S -> Int
getV A { v = x } = x
getV B { v = x } = x
getV C { v = x } = x

qual :: D.P -> Int
qual D.P { D.px = a, py = b } = a * 100 + b

ownX :: Own -> Int
ownX Own { at = P { px } } = px

cx :: Cx -> Int
cx (:+) { re = r, im = i } = r - i

main :: IO ()
main = do
  print (swapP (P 1 2), swapP origin, px origin + py (P 0 7))
  print (map area [Circle "c" 2, Rect "r" 3 4, D.Dot])
  print (map (rename "z") [Circle "c" 2, Rect "r" 3 4, D.Dot])
  print (map describe [Circle "c" 2, Rect { name = "r", w = 3, D.h = 4 }, D.Dot])
  print (map getV [A 1, B "b" 2, C "c" 0 3], map v [A 1, B "b" 2, C "c" 0 3])
  print (map (\s -> s { v = 9 }) [A 1, B "b" 2, C "c" 0 3])
  print (qual (P 3 4), qual D.P { D.px = 5, D.py = 6 }, D.px (P 7 8))
  print (ownX (Own "o" (P 9 0)), Own { label = "l", at = origin })
  print (W { unW = 1 }, (\W { unW = n } -> n) (W 2), (W 3) { unW = 4 })
  print (cx (5 :+ 2), (1 :+ 2) { re = 8 }, (:+) { im = 1, re = 0 })
  let label = "local"
      o = Own { label, at = P 1 1 }
  print (o, o { label = label <> "!" })
