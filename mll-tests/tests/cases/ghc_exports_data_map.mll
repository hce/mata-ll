-- Data.Map exports what containers' Data.Map exports (Q54): every function at containers' results — which value wins, what a combining function is given and in which order, the ordered queries, the error texts.
import qualified Data.Map as M
import qualified Data.Set as S

type MS = M.Map Int String

sh :: MS -> [(Int, String)]
sh m = M.toList m

m1 :: MS
m1 = M.fromList [(5, "e"), (1, "a"), (3, "c"), (7, "g")]

m2 :: MS
m2 = M.fromList [(3, "C"), (4, "D"), (7, "G"), (9, "I")]

cat3 :: Int -> String -> String -> String
cat3 k a b = show k <> ":" <> a <> "|" <> b

sep :: String -> String -> String
sep a b = a <> "|" <> b

keep :: Int -> String -> Maybe String
keep k v = if even k then Nothing else Just (v <> v)

sec :: (a, MS) -> (a, [(Int, String)])
sec p = (fst p, sh (snd p))

raised :: String -> Either String a -> String
raised what r = either (\_ -> what <> " raised") (\_ -> what <> " returned") r

main :: IO ()
main = do
    print (sh m1, M.size m1, M.null m1, M.null (M.empty :: MS))
    print (sh (M.singleton 2 "b"), sh (M.fromSet show (S.fromList [3, 1, 2 :: Int])))
    print (sh (M.fromList [(1, "a"), (2, "b"), (1, "c")]))
    print (sh (M.fromListWith sep [(1, "a"), (2, "b"), (1, "c"), (1, "d")]))
    print (sh (M.fromListWithKey cat3 [(1, "a"), (2, "b"), (1, "c"), (1, "d")]))
    print (sh (M.fromAscList [(1, "a"), (2, "b"), (2, "c")]), sh (M.fromAscListWith sep [(1, "a"), (2, "b"), (2, "c")]))
    print (sh (M.fromAscListWithKey cat3 [(1, "a"), (2, "b"), (2, "c")]), sh (M.fromDistinctAscList [(1, "a"), (2, "b")]))
    print (sh (M.fromDescList [(2, "b"), (2, "c"), (1, "a")]), sh (M.fromDescListWith sep [(2, "b"), (2, "c"), (1, "a")]))
    print (sh (M.fromDescListWithKey cat3 [(2, "b"), (2, "c"), (1, "a")]), sh (M.fromDistinctDescList [(2, "b"), (1, "a")]))
    print (sh (M.insert 3 "x" m1), sh (M.insert 4 "x" m1))
    print (sh (M.insertWith sep 3 "new" m1), sh (M.insertWith sep 4 "new" m1))
    print (sh (M.insertWithKey cat3 3 "new" m1), sh (M.insertWithKey cat3 4 "new" m1))
    print (sec (M.insertLookupWithKey cat3 3 "new" m1), sec (M.insertLookupWithKey cat3 4 "new" m1))
    print (sh (M.delete 3 m1), sh (M.delete 4 m1))
    print (sh (M.adjust (\v -> v <> "!") 3 m1), sh (M.adjust (\v -> v <> "!") 4 m1), sh (M.adjustWithKey (\k v -> show k <> v) 3 m1))
    print (sh (M.update (\v -> Just (v <> "!")) 3 m1), sh (M.update (\_ -> Nothing) 3 m1), sh (M.update (\_ -> Nothing) 4 m1))
    print (sh (M.updateWithKey keep 3 m1), sh (M.updateWithKey keep 4 (M.insert 4 "d" m1)))
    print (sec (M.updateLookupWithKey keep 3 m1), sec (M.updateLookupWithKey keep 4 (M.insert 4 "d" m1)), sec (M.updateLookupWithKey keep 8 m1))
    print (sh (M.alter (\_ -> Just "z") 4 m1), sh (M.alter (\_ -> Nothing) 3 m1), sh (M.alter (fmap (\v -> v <> "!")) 3 m1), sh (M.alter (\_ -> Nothing) 4 m1))
    print (fmap sh (M.alterF (\r -> Just (fmap (\v -> v <> "?") r)) 3 m1), fmap sh (M.alterF (\_ -> [Nothing, Just "n"]) 4 m1))
    print (M.lookup 3 m1, M.lookup 4 m1, m1 M.!? 5, m1 M.!? 6, m1 M.! 7)
    print (M.findWithDefault "none" 3 m1, M.findWithDefault "none" 4 m1, M.member 3 m1, M.member 4 m1, M.notMember 3 m1, M.notMember 4 m1)
    print (M.lookupLT 3 m1, M.lookupLT 4 m1, M.lookupLT 1 m1, M.lookupLT 99 m1)
    print (M.lookupGT 3 m1, M.lookupGT 4 m1, M.lookupGT 7 m1, M.lookupGT 0 m1)
    print (M.lookupLE 3 m1, M.lookupLE 4 m1, M.lookupLE 0 m1, M.lookupLE 99 m1)
    print (M.lookupGE 3 m1, M.lookupGE 4 m1, M.lookupGE 8 m1, M.lookupGE 0 m1)
    print (M.lookupLT 3 (M.empty :: MS), M.lookupGE 3 (M.empty :: MS))
    print (sh (M.union m1 m2), sh (M.union m2 m1))
    print (sh (M.unionWith sep m1 m2), sh (M.unionWithKey cat3 m1 m2))
    print (sh (M.unions [m1, m2, M.singleton 1 "z"]), sh (M.unionsWith sep [m1, m2, M.singleton 3 "z"]), sh (M.unions (Just m1)))
    print (sh (M.difference m1 m2), sh (m1 M.\\ m2), sh (M.difference m2 m1))
    print (sh (M.differenceWith (\a b -> if b == "C" then Nothing else Just (sep a b)) m1 m2))
    print (sh (M.differenceWithKey (\k a b -> if k == 7 then Nothing else Just (cat3 k a b)) m1 m2))
    print (sh (M.intersection m1 m2), sh (M.intersection m2 m1), sh (M.intersectionWith sep m1 m2), sh (M.intersectionWithKey cat3 m1 m2))
    print (sh (M.symmetricDifference m1 m2), M.disjoint m1 m2, M.disjoint m1 (M.singleton 2 "b"), M.disjoint m1 (M.empty :: MS))
    print (M.toList (M.compose (M.fromList [("a", 1 :: Int), ("c", 3)]) m1), M.toList (M.compose (M.empty :: M.Map String Int) m1))
    print (sh (M.mergeWithKey (\k a b -> if k == 3 then Nothing else Just (cat3 k a b)) (M.map (\v -> "L" <> v)) (M.filter (\v -> v /= "D")) m1 m2))
    print (sh (M.map (\v -> v <> v) m1), sh (M.mapWithKey (\k v -> show k <> v) m1))
    print (fmap sh (M.traverseWithKey (\k v -> if k > 0 then Just (v <> "+") else Nothing) m1), fmap sh (M.traverseWithKey (\k v -> if k > 3 then Just v else Nothing) m1))
    r0 <- M.traverseWithKey (\k v -> putStrLn (show k <> v) >> pure (k * 2)) m1
    print (M.toList r0)
    print (fmap sh (M.traverseMaybeWithKey (\k v -> Just (keep k v)) (M.insert 4 "d" m1)))
    print (sec (M.mapAccum (\a v -> (a <> v, v <> "!")) "" m1))
    print (sec (M.mapAccumWithKey (\a k v -> (a <> show k, a <> v)) "" m1))
    print (sec (M.mapAccumRWithKey (\a k v -> (a <> show k, a <> v)) "" m1))
    print (sh (M.mapKeys (\k -> k * 2) m1), sh (M.mapKeys (\k -> div k 4) m1), sh (M.mapKeysWith sep (\k -> div k 4) m1), sh (M.mapKeysMonotonic (\k -> k + 1) m1))
    print (M.foldr (\v r -> v <> r) "." m1, M.foldl (\r v -> r <> v) "." m1, M.foldr' (\v r -> v <> r) "." m1, M.foldl' (\r v -> r <> v) "." m1)
    print (M.foldrWithKey (\k v r -> show k <> v <> r) "." m1, M.foldlWithKey (\r k v -> r <> show k <> v) "." m1)
    print (M.foldrWithKey' (\k v r -> show k <> v <> r) "." m1, M.foldlWithKey' (\r k v -> r <> show k <> v) "." m1, M.foldMapWithKey (\k v -> [show k, v]) m1)
    print (M.elems m1, M.keys m1, M.assocs m1, S.toList (M.keysSet m1), M.toAscList m1, M.toDescList m1)
    print (sh (M.filter (\v -> v > "b") m1), sh (M.filterKeys (\k -> k > 3) m1), sh (M.filterWithKey (\k v -> k > 1 && v < "g") m1))
    print (sh (M.restrictKeys m1 (S.fromList [1, 7, 8])), sh (M.withoutKeys m1 (S.fromList [1, 7, 8])))
    print (sh (fst (M.partition (\v -> v > "b") m1)), sh (snd (M.partition (\v -> v > "b") m1)), sh (fst (M.partitionWithKey (\k _ -> even (div k 2)) m1)), sh (snd (M.partitionWithKey (\k _ -> even (div k 2)) m1)))
    print (sh (M.takeWhileAntitone (\k -> k < 4) m1), sh (M.dropWhileAntitone (\k -> k < 4) m1), sh (fst (M.spanAntitone (\k -> k < 6) m1)), sh (snd (M.spanAntitone (\k -> k < 6) m1)))
    print (sh (M.mapMaybe (\v -> if v == "c" then Nothing else Just (v <> "!")) m1), sh (M.mapMaybeWithKey keep (M.insert 4 "d" m1)))
    print (M.toList (fst (M.mapEither (\v -> if v < "d" then Left (v <> "L") else Right [v]) m1)), M.toList (snd (M.mapEither (\v -> if v < "d" then Left (v <> "L") else Right [v]) m1)))
    print (M.toList (fst (M.mapEitherWithKey (\k v -> if k < 4 then Left k else Right v) m1)), M.toList (snd (M.mapEitherWithKey (\k v -> if k < 4 then Left k else Right v) m1)))
    print (sh (fst (M.split 3 m1)), sh (snd (M.split 3 m1)), sh (fst (M.split 4 m1)), sh (snd (M.split 4 m1)), sh (fst (M.split 0 m1)), sh (snd (M.split 99 m1)))
    print (case M.splitLookup 3 m1 of (a, b, c) -> (sh a, b, sh c), case M.splitLookup 4 m1 of (a, b, c) -> (sh a, b, sh c))
    print (M.isSubmapOf (M.fromList [(1, "a"), (3, "c")]) m1, M.isSubmapOf (M.fromList [(1, "a"), (3, "x")]) m1, M.isSubmapOf m1 m1, M.isSubmapOf m1 (M.delete 1 m1))
    print (M.isSubmapOfBy (\a b -> a <= b) (M.fromList [(1, "a"), (3, "b")]) m1, M.isSubmapOfBy (\a b -> a < b) (M.fromList [(1, "a")]) m1)
    print (M.isProperSubmapOf (M.fromList [(1, "a")]) m1, M.isProperSubmapOf m1 m1, M.isProperSubmapOfBy (\a b -> a <= b) (M.fromList [(1, "A")]) m1, M.isProperSubmapOfBy (\a b -> a <= b) m1 m1)
    print (M.lookupIndex 5 m1, M.lookupIndex 4 m1, M.findIndex 7 m1, M.elemAt 0 m1, M.elemAt 3 m1)
    print (sh (M.updateAt (\k v -> Just (show k <> v)) 1 m1), sh (M.updateAt (\_ _ -> Nothing) 1 m1), sh (M.deleteAt 0 m1), sh (M.deleteAt 3 m1))
    print (sh (M.take 2 m1), sh (M.drop 2 m1), sh (M.take 0 m1), sh (M.take 9 m1), sh (M.drop 9 m1), sh (fst (M.splitAt 1 m1)), sh (snd (M.splitAt 1 m1)))
    print (M.lookupMin m1, M.lookupMax m1, M.lookupMin (M.empty :: MS), M.findMin m1, M.findMax m1)
    print (sh (M.deleteMin m1), sh (M.deleteMax m1), sh (M.deleteMin M.empty), sec (M.deleteFindMin m1), sec (M.deleteFindMax m1))
    print (sh (M.updateMin (\v -> Just (v <> "!")) m1), sh (M.updateMin (\_ -> Nothing) m1), sh (M.updateMax (\v -> Just (v <> "!")) m1), sh (M.updateMax (\_ -> Nothing) m1))
    print (sh (M.updateMinWithKey keep m1), sh (M.updateMaxWithKey (\k v -> Just (show k <> v)) m1), sh (M.updateMinWithKey keep (M.empty :: MS)))
    print (fmap sec (M.minView m1), fmap sec (M.maxView m1), fmap sec (M.minView (M.empty :: MS)))
    print (fmap sec (M.minViewWithKey m1), fmap sec (M.maxViewWithKey m1), fmap sec (M.maxViewWithKey (M.empty :: MS)))
    print (M.toList (M.fromList [((2, "b"), 1 :: Int), ((1, "z"), 2), ((1, "a"), 3)]), M.lookupLT (1 :: Int, "z") (M.fromList [((2, "b"), 1 :: Int), ((1, "z"), 2), ((1, "a"), 3)]))
    print (M.lookupGE [2 :: Int] (M.fromList [([1, 2], "x"), ([2], "y"), ([2, 0], "z"), ([], "e")]), M.lookupGT [2 :: Int] (M.fromList [([1, 2], "x"), ([2], "y"), ([2, 0], "z"), ([], "e")]), M.lookupIndex [2, 0 :: Int] (M.fromList [([1, 2], "x"), ([2], "y"), ([2, 0], "z"), ([], "e")]))
    e1 <- try ((m1 M.! 4) `seq` pure ())
    print (raised "(!)" e1)
    e2 <- try (print (M.findMin (M.empty :: MS)))
    print (raised "findMin" e2)
    e3 <- try (print (M.findMax (M.empty :: MS)))
    print (raised "findMax" e3)
    e4 <- try (print (M.elemAt 4 m1))
    print (raised "elemAt" e4)
    e5 <- try (print (M.findIndex 4 m1))
    print (raised "findIndex" e5)
    e6 <- try (print (sh (M.deleteAt 4 m1)))
    print (raised "deleteAt" e6)
    e7 <- try (print (sh (M.updateAt (\_ _ -> Nothing) (-1) m1)))
    print (raised "updateAt" e7)
    e8 <- try (print (fst (M.deleteFindMin (M.empty :: MS))))
    print (raised "deleteFindMin" e8)
