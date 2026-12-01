-- A do-bind binder is in scope in the statements after it and not in its
-- own right-hand side (Haskell 2010 3.14: `p <- e; stmts` is `e >>= \p ->
-- stmts`), while a do-`let` is recursive (review Q63). Each line of `main`
-- binds a name whose right-hand side uses the meaning the name had before
-- the statement: a top-level function (bump, label, next, half, step — none
-- of them small enough to be inlined at the use), a Prelude function and
-- imported ones (reverse, fromMaybe, mapMaybe), a parameter, an earlier
-- binder of the same spelling, a pattern's variables; in IO, ST, Maybe and
-- list do blocks, under try/catch/when/mapM_/forM_ lambdas, in nested do
-- blocks and in list comprehension generators. The use sits in a suspended
-- argument wherever it can, since that is where the binder was once read
-- instead (the emitter had declared it before emitting the right-hand side).
import Control.Monad
import Data.IORef
import Data.Maybe (fromMaybe, mapMaybe)

bump :: Int -> String -> Int
bump 0 _ = 1
bump n s = n + length [s]

label :: Int -> String
label 0 = "zero"
label n = "label " <> show n

next :: Int -> IO Int
next 0 = pure 10
next n = pure (n + 10)

step :: Int -> Int
step 0 = 100
step n = n * 2

half :: Int -> Maybe Int
half 0 = Nothing
half n = if n > 1 then Just (n - 1) else Nothing

halfIO :: Int -> IO (Maybe Int)
halfIO n = pure (half n)

pair :: Int -> Int -> IO (Int, Int)
pair 0 b = pure (b, 0)
pair a b = pure (b + 1, a + 1)

echo :: String -> IO String
echo s = do
  putStrLn ("echo " <> s)
  pure (s <> "!")

echoInt :: Int -> IO Int
echoInt n = do
  print n
  pure (n + 1)

param :: Int -> IO Int
param x = do
  x <- next x
  x <- next (x * 2)
  pure x

paramLazy :: Int -> IO Int
paramLazy x = do
  x <- pure (x + 100)
  let y = x
  x <- echoInt (x + y)
  pure x

viaTry :: Int -> IO String
viaTry step = do
  step <- try (echoInt (step + 1))
  pure (either (\_ -> "left") (\v -> "right " <> show v) step)

letIsRecursive :: Int -> [Int]
letIsRecursive n = runST (do
  let xs = n : map (\v -> v + 1) xs
  pure (take 3 xs))

stChain :: Int -> Int
stChain x = runST (do
  arr <- newSTArray 4 x
  x <- readSTArray arr (x - x)
  writeSTArray arr 1 (step x)
  x <- readSTArray arr 1
  step <- pure (step x)
  pure (x + step))

inMaybe :: Int -> Maybe Int
inMaybe x = do
  x <- half x
  half <- half x
  pure (x * 10 + half)

inList :: Int -> [Int]
inList x = do
  x <- [x, x + 1]
  step <- [step x, step (x * 100)]
  pure (x + step)

comp :: Int -> [Int]
comp x = [x | x <- [x, x + 1], x <- [step x]]

compNested :: [Int] -> [Int]
compNested xs = [xs | xs <- xs, even xs]

compShadow :: Int -> [Int]
compShadow step = [step | step <- [step, step + 1]]

main :: IO ()
main = do
  let one = 1
  bump <- try (putStrLn (show (bump one "a")))
  case bump of
    Right _ -> putStrLn "right"
    Left _ -> putStrLn "left"
  reverse <- try (print (reverse [1, 2, 3 :: Int]))
  putStrLn (either (\_ -> "left") (\_ -> "right") reverse)
  fromMaybe <- try (print (fromMaybe 0 (half 3)))
  putStrLn (either (\_ -> "left") (\_ -> "right") fromMaybe)
  mapMaybe <- pure (mapMaybe half [1, 2, 3])
  print mapMaybe
  label <- echo (label 3)
  putStrLn label
  step <- pure (step 4)
  print step
  half <- pure (half 5)
  print half
  x <- param 1
  print x
  y <- paramLazy 1
  print y
  (a, b) <- pair 1 2
  (a, b) <- pair a b
  print (a, b)
  Just m <- halfIO 9
  Just m <- halfIO m
  print m
  r <- newIORef (5 :: Int)
  r <- readIORef r
  print r
  v <- pure 1
  v <- try (when (v > 0) (print (v + 1)) >> pure (v + 2))
  print (either (\_ -> 0) (\w -> w) v)
  mapM_ (\w -> do
           w <- next w
           print w) [1, 2]
  forM_ [3, 4] (\w -> do
           w <- catch (next w) (\_ -> pure w)
           print w)
  t <- viaTry 6
  putStrLn t
  print (letIsRecursive 7)
  print (stChain 5)
  print (inMaybe 5)
  print (inMaybe 2)
  print (inList 1)
  print (comp 3)
  print (compNested [1, 2, 3, 4])
  print (compShadow 8)
  z <- pure 5
  z <- do
    z <- next z
    z <- next (z + 1)
    pure (z * 2)
  print z
  echo <- echo "last"
  putStrLn echo
  next <- try (next 1 >>= \n -> next n)
  print (either (\_ -> 0) (\n -> n) next)
