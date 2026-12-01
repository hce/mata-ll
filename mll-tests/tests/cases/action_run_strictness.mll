-- Evaluating a call of an action-returning function forces what the
-- function's SELECTION forces and nothing a statement of the action reads
-- (review Q125, the over-forcing half): the compiler's demand rows say what
-- a function forces when it RUNS, and were applied where an action is only
-- built. In ST (where a function builds its action when called) and in IO:
--   * `seq` on a call whose index or stored value is a bottom returns for a
--     do-body function, a multi-clause one and a guarded one whose guard
--     does not read the bottom, and raises when the guard does;
--   * a let-bound action built from such a call is never evaluated when it
--     is unused, and performs twice when run twice — the parameters it
--     forces when it starts are forced each time, to the same values;
--   * a `let` over a bind chain and an `if` selecting between two of them
--     pick once and perform per run, with the let's values the same on
--     every run;
--   * a where binding that shadows a parameter is the one the statements
--     read;
--   * a partially applied array operation is still a function that builds
--     its action per element;
--   * the same for where-bound functions, class methods (called at a known
--     instance and through a dictionary), a monad-polymorphic selector, and
--     two functions that select each other 200000 calls deep, performed
--     directly and through a let-bound value.
import Control.Monad
import Data.IORef

bumpAt :: STArray s -> Int -> Int -> ST s ()
bumpAt arr i d = do
  v <- readSTArray arr i
  writeSTArray arr i (v + d)

pokeN :: Int -> STArray s -> Int -> ST s ()
pokeN 0 arr i = writeSTArray arr i 0
pokeN k arr i = do
  writeSTArray arr i k
  pokeN (k - 1) arr (i + 1)

counted :: IORef Int -> Int -> IO Int
counted r n =
  let k = n * 2
      m = k + 1
  in modifyIORef r (+ m) >> readIORef r

branchy :: IORef Int -> Int -> IO Int
branchy r n =
  if n > 0
    then let d = n + 100 in modifyIORef r (+ d) >> readIORef r
    else let d = n - 100 in modifyIORef r (+ d) >> readIORef r

setOr :: STArray s -> Int -> Int -> ST s ()
setOr arr i v
  | v > 10 = writeSTArray arr i (v - 10)
  | otherwise = writeSTArray arr (i + 1) v

twice :: Monad m => m a -> m a
twice a = a >> a

shadowed :: STArray s -> Int -> ST s Int
shadowed arr i = do
  writeSTArray arr i 9
  readSTArray arr i
  where i = 5

stProg :: Int -> [Int]
stProg n = runST (do
  arr <- newSTArray 6 0
  let a = bumpAt arr (n - n) (n + 1)
  a
  a
  twice (bumpAt arr 1 n)
  pokeN 2 arr (n - 3)
  setOr arr 4 25
  setOr arr 4 7
  let unused = bumpAt arr (error "never index") 1
  _ <- shadowed arr (error "shadowed parameter")
  mapM_ (writeSTArray arr 0) [7, 8]
  vs <- mapM (readSTArray arr) [0, 1]
  let rd = readSTArray arr
  w <- rd 2
  xs <- stArrayToList arr
  pure (sum vs + w : xs))

stSeq :: Int -> Int
stSeq n = runST (do
  arr <- newSTArray 2 0
  seq (bumpAt arr (error "index") 1) (pure ())
  seq (pokeN 1 arr (error "index")) (pure ())
  seq (setOr arr (error "index") 5) (pure ())
  pure n)

class Speaker a where
  speak :: a -> Int -> IO Int

data Dog = Dog
data Cat = Cat

instance Speaker Dog where
  speak _ 0 = pure 0
  speak _ n = putStrLn "woof" >> pure n

instance Speaker Cat where
  speak _ n = do
    putStrLn "meow"
    pure (n + 1)

sel :: Monad m => Bool -> m Int -> m Int -> m Int
sel c a b = if c then a else b

viaClass :: Speaker a => a -> Int -> IO Int
viaClass x n = speak x n

ping :: Int -> IO Int
ping n = if n == 0 then pure 0 else pong (n - 1)

pong :: Int -> IO Int
pong n = if n == 0 then pure 1 else ping (n - 1)

probe :: String -> IO Int -> IO ()
probe name m = do
  r <- try m
  case r of
    Left _ -> putStrLn (name <> ": raised")
    Right v -> putStrLn (name <> ": " <> show v)

outer :: Int -> IO ()
outer n = do
  probe "local do seq" (seq (step (error "x")) (pure 7))
  probe "local multi seq" (seq (pick 1 (error "x")) (pure 7))
  probe "local multi dispatch" (seq (pick (error "x") 1) (pure 7))
  probe "local if seq" (seq (choose (error "x")) (pure 7))
  let a = pick 1 (error "unused")
  let b = step n
  probe "local let run" b
  probe "local let run again" b
  probe "local multi run" (pick 0 n)
  where
    step :: Int -> IO Int
    step k = do
      print k
      pure k
    pick :: Int -> Int -> IO Int
    pick 0 k = print k >> pure k
    pick j k = print (k + j) >> pure k
    choose :: Int -> IO Int
    choose k = if k > 0 then pure k else pure 0

localAndClass :: IO ()
localAndClass = do
  outer 4
  probe "dog seq" (seq (speak Dog (error "x")) (pure 7))
  probe "cat seq" (seq (speak Cat (error "x")) (pure 7))
  probe "dog run" (speak Dog 3)
  probe "cat run" (speak Cat 3)
  probe "class seq" (seq (viaClass Dog (error "x")) (pure 7))
  probe "class run" (viaClass Cat 1)
  probe "sel seq" (seq (sel (error "x") (pure 1) (pure 2) :: IO Int) (pure 7))
  probe "sel run" (sel (length [()] > 0) (putStrLn "left" >> pure 1) (putStrLn "right" >> pure 2))
  probe "sel lazy branch" (sel True (pure 1) (error "untaken"))
  probe "ping run" (ping 200001)
  let p = ping 200000
  probe "ping let seq" (p `seq` pure 7)
  probe "ping let run" p
  probe "ping let run again" p

main :: IO ()
main = do
  print (stProg 5)
  print (stSeq 3)
  r <- newIORef 0
  let c = counted r 3
  x <- c
  y <- c
  print (x, y)
  z <- branchy r 1
  w <- branchy r (-1)
  print (z, w)
  let b = branchy r (error "branch selector")
  e <- try (b `seq` pure 0)
  putStrLn (either (\_ -> "raised") show e)
  e2 <- try (counted r (error "lazy n") `seq` pure 0)
  putStrLn (either (\_ -> "raised") show e2)
  e3 <- counted r 4
  print e3
  e4 <- try (pure $! runST (do
    arr <- newSTArray 2 0
    seq (setOr arr 0 (error "guard")) (pure 1)))
  putStrLn (either (\_ -> "raised") show e4)
  v <- readIORef r
  print v
  localAndClass
