-- Data.Set: ordered sets over the structural-key HashMap machinery.
-- A Set is a HashMap to Bool (True per present element — NOT to (): the
-- unit value's runtime representation is Lua nil, and a nil table value
-- DELETES its key): scalar elements key the Lua table directly,
-- structural elements (tuples, lists, Maybe) go through the encoded
-- entries, and toList enumerates in ascending Ord order either way.
-- Implemented directly over the hm* builtins.
--
-- The export list is containers' Data.Set (containers 0.8) without
-- powerSet and disjointUnion (a set of sets and a set of Either need
-- element types that are not Hashable), `intersections` (it takes a
-- NonEmpty), and showTree, showTreeWith, splitRoot and valid (they show,
-- expose and check the balanced tree, which this set does not have). As
-- in Data.Map, the element class is Hashable where containers has Ord, a
-- function that builds a set needs it even where containers needs no
-- constraint, and the ordered operations use the set's own ascending
-- enumeration (HASKDIFF).
module Data.Set
    ( Set, Intersection(..)
    , empty, singleton, fromList
    , fromAscList, fromDescList, fromDistinctAscList, fromDistinctDescList
    , insert, delete, alterF
    , member, notMember, lookupLT, lookupGT, lookupLE, lookupGE
    , null, size, isSubsetOf, isProperSubsetOf, disjoint
    , union, unions, difference, (\\), intersection, symmetricDifference
    , cartesianProduct
    , filter, takeWhileAntitone, dropWhileAntitone, spanAntitone, partition
    , split, splitMember
    , lookupIndex, findIndex, elemAt, deleteAt, take, drop, splitAt
    , map, mapMonotonic
    , foldr, foldl, foldr', foldl', fold
    , lookupMin, lookupMax, findMin, findMax
    , deleteMin, deleteMax, deleteFindMin, deleteFindMax, maxView, minView
    , elems, toList, toAscList, toDescList
    ) where

import Prelude
import qualified Prelude as P

type Set a = HashMap a Bool

infixl 9 \\

-- containers' newtype whose Semigroup is intersection.
newtype Intersection a = Intersection { getIntersection :: Set a }

instance Hashable a => Semigroup (Intersection a) where
    (<>) (Intersection a) (Intersection b) = Intersection (intersection a b)

empty :: Set a
empty = hmEmpty

singleton :: Hashable a => a -> Set a
singleton x = hmInsert x True hmEmpty

-- One pass over the list into the runtime's map builder: constant stack at
-- any length, like containers' strict fold.
fromList :: Hashable a => [a] -> Set a
fromList xs = hmFromList (P.map (\x -> (x, True)) xs)

fromAscList :: Hashable a => [a] -> Set a
fromAscList xs = fromList xs

fromDescList :: Hashable a => [a] -> Set a
fromDescList xs = fromList xs

fromDistinctAscList :: Hashable a => [a] -> Set a
fromDistinctAscList xs = fromList xs

fromDistinctDescList :: Hashable a => [a] -> Set a
fromDistinctDescList xs = fromList xs

insert :: Hashable a => a -> Set a -> Set a
insert x s = hmInsert x True s

delete :: Hashable a => a -> Set a -> Set a
delete x s = hmDelete x s

alterF :: (Hashable a, Functor f) => (Bool -> f Bool) -> a -> Set a -> f (Set a)
alterF f x s = fmap (\b -> if b then hmInsert x True s else hmDelete x s) (f (hmMember x s))

member :: Hashable a => a -> Set a -> Bool
member x s = hmMember x s

notMember :: Hashable a => a -> Set a -> Bool
notMember x s = not (hmMember x s)

