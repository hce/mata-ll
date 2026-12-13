-- Data.List exports what GHC's Data.List exports (Q77, Q101, Q55): every function mata-ll had to gain, at GHC's results, argument orders, tie rules and laziness.
import Data.List

data P = P Int String

pk :: P -> Int
pk (P k _) = k

pn :: P -> String
pn (P _ n) = n

byKey :: P -> P -> Ordering
byKey a b = compare (pk a) (pk b)

sameKey :: P -> P -> Bool
sameKey a b = pk a == pk b

names :: [P] -> [String]
names ps = map pn ps

ps1 :: [P]
ps1 = [P 2 "a", P 1 "b", P 2 "c", P 1 "d", P 3 "e", P 3 "f"]

nat :: [Int]
nat = [1 ..]

main :: IO ()
main = do
    print (sort [3, 1, 2 :: Int])
    print (uncons ([] :: [Int]), uncons [1, 2, 3 :: Int])
    print (unsnoc ([] :: [Int]), unsnoc [1, 2, 3 :: Int])
    print (fmap (\p -> take 2 (fst p)) (unsnoc [1, 2, 3 :: Int]))
    print (singleton (7 :: Int))
    print (compareLength [1, 2, 3 :: Int] 2, compareLength [1, 2, 3 :: Int] 3, compareLength [1, 2, 3 :: Int] 4, compareLength nat 5, compareLength ([] :: [Int]) (-1))
    print (transpose [[1, 2, 3], [4, 5], [6 :: Int]])
    print (transpose [[1 :: Int], [], [2, 3]])
    print (take 3 (map (take 3) (transpose [nat, map (\x -> x * 10) nat])))
    print (subsequences [1, 2, 3 :: Int])
    print (take 5 (subsequences nat))
    print (permutations [1, 2, 3 :: Int])
    print (map (take 3) (take 4 (permutations nat)))
    print (length (permutations [1, 2, 3, 4, 5 :: Int]))
    print (foldl1' (-) [10, 2, 3 :: Int])
    print (scanl' (+) 0 [1, 2, 3 :: Int])
    print (take 4 (scanl' (+) 0 nat))
    print (take 4 (iterate' (\x -> x * 2) (1 :: Int)))
    print (dropWhileEnd even [1, 2, 3, 4, 6 :: Int])
    print (take 3 (dropWhileEnd even nat))
    print (stripPrefix [1, 2] [1, 2, 3 :: Int], stripPrefix [2] [1, 2, 3 :: Int], stripPrefix [] [1 :: Int])
    print (group [1, 1, 2, 3, 3, 3, 1 :: Int])
    print (take 3 (group (concatMap (\x -> [x, x]) nat)))
    print (inits [1, 2, 3 :: Int], tails [1, 2, 3 :: Int])
    print (take 3 (inits nat), map (take 2) (take 3 (tails nat)))
    print (isPrefixOf [1, 2] [1, 2, 3 :: Int], isPrefixOf [1, 2] nat, isPrefixOf [2] [1, 2 :: Int])
    print (isSuffixOf [2, 3] [1, 2, 3 :: Int], isSuffixOf [1, 2] [1, 2, 3 :: Int], isSuffixOf [] [1 :: Int])
    print (isInfixOf [2, 3] [1, 2, 3, 4 :: Int], isInfixOf [3, 2] [1, 2, 3, 4 :: Int], isInfixOf [5, 6] nat)
    print (isSubsequenceOf [1, 3] [1, 2, 3 :: Int], isSubsequenceOf [3, 1] [1, 2, 3 :: Int], isSubsequenceOf [2, 9] nat)
    print ([1, 2, 3 :: Int] !? 0, [1, 2, 3 :: Int] !? 2, [1, 2, 3 :: Int] !? 3, [1, 2, 3 :: Int] !? (-1), nat !? 10)
    print (elemIndex 3 [1, 2, 3, 3 :: Int], elemIndex 9 [1, 2 :: Int], elemIndices 3 [3, 1, 3 :: Int])
    print (findIndex even [1, 3, 4, 6 :: Int], findIndex even [1 :: Int], findIndices even [1, 2, 4, 5, 6 :: Int])
    print (take 3 (findIndices even nat), elemIndex 5 nat)
    print (zip4 [1, 2 :: Int] ["a", "b"] [True, False] [3.5, 4.5 :: Number])
    print (zipWith5 (\a b c d e -> a + b + c + d + e) [1, 2 :: Int] [10, 20] [100, 200] [1000, 2000] nat)
    print (zip7 [1 :: Int] [2 :: Int] [3 :: Int] [4 :: Int] [5 :: Int] [6 :: Int] [7 :: Int])
    print (zipWith6 (\a b c d e f -> [a, b, c, d, e, f]) [1 :: Int] [2] [3] [4] [5] [6])
    print (zipWith7 (\a b c d e f g -> a + b + c + d + e + f + g) nat nat nat nat nat nat [1, 2 :: Int])
    print (zip5 [1 :: Int] [2 :: Int] [3 :: Int] [4 :: Int] [5 :: Int], zip6 [1 :: Int] [2 :: Int] [3 :: Int] [4 :: Int] [5 :: Int] [6 :: Int])
    print (unzip4 [(1 :: Int, 2 :: Int, 3 :: Int, 4 :: Int), (5, 6, 7, 8)])
    print (unzip5 [(1 :: Int, 2 :: Int, 3 :: Int, 4 :: Int, 5 :: Int)], unzip6 [(1 :: Int, 2 :: Int, 3 :: Int, 4 :: Int, 5 :: Int, 6 :: Int)])
    print (unzip7 [(1 :: Int, 2 :: Int, 3 :: Int, 4 :: Int, 5 :: Int, 6 :: Int, 7 :: Int)])
    print (case unzip4 (map (\n -> (n, n, n, n)) nat) of (as, _, _, ds) -> (take 2 as, take 3 ds))
    print (nub [3, 1, 3, 2, 1 :: Int], take 3 (nub (cycle [1, 2, 3 :: Int])))
    print (names (nubBy sameKey ps1))
    print (nubBy (\x y -> x + 1 == y) [1, 2, 3, 4, 2 :: Int])
    print (nubBy (\x y -> mod y x == 0) [2, 3, 4, 5, 6, 7, 8, 9 :: Int])
    print (delete 3 [1, 3, 2, 3 :: Int], delete 9 [1, 2 :: Int])
    print (names (deleteBy sameKey (P 1 "x") ps1))
    print (deleteBy (\x y -> x < y) 2 [1, 2, 3, 4 :: Int])
    print (names (deleteFirstsBy sameKey ps1 [P 3 "x", P 2 "y", P 3 "z"]))
    print ([1, 2, 3, 2, 1 :: Int] \\ [2, 1, 2], [1, 2 :: Int] \\ [3])
    print (union [1, 2, 2, 3] [3, 4, 4, 1, 5 :: Int])
    print (names (unionBy sameKey [P 1 "a", P 1 "b"] [P 2 "c", P 2 "d", P 1 "e"]))
    print (intersect [1, 2, 2, 3, 4] [2, 4, 4, 6 :: Int])
    print (names (intersectBy sameKey ps1 [P 3 "x", P 1 "y"]))
    print (intersectBy (\x y -> x < y) [1, 5, 3 :: Int] [4])
    print (take 2 (intersect nat [2, 4]))
    print (insert 3 [1, 2, 4, 5 :: Int], insert 3 [1, 3, 3, 5 :: Int], insert 9 ([] :: [Int]))
    print (take 5 (insert 3 (map (\x -> x * 2) nat)))
    print (names (insertBy byKey (P 2 "x") [P 1 "a", P 2 "b", P 2 "c", P 3 "d"]))
    print (pn (maximumBy byKey ps1), pn (minimumBy byKey ps1))
    print (maximumBy (\_ _ -> GT) [1, 2, 3 :: Int], maximumBy (\_ _ -> LT) [1, 2, 3 :: Int], maximumBy (\_ _ -> EQ) [1, 2, 3 :: Int])
    print (minimumBy (\_ _ -> GT) [1, 2, 3 :: Int], minimumBy (\_ _ -> LT) [1, 2, 3 :: Int], minimumBy (\_ _ -> EQ) [1, 2, 3 :: Int])
    print (maximumBy compare (Just (4 :: Int)), find even (Just (4 :: Int)), find even [1, 3, 5 :: Int], find even nat)
    print (names (sortOn pk ps1), sortOn negate [3, 1, 2 :: Int])
    print (names (sortBy byKey ps1))
    print (mapAccumL (\s x -> (s + x, s * x)) 0 [1, 2, 3 :: Int])
    print (mapAccumR (\s x -> (s + x, s * x)) 0 [1, 2, 3 :: Int])
    print (take 4 (snd (mapAccumL (\s x -> (s + x, s)) 0 nat)))
    print (mapAccumL (\s x -> (s <> x, s)) "" (Just "q"))
    print (genericLength [1, 2, 3 :: Int] :: Integer, genericLength [True, False, True] :: Number)
    print (genericTake (2 :: Integer) [1, 2, 3 :: Int], genericDrop (2 :: Integer) [1, 2, 3 :: Int], genericSplitAt (1 :: Integer) [1, 2, 3 :: Int])
    print (genericTake (0 :: Integer) nat, take 2 (genericDrop (3 :: Integer) nat), genericIndex nat (4 :: Integer))
    print (genericReplicate (3 :: Integer) "x", genericReplicate (-1 :: Integer) (0 :: Int))
    print (lines "one\ntwo\n\nfour", lines "", lines "\n", lines "a\n", lines "a\n\n", lines "no newline")
    print (words "  the quick\tbrown\n\nfox  ", words "", words " \t\n", words "one")
    print (unlines ["a", "b"], unlines [], unlines [""], unwords ["a", "b", "c"], unwords [], unwords ["", ""])
    print (lookup 2 [(1, "a"), (2 :: Int, "b")], elem 3 [1, 2, 3 :: Int], notElem 3 [1, 2, 3 :: Int])
    print (foldl1 (-) [10, 2, 3 :: Int], foldr1 (-) [10, 2, 3 :: Int], scanl1 (+) [1, 2, 3 :: Int], scanr1 (+) [1, 2, 3 :: Int])
    print (splitAt 2 [1, 2, 3 :: Int], break even [1, 3, 4, 5 :: Int], take 3 (cycle [1, 2 :: Int]), take 2 (repeat "x"))
    print (unzip3 [(1 :: Int, "a", True)], zip3 [1 :: Int] ["a"] [True], zipWith3 (\a b c -> a + b + c) [1 :: Int] [2] [3])
    print ([1, 2 :: Int] ++ [3], [1, 2, 3 :: Int] !! 1, maximum [1, 3, 2 :: Int], minimum [1, 3, 2 :: Int])
    r1 <- try (print (foldl1' (+) ([] :: [Int])))
    print (either (\_ -> "foldl1' raised") (\_ -> "no error") r1)
    r2 <- try (print (genericIndex [1, 2 :: Int] (5 :: Integer)))
    print (either (\_ -> "genericIndex raised") (\_ -> "no error") r2)
    r3 <- try (print (maximumBy compare ([] :: [Int])))
    print (either (\_ -> "maximumBy raised") (\_ -> "no error") r3)
