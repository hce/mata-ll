-- An operator in parentheses that is no constructor is a variable pattern
-- (Haskell 2010 section 3.17.1 `var`): a parameter, a lambda parameter or a
-- let binder named by an operator, used infix, prefix and in sections, and
-- shadowing a Prelude operator of the same spelling. (Q84)
apply :: (Int -> Int -> Int) -> Int -> Int -> Int
apply (<+>) a b = a <+> b

fold3 :: (a -> a -> a) -> a -> a -> a -> a
fold3 (#) x y z = x # y # z

twice :: (Int -> Int -> Int) -> Int -> Int
twice (%%) x = (%%) x x

viaLambda :: Int
viaLambda = (\(.+.) -> 3 .+. 4) (*)

sect :: (Int -> Int -> Int) -> [Int]
sect (<>) = map (<> 1) [10, 20] ++ map (2 <>) [5]


main :: IO ()
main = do
  print (apply (+) 1 2, apply (-) 5 3, apply div 9 2)
  print (fold3 (-) 10 3 2, twice (*) 7, viaLambda)
  print (sect (-))
  print (let (|>) = \x f -> f x in 3 |> (+ 1))
  print (minus (+) 5 3, minus (\a b -> a * b) 5 3, neg (+) 4)
  print (dup (+) 1)

minus :: (Int -> Int -> Int) -> Int -> Int -> Int
minus (-) a b = a - b

neg :: (Int -> Int -> Int) -> Int -> Int
neg (-) a = -a

dup :: (Int -> Int -> Int) -> Int -> Int
dup (+) x = x + x + 1
