-- A `case` that no alternative matches fails (Haskell 2010 §3.17.3: the
-- result is bottom; GHC raises "Non-exhaustive patterns in case"). It must
-- do so for every literal type, for a literal nested under a constructor or
-- a tuple whose own constructors are all covered, for alternatives whose
-- guards all fail, in every position a case is emitted in (a function's
-- body, an inlined copy, a thunk, a where binding, a local function, a
-- class method, an action, a loop) — and only when the case's value is
-- demanded: an undemanded partial case costs nothing, and `try`/`catch`
-- see the failure like any other error. Each line says whether evaluating
-- the value raised. The text of the failure is pinned by the runtime test
-- `case_without_a_matching_alternative_raises_ghcs_error` (GHC puts the
-- source span in front). (Q105)
data T = A | B Int | C

data V a where
  VI :: Int -> V Int
  VB :: Bool -> V Bool
  VP :: V a -> V b -> V (a, b)

data R = R { rv :: Int, rw :: Int }

class K a where
  k :: a -> Int -> Int

instance K Int where
  k _ n = case n of
    1 -> 1

instance K Bool where
  k b n = case (b, n) of
    (True, 0) -> 0
    (False, _) -> 1

overInt :: Int -> Int
overInt x = case x of
  1 -> 10
  2 -> 20

overString :: String -> Int
overString s = case s of
  "a" -> 1
  "b" -> 2

overInteger :: Integer -> Int
overInteger n = case n of
  100000000000000000000 -> 1
  5 -> 2

overNumber :: Number -> Int
overNumber d = case d of
  1.5 -> 1
  2 -> 2

overNegative :: Int -> Int
overNegative x = case x of
  -1 -> 1
  -2 -> 2

overPoly :: (Eq a, Num a) => a -> Int
overPoly x = case x of
  1 -> 1
  2 -> 2

underTuple :: (Int, Bool) -> Int
underTuple p = case p of
  (1, _) -> 1
  (2, True) -> 2

underJust :: Maybe Int -> Int
underJust m = case m of
  Just 1 -> 1
  Nothing -> 0

underBoth :: Maybe (Int, String) -> Int
underBoth m = case m of
  Just (1, "a") -> 1
  Just (_, "b") -> 2
  Nothing -> 0

underList :: [Int] -> Int
underList xs = case xs of
  [] -> 0
  [1] -> 1
  (2 : _) -> 2

underGadt :: V a -> Int
underGadt v = case v of
  VI 1 -> 1
  VB b -> if b then 1 else 0
  VP (VI _) _ -> 2

literalGuards :: Int -> Int
literalGuards x = case x of
  1 | x > 5 -> 1
  2 | x > 5 -> 2

constructorGuards :: T -> Int
constructorGuards t = case t of
  A | False -> 0
  B n | n > 0 -> n
  C -> 3

variableGuards :: Int -> Int -> Int
variableGuards a b = case a of
  n | n > b -> 1
    | n < b -> 2

mixedGuards :: Int -> Int -> Int
mixedGuards a b = case (a, b) of
  (0, n) | n > 0 -> 1
  (1, _) -> 2
  (m, 0) | m > 5 -> 3

total :: T -> Int
total t = case t of
  A -> 1
  B n | n > 0 -> n
      | otherwise -> 0
  C -> 3

totalNested :: (Bool, Maybe Int) -> Int
totalNested p = case p of
  (True, Just n) -> n
  (True, Nothing) -> 0
  (False, _) -> 1

constant :: Int
constant = case length [1, 2, 3 :: Int] of
  0 -> 0
  1 -> 1

inWhere :: Int -> Int
inWhere n = r + 1
  where
    r = case n of
      0 -> 100
      1 -> 200

inLocalFunction :: Int -> Int
inLocalFunction n = go n
  where
    go m = case m of
      0 -> 0
      5 -> 5

inLambda :: Int -> Int
inLambda = \x -> case x of
  1 -> 10
  2 -> 20

inLoop :: Int -> Int -> Int
inLoop acc n = case n of
  0 -> acc
  1 -> inLoop (acc + 1) 0
  2 -> inLoop (acc + 2) 1
  3 -> inLoop (acc + 3) 2

