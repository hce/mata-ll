-- Control.Monad exports what GHC's Control.Monad exports for every class mata-ll has: the Kleisli arrows, forever, void over any Functor, filterM, foldM, replicateM, zipWithM, mapAndUnzipM, the liftM family, ap and the strict fmap.
import Control.Monad
import Data.IORef

half :: Int -> Maybe Int
half n = if even n then Just (div n 2) else Nothing

say :: String -> IO ()
say s = putStrLn s

main :: IO ()
main = do
    print ((half >=> half) 8, (half >=> half) 6, (half <=< (\x -> Just (x * 4))) 3, (half >=> half >=> half) 16)
    print (((\x -> [x, x + 1]) >=> (\y -> [y * 10])) 1, ((\y -> [y * 10]) <=< (\x -> [x, x + 1])) 1)
    print (void (Just 3), void [1, 2, 3 :: Int], void (Right 1 :: Either String Int), void (Left "e" :: Either String Int))
    void (pure 3 :: IO Int)
    print (join [[1], [2, 3 :: Int]], join (Just (Just 4)), join (Just (Nothing :: Maybe Int)))
    print (guard True :: [()], guard False :: [()], [x | x <- [1 .. 6 :: Int], _ <- guard (even x)])
    when True (say "when")
    unless False (say "unless")
    print (filterM (\x -> if x > 0 then Just (even x) else Nothing) [1, 2, 3, 4], filterM (\x -> if x > 0 then Just (even x) else Nothing) [1, 0, 2 :: Int])
    print (filterM (\_ -> [True, False]) [1, 2, 3 :: Int])
    kept <- filterM (\x -> say ("f" <> show x) >> pure (odd x)) [1, 2, 3 :: Int]
    print kept
    print (mapAndUnzipM (\x -> Just (x, x * 2)) [1, 2, 3 :: Int], mapAndUnzipM (\x -> if x > 1 then Nothing else Just (x, x)) [1, 2 :: Int])
    print (zipWithM (\a b -> if b /= 0 then Just (div a b) else Nothing) [6, 8] [2, 4 :: Int], zipWithM (\a b -> if b /= 0 then Just (div a b) else Nothing) [6, 8] [2, 0 :: Int])
    zs <- zipWithM (\a b -> say (a <> b) >> pure (a <> b)) ["a", "b", "c"] ["x", "y"]
    print zs
    zipWithM_ (\a b -> say (show (a + b))) [1, 2, 3 :: Int] [10, 20]
    print (zipWithM_ (\a b -> if a < b then Just () else Nothing) [1, 2 :: Int] [2, 3], zipWithM_ (\a b -> if a < b then Just () else Nothing) [1, 5 :: Int] [2, 3])
    print (foldM (\acc x -> if x > 0 then Just (acc + x) else Nothing) 0 [1, 2, 3 :: Int], foldM (\acc x -> if x > 0 then Just (acc + x) else Nothing) 0 [1, 0, 3 :: Int])
    print (foldM (\acc x -> [acc + x, acc * x]) 1 [2, 3 :: Int], foldM (\acc x -> Just (acc + x)) 0 (Just (5 :: Int)))
    total <- foldM (\acc x -> say ("acc" <> show acc) >> pure (acc + x)) 0 [1, 2, 3 :: Int]
    print total
    foldM_ (\acc x -> say ("run" <> show (acc + x)) >> pure (acc + x)) 0 [4, 5 :: Int]
    print (replicateM 2 [0, 1 :: Int], replicateM 0 (Just 1 :: Maybe Int), replicateM 3 (Just (1 :: Int)), replicateM (-1) [1 :: Int], replicateM 2 (Nothing :: Maybe Int))
    xs <- replicateM 2 (say "rep" >> pure (1 :: Int))
    print xs
    replicateM_ 2 (say "rep_")
    print (replicateM_ 3 (Just (1 :: Int)), replicateM_ 0 (Nothing :: Maybe Int), replicateM_ 2 [1, 2 :: Int])
    print (liftM (\x -> x + 1) (Just 1), liftM2 (+) [1, 2] [10, 20 :: Int], liftM3 (\a b c -> a + b + c) (Just 1) (Just 2) (Just (3 :: Int)))
    print (liftM4 (\a b c d -> [a, b, c, d]) (Just 1) (Just 2) (Just 3) (Just (4 :: Int)), liftM5 (\a b c d e -> a + b + c + d + e) [1] [2] [3] [4] [5 :: Int], liftM2 (+) (Just 1) (Nothing :: Maybe Int))
    print (ap [(\x -> x + 1), (\x -> x * 2)] [10, 20 :: Int], ap (Just (\x -> x + 1)) (Just (1 :: Int)), ap (Nothing :: Maybe (Int -> Int)) (Just 1))
    n <- (\x -> x + 1) <$!> pure (41 :: Int)
    print n
    print ((\x -> x * 2) <$!> Just (4 :: Int), (\x -> x * 2) <$!> [1, 2 :: Int])
    e1 <- try ((\_ -> undefined :: Int) <$!> pure (1 :: Int))
    print (either (\_ -> "<$!> forced") (\_ -> "not forced") e1)
    e2 <- try (fmap (\_ -> undefined :: Int) (pure (1 :: Int)) >>= \_ -> pure ())
    print (either (\_ -> "fmap forced") (\_ -> "fmap left it") e2)
    print (fmap (\x -> x + 1) (Just 1), 5 <$ Just "x", Just 1 >>= half, Just 1 >> Just 2, (return 3 :: Maybe Int), (fail "no" :: Maybe Int))
    print (mapM half [2, 4], mapM_ half [2, 3], forM [2, 4] half, forM_ [2, 4] half, sequence [Just 1, Just (2 :: Int)], sequence_ [Just 1, Nothing :: Maybe Int], half =<< Just 4)
    counter <- newIORef (0 :: Int)
    e3 <- try (forever (readIORef counter >>= \n -> if n >= 100000 then error "done" else writeIORef counter (n + 1)))
    final <- readIORef counter
    print (either (\_ -> "forever ran until the error") (\_ -> "returned") (e3 :: Either String ()), final)
    print (either (\l -> l) (\_ -> "right") (forever (Left "left ends forever" :: Either String Int) :: Either String Int))
    print (forever (Nothing :: Maybe Int) :: Maybe String)
