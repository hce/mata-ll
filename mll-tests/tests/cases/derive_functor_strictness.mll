-- U3 (2026-10 fresh-eyes review): a derived fmap rebuilt a tuple field
-- from projections of the unevaluated field, so `fmap f (C undefined 3)`
-- had a tuple of two undefined components where GHC's has an undefined
-- tuple (`case t of (a, b) -> (f a, f b)`). What a derived fmap evaluates
-- and what it leaves alone, shape by shape: tuples (nested too), a list
-- and a Maybe, a strict field, a lazy one, an undefined value, a function
-- field and one returning a tuple, an undefined function.

data C a = C (a, a) Int deriving (Functor)
data D a = D (Int, (a, Int)) deriving (Functor)
data L a = L [a] (Maybe a) deriving (Functor)
data S a = S !a deriving (Functor)
data K a = K Int a deriving (Functor)
data G a = G (Int -> a) deriving (Functor)
data H a = H (Int -> (a, a)) deriving (Functor)

probe :: String -> IO String -> IO ()
probe name act = do
  r <- try act
  case r of
    Left _ -> putStrLn (name <> ": raised")
    Right s -> putStrLn (name <> ": " <> s)

main :: IO ()
main = do
  probe "tuple" (case fmap (\x -> x + (1 :: Int)) (C undefined 3) of C _ _ -> pure "whnf")
  probe "tuple-field" (case fmap (\x -> x + (1 :: Int)) (C undefined 3) of C (_, _) _ -> pure "matched")
  probe "tuple-other" (case fmap (\x -> x + (1 :: Int)) (C undefined 3) of C _ n -> pure (show n))
  probe "nested-outer" (case fmap (\x -> x + (1 :: Int)) (D undefined) of D (_, _) -> pure "matched")
  probe "nested-inner" (case fmap (\x -> x + (1 :: Int)) (D (1, undefined)) of D (_, _) -> pure "matched")
  probe "nested-inner2" (case fmap (\x -> x + (1 :: Int)) (D (1, undefined)) of D (_, (_, _)) -> pure "matched")
  probe "list" (case fmap (\x -> x + (1 :: Int)) (L undefined Nothing) of L _ _ -> pure "whnf")
  probe "list-field" (case fmap (\x -> x + (1 :: Int)) (L undefined Nothing) of L [] _ -> pure "nil"; L _ _ -> pure "cons")
  probe "maybe-elem" (case fmap (\x -> x + (1 :: Int)) (L [] (Just undefined)) of L _ (Just _) -> pure "just"; L _ Nothing -> pure "nothing")
  probe "strict" (case fmap (\x -> x + (1 :: Int)) (S 1) of S _ -> pure "whnf")
  probe "strict-f" (case fmap (\x -> (undefined :: Int)) (S (1 :: Int)) of S _ -> pure "whnf")
  probe "lazy-f" (case fmap (\x -> (undefined :: Int)) (K 1 (1 :: Int)) of K n _ -> pure (show n))
  probe "undefined-value" (case fmap (\x -> x + (1 :: Int)) (undefined :: K Int) of K _ _ -> pure "whnf")
  probe "fun" (case fmap (\x -> x + (1 :: Int)) (G undefined) of G _ -> pure "whnf")
  probe "fun-tuple" (case fmap (\x -> x + (1 :: Int)) (H (\n -> undefined)) of H g -> case g 1 of (_, _) -> pure "matched")
  probe "f-undefined" (case fmap (undefined :: Int -> Int) (K 1 2) of K n _ -> pure (show n))
