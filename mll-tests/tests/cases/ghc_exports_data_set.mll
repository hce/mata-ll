-- Data.Set exports what containers' Data.Set exports (Q54): every function at containers' results, the ordered queries and the error texts included.
import qualified Data.Set as S

type SI = S.Set Int

sh :: SI -> [Int]
sh s = S.toList s

s1 :: SI
s1 = S.fromList [5, 1, 3, 7, 3]

s2 :: SI
s2 = S.fromList [3, 4, 7, 9]

sec :: (a, SI) -> (a, [Int])
sec p = (fst p, sh (snd p))

raised :: String -> Either String a -> String
raised what r = either (\_ -> what <> " raised") (\_ -> what <> " returned") r

main :: IO ()
main = do
    print (sh s1, S.size s1, S.null s1, S.null (S.empty :: SI), sh (S.singleton 4))
    print (sh (S.fromAscList [1, 2, 2, 3]), sh (S.fromDescList [3, 2, 2, 1]), sh (S.fromDistinctAscList [1, 2]), sh (S.fromDistinctDescList [2, 1]))
    print (sh (S.insert 4 s1), sh (S.insert 3 s1), sh (S.delete 3 s1), sh (S.delete 4 s1))
    print (fmap sh (S.alterF (\b -> Just (not b)) 3 s1), fmap sh (S.alterF (\b -> [b, not b]) 4 s1))
    print (S.member 3 s1, S.member 4 s1, S.notMember 3 s1, S.notMember 4 s1)
    print (S.lookupLT 3 s1, S.lookupLT 4 s1, S.lookupLT 1 s1, S.lookupGT 3 s1, S.lookupGT 4 s1, S.lookupGT 7 s1)
    print (S.lookupLE 3 s1, S.lookupLE 4 s1, S.lookupLE 0 s1, S.lookupGE 3 s1, S.lookupGE 4 s1, S.lookupGE 8 s1)
    print (S.isSubsetOf (S.fromList [1, 7]) s1, S.isSubsetOf (S.fromList [1, 8]) s1, S.isSubsetOf s1 s1, S.isProperSubsetOf s1 s1, S.isProperSubsetOf (S.fromList [1]) s1)
    print (S.disjoint s1 s2, S.disjoint s1 (S.fromList [2, 4]), S.disjoint s1 S.empty)
    print (sh (S.union s1 s2), sh (S.unions [s1, s2, S.singleton 0]), sh (S.unions (Just s1)))
    print (sh (S.difference s1 s2), sh (s1 S.\\ s2), sh (S.intersection s1 s2), sh (S.symmetricDifference s1 s2))
    print (S.toList (S.cartesianProduct (S.fromList [2, 1 :: Int]) (S.fromList ["b", "a"])))
    print (sh (S.getIntersection (S.Intersection s1 <> S.Intersection s2)))
    print (sh (S.filter even s2), sh (S.takeWhileAntitone (\x -> x < 4) s1), sh (S.dropWhileAntitone (\x -> x < 4) s1))
    print (sh (fst (S.spanAntitone (\x -> x < 6) s1)), sh (snd (S.spanAntitone (\x -> x < 6) s1)), sh (fst (S.partition even s2)), sh (snd (S.partition even s2)))
    print (sh (fst (S.split 3 s1)), sh (snd (S.split 3 s1)), sh (fst (S.split 4 s1)), sh (snd (S.split 4 s1)))
    print (case S.splitMember 3 s1 of (a, b, c) -> (sh a, b, sh c), case S.splitMember 4 s1 of (a, b, c) -> (sh a, b, sh c))
    print (S.lookupIndex 5 s1, S.lookupIndex 4 s1, S.findIndex 7 s1, S.elemAt 0 s1, S.elemAt 3 s1, sh (S.deleteAt 1 s1))
    print (sh (S.take 2 s1), sh (S.drop 2 s1), sh (S.take 9 s1), sh (fst (S.splitAt 1 s1)), sh (snd (S.splitAt 1 s1)))
    print (sh (S.map (\x -> div x 2) s1), S.toList (S.map show s1), sh (S.mapMonotonic (\x -> x + 1) s1))
    print (S.foldr (\x r -> x : r) [] s1, S.foldl (\r x -> x : r) [] s1, S.foldr' (\x r -> x - r) 0 s1, S.foldl' (\r x -> r - x) 0 s1, S.fold (\x r -> x : r) [] s1)
    print (S.lookupMin s1, S.lookupMax s1, S.lookupMin (S.empty :: SI), S.findMin s1, S.findMax s1)
    print (sh (S.deleteMin s1), sh (S.deleteMax s1), sh (S.deleteMin S.empty), sec (S.deleteFindMin s1), sec (S.deleteFindMax s1))
    print (fmap sec (S.minView s1), fmap sec (S.maxView s1), fmap sec (S.minView (S.empty :: SI)))
    print (S.elems s1, S.toAscList s1, S.toDescList s1)
    print (S.toList (S.fromList [(2 :: Int, "b"), (1, "z"), (1, "a")]), S.lookupLT (1 :: Int, "z") (S.fromList [(2, "b"), (1, "z"), (1, "a")]), S.lookupGT (Just (1 :: Int)) (S.fromList [Nothing, Just 1, Just 5]))
    print (s1 == S.fromList [7, 5, 3, 1], compare s1 s2, S.insert 9 s1 == s2)
    e1 <- try (print (S.findMin (S.empty :: SI)))
    print (raised "findMin" e1)
    e2 <- try (print (S.findMax (S.empty :: SI)))
    print (raised "findMax" e2)
    e3 <- try (print (S.elemAt 4 s1))
    print (raised "elemAt" e3)
    e4 <- try (print (S.findIndex 4 s1))
    print (raised "findIndex" e4)
    e5 <- try (print (sh (S.deleteAt 4 s1)))
    print (raised "deleteAt" e5)
    e6 <- try (print (fst (S.deleteFindMax (S.empty :: SI))))
    print (raised "deleteFindMax" e6)
