-- The Foldable methods through dictionaries: an existential's hidden
-- Foldable (the structure is a list, a Maybe, an Either, a pair, a Map, a
-- Set, a tree that defines only `foldMap` and a rose tree that defines
-- only `foldr`), a function past the specialization limit, and a
-- polymorphically recursive one. Every method and every Foldable-generic
-- function reads its implementation from the structure's dictionary, the
-- method's own constraint (`Eq a` of elem, `Ord a` of maximum, `Num a` of
-- sum, `Monoid m` of foldMap) as a further dictionary.
-- A method use whose INSTANCE is decided while its own constraint is not
-- — `elem x xs` and `maximum xs` at a list of an existential's hidden
-- type, `traverse g xs` at a list in an existential's hidden monad — goes
-- through the instance's dictionary too (it used to be a copy of the
-- instance's implementation with nothing to dispatch `==`, `max` or
-- `liftA2` on: "attempt to call a nil value").

import Data.Foldable (toList, fold, foldMap', foldr', foldl', traverse_, for_, find, maximumBy, minimumBy, foldlM, foldrM)
import qualified Data.Map as M
import qualified Data.Set as S

data Tree a = Leaf | Node (Tree a) a (Tree a)

instance Foldable Tree where
    foldMap f Leaf = mempty
    foldMap f (Node l v r) = foldMap f l <> f v <> foldMap f r

data Rose a = Rose a [Rose a]

instance Foldable Rose where
    foldr f z (Rose x cs) = f x (foldr (\c acc -> foldr f acc c) z cs)

newtype Wrap a = Wrap [a]

instance Foldable Wrap where
    foldr f z (Wrap xs) = foldr f z xs

data AnyF = forall t. Foldable t => AnyF String (t Int)

describe :: AnyF -> String
describe (AnyF name t) =
    name <> ": " <> show (toList t) <> " sum=" <> show (sum t) <> " product=" <> show (product t)
        <> " length=" <> show (length t) <> " null=" <> show (null t)
        <> " elem3=" <> show (elem 3 t) <> " max=" <> show (if null t then 0 else maximum t)
        <> " min=" <> show (if null t then 0 else minimum t)
        <> " foldr=" <> show (foldr (\x a -> a * 10 + x) 0 t)
        <> " foldl=" <> show (foldl (\a x -> a * 10 + x) 0 t)
        <> " foldr'=" <> show (foldr' (\x a -> a * 10 + x) 0 t)
        <> " foldl'=" <> show (foldl' (\a x -> a * 10 + x) 0 t)
        <> " foldMap=" <> foldMap show t <> " foldMap'=" <> foldMap' show t
        <> " fold=" <> show (fold (Wrap (foldMap (\x -> [[x]]) t)))
        <> " foldr1=" <> show (if null t then 0 else foldr1 (-) t)
        <> " foldl1=" <> show (if null t then 0 else foldl1 (-) t)
        <> " any=" <> show (any (> 3) t) <> " all=" <> show (all (> 3) t)
        <> " find=" <> show (find (> 1) t)
        <> " concatMap=" <> show (concatMap (\x -> [x, x]) t)

data Elems = forall a. (Show a, Ord a) => Elems a [a]

look :: Elems -> String
look (Elems x xs) = show (elem x xs, maximum xs, minimum xs, length xs)

data Act = forall m. Monad m => Act (m Int) (m [Int] -> String)

run :: Act -> String
run (Act act sh) = sh (traverse (\_ -> act) [1, 2, 3]) <> sh (mapM (\_ -> act) [1]) <> sh (sequenceA [act, act])

total :: Foldable t => t Int -> Int
total t = sum t + length t

many :: Foldable t => Int -> t Int -> Int
many n t = if n == 0 then total t else many (n - 1) t + length [t]

deep :: Foldable t => Int -> t Int -> Int
deep n t = if n == 0 then sum t else deep (n - 1) (Just 1) + deep (n - 1) [n] + sum t

main :: IO ()
main = do
    let t1 = Node (Node Leaf 1 Leaf) 2 (Node (Node Leaf 3 Leaf) 4 Leaf)
    let r1 = Rose 5 [Rose 6 [Rose 7 []], Rose 8 []]
    let fs = [ AnyF "list" [3, 1, 2], AnyF "empty" [], AnyF "just" (Just 4), AnyF "nothing" Nothing
             , AnyF "right" (Right 5 :: Either String Int), AnyF "left" (Left "no" :: Either String Int)
             , AnyF "pair" ("p", 6), AnyF "map" (M.fromList [(3, 30), (1, 10), (2, 20)])
             , AnyF "set" (S.fromList [9, 3, 5]), AnyF "tree" t1, AnyF "leaf" Leaf, AnyF "rose" r1 ]
    mapM_ (\f -> putStrLn (describe f)) fs
    putStrLn (look (Elems 3 [1, 5, 3]))
    putStrLn (look (Elems "x" ["y", "a"]))
    putStrLn (run (Act (Just 1) show))
    putStrLn (run (Act [1, 2] show))
    print (many 3 [1, 2, 3], many 3 (Just 1), many 3 t1, many 3 r1, many 3 (M.fromList [(1, 2)]), many 3 (S.fromList [4, 5]), many 3 ("a", 7))
    print (deep 3 t1, deep 2 (S.fromList [1, 2]))
    traverse_ print (S.fromList [2, 1])
    for_ (M.fromList [(2, "b"), (1, "a")]) putStrLn
    r <- foldlM (\a x -> do { print x; pure (a + x) }) 0 t1
    print r
    q <- foldrM (\x a -> do { print x; pure (a * 10 + x) }) 0 r1
    print q
    print (maximumBy (\a b -> compare (snd a) (snd b)) (M.fromList [(1, (1, 5)), (2, (2, 9)), (3, (3, 9))]))
    print (minimumBy (\a b -> compare (snd a) (snd b)) (M.fromList [(1, (1, 5)), (2, (2, 5)), (3, (3, 9))]))
    print (total [1 .. 20], total (Just 1), total (Right 2 :: Either String Int), total (3, 4))
