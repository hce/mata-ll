-- Data.Set: ordered sets over the structural-key HashMap machinery.
-- A Set is a type of its own, as in containers: a newtype over a HashMap
-- to Bool (True per present element — NOT to (): the unit value's runtime
-- representation is Lua nil, and a nil table value DELETES its key).
-- Scalar elements key the Lua table directly, structural elements
-- (tuples, lists, Maybe) go through the encoded entries, and toList
-- enumerates in ascending Ord order either way. The newtype costs nothing
-- at run time (a Set IS its map), and it is what lets a Set have
-- containers' instances: Foldable over the ELEMENTS (an alias of `HashMap
-- a Bool` would fold over the `True`s), Show as `fromList [...]`, a
-- Semigroup that is union. The constructor is not exported.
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

newtype Set a = MkSet (HashMap a Bool)

infixl 9 \\

-- containers' instances (Data.Set.Internal). Eq and Ord compare the
-- ascending element lists, the sizes first for Eq; Show is `fromList`
-- of the ascending list, parenthesized as an application; `<>` is union
-- and `mconcat` is unions.
instance Eq a => Eq (Set a) where
    (==) (MkSet a) (MkSet b) = hmSize a == hmSize b && hmKeys a == hmKeys b

instance Ord a => Ord (Set a) where
    compare (MkSet a) (MkSet b) = compare (hmKeys a) (hmKeys b)

instance Show a => Show (Set a) where
    showsPrec d (MkSet s) rest =
        let body = "fromList " <> show (hmKeys s)
        in if d > 10 then "(" <> body <> (")" <> rest) else body <> rest

instance Hashable a => Semigroup (Set a) where
    (<>) a b = union a b
    stimes n x = case compare n 0 of
        LT -> error "stimesIdempotentMonoid: negative multiplier"
        EQ -> empty
        GT -> x

instance Hashable a => Monoid (Set a) where
    mempty = MkSet hmEmpty
    mconcat ss = unions ss

-- Foldable over the elements in ascending order, with the methods
-- containers defines: the folds over the ascending list, `length` the
-- size, `null`, `toList`, `elem` (a walk with `==`: the class gives it an
-- `Eq`, not the key class), `minimum` and `maximum` the first and last
-- element, `sum` and `product` strict left folds. Every other method is
-- the class default.
instance Foldable Set where
    fold (MkSet s) = mconcat (hmKeys s)
    foldMap f (MkSet s) = list_foldMap f (hmKeys s)
    foldr f z (MkSet s) = P.foldr f z (hmKeys s)
    foldl f z (MkSet s) = P.foldl f z (hmKeys s)
    foldr' f z (MkSet s) = P.foldl' (\r x -> f x r) z (reverse (hmKeys s))
    foldl' f z (MkSet s) = P.foldl' f z (hmKeys s)
    toList (MkSet s) = hmKeys s
    null (MkSet s) = hmSize s == 0
    length (MkSet s) = hmSize s
    elem x (MkSet s) = P.elem x (hmKeys s)
    minimum (MkSet s) = case hmKeys s of
        [] -> error "Set.findMin: empty set has no minimal element"
        (x : _) -> x
    maximum (MkSet s) = case reverse (hmKeys s) of
        [] -> error "Set.findMax: empty set has no maximal element"
        (x : _) -> x
    sum (MkSet s) = P.foldl' (\acc x -> acc + x) 0 (hmKeys s)
    product (MkSet s) = P.foldl' (\acc x -> acc * x) 1 (hmKeys s)

-- containers' newtype whose Semigroup is intersection (`deriving (Show,
-- Eq, Ord)` there: the record's derived Show, the set's Eq and Ord).
newtype Intersection a = Intersection { getIntersection :: Set a }
    deriving (Show, Eq, Ord)

instance Hashable a => Semigroup (Intersection a) where
    (<>) (Intersection a) (Intersection b) = Intersection (intersection a b)
    stimes n x = if n <= 0 then error "stimesIdempotent: positive multiplier expected" else x

empty :: Set a
empty = MkSet hmEmpty

singleton :: Hashable a => a -> Set a
singleton x = MkSet (hmInsert x True hmEmpty)

-- One pass over the list into the runtime's map builder: constant stack at
-- any length, like containers' strict fold.
fromList :: Hashable a => [a] -> Set a
fromList xs = MkSet (hmFromList (P.map (\x -> (x, True)) xs))

fromAscList :: Hashable a => [a] -> Set a
fromAscList xs = fromList xs

fromDescList :: Hashable a => [a] -> Set a
fromDescList xs = fromList xs

fromDistinctAscList :: Hashable a => [a] -> Set a
fromDistinctAscList xs = fromList xs

fromDistinctDescList :: Hashable a => [a] -> Set a
fromDistinctDescList xs = fromList xs

insert :: Hashable a => a -> Set a -> Set a
insert x (MkSet s) = MkSet (hmInsert x True s)

delete :: Hashable a => a -> Set a -> Set a
delete x (MkSet s) = MkSet (hmDelete x s)

alterF :: (Hashable a, Functor f) => (Bool -> f Bool) -> a -> Set a -> f (Set a)
alterF f x (MkSet s) = fmap (\b -> if b then MkSet (hmInsert x True s) else MkSet (hmDelete x s)) (f (hmMember x s))

member :: Hashable a => a -> Set a -> Bool
member x (MkSet s) = hmMember x s

notMember :: Hashable a => a -> Set a -> Bool
notMember x (MkSet s) = not (hmMember x s)

-- How many elements of the set are smaller than `x`: its position in the
-- ascending element list of the set with `x` added, where it is recognized
-- by membership in the one-element set of `x` (Data.Map's `rank`).
rank :: Hashable a => a -> HashMap a Bool -> Int
rank x s = count 0 (if hmMember x s then hmKeys s else hmKeys (hmInsert x True s))
  where
    one = hmInsert x True hmEmpty
    count n [] = n
    count n (y : ys) = if hmMember y one then n else (let n' = n + 1 in n' `seq` count n' ys)

hit :: Hashable a => a -> HashMap a Bool -> Int
hit x s = if hmMember x s then 1 else 0

headMaybe :: [a] -> Maybe a
headMaybe [] = Nothing
headMaybe (x : _) = Just x

lookupLT :: Hashable a => a -> Set a -> Maybe a
lookupLT x (MkSet s) = let r = rank x s in if r == 0 then Nothing else headMaybe (P.drop (r - 1) (hmKeys s))

lookupGT :: Hashable a => a -> Set a -> Maybe a
lookupGT x (MkSet s) = headMaybe (P.drop (rank x s + hit x s) (hmKeys s))

lookupLE :: Hashable a => a -> Set a -> Maybe a
lookupLE x (MkSet s) = let r = rank x s + hit x s in if r == 0 then Nothing else headMaybe (P.drop (r - 1) (hmKeys s))

lookupGE :: Hashable a => a -> Set a -> Maybe a
lookupGE x (MkSet s) = headMaybe (P.drop (rank x s) (hmKeys s))

null :: Set a -> Bool
null (MkSet s) = hmSize s == 0

size :: Set a -> Int
size (MkSet s) = hmSize s

isSubsetOf :: Hashable a => Set a -> Set a -> Bool
isSubsetOf (MkSet s1) (MkSet s2) = hmSize s1 <= hmSize s2 && go (hmKeys s1)
  where
    go [] = True
    go (x : xs) = if hmMember x s2 then go xs else False

isProperSubsetOf :: Hashable a => Set a -> Set a -> Bool
isProperSubsetOf s1 s2 = size s1 < size s2 && isSubsetOf s1 s2

disjoint :: Hashable a => Set a -> Set a -> Bool
disjoint (MkSet s1) (MkSet s2) = go (hmKeys s1)
  where
    go [] = True
    go (x : xs) = if hmMember x s2 then False else go xs

-- The elements of s1 inserted into s2 by a strict left fold, one tail
-- call per element.
union :: Hashable a => Set a -> Set a -> Set a
union (MkSet s1) (MkSet s2) = MkSet (P.foldl' (\s x -> hmInsert x True s) s2 (hmKeys s1))

unions :: (Foldable f, Hashable a) => f (Set a) -> Set a
unions ss = P.foldl' union empty ss

-- intersection/difference probe the second set per element (a hash
-- lookup), O(n) overall.
keepIn :: Hashable a => HashMap a Bool -> [a] -> [a]
keepIn _ [] = []
keepIn s (x : xs) = if hmMember x s then x : keepIn s xs else keepIn s xs

dropIn :: Hashable a => HashMap a Bool -> [a] -> [a]
dropIn _ [] = []
dropIn s (x : xs) = if hmMember x s then dropIn s xs else x : dropIn s xs

difference :: Hashable a => Set a -> Set a -> Set a
difference (MkSet s1) (MkSet s2) = fromList (dropIn s2 (hmKeys s1))

(\\) :: Hashable a => Set a -> Set a -> Set a
(\\) s1 s2 = difference s1 s2

intersection :: Hashable a => Set a -> Set a -> Set a
intersection (MkSet s1) (MkSet s2) = fromList (keepIn s2 (hmKeys s1))

symmetricDifference :: Hashable a => Set a -> Set a -> Set a
symmetricDifference (MkSet s1) (MkSet s2) = fromList (dropIn s2 (hmKeys s1) ++ dropIn s1 (hmKeys s2))

cartesianProduct :: (Hashable a, Hashable b) => Set a -> Set b -> Set (a, b)
cartesianProduct (MkSet s1) (MkSet s2) = fromList (concatMap (\x -> P.map (\y -> (x, y)) (hmKeys s2)) (hmKeys s1))

filter :: Hashable a => (a -> Bool) -> Set a -> Set a
filter p (MkSet s) = fromList (P.filter p (hmKeys s))

takeWhileAntitone :: Hashable a => (a -> Bool) -> Set a -> Set a
takeWhileAntitone p (MkSet s) = fromList (takeWhile p (hmKeys s))

dropWhileAntitone :: Hashable a => (a -> Bool) -> Set a -> Set a
dropWhileAntitone p (MkSet s) = fromList (dropWhile p (hmKeys s))

spanAntitone :: Hashable a => (a -> Bool) -> Set a -> (Set a, Set a)
spanAntitone p s = (takeWhileAntitone p s, dropWhileAntitone p s)

partition :: Hashable a => (a -> Bool) -> Set a -> (Set a, Set a)
partition p (MkSet s) = (fromList (pick True), fromList (pick False))
  where
    tagged = P.map (\x -> (p x, x)) (hmKeys s)
    pick want = P.map snd (P.filter (\t -> fst t == want) tagged)

split :: Hashable a => a -> Set a -> (Set a, Set a)
split x (MkSet s) = (fromList (P.take r xs), fromList (P.drop (r + hit x s) xs))
  where
    xs = hmKeys s
    r = rank x s

splitMember :: Hashable a => a -> Set a -> (Set a, Bool, Set a)
splitMember x (MkSet s) = (fromList (P.take r xs), hmMember x s, fromList (P.drop (r + hit x s) xs))
  where
    xs = hmKeys s
    r = rank x s

lookupIndex :: Hashable a => a -> Set a -> Maybe Int
lookupIndex x (MkSet s) = if hmMember x s then Just (rank x s) else Nothing

findIndex :: Hashable a => a -> Set a -> Int
findIndex x (MkSet s) = if hmMember x s then rank x s else error "Set.findIndex: element is not in the set"

elemAt :: Int -> Set a -> a
elemAt i (MkSet s) = if i < 0 then error "Set.elemAt: index out of range" else case P.drop i (hmKeys s) of
    [] -> error "Set.elemAt: index out of range"
    (x : _) -> x

deleteAt :: Hashable a => Int -> Set a -> Set a
deleteAt i (MkSet s) = if i < 0 || i >= hmSize s then error "Set.deleteAt: index out of range" else MkSet (hmDelete (elemAt i (MkSet s)) s)

take :: Hashable a => Int -> Set a -> Set a
take n (MkSet s) = fromList (P.take n (hmKeys s))

drop :: Hashable a => Int -> Set a -> Set a
drop n (MkSet s) = fromList (P.drop n (hmKeys s))

splitAt :: Hashable a => Int -> Set a -> (Set a, Set a)
splitAt n s = (take n s, drop n s)

map :: Hashable b => (a -> b) -> Set a -> Set b
map f (MkSet s) = fromList (P.map f (hmKeys s))

mapMonotonic :: Hashable b => (a -> b) -> Set a -> Set b
mapMonotonic f s = map f s

foldr :: (a -> b -> b) -> b -> Set a -> b
foldr f z (MkSet s) = P.foldr f z (hmKeys s)

foldl :: (a -> b -> a) -> a -> Set b -> a
foldl f z (MkSet s) = P.foldl f z (hmKeys s)

foldr' :: (a -> b -> b) -> b -> Set a -> b
foldr' f z (MkSet s) = P.foldl' (\r x -> f x r) z (reverse (hmKeys s))

foldl' :: (a -> b -> a) -> a -> Set b -> a
foldl' f z (MkSet s) = P.foldl' f z (hmKeys s)

fold :: (a -> b -> b) -> b -> Set a -> b
fold f z s = foldr f z s

lookupMin :: Set a -> Maybe a
lookupMin (MkSet s) = headMaybe (hmKeys s)

lookupMax :: Set a -> Maybe a
lookupMax (MkSet s) = headMaybe (reverse (hmKeys s))

findMin :: Set a -> a
findMin (MkSet s) = case hmKeys s of
    [] -> error "Set.findMin: empty set has no minimal element"
    (x : _) -> x

findMax :: Set a -> a
findMax (MkSet s) = case reverse (hmKeys s) of
    [] -> error "Set.findMax: empty set has no maximal element"
    (x : _) -> x

deleteMin :: Hashable a => Set a -> Set a
deleteMin (MkSet s) = case hmKeys s of
    [] -> MkSet s
    (x : _) -> MkSet (hmDelete x s)

deleteMax :: Hashable a => Set a -> Set a
deleteMax (MkSet s) = case reverse (hmKeys s) of
    [] -> MkSet s
    (x : _) -> MkSet (hmDelete x s)

deleteFindMin :: Hashable a => Set a -> (a, Set a)
deleteFindMin (MkSet s) = case hmKeys s of
    [] -> (error "Set.deleteFindMin: can not return the minimal element of an empty set", MkSet s)
    (x : _) -> (x, MkSet (hmDelete x s))

deleteFindMax :: Hashable a => Set a -> (a, Set a)
deleteFindMax (MkSet s) = case reverse (hmKeys s) of
    [] -> (error "Set.deleteFindMax: can not return the maximal element of an empty set", MkSet s)
    (x : _) -> (x, MkSet (hmDelete x s))

minView :: Hashable a => Set a -> Maybe (a, Set a)
minView (MkSet s) = case hmKeys s of
    [] -> Nothing
    (x : _) -> Just (x, MkSet (hmDelete x s))

maxView :: Hashable a => Set a -> Maybe (a, Set a)
maxView (MkSet s) = case reverse (hmKeys s) of
    [] -> Nothing
    (x : _) -> Just (x, MkSet (hmDelete x s))

elems :: Set a -> [a]
elems (MkSet s) = hmKeys s

-- Ascending element order (scalars natively, structural elements by the
-- structural compare).
toList :: Set a -> [a]
toList (MkSet s) = hmKeys s

toAscList :: Set a -> [a]
toAscList (MkSet s) = hmKeys s

toDescList :: Set a -> [a]
toDescList (MkSet s) = reverse (hmKeys s)
