-- Data.Map's Map and Data.Set's Set have containers' class instances.
-- Map k: Functor, Foldable and Traversable over the VALUES in ascending
-- key order (the keys are inserted out of order here), Semigroup and
-- Monoid (the left-biased union), Eq, Ord, and Show as `fromList [...]`
-- (parenthesized as an application). Set: Foldable over the ELEMENTS in
-- ascending order, Semigroup and Monoid (union), Eq, Ord, Show. A Set is
-- a type of its own: its Foldable is not a map's (which would fold over
-- the `True`s a set's elements are stored against). `stimes` is the
-- idempotent monoid's. Through a `Foldable t =>` function, specialized
-- and by dictionary.
-- Before: "No instance for 'Foldable (HashMap Int)'" (and Functor,
-- Traversable, Semigroup, Monoid), a map printed as `{1 -> 10}`, and
-- `sum (S.fromList [1, 2])` was "No instance for 'Num Bool'".

import Data.Foldable (toList, traverse_, fold, foldl', foldr')
import qualified Data.Map as M
import qualified Data.Set as S

data V = V Int
instance Show V where
    show (V n) = "<" <> show n <> ">"

total :: Foldable t => t Int -> Int
total t = sum t + length t

main :: IO ()
main = do
    let m = M.fromList [(3, 30), (1, 10), (2, 20)] :: M.Map Int Int
    let ms = M.fromList [(2, "b"), (1, "a")] :: M.Map Int String
    traverse_ print ms
    print (sum m, product m, length m, null m, null (M.empty :: M.Map Int Int))
    print (elem 20 m, elem 2 m, toList m, maximum m, minimum m)
    print (foldr (:) [] m, foldl (\a x -> x : a) [] m, foldl' (\a x -> a * 100 + x) 0 m, foldr' (\x a -> a * 100 + x) 0 m)
    print (foldMap show m, fold ms, foldr1 (-) m, foldl1 (-) m)
    print (fmap (+ 1) m, fmap show m, 0 <$ m)
    print (traverse (\x -> if x > 0 then Just (x * 2) else Nothing) m)
    print (traverse (\x -> if x > 10 then Just (x * 2) else Nothing) m)
    print (traverse (\x -> [x, x + 1]) (M.fromList [(2, 20), (1, 10)]))
    print (sequenceA (M.fromList [(1, Just "a"), (2, Just "b")]), mapM (\x -> Right x :: Either String Int) m)
    print (total m, any (> 25) m, all (> 25) m, concatMap (\x -> [x, x]) m)
    print (m <> M.fromList [(1, 99), (7, 70)], M.fromList [(1, 99), (7, 70)] <> m)
    print (mempty :: M.Map Int Int, mconcat [M.fromList [(1, "a")], M.fromList [(1, "b"), (2, "c")], M.fromList [(3, "d")]])
    print (m == m, m == fmap (+ 0) m, m /= M.fromList [(1, 10)], compare m (M.fromList [(1, 10)]), m < fmap (+ 1) m)
    print m
    print (M.fromList [("b", Just 1), ("a", Nothing)])
    print (Just m, [m, M.empty])
    print (M.fromList [(1, V 1), (2, V 2)])
    print (M.fromList [((1, "x"), [1.5]), ((0, "y"), [])])
    putStrLn (showsPrec 11 m "!")
    putStrLn (showsPrec 10 m "!")
    print (M.fromList [(1, M.fromList [(2, "in")])])
    let s = S.fromList [5, 3, 9, 1] :: S.Set Int
    print (sum s, product s, length s, null s, null (S.empty :: S.Set Int))
    print (elem 9 s, elem 2 s, toList s, maximum s, minimum s)
    print (foldr (:) [] s, foldl (\a x -> x : a) [] s, foldl' (\a x -> a * 10 + x) 0 s, foldr' (\x a -> a * 10 + x) 0 s)
    print (foldMap show s, fold (S.fromList ["b", "a"]), foldr1 (-) s, foldl1 (-) s)
    traverse_ print s
    mapM_ print (S.fromList ["z", "y"])
    print (total s, any (> 8) s, all (> 8) s, concatMap (\x -> [x, x]) s)
    print s
    print (Just s, [s, S.empty])
    print (S.fromList [(2, "x"), (1, "y")], S.fromList [[2], [1, 5], []])
    putStrLn (showsPrec 11 s "!")
    print (s <> S.fromList [2, 3], mempty :: S.Set Int, mconcat [S.fromList [3], S.fromList [1, 3], s])
    print (s == s, s == S.fromList [1, 3, 5, 9], compare s (S.fromList [1]), s < S.fromList [1, 4])
    print (M.keysSet m, M.restrictKeys m (S.fromList [1, 3, 8]), M.withoutKeys m (S.fromList [1, 3, 8]), M.fromSet (* 2) s)
    print (S.Intersection s <> S.Intersection (S.fromList [3, 9, 4]))
    print (S.getIntersection (S.Intersection s), S.Intersection s == S.Intersection s, S.Intersection s < S.Intersection (S.fromList [2]))
    print (stimes 3 m == m, stimes 0 m, stimes 2 s, stimes 0 s, stimes 5 (S.Intersection s))
    catch (print (S.size (stimes (-1) s))) (\e -> putStrLn ("caught: " <> e))
    catch (print (M.size (stimes (-1) m))) (\e -> putStrLn ("caught: " <> e))
    catch (print (S.size (S.getIntersection (stimes 0 (S.Intersection s))))) (\e -> putStrLn ("caught: " <> e))
    catch (print (maximum (M.empty :: M.Map Int Int))) (\e -> putStrLn ("caught: " <> e))
    catch (print (minimum (M.empty :: M.Map Int Int))) (\e -> putStrLn ("caught: " <> e))
    catch (print (maximum (S.empty :: S.Set Int))) (\e -> putStrLn ("caught: " <> e))
    catch (print (minimum (S.empty :: S.Set Int))) (\e -> putStrLn ("caught: " <> e))
