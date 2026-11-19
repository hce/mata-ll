-- A `;` written in the source separates the items of the implicit layout
-- block it stands in, like the `;` the layout rule inserts at a line
-- start (Haskell 2010 §10.3): a module's declarations, a class or
-- instance body, `where`, `let`, `do`, a case's alternatives. It belongs
-- to the innermost open block, an item may be empty (`;;`), and `then`
-- and `else` may follow one (§3.6). (Q97)
class Tag a where tag :: a -> String; code :: a -> Int

instance Tag Bool where tag _ = "bool"; code b = if b then 1; else 0

one :: Int; one = 1

orZero :: Maybe Int -> Int
orZero m = (case m of Nothing -> 0; Just n -> n) + 1

flags :: [Bool] -> [Int]
flags bs = [case b of True -> 1; False -> 0 | b <- bs]

sums :: Int -> Int
sums x = let a = 1; b = 2 in a + b + c + d + x
  where c = 3; d = 4

innermost :: Int -> Int -> Int
innermost x y = case x of { 1 -> case y of 5 -> 1; 6 -> 2; _ -> 3 }

guarded :: Int -> String
guarded n = case n of 0 -> "zero"; m | m < 0 -> "neg" | even m -> "even"; _ -> "odd"

steps :: IO Int
steps = do print one; v <- return 5; return (v + one)

main :: IO ()
main = do
  print (tag True, code True, code False, one)
  print (orZero (Just 2), orZero Nothing, flags [True, False], sums 0)
  print (innermost 1 5, innermost 1 6, innermost 1 7, map guarded [0, 0 - 3, 4, 7])
  r <- steps; print r
  print 1;; print 2;
  do print 3; print 4