-- How many elements of the set are smaller than `x`: its position in the
-- ascending element list of the set with `x` added, where it is recognized
-- by membership in the one-element set of `x` (Data.Map's `rank`).
rank :: Hashable a => a -> Set a -> Int
rank x s = count 0 (if hmMember x s then hmKeys s else hmKeys (hmInsert x True s))
  where
    one = hmInsert x True hmEmpty
    count n [] = n
    count n (y : ys) = if hmMember y one then n else (let n' = n + 1 in n' `seq` count n' ys)

hit :: Hashable a => a -> Set a -> Int
hit x s = if hmMember x s then 1 else 0

headMaybe :: [a] -> Maybe a
headMaybe [] = Nothing
headMaybe (x : _) = Just x

lookupLT :: Hashable a => a -> Set a -> Maybe a
lookupLT x s = let r = rank x s in if r == 0 then Nothing else headMaybe (P.drop (r - 1) (hmKeys s))

lookupGT :: Hashable a => a -> Set a -> Maybe a
lookupGT x s = headMaybe (P.drop (rank x s + hit x s) (hmKeys s))

lookupLE :: Hashable a => a -> Set a -> Maybe a
lookupLE x s = let r = rank x s + hit x s in if r == 0 then Nothing else headMaybe (P.drop (r - 1) (hmKeys s))

lookupGE :: Hashable a => a -> Set a -> Maybe a
lookupGE x s = headMaybe (P.drop (rank x s) (hmKeys s))

null :: Set a -> Bool
null s = hmSize s == 0

size :: Set a -> Int
size = hmSize

isSubsetOf :: Hashable a => Set a -> Set a -> Bool
isSubsetOf s1 s2 = hmSize s1 <= hmSize s2 && go (hmKeys s1)
  where
    go [] = True
    go (x : xs) = if hmMember x s2 then go xs else False

isProperSubsetOf :: Hashable a => Set a -> Set a -> Bool
isProperSubsetOf s1 s2 = hmSize s1 < hmSize s2 && isSubsetOf s1 s2

disjoint :: Hashable a => Set a -> Set a -> Bool
disjoint s1 s2 = go (hmKeys s1)
  where
    go [] = True
    go (x : xs) = if hmMember x s2 then False else go xs

-- The elements of s1 inserted into s2 by a strict left fold, one tail
-- call per element.
union :: Hashable a => Set a -> Set a -> Set a
union s1 s2 = P.foldl' (\s x -> hmInsert x True s) s2 (hmKeys s1)

unions :: (Foldable f, Hashable a) => f (Set a) -> Set a
unions ss = P.foldl' union hmEmpty ss

-- intersection/difference probe the second set per element (a hash
-- lookup), O(n) overall.
keepIn :: Hashable a => Set a -> [a] -> [a]
keepIn _ [] = []
keepIn s (x : xs) = if hmMember x s then x : keepIn s xs else keepIn s xs

dropIn :: Hashable a => Set a -> [a] -> [a]
dropIn _ [] = []
dropIn s (x : xs) = if hmMember x s then dropIn s xs else x : dropIn s xs

difference :: Hashable a => Set a -> Set a -> Set a
difference s1 s2 = fromList (dropIn s2 (hmKeys s1))

(\\) :: Hashable a => Set a -> Set a -> Set a
(\\) s1 s2 = difference s1 s2

intersection :: Hashable a => Set a -> Set a -> Set a
intersection s1 s2 = fromList (keepIn s2 (hmKeys s1))

symmetricDifference :: Hashable a => Set a -> Set a -> Set a
symmetricDifference s1 s2 = fromList (dropIn s2 (hmKeys s1) ++ dropIn s1 (hmKeys s2))

cartesianProduct :: (Hashable a, Hashable b) => Set a -> Set b -> Set (a, b)
cartesianProduct s1 s2 = fromList (concatMap (\x -> P.map (\y -> (x, y)) (hmKeys s2)) (hmKeys s1))

filter :: Hashable a => (a -> Bool) -> Set a -> Set a
filter p s = fromList (P.filter p (hmKeys s))

takeWhileAntitone :: Hashable a => (a -> Bool) -> Set a -> Set a
takeWhileAntitone p s = fromList (takeWhile p (hmKeys s))

dropWhileAntitone :: Hashable a => (a -> Bool) -> Set a -> Set a
dropWhileAntitone p s = fromList (dropWhile p (hmKeys s))

spanAntitone :: Hashable a => (a -> Bool) -> Set a -> (Set a, Set a)
spanAntitone p s = (takeWhileAntitone p s, dropWhileAntitone p s)

partition :: Hashable a => (a -> Bool) -> Set a -> (Set a, Set a)
partition p s = (fromList (pick True), fromList (pick False))
  where
    tagged = P.map (\x -> (p x, x)) (hmKeys s)
    pick want = P.map snd (P.filter (\t -> fst t == want) tagged)

split :: Hashable a => a -> Set a -> (Set a, Set a)
split x s = (fromList (P.take r xs), fromList (P.drop (r + hit x s) xs))
  where
    xs = hmKeys s
    r = rank x s

splitMember :: Hashable a => a -> Set a -> (Set a, Bool, Set a)
splitMember x s = (fromList (P.take r xs), hmMember x s, fromList (P.drop (r + hit x s) xs))
  where
    xs = hmKeys s
    r = rank x s

lookupIndex :: Hashable a => a -> Set a -> Maybe Int
lookupIndex x s = if hmMember x s then Just (rank x s) else Nothing

findIndex :: Hashable a => a -> Set a -> Int
findIndex x s = if hmMember x s then rank x s else error "Set.findIndex: element is not in the set"

elemAt :: Int -> Set a -> a
elemAt i s = if i < 0 then error "Set.elemAt: index out of range" else case P.drop i (hmKeys s) of
    [] -> error "Set.elemAt: index out of range"
    (x : _) -> x

deleteAt :: Hashable a => Int -> Set a -> Set a
deleteAt i s = if i < 0 || i >= hmSize s then error "Set.deleteAt: index out of range" else hmDelete (elemAt i s) s

take :: Hashable a => Int -> Set a -> Set a
take n s = fromList (P.take n (hmKeys s))

drop :: Hashable a => Int -> Set a -> Set a
drop n s = fromList (P.drop n (hmKeys s))

splitAt :: Hashable a => Int -> Set a -> (Set a, Set a)
splitAt n s = (take n s, drop n s)

map :: Hashable b => (a -> b) -> Set a -> Set b
map f s = fromList (P.map f (hmKeys s))

mapMonotonic :: Hashable b => (a -> b) -> Set a -> Set b
mapMonotonic f s = map f s

foldr :: (a -> b -> b) -> b -> Set a -> b
foldr f z s = P.foldr f z (hmKeys s)

foldl :: (a -> b -> a) -> a -> Set b -> a
foldl f z s = P.foldl f z (hmKeys s)

foldr' :: (a -> b -> b) -> b -> Set a -> b
foldr' f z s = P.foldl' (\r x -> f x r) z (reverse (hmKeys s))

foldl' :: (a -> b -> a) -> a -> Set b -> a
foldl' f z s = P.foldl' f z (hmKeys s)

fold :: (a -> b -> b) -> b -> Set a -> b
fold f z s = foldr f z s

lookupMin :: Set a -> Maybe a
lookupMin s = headMaybe (hmKeys s)

lookupMax :: Set a -> Maybe a
lookupMax s = headMaybe (reverse (hmKeys s))

findMin :: Set a -> a
findMin s = case hmKeys s of
    [] -> error "Set.findMin: empty set has no minimal element"
    (x : _) -> x

findMax :: Set a -> a
findMax s = case reverse (hmKeys s) of
    [] -> error "Set.findMax: empty set has no maximal element"
    (x : _) -> x

deleteMin :: Hashable a => Set a -> Set a
deleteMin s = case hmKeys s of
    [] -> s
    (x : _) -> hmDelete x s

deleteMax :: Hashable a => Set a -> Set a
deleteMax s = case reverse (hmKeys s) of
    [] -> s
    (x : _) -> hmDelete x s

deleteFindMin :: Hashable a => Set a -> (a, Set a)
deleteFindMin s = case hmKeys s of
    [] -> (error "Set.deleteFindMin: can not return the minimal element of an empty set", s)
    (x : _) -> (x, hmDelete x s)

deleteFindMax :: Hashable a => Set a -> (a, Set a)
deleteFindMax s = case reverse (hmKeys s) of
    [] -> (error "Set.deleteFindMax: can not return the maximal element of an empty set", s)
    (x : _) -> (x, hmDelete x s)

minView :: Hashable a => Set a -> Maybe (a, Set a)
minView s = case hmKeys s of
    [] -> Nothing
    (x : _) -> Just (x, hmDelete x s)

maxView :: Hashable a => Set a -> Maybe (a, Set a)
maxView s = case reverse (hmKeys s) of
    [] -> Nothing
    (x : _) -> Just (x, hmDelete x s)

elems :: Set a -> [a]
elems s = hmKeys s

-- Ascending element order (scalars natively, structural elements by the
-- structural compare).
toList :: Set a -> [a]
toList s = hmKeys s

toAscList :: Set a -> [a]
toAscList s = hmKeys s

toDescList :: Set a -> [a]
toDescList s = reverse (hmKeys s)