asAction :: Int -> IO ()
asAction x = case x of
  1 -> putStrLn "one"
  2 -> putStrLn "two"

lastStatement :: Int -> IO Int
lastStatement x = do
  putStrLn "lastStatement runs"
  case x of
    1 -> pure 1
    2 -> pure 2

boundStatement :: Int -> IO Int
boundStatement x = do
  y <- case x of
    1 -> pure 1
    2 -> pure 2
  pure (y + 1)

unusedLet :: Int -> Int
unusedLet x = let v = case x of { 1 -> 10; 2 -> 20 } in if x > 100 then v else 5

unusedWhere :: Int -> Int
unusedWhere x = if x > 100 then v + w else 5
  where
    v = case x of
      1 -> 10
    w = case x of
      n | n < 0 -> 1

unusedArgument :: Int -> Int
unusedArgument x = const 1 (case x of { 1 -> 10 })

unusedField :: Int -> Int
unusedField x = rw (R { rv = case x of { 1 -> 10 }, rw = 3 })

unusedPayload :: Int -> Bool
unusedPayload x = case Just (case x of { 1 -> 10 :: Int }) of
  Just _ -> True
  Nothing -> False

unusedElements :: Int -> Int
unusedElements x = length [case x of { 1 -> 1 :: Int }, case x of { 2 -> 2 }]

unusedComponent :: Int -> (Int, Int)
unusedComponent x = (case x of { 1 -> 10; 2 -> 20 }, 7)

strictLet :: Int -> Int
strictLet x = let !v = case x of { 1 -> 10 :: Int } in 5

sequenced :: Int -> Int
sequenced x = let v = case x of { 1 -> 10; 2 -> 20 } in v `seq` 0

unusedDoLet :: Int -> IO Int
unusedDoLet x = do
  let v = case x of { 1 -> 10 :: Int }
  putStrLn "unusedDoLet runs"
  pure 3

returnedDoLet :: Int -> IO Int
returnedDoLet x = do
  let v = case x of { 1 -> 10 :: Int }
  putStrLn "returnedDoLet runs"
  pure v

joined :: Int -> String
joined x = (case x of { 1 -> "one" }) <> "!"

clauses :: Int -> Int
clauses 0 = 1
clauses 1 = 2

localClauses :: Int -> Int
localClauses n = h n
  where
    h 0 = 1
    h 1 = 2

lambdaConstructor :: Maybe Int -> Int
lambdaConstructor = \(Just x) -> x

lambdaLiteral :: Int -> Int
lambdaLiteral = \1 -> 0

letPattern :: Maybe Int -> Int
letPattern m = let Just x = m in x + 1

unusedLetPattern :: Maybe Int -> Int
unusedLetPattern m = let Just x = m in 7

bangPattern :: Maybe Int -> Int
bangPattern m = let !(Just x) = m in 7

wherePattern :: Maybe Int -> Int
wherePattern m = x + 1
  where
    Just x = m

bindInMaybe :: Maybe Int -> Maybe Int
bindInMaybe m = do
  1 <- m
  pure 5

outcome :: a -> IO String
outcome v = do
  r <- try (seq v (pure ()))
  pure (case r of
    Left _ -> "raised"
    Right _ -> "a value")

check :: String -> a -> IO ()
check name v = do
  o <- outcome v
  putStrLn (name <> ": " <> o)

ran :: String -> IO a -> IO ()
ran name act = do
  r <- try act
  putStrLn (name <> ": " <> (case r of
    Left _ -> "raised"
    Right _ -> "completed"))

