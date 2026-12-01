-- An action is a value, and evaluating it is neither performing it nor
-- nothing (review Q125, Q15): `seq`, `$!`, a bang pattern or a strict field
-- applied to an action-typed expression runs the computation that SELECTS
-- the action — the `case`, the `if`, the pattern match, the call that
-- decides which action it is — and none of the action's effects. Each line
-- of `main` evaluates (or performs, or neither) one shape and reports
-- whether a bottom planted in the selecting computation was reached:
--   * every spelling of an action-returning function — one clause over a
--     `case`, an `if`, a `let`, a call, a `$` call, a where binding;
--     several clauses; guards; a do block (nothing to evaluate: a bottom
--     argument read only by a statement is NOT reached); a local function;
--     a lambda; a partial application; in IO and in ST;
--   * top-level actions (a bottom, an `if`, guards — selected once and
--     performed by every run —, a recursion that never reaches a bind);
--   * let- and where-bound actions: evaluated at most once, never when
--     unused, performed again by every run;
--   * actions in lazy and strict fields, records, lists and IORefs;
--   * the other direction: evaluating never performs (`seq (putStrLn …)`),
--     and evaluating forces no argument that only a statement of the
--     action reads (`seq (readIORef undefined) ()`, a do-body function, a
--     multi-clause function strict in an argument only when it runs).
import Control.Monad
import Data.IORef

data Holder = Holder !(IO Int)

newtype Wrap = Wrap (IO Int)

single :: Int -> IO Int
single n = case n of
  0 -> pure 0
  _ -> pure 1

multi :: Int -> IO Int
multi 0 = pure 0
multi _ = pure 1

guarded :: Int -> IO Int
guarded n
  | n > 0 = pure 1
  | otherwise = pure 0

viaIf :: Bool -> IO Int
viaIf c = if c then pure 1 else pure 0

viaDo :: Int -> IO Int
viaDo n = do
  putStrLn "viaDo performed"
  pure (n + 1)

viaCall :: Int -> IO Int
viaCall n = single (n + 1)

viaLet :: Int -> IO Int
viaLet n = let m = n + 1 in if m > 0 then pure m else pure 0

lazyArg :: Int -> IO Int
lazyArg n = pure n

viaWhen :: Bool -> IO ()
viaWhen c = when c (putStrLn "when body")

twoArgs :: Int -> Int -> IO Int
twoArgs a b = if a > 0 then pure b else pure a

stSingle :: Int -> ST s Int
stSingle n = case n of
  0 -> pure 0
  _ -> pure 1

stDo :: Int -> ST s Int
stDo n = do
  arr <- newSTArray 1 n
  readSTArray arr 0

stStrict :: Int -> ST s Int
stStrict n = do
  arr <- newSTArray n 0
  stArrayLength arr

ioStrict :: Int -> IO Int
ioStrict n = do
  print n
  pure n

ioStrictMulti :: Int -> Int -> IO Int
ioStrictMulti 0 n = pure n
ioStrictMulti k n = do
  print (n + k)
  pure n

topErr :: IO Int
topErr = error "top"

topIf :: IO Int
topIf = if length [(), ()] > 5 then pure 1 else error "topIf"

noisy :: Int -> IO Int
noisy n = case n of
  0 -> putStrLn "noisy zero" >> pure 0
  _ -> putStrLn "noisy other" >> pure 1

unwrap :: Wrap -> IO Int
unwrap (Wrap a) = a

data Lazy = Lazy (IO Int)

data Strict = Strict !(IO Int)

data Rec = Rec { name :: String, run :: IO Int }

pick :: Int -> IO Int
pick n = case n of
  0 -> pure 0
  _ -> pure 1

loud :: Int -> IO Int
loud n = if n > 0
  then putStrLn "loud positive" >> pure n
  else putStrLn "loud other" >> pure 0

guardTop :: IO Int
guardTop
  | length [(), ()] > 5 = pure 1
  | otherwise = error "guardTop"

guardRun :: IO Int
guardRun
  | length [(), ()] > 5 = putStrLn "guard first" >> pure 1
  | otherwise = putStrLn "guard second" >> pure 2

