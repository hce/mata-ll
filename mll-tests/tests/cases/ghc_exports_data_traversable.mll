-- Data.Traversable exports what GHC's Data.Traversable exports: for, forM, the accumulating maps in both directions and over a monad, and the two defaults, for any Traversable and with base's laziness.
import Data.Traversable

data Pair a = Pair a a
    deriving Show

instance Functor Pair where
    fmap f t = fmapDefault f t

instance Foldable Pair where
    foldr f z (Pair a b) = f a (f b z)
    foldl f z (Pair a b) = f (f z a) b

instance Traversable Pair where
    traverse f (Pair a b) = liftA2 Pair (f a) (f b)

step :: Int -> Int -> (Int, String)
step s x = (s + x, show s <> "+" <> show x)

main :: IO ()
main = do
    print (mapAccumL step 0 [1, 2, 3], mapAccumR step 0 [1, 2, 3])
    print (mapAccumL step 10 (Just 5), mapAccumR step 10 (Nothing :: Maybe Int), mapAccumL step 1 (Pair 2 3), mapAccumR step 1 (Pair 2 3))
    print (mapAccumL step 0 (Right 4 :: Either String Int), mapAccumL step 0 (Left "l" :: Either String Int))
    print (take 4 (snd (mapAccumL (\s x -> (s + x, s * x)) 0 [1 :: Int ..])))
    print (fst (mapAccumL (\s _ -> (s, ())) "kept" [undefined, undefined :: Int]))
    print (fst (mapAccumR (\s x -> (s <> x, x)) "" ["a", "b", "c"]), snd (mapAccumR (\s x -> (s <> x, s)) "" ["a", "b", "c"]))
    r1 <- mapAccumM (\s x -> putStrLn ("m" <> show x) >> pure (s + x, s * x)) 1 [1, 2, 3 :: Int]
    print r1
    r2 <- forAccumM 1 (Pair 5 6) (\s x -> putStrLn ("f" <> show x) >> pure (s + x, s * x))
    print r2
    print (mapAccumM (\s x -> if x > 2 then Nothing else Just (s + x, s)) 0 [1, 2 :: Int], mapAccumM (\s x -> if x > 2 then Nothing else Just (s + x, s)) 0 [1, 2, 3 :: Int])
    r3 <- for [1, 2 :: Int] (\x -> putStrLn ("for" <> show x) >> pure (x * 2))
    print r3
    r4 <- forM (Pair 1 2) (\x -> putStrLn ("forM" <> show (x :: Int)) >> pure (x + 1))
    print r4
    print (for [1, 2, 3 :: Int] (\x -> if x > 0 then Just x else Nothing), for (Just 0) (\x -> if x > (0 :: Int) then Just x else Nothing))
    print (fmap (\x -> x * 2) (Pair 3 4), fmapDefault (\x -> x + 1) [1, 2, 3 :: Int], fmapDefault show (Just (1 :: Int)))
    print (foldMapDefault (\x -> [x, x]) (Pair 1 2), foldMapDefault show [1, 2, 3 :: Int], foldMapDefault (\x -> [x]) (Nothing :: Maybe Int))
    print (traverse (\x -> [x, x + 10]) (Pair 1 2), sequenceA (Pair (Just 1) (Just 2)), sequence [Just 1, Nothing], mapM (\x -> Just x) (Pair 1 2))
    print (length (Pair 1 2), sum (Pair 3 4), take 3 (fmapDefault (\x -> x * x) [1 :: Int ..]))
