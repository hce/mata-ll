-- Foldable has GHC's seventeen methods, GHC's minimal definition `foldMap |
-- foldr` and GHC's defaults: an instance that gives `foldMap` alone (Tree)
-- or `foldr` alone (Rose) is complete, and every method works through it —
-- sum, product, length, elem, toList, foldl', foldl, foldr, foldr', foldr1,
-- foldl1, maximum, minimum, null, fold, foldMap, foldMap' — as do the
-- functions over them (traverse_, mapM_, any, all, concatMap). An instance
-- may define any method (Own gives its own length, sum, elem, toList,
-- null, maximum, foldl' and foldMap', each visibly not the default), and
-- what a default calls is what base's default calls: `sum` and `maximum`
-- go through the instance's `foldMap'`, `elem` and `fold` through its
-- `foldMap`, `length` through its `foldl'`, `toList` and `null` through
-- its `foldr`. The defaults' `maximum`/`minimum` keep the FIRST of equal
-- elements (base's Max/Min monoids, `>=`/`<=`), the list instance's the
-- last maximum and the first minimum (`foldl1' max`); the empty-structure
-- errors are base's per instance (`maximum: empty structure`, and
-- `Prelude.maximum: empty list` at a list).
-- Before, `foldMap` was a Prelude function: `instance Foldable Tree where
-- foldMap = ...` was "'foldMap' is not a method of class 'Foldable'".

import Data.Foldable (fold, foldMap', foldr', toList, traverse_)

data Tree a = Leaf | Node (Tree a) a (Tree a)

instance Foldable Tree where
    foldMap f Leaf = mempty
    foldMap f (Node l v r) = foldMap f l <> f v <> foldMap f r

data Rose a = Rose a [Rose a]

instance Foldable Rose where
    foldr f z (Rose x cs) = f x (foldr (\c acc -> foldr f acc c) z cs)

data Own a = Own [a]

instance Foldable Own where
    foldr f z (Own xs) = foldr f z xs
    length _ = 100
    sum _ = 200
    elem _ _ = True
    toList (Own xs) = reverse xs
    null _ = True
    maximum (Own xs) = xs !! 0
    foldl' f z (Own xs) = foldl' f z (take 1 xs)
    foldMap' f (Own xs) = foldMap' f (drop 1 xs)

data Via a = Via [a]

instance Foldable Via where
    foldr f z (Via xs) = foldr f z xs
    foldMap f (Via xs) = foldMap f (take 2 xs)
    foldMap' f (Via xs) = foldMap' f (take 1 xs)
    foldl' f z (Via xs) = foldl' f z (drop 1 xs)

data P = P Int String deriving (Show)
instance Eq P where
    (==) (P a _) (P b _) = a == b
instance Ord P where
    compare (P a _) (P b _) = compare a b

t1 :: Tree Int
t1 = Node (Node Leaf 1 Leaf) 2 (Node (Node Leaf 3 Leaf) 4 Leaf)

r1 :: Rose Int
r1 = Rose 5 [Rose 6 [Rose 7 []], Rose 8 []]

tp :: Tree P
tp = Node (Node Leaf (P 1 "a") Leaf) (P 1 "b") (Node Leaf (P 0 "c") (Node Leaf (P 0 "d") Leaf))

total :: Foldable t => t Int -> Int
total t = sum t + length t

every :: (Foldable t, Show (t Int)) => String -> t Int -> IO ()
every name t = do
    putStrLn name
    print (sum t, product t, length t, null t)
    print (elem 3 t, elem 9 t, toList t)
    print (foldl' (\a x -> a * 10 + x) 0 t, foldl (\a x -> a * 10 + x) 0 t)
    print (foldr (\x a -> a * 10 + x) 0 t, foldr' (\x a -> a * 10 + x) 0 t)
    print (maximum t, minimum t, foldr1 (-) t, foldl1 (-) t)
    print (foldMap (\x -> [x, x]) t, foldMap' show t, fold (foldr (\x a -> [show x] : a) [] t))
    print (any (> 3) t, all (> 3) t, concatMap (\x -> [x, x]) t)
    traverse_ print t
    mapM_ print t

instance Show a => Show (Tree a) where
    show t = "Tree " <> show (toList t)

instance Show a => Show (Rose a) where
    show t = "Rose " <> show (toList t)

main :: IO ()
main = do
    every "foldMap only" t1
    every "foldr only" r1
    print (null (Leaf :: Tree Int), length (Leaf :: Tree Int), sum (Leaf :: Tree Int), toList (Leaf :: Tree Int))
    print (total t1, total r1, total [1, 2, 3], total (Just 4))
    let o = Own [3, 1, 2]
    print (length o, sum o, elem 9 o, toList o, null o, maximum o)
    print (product o, minimum o, foldl' (\a x -> a * 10 + x) 0 o, foldMap' show o, foldMap show o)
    print (foldr (:) [] o, foldl (\a x -> x : a) [] o, foldr1 (-) o, foldl1 (-) o, fold (Own ["a", "b"]))
    let v = Via [1, 2, 3]
    print (sum v, product v, maximum v, minimum v, length v, elem 3 v, fold (Via ["a", "b", "c"]))
    print (toList v, null v, foldr1 (+) v, any (== 3) v)
    print (maximum tp, minimum tp)
    print (maximum [P 1 "a", P 1 "b"], minimum [P 1 "a", P 1 "b"])
    print (maximum (Just (P 1 "a")), minimum (Right (P 2 "r") :: Either String P))
    catch (print (maximum ([] :: [Int]))) (\e -> putStrLn ("caught: " <> e))
    catch (print (minimum ([] :: [Int]))) (\e -> putStrLn ("caught: " <> e))
    catch (print (foldr1 (+) ([] :: [Int]))) (\e -> putStrLn ("caught: " <> e))
    catch (print (foldl1 (+) ([] :: [Int]))) (\e -> putStrLn ("caught: " <> e))
    catch (print (maximum (Nothing :: Maybe Int))) (\e -> putStrLn ("caught: " <> e))
    catch (print (minimum (Leaf :: Tree Int))) (\e -> putStrLn ("caught: " <> e))
    catch (print (foldr1 (+) (Nothing :: Maybe Int))) (\e -> putStrLn ("caught: " <> e))
    catch (print (foldl1 (+) (Leaf :: Tree Int))) (\e -> putStrLn ("caught: " <> e))
    catch (print (foldr' (\_ _ -> 1) (error "seed") (Just (1 :: Int)))) (\e -> putStrLn ("caught: " <> e))
    catch (print (foldl' (\_ _ -> 1) (error "seed") (Node Leaf (1 :: Int) Leaf))) (\e -> putStrLn ("caught: " <> e))
    print (foldr' (\_ _ -> 1) (error "seed") [1 :: Int], foldr (\_ _ -> 1) (error "seed") t1)
    print (elem 2 [1 ..], null [1 ..], take 3 (toList [1 ..]), length (take 100000 [1 ..]), sum [1 .. 100000])
    print (foldMap show [1, 2, 3], fold [[1], [2, 3]], foldMap' (\x -> [x]) [1, 2, 3])
