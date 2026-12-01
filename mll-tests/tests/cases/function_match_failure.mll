-- A function none of whose equations accepts its arguments fails (Haskell
-- 2010 §4.4.3.2: the result is bottom; GHC raises "Non-exhaustive patterns
-- in function f") — when no pattern matches, and when the guards of the
-- equations that match all fail. It does so for a top-level function, an
-- operator, a guarded value, a local function of a `where` and of a `let`,
-- an instance's method, and equations with pattern guards that fall
-- through; a pattern binding whose guards all fail raises "Non-exhaustive
-- guards in pattern binding". Each fails only when its value is demanded,
-- and `try` sees the failure like any other error. Each line says whether
-- evaluating the value raised. The text of the failure is pinned by the
-- runtime test `function_without_a_matching_equation_raises_ghcs_error`
-- (GHC puts the source span in front). (Q124)
class K a where
  k :: a -> Int -> Int

instance K Bool where
  k _ n | n > 5 = 1

instance K Int where
  k 1 n = n
  k m n | m > n = m

guarded :: Int -> Int
guarded x | x > 5 = 1

(+++) :: Int -> Int -> Int
x +++ y | x > 5 = x + y

value :: Int
value | length [1, 2, 3 :: Int] > 5 = 1

locals :: Int -> Int
locals n = go n + lg n
  where
    go 1 = 1
    go 7 = 7
    lg m | m > 5 = 2

inLet :: Int -> Int
inLet n = let lf 1 = 1 in lf n

patternGuards :: Maybe Int -> Int
patternGuards m | Just x <- m, x > 3 = x

fallThrough :: Int -> Int
fallThrough 1 = 1
fallThrough n | n > 5 = 2

twoArgs :: Int -> Bool -> Int
twoArgs 1 True = 1
twoArgs n b | n > 5, b = 2

guardedPair :: Int -> Int
guardedPair n = let (a, b) | n > 5 = (n, n + 1) in a + b

unused :: Int -> Int
unused n = if n > 100 then guarded n else 5

check :: String -> Int -> IO ()
check label v = do
  r <- try (seq v (pure ()))
  putStrLn (label <> ": " <> case r of
    Left _ -> "raised"
    Right _ -> "no failure")

main :: IO ()
main = do
  print (guarded 6)
  check "guarded" (guarded 2)
  print (6 +++ 1)
  check "operator" (2 +++ 2)
  check "value" value
  print (locals 7)
  check "local patterns" (locals 2)
  check "local guards" (locals 1)
  print (inLet 1)
  check "let function" (inLet 2)
  print (k True 6 + k (1 :: Int) 2 + k (5 :: Int) 2)
  check "method guards" (k False 1)
  check "method patterns then guards" (k (2 :: Int) 3)
  print (patternGuards (Just 4))
  check "pattern guards" (patternGuards Nothing)
  check "pattern guards, bound" (patternGuards (Just 1))
  print (fallThrough 1 + fallThrough 6)
  check "fall through" (fallThrough 3)
  print (twoArgs 1 True + twoArgs 6 True)
  check "two arguments" (twoArgs 6 False)
  check "two arguments, first" (twoArgs 2 True)
  print (guardedPair 6)
  check "guarded pattern binding" (guardedPair 1)
  print (unused 1)
  check "unused" (unused 1)