spin :: Int -> IO Int
spin n = if n > 1000 then error "spun out" else spin (n + 1)

forward :: Int -> IO Int
forward n = loud (n - 1)

viaDollar :: Int -> IO Int
viaDollar n = loud $ n + 1

viaWhere :: Int -> IO Int
viaWhere n = go
  where go = if n > 0 then pure n else error "where selected"

bang :: Int -> IO Int
bang n = do
  let !a = pick n
  pure 7

apply :: (Int -> IO Int) -> Int -> IO Int
apply f n = f n

stPick :: Int -> ST s Int
stPick n = if n > 0 then pure n else error "stPick"

stWhere :: Int -> ST s Int
stWhere n = do
  arr <- newSTArray 2 k
  readSTArray arr 0
  where k = if n > 0 then n else error "stWhere k"

stMulti :: Int -> Int -> ST s Int
stMulti 0 n = do
  arr <- newSTArray 1 n
  readSTArray arr 0
stMulti k n = do
  arr <- newSTArray k n
  readSTArray arr 0

ioMulti :: Int -> Int -> IO Int
ioMulti 0 n = print n >> pure n
ioMulti k n = print (n + k) >> pure n

firstOf :: [IO Int] -> IO Int
firstOf (a : _) = a
firstOf [] = pure 0

probe :: String -> IO Int -> IO ()
probe name m = do
  r <- try m
  case r of
    Left _ -> putStrLn (name <> ": raised")
    Right v -> putStrLn (name <> ": " <> show v)