main :: IO ()
main = do
  print (overInt 1 + overInt 2)
  check "overInt" (overInt 6)
  print (overString "b")
  check "overString" (overString "z")
  print (overInteger 100000000000000000000)
  check "overInteger" (overInteger 7)
  print (overNumber 1.5 + overNumber 2)
  check "overNumber" (overNumber 3)
  print (overNegative (0 - 2))
  check "overNegative" (overNegative 1)
  print (overPoly (2 :: Integer) + overPoly (1 :: Number))
  check "overPoly Int" (overPoly (3 :: Int))
  check "overPoly Number" (overPoly (3.5 :: Number))
  check "overPoly Integer" (overPoly (3 :: Integer))
  print (underTuple (2, True))
  check "underTuple" (underTuple (2, False))
  check "underTuple other" (underTuple (3, False))
  print (underJust Nothing)
  check "underJust" (underJust (Just 2))
  print (underBoth (Just (2, "b")))
  check "underBoth" (underBoth (Just (2, "a")))
  print (underList [2, 9])
  check "underList" (underList [1, 2])
  check "underList other" (underList [3])
  print (underGadt (VP (VI 1) (VI 1)))
  check "underGadt" (underGadt (VI 2))
  check "underGadt pair" (underGadt (VP (VB True) (VI 1)))
  check "literalGuards" (literalGuards 1)
  print (constructorGuards C + constructorGuards (B 4))
  check "constructorGuards A" (constructorGuards A)
  check "constructorGuards B" (constructorGuards (B 0))
  print (variableGuards 1 2)
  check "variableGuards" (variableGuards 1 1)
  print (mixedGuards 9 0)
  check "mixedGuards" (mixedGuards 0 0)
  check "mixedGuards other" (mixedGuards 3 0)
  print (total A + total (B 0) + total (B 5) + total C)
  print (totalNested (True, Just 4) + totalNested (True, Nothing) + totalNested (False, Just 9))
  check "class method" (k (1 :: Int) 2)
  print (k (1 :: Int) 1)
  check "class method pair" (k True 5)
  check "constant" constant
  print (inWhere 1)
  check "inWhere" (inWhere 2)
  print (inLocalFunction 5)
  check "inLocalFunction" (inLocalFunction 3)
  print (inLambda 2)
  check "inLambda" (inLambda 3)
  print (inLoop 0 3)
  check "inLoop" (inLoop 0 4)
  ran "asAction 1" (asAction 1)
  ran "asAction" (asAction 5)
  ran "lastStatement 2" (lastStatement 2)
  ran "lastStatement" (lastStatement 3)
  ran "boundStatement 2" (boundStatement 2)
  ran "boundStatement" (boundStatement 3)
  print (unusedLet 3)
  check "unusedLet demanded" (unusedLet 200)
  print (unusedWhere 3)
  check "unusedWhere demanded" (unusedWhere 200)
  print (unusedArgument 3)
  print (unusedField 3)
  print (unusedPayload 3)
  print (unusedElements 3)
  print (snd (unusedComponent 5))
  check "unusedComponent demanded" (fst (unusedComponent 5))
  check "strictLet" (strictLet 3)
  print (sequenced 2)
  check "sequenced" (sequenced 3)
  ran "unusedDoLet" (unusedDoLet 3)
  ran "returnedDoLet" (returnedDoLet 3 >>= \v -> seq v (pure v))
  ran "returnedDoLet undemanded" (returnedDoLet 3)
  check "joined" (joined 2 == "x")
  print (joined 1)
  check "clauses" (clauses 5)
  check "localClauses" (localClauses 5)
  check "lambdaConstructor" (lambdaConstructor Nothing)
  check "lambdaLiteral" (lambdaLiteral 5)
  check "letPattern" (letPattern Nothing)
  print (unusedLetPattern Nothing)
  check "bangPattern" (bangPattern Nothing)
  check "wherePattern" (wherePattern Nothing)
  print (bindInMaybe (Just 1))
  print (bindInMaybe (Just 2))
  print [x | Just x <- [Just 1, Nothing, Just 3 :: Maybe Int]]
  print [n | (1, n) <- [(1, 10), (2, 20), (1, 30) :: (Int, Int)]]
  r <- try (pure (overInt 6))
  putStrLn (case r of
    Left _ -> "pure: raised"
    Right _ -> "pure: returned unevaluated")
  s <- (print (overInt 6) >> pure "printed") `catch` (\_ -> pure "caught")
  putStrLn s
  putStrLn "done"
