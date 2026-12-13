-- Data.Foldable exports what GHC's Data.Foldable exports: fold, foldMap', foldr', the monadic folds, the applicative traversals that discard, maximumBy and minimumBy with base's tie rules, find over any Foldable.
import Data.Foldable

data Tree a = Leaf | Node (Tree a) a (Tree a)

instance Foldable Tree where
    foldr _ z Leaf = z
    foldr f z (Node l x r) = foldr f (f x (foldr f z r)) l
    foldl _ z Leaf = z
    foldl f z (Node l x r) = foldl f (f (foldl f z l) x) r

tree :: Tree Int
tree = Node (Node Leaf 1 Leaf) 2 (Node (Node Leaf 3 Leaf) 4 Leaf)

cmpMod :: Int -> Int -> Ordering
cmpMod a b = compare (mod a 3) (mod b 3)

main :: IO ()
main = do
    print (toList tree, toList (Just 1), toList (Nothing :: Maybe Int), toList (Right 2 :: Either String Int))
    print (fold [[1, 2], [3 :: Int]], fold ["ab", "cd"], fold (Just "x"), fold (Node Leaf "l" (Node Leaf "r" Leaf)))
    print (foldMap' (\x -> [x, x]) tree, foldMap' show [1, 2, 3 :: Int], foldMap (\x -> [x]) tree)
    print (foldr' (\x r -> x : r) [] tree, foldr' (-) 0 [10, 3, 2 :: Int], foldl' (-) 0 tree, foldr1 (-) tree, foldl1 (-) tree)
    r1 <- foldlM (\acc x -> putStrLn ("l" <> show x) >> pure (acc * 10 + x)) 0 tree
    print r1
    r2 <- foldrM (\x acc -> putStrLn ("r" <> show x) >> pure (acc * 10 + x)) 0 tree
    print r2
    print (foldlM (\acc x -> if x > 3 then Nothing else Just (acc + x)) 0 [1, 2, 3 :: Int], foldlM (\acc x -> if x > 3 then Nothing else Just (acc + x)) 0 tree)
    print (foldrM (\x acc -> if x > 3 then Left x else Right (acc + x)) 0 [1, 2, 5, 9 :: Int])
    traverse_ (\x -> putStrLn ("t" <> show x)) tree
    for_ (Just 9) (\x -> putStrLn ("f" <> show (x :: Int)))
    sequenceA_ [putStrLn "s1", putStrLn "s2"]
    print (traverse_ (\x -> if x > 0 then Just x else Nothing) tree, traverse_ (\x -> if x > 2 then Just x else Nothing) tree)
    print (sequenceA_ [Just 1, Just (2 :: Int)], sequenceA_ [Just 1, Nothing], for_ [1, 2 :: Int] (\x -> [x, x]))
    mapM_ (\x -> putStrLn ("m" <> show x)) tree
    forM_ [1, 2 :: Int] (\x -> putStrLn ("M" <> show x))
    sequence_ (Just (putStrLn "q"))
    print (maximumBy cmpMod [1, 2, 5, 4, 8, 3 :: Int], minimumBy cmpMod [4, 2, 1, 7, 3, 6 :: Int])
    print (maximumBy cmpMod tree, minimumBy cmpMod tree, maximumBy compare (Just (3 :: Int)))
    print (maximumBy (\_ _ -> GT) tree, maximumBy (\_ _ -> EQ) tree, minimumBy (\_ _ -> GT) tree, minimumBy (\_ _ -> EQ) tree)
    print (find even tree, find (\x -> x > 9) tree, find even (Just (3 :: Int)), find even [1 :: Int ..])
    print (notElem 3 tree, notElem 9 tree, elem 3 tree, length tree, null tree, null Leaf, sum tree, product tree, maximum tree, minimum tree)
    print (and (Just True), or [False, True], any even tree, all even tree, concat (Just [1, 2 :: Int]), concatMap (\x -> [x, x]) tree)
    e1 <- try (print (maximumBy compare ([] :: [Int])))
    print (either (\_ -> "maximumBy raised") (\_ -> "no error") e1)
    e2 <- try (print (minimumBy compare (Nothing :: Maybe Int)))
    print (either (\_ -> "minimumBy raised") (\_ -> "no error") e2)
    e3 <- try (print (foldr' (\x _ -> x) 0 [1, 2, undefined :: Int]))
    print (either (\_ -> "foldr' forced the last application") show e3)
    print (foldr (\x _ -> x) 0 [1, 2, undefined :: Int])