main :: IO ()
main = do
  probe "single" (seq (single (error "x")) (pure 7))
  probe "multi" (seq (multi (error "x")) (pure 7))
  probe "guarded" (seq (guarded (error "x")) (pure 7))
  probe "viaIf" (seq (viaIf (error "x")) (pure 7))
  probe "viaDo" (seq (viaDo (error "x")) (pure 7))
  probe "viaCall" (seq (viaCall (error "x")) (pure 7))
  probe "viaLet" (seq (viaLet (error "x")) (pure 7))
  probe "lazyArg" (seq (lazyArg (error "x")) (pure 7))
  probe "viaWhen" (seq (viaWhen (error "x")) (pure 7))
  probe "twoArgs" (seq (twoArgs 1 (error "x")) (pure 7))
  probe "twoArgs first" (seq (twoArgs (error "x") 1) (pure 7))
  probe "partial" (seq (twoArgs (error "x")) (pure 7))
  probe "topErr" (seq topErr (pure 7))
  probe "topIf" (seq topIf (pure 7))
  probe "noisy seq" (seq (noisy 0) (pure 7))
  probe "noisy seq bottom" (seq (noisy (error "x")) (pure 7))
  probe "putStrLn" (seq (putStrLn "must not print") (pure 7))
  probe "lambda" (seq (((\n -> if n > 0 then pure 1 else pure 2) :: Int -> IO Int) (error "x")) (pure 7))
  probe "dollar bang" ((\_ -> pure 7) $! single (error "x"))
  probe "strict field" (case Holder (single (error "x")) of Holder _ -> pure 7)
  probe "newtype scrutinee" (case Wrap (single (error "x")) of Wrap _ -> pure 7)
  probe "newtype run" (unwrap (Wrap (single 5)))
  probe "st single" (pure $! runST (seq (stSingle (error "x")) (pure 7)))
  probe "st do" (pure $! runST (seq (stDo (error "x")) (pure 7)))
  probe "st strict do" (pure $! runST (seq (stStrict (error "x")) (pure 7)))
  probe "st strict let" (pure $! runST (let s = stStrict (error "x") in seq s (pure 7)))
  probe "io strict do" (seq (ioStrict (error "x")) (pure 7))
  probe "io strict multi" (seq (ioStrictMulti 1 (error "x")) (pure 7))
  probe "readIORef" (seq (readIORef (error "x")) (pure 7))
  let a = error "let action" :: IO Int
  probe "let error unused" (pure 7)
  probe "let error seq" (a `seq` pure 7)
  probe "let error run" a
  let b = single (error "let arg")
  probe "let call seq" (b `seq` pure 7)
  let c = noisy 3
  probe "let noisy seq" (c `seq` pure 7)
  probe "let noisy run" c
  probe "let noisy run again" c
  let d = if length [(), ()] > 1 then noisy 0 else noisy 1
  probe "let if run" d
  probe "let if run again" d
  let e = foldl' (\acc k -> acc >> single k) (pure 0) [1, error "elem", 3]
  probe "foldl' actions" (e `seq` pure 7)
  r <- newIORef (0 :: Int)
  let f = modifyIORef r (+ 1) >> readIORef r
  probe "let chain" f
  probe "let chain again" f
  probe "where action" whereAct
  probe "local fn" (seq (localFn (error "x")) (pure 7))
  probe "guarded caf" (seq guardTop (pure 7))
  probe "guarded caf seq" (seq guardRun (pure 7))
  probe "guarded caf run" guardRun
  probe "guarded caf run again" guardRun
  probe "spin" (seq (spin 0) (pure 7))
  probe "forward" (seq (forward (error "x")) (pure 7))
  probe "forward run" (forward 3)
  probe "dollar" (seq (viaDollar (error "x")) (pure 7))
  probe "dollar run" (viaDollar 3)
  probe "where selected" (seq (viaWhere 0) (pure 7))
  probe "where run" (viaWhere 4)
  probe "bang" (bang (error "x"))
  probe "bang ok" (bang 3)
  probe "lambda bang" ((\ !a -> pure 7) (pick (error "x")))
  probe "apply seq" (seq (apply pick (error "x")) (pure 7))
  probe "apply partial" (seq (apply pick) (pure 7))
  probe "lazy field" (case Lazy (pick (error "x")) of Lazy _ -> pure 7)
  probe "lazy field run" (case Lazy (pick (error "x")) of Lazy a -> a)
  probe "strict field" (case Strict (pick (error "x")) of Strict _ -> pure 7)
  probe "record" (case Rec { name = "r", run = pick (error "x") } of Rec { name = s } -> pure (length [s]))
  probe "list of actions" (pure (length [pick (error "x"), loud 1]))
  probe "list head run" (firstOf [loud 2, pick (error "x")])
  probe "mapM_ over actions" (mapM_ (\a -> a) [loud 1 >> pure (), loud 0 >> pure ()] >> pure 7)
  let twice = loud 5
  x <- twice
  y <- twice
  print (x + y)
  ref <- newIORef (loud 9)
  act <- readIORef ref
  z <- act
  z' <- act
  print (z + z')
  probe "ioref bottom stored" (newIORef (pick (error "x")) >> pure 7)
  probe "when" (seq (when (error "x") (putStrLn "no")) (pure 7))
  probe "unless false" (seq (unless False (putStrLn "must not print")) (pure 7))
  probe "st pick" (pure $! runST (seq (stPick 0) (pure 7)))
  probe "st pick run" (pure $! runST (stPick 5))
  probe "st where seq" (pure $! runST (seq (stWhere 0) (pure 7)))
  probe "st where run" (pure $! runST (stWhere 0))
  probe "st multi seq" (pure $! runST (seq (stMulti 1 (error "x")) (pure 7)))
  probe "st multi dispatch" (pure $! runST (seq (stMulti (error "x") 1) (pure 7)))
  probe "io multi seq" (seq (ioMulti 1 (error "x")) (pure 7))
  probe "io multi dispatch" (seq (ioMulti (error "x") 1) (pure 7))
  let unused = error "unused action" :: IO Int
  let unusedCall = pick (error "unused arg")
  probe "unused" (pure 7)
  probe "seq prints nothing" (seq (putStrLn "must not print") (pure 7))
  probe "seq chain" (seq (putStrLn "must not print" >> pure (1 :: Int)) (pure 7))
  probe "seq bind bottom" (seq ((error "lhs" :: IO Int) >>= \v -> pure v) (pure 7))
  probe "run bind bottom" ((error "lhs" :: IO Int) >>= \v -> pure v)
  where
    whereAct = seq localErr (pure 7)
    localErr = error "where" :: IO Int
    localFn :: Int -> IO Int
    localFn n = case n of
      0 -> pure 0
      _ -> pure 1
