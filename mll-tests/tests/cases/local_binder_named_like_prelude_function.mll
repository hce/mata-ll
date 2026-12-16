-- A local binder may carry the name of a Prelude function: inside its
-- scope the name is the local, outside it — in the same clause, in the
-- same expression, before the binding statement of a do block — it is
-- the Prelude's function again. Pattern variables (an as-pattern, a case
-- alternative), `let` and `where` bindings, a local function, lambda
-- parameters and a do-bound variable, each named like a Foldable
-- function, next to real uses of the same functions.
-- (The dead-code pass read every such local as a use of the Prelude
-- function and emitted it with everything it calls; codegen_shape pins
-- that a program with only the local emits nothing for the name.)

pick :: [Int] -> ([Int], [Int])
pick all@(x : y : _) = (all, [x, y])
pick xs = (xs, xs)

evens :: [Int] -> Bool
evens xs = all even xs

twice :: [Int] -> Int
twice xs = (let sum = 3 in sum * 2) + sum xs

bump :: [Int] -> ([Int], Bool)
bump xs = (map (\any -> any + 1) xs, any even xs)

firstOr :: [Int] -> (Int, Bool)
firstOr xs = (case xs of { (elem : _) -> elem; [] -> 0 }, elem 3 xs)

seven :: Int -> Int
seven n = n + length
  where
    length = 7

size :: [Int] -> Int
size xs = length xs

shifted :: [Int] -> [Int]
shifted xs = map null xs
  where
    null x = x + 1

empty :: [Int] -> Bool
empty xs = null xs

main :: IO ()
main = do
    print (pick [1, 2, 3], pick [9], evens [2, 4], evens [2, 5])
    print (twice [1, 2, 3], bump [1, 3], firstOr [3, 4], firstOr [])
    print (seven 1, size [1, 2, 3], shifted [1, 2], empty [1], empty [])
    print (maximum [1, 5, 2])
    maximum <- pure 7
    print (maximum + 1)
    let minimum = maximum - 1
    print (minimum, or [False], and [True])
