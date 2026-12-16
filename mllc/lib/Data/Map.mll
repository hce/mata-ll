module Data.Map
    ( Map
    , empty, singleton, fromSet
    , fromList, fromListWith, fromListWithKey
    , fromAscList, fromAscListWith, fromAscListWithKey, fromDistinctAscList
    , fromDescList, fromDescListWith, fromDescListWithKey, fromDistinctDescList
    , insert, insertWith, insertWithKey, insertLookupWithKey
    , delete, adjust, adjustWithKey, update, updateWithKey, updateLookupWithKey
    , alter, alterF
    , lookup, (!?), (!), findWithDefault, member, notMember
    , lookupLT, lookupGT, lookupLE, lookupGE
    , null, size
    , union, unionWith, unionWithKey, unions, unionsWith
    , difference, (\\), differenceWith, differenceWithKey
    , intersection, intersectionWith, intersectionWithKey
    , symmetricDifference, disjoint, compose, mergeWithKey
    , map, mapWithKey, traverseWithKey, traverseMaybeWithKey
    , mapAccum, mapAccumWithKey, mapAccumRWithKey
    , mapKeys, mapKeysWith, mapKeysMonotonic
    , foldr, foldl, foldrWithKey, foldlWithKey, foldMapWithKey
    , foldr', foldl', foldrWithKey', foldlWithKey'
    , elems, keys, assocs, keysSet
    , toList, toAscList, toDescList
    , filter, filterKeys, filterWithKey, restrictKeys, withoutKeys
    , partition, partitionWithKey
    , takeWhileAntitone, dropWhileAntitone, spanAntitone
    , mapMaybe, mapMaybeWithKey, mapEither, mapEitherWithKey
    , split, splitLookup
    , isSubmapOf, isSubmapOfBy, isProperSubmapOf, isProperSubmapOfBy
    , lookupIndex, findIndex, elemAt, updateAt, deleteAt, take, drop, splitAt
    , lookupMin, lookupMax, findMin, findMax
    , deleteMin, deleteMax, deleteFindMin, deleteFindMax
    , updateMin, updateMax, updateMinWithKey, updateMaxWithKey
    , minView, maxView, minViewWithKey, maxViewWithKey
    ) where

import Prelude
import qualified Prelude as P
import Data.Set (Set)
import qualified Data.Set as S

-- Data.Map over the HashMap primitive: the export list is containers'
-- Data.Map (containers 0.8, the lazy API) without argSet/fromArgSet (they
-- need Data.Semigroup's Arg), and without splitRoot and valid (they expose
-- and check the balanced tree, which this map does not have).
--
-- Import this module `qualified`, as in Haskell — the type may come in
-- unqualified alongside:
--     import Data.Map (Map)
--     import qualified Data.Map as M
-- Many names here (map, filter, foldr, null, lookup, take, ...) share a
-- name with the Prelude at another type, as they do in containers.
--
-- Three things differ from containers, all recorded in HASKDIFF:
--   * the key class is Hashable where containers has Ord (the scalars,
--     and tuples, lists and Maybe of them), and a function that builds a
--     map needs it even where containers needs no constraint at all
--     (`map`, `filter`, `take`, ...): building needs the key's encoder,
--     which is the class's evidence;
--   * every operation is a hash lookup or a pass over the ascending entry
--     list (`hmToList` sorts): the results are containers', the costs are
--     not;
--   * what a build does with a value (whether it is forced) is the
--     primitive's, the same for every function here.
-- The ordered operations (lookupLT, split, lookupIndex, ...) need no Ord:
-- the map's own ascending enumeration is the order, and a key is found in
-- it by membership in a one-key map.

-- (The synonym is of the constructor itself, so that `Map k` — the type
-- a class over containers sees a map at — is a type one can write.)
type Map = HashMap

infixl 9 !, !?, \\

empty :: Map k v
empty = hmEmpty

singleton :: Hashable k => k -> v -> Map k v
singleton k v = hmInsert k v hmEmpty

fromSet :: Hashable k => (k -> a) -> Set k -> Map k a
fromSet f s = hmFromList (P.map (\k -> (k, f k)) (S.toAscList s))

fromList :: Hashable k => [(k, v)] -> Map k v
fromList kvs = hmFromList kvs

fromListWith :: Hashable k => (a -> a -> a) -> [(k, a)] -> Map k a
fromListWith f xs = P.foldl' (\t (k, x) -> insertWith f k x t) hmEmpty xs

fromListWithKey :: Hashable k => (k -> a -> a -> a) -> [(k, a)] -> Map k a
fromListWithKey f xs = P.foldl' (\t (k, x) -> insertWithKey f k x t) hmEmpty xs

fromAscList :: Hashable k => [(k, a)] -> Map k a
fromAscList xs = hmFromList xs

fromAscListWith :: Hashable k => (a -> a -> a) -> [(k, a)] -> Map k a
fromAscListWith f xs = fromListWith f xs

fromAscListWithKey :: Hashable k => (k -> a -> a -> a) -> [(k, a)] -> Map k a
fromAscListWithKey f xs = fromListWithKey f xs

fromDistinctAscList :: Hashable k => [(k, a)] -> Map k a
fromDistinctAscList xs = hmFromList xs

fromDescList :: Hashable k => [(k, a)] -> Map k a
fromDescList xs = hmFromList xs

fromDescListWith :: Hashable k => (a -> a -> a) -> [(k, a)] -> Map k a
fromDescListWith f xs = fromListWith f xs

fromDescListWithKey :: Hashable k => (k -> a -> a -> a) -> [(k, a)] -> Map k a
fromDescListWithKey f xs = fromListWithKey f xs

fromDistinctDescList :: Hashable k => [(k, a)] -> Map k a
fromDistinctDescList xs = hmFromList xs

insert :: Hashable k => k -> v -> Map k v -> Map k v
insert k v m = hmInsert k v m

insertWith :: Hashable k => (v -> v -> v) -> k -> v -> Map k v -> Map k v
insertWith f k v m = case hmLookup k m of
    Nothing  -> hmInsert k v m
    Just old -> hmInsert k (f v old) m

insertWithKey :: Hashable k => (k -> a -> a -> a) -> k -> a -> Map k a -> Map k a
insertWithKey f k v m = case hmLookup k m of
    Nothing  -> hmInsert k v m
    Just old -> hmInsert k (f k v old) m

insertLookupWithKey :: Hashable k => (k -> a -> a -> a) -> k -> a -> Map k a -> (Maybe a, Map k a)
insertLookupWithKey f k v m = (hmLookup k m, insertWithKey f k v m)

delete :: Hashable k => k -> Map k v -> Map k v
delete k m = hmDelete k m

adjust :: Hashable k => (v -> v) -> k -> Map k v -> Map k v
adjust f k m = case hmLookup k m of
    Nothing -> m
    Just v  -> hmInsert k (f v) m

adjustWithKey :: Hashable k => (k -> a -> a) -> k -> Map k a -> Map k a
adjustWithKey f k m = adjust (f k) k m

update :: Hashable k => (a -> Maybe a) -> k -> Map k a -> Map k a
update f k m = updateWithKey (\_ x -> f x) k m

updateWithKey :: Hashable k => (k -> a -> Maybe a) -> k -> Map k a -> Map k a
updateWithKey f k m = case hmLookup k m of
    Nothing -> m
    Just x -> case f k x of
        Nothing -> hmDelete k m
        Just y -> hmInsert k y m

-- containers: the value returned is the NEW one when the key was updated
-- and the ORIGINAL one when it was deleted.
updateLookupWithKey :: Hashable k => (k -> a -> Maybe a) -> k -> Map k a -> (Maybe a, Map k a)
updateLookupWithKey f k m = case hmLookup k m of
    Nothing -> (Nothing, m)
    Just x -> case f k x of
        Nothing -> (Just x, hmDelete k m)
        Just y -> (Just y, hmInsert k y m)

alter :: Hashable k => (Maybe a -> Maybe a) -> k -> Map k a -> Map k a
alter f k m = case f (hmLookup k m) of
    Nothing -> hmDelete k m
    Just v -> hmInsert k v m

alterF :: (Hashable k, Functor f) => (Maybe a -> f (Maybe a)) -> k -> Map k a -> f (Map k a)
alterF f k m = fmap (\r -> case r of
    Nothing -> hmDelete k m
    Just v -> hmInsert k v m) (f (hmLookup k m))

lookup :: Hashable k => k -> Map k v -> Maybe v
lookup k m = hmLookup k m

(!?) :: Hashable k => Map k a -> k -> Maybe a
(!?) m k = hmLookup k m

(!) :: Hashable k => Map k a -> k -> a
(!) m k = case hmLookup k m of
    Nothing -> error "Map.!: given key is not an element in the map"
    Just v -> v

findWithDefault :: Hashable k => v -> k -> Map k v -> v
findWithDefault d k m = case hmLookup k m of
    Nothing -> d
    Just v  -> v

member :: Hashable k => k -> Map k v -> Bool
member k m = hmMember k m

notMember :: Hashable k => k -> Map k a -> Bool
notMember k m = not (hmMember k m)

-- How many keys of the map are smaller than `k`: the position of `k` in
-- the ascending key list of the map with `k` added. The key is recognized
-- in that list by membership in the one-key map of `k`, so the key type's
-- order and equality are exactly the ones the map itself enumerates and
-- looks up by.
rank :: Hashable k => k -> Map k a -> Int
rank k m = count 0 ks
  where
    one = hmInsert k True hmEmpty
    ks = if hmMember k m
         then hmKeys m
         else hmKeys (hmInsert k True (hmFromList (P.map (\x -> (x, True)) (hmKeys m))))
    count n [] = n
    count n (x : xs) = if hmMember x one then n else (let n' = n + 1 in n' `seq` count n' xs)

hit :: Hashable k => k -> Map k a -> Int
hit k m = if hmMember k m then 1 else 0

headMaybe :: [a] -> Maybe a
headMaybe [] = Nothing
headMaybe (x : _) = Just x

lookupLT :: Hashable k => k -> Map k v -> Maybe (k, v)
lookupLT k m = let r = rank k m in if r == 0 then Nothing else headMaybe (P.drop (r - 1) (hmToList m))

lookupGT :: Hashable k => k -> Map k v -> Maybe (k, v)
lookupGT k m = headMaybe (P.drop (rank k m + hit k m) (hmToList m))

lookupLE :: Hashable k => k -> Map k v -> Maybe (k, v)
lookupLE k m = let r = rank k m + hit k m in if r == 0 then Nothing else headMaybe (P.drop (r - 1) (hmToList m))

lookupGE :: Hashable k => k -> Map k v -> Maybe (k, v)
lookupGE k m = headMaybe (P.drop (rank k m) (hmToList m))

null :: Map k v -> Bool
null m = hmSize m == 0

size :: Map k v -> Int
size = hmSize

-- The entries of a list whose keys are, or are not, keys of a map: one
-- hash lookup per entry.
keepIn :: Hashable k => Map k b -> [(k, a)] -> [(k, a)]
keepIn _ [] = []
keepIn m ((k, v) : rest) = if hmMember k m then (k, v) : keepIn m rest else keepIn m rest

dropIn :: Hashable k => Map k b -> [(k, a)] -> [(k, a)]
dropIn _ [] = []
dropIn m ((k, v) : rest) = if hmMember k m then dropIn m rest else (k, v) : dropIn m rest

union :: Hashable k => Map k v -> Map k v -> Map k v
union m1 m2 = hmFromList (hmToList m2 ++ hmToList m1)

unionWith :: Hashable k => (a -> a -> a) -> Map k a -> Map k a -> Map k a
unionWith f m1 m2 = unionWithKey (\_ x y -> f x y) m1 m2

unionWithKey :: Hashable k => (k -> a -> a -> a) -> Map k a -> Map k a -> Map k a
unionWithKey f m1 m2 = hmFromList (P.map both (hmToList m1) ++ dropIn m1 (hmToList m2))
  where
    both (k, x) = case hmLookup k m2 of
        Nothing -> (k, x)
        Just y -> (k, f k x y)

unions :: (Foldable f, Hashable k) => f (Map k a) -> Map k a
unions ms = P.foldl' union hmEmpty ms

unionsWith :: (Foldable f, Hashable k) => (a -> a -> a) -> f (Map k a) -> Map k a
unionsWith f ms = P.foldl' (unionWith f) hmEmpty ms

-- intersection/difference probe the SECOND map directly (a hash lookup)
-- per entry of the first — O(n) overall. Only the second map's KEYS
-- matter, so its value type is free, as in containers.
difference :: Hashable k => Map k a -> Map k b -> Map k a
difference m1 m2 = hmFromList (dropIn m2 (hmToList m1))

(\\) :: Hashable k => Map k a -> Map k b -> Map k a
(\\) m1 m2 = difference m1 m2

differenceWith :: Hashable k => (a -> b -> Maybe a) -> Map k a -> Map k b -> Map k a
differenceWith f m1 m2 = differenceWithKey (\_ x y -> f x y) m1 m2

differenceWithKey :: Hashable k => (k -> a -> b -> Maybe a) -> Map k a -> Map k b -> Map k a
differenceWithKey f m1 m2 = hmFromList (go (hmToList m1))
  where
    go [] = []
    go ((k, x) : rest) = case hmLookup k m2 of
        Nothing -> (k, x) : go rest
        Just y -> case f k x y of
            Nothing -> go rest
            Just z -> (k, z) : go rest

intersection :: Hashable k => Map k a -> Map k b -> Map k a
intersection m1 m2 = hmFromList (keepIn m2 (hmToList m1))

intersectionWith :: Hashable k => (a -> b -> c) -> Map k a -> Map k b -> Map k c
intersectionWith f m1 m2 = intersectionWithKey (\_ x y -> f x y) m1 m2

intersectionWithKey :: Hashable k => (k -> a -> b -> c) -> Map k a -> Map k b -> Map k c
intersectionWithKey f m1 m2 = hmFromList (go (hmToList m1))
  where
    go [] = []
    go ((k, x) : rest) = case hmLookup k m2 of
        Nothing -> go rest
        Just y -> (k, f k x y) : go rest

symmetricDifference :: Hashable k => Map k a -> Map k a -> Map k a
symmetricDifference m1 m2 = hmFromList (dropIn m2 (hmToList m1) ++ dropIn m1 (hmToList m2))

disjoint :: Hashable k => Map k a -> Map k b -> Bool
disjoint m1 m2 = go (hmKeys m1)
  where
    go [] = True
    go (k : ks) = if hmMember k m2 then False else go ks

compose :: (Hashable a, Hashable b) => Map b c -> Map a b -> Map a c
compose bc ab = if hmSize bc == 0 then hmEmpty else mapMaybe (\b -> hmLookup b bc) ab

-- containers' contract: the keys of both maps go through `f`, the keys of
-- the first map only through `g1` and those of the second only through
-- `g2`, each given as a whole map; the three results have no key in
-- common.
mergeWithKey :: Hashable k => (k -> a -> b -> Maybe c) -> (Map k a -> Map k c) -> (Map k b -> Map k c) -> Map k a -> Map k b -> Map k c
mergeWithKey f g1 g2 m1 m2 =
    hmFromList (go (hmToList m1) ++ hmToList (g1 (difference m1 m2)) ++ hmToList (g2 (difference m2 m1)))
  where
    go [] = []
    go ((k, x) : rest) = case hmLookup k m2 of
        Nothing -> go rest
        Just y -> case f k x y of
            Nothing -> go rest
            Just z -> (k, z) : go rest

map :: Hashable k => (v -> w) -> Map k v -> Map k w
map f m = hmFromList (P.map (\(k, v) -> (k, f v)) (hmToList m))

mapWithKey :: Hashable k => (k -> a -> b) -> Map k a -> Map k b
mapWithKey f m = hmFromList (P.map (\(k, v) -> (k, f k v)) (hmToList m))

traverseWithKey :: (Hashable k, Applicative t) => (k -> a -> t b) -> Map k a -> t (Map k b)
traverseWithKey f m = fmap hmFromList (traverse (\(k, v) -> fmap (\b -> (k, b)) (f k v)) (hmToList m))

traverseMaybeWithKey :: (Hashable k, Applicative f) => (k -> a -> f (Maybe b)) -> Map k a -> f (Map k b)
traverseMaybeWithKey f m = fmap (\ps -> hmFromList (justs ps)) (traverse (\(k, v) -> fmap (\b -> (k, b)) (f k v)) (hmToList m))
  where
    justs [] = []
    justs ((k, r) : rest) = case r of
        Nothing -> justs rest
        Just b -> (k, b) : justs rest

mapAccum :: Hashable k => (a -> b -> (a, c)) -> a -> Map k b -> (a, Map k c)
mapAccum f a m = mapAccumWithKey (\a' _ x -> f a' x) a m

mapAccumWithKey :: Hashable k => (a -> k -> b -> (a, c)) -> a -> Map k b -> (a, Map k c)
mapAccumWithKey f a m = accumulate f a (hmToList m)

mapAccumRWithKey :: Hashable k => (a -> k -> b -> (a, c)) -> a -> Map k b -> (a, Map k c)
mapAccumRWithKey f a m = accumulate f a (reverse (hmToList m))

accumulate :: Hashable k => (a -> k -> b -> (a, c)) -> a -> [(k, b)] -> (a, Map k c)
accumulate f a0 es = go [] a0 es
  where
    go acc a [] = (a, hmFromList acc)
    go acc a ((k, x) : rest) = case f a k x of
        (a', y) -> go ((k, y) : acc) a' rest

-- When two keys map to one, the value of the GREATEST original key stays
-- (the entries are taken in ascending order and a later one replaces an
-- earlier one).
mapKeys :: Hashable k2 => (k1 -> k2) -> Map k1 a -> Map k2 a
mapKeys f m = hmFromList (P.map (\(k, v) -> (f k, v)) (hmToList m))

mapKeysWith :: Hashable k2 => (a -> a -> a) -> (k1 -> k2) -> Map k1 a -> Map k2 a
mapKeysWith c f m = fromListWith c (P.map (\(k, v) -> (f k, v)) (hmToList m))

mapKeysMonotonic :: Hashable k2 => (k1 -> k2) -> Map k1 a -> Map k2 a
mapKeysMonotonic f m = mapKeys f m

foldr :: (a -> b -> b) -> b -> Map k a -> b
foldr f z m = P.foldr f z (hmValues m)

foldl :: (a -> b -> a) -> a -> Map k b -> a
foldl f z m = P.foldl f z (hmValues m)

foldrWithKey :: (k -> v -> b -> b) -> b -> Map k v -> b
foldrWithKey f z m = P.foldr (\(k, v) r -> f k v r) z (hmToList m)

foldlWithKey :: (b -> k -> v -> b) -> b -> Map k v -> b
foldlWithKey f z m = P.foldl (\r (k, v) -> f r k v) z (hmToList m)

foldMapWithKey :: Monoid m => (k -> a -> m) -> Map k a -> m
foldMapWithKey f m = mconcat (P.map (\(k, v) -> f k v) (hmToList m))

foldr' :: (a -> b -> b) -> b -> Map k a -> b
foldr' f z m = P.foldl' (\r x -> f x r) z (reverse (hmValues m))

foldl' :: (a -> b -> a) -> a -> Map k b -> a
foldl' f z m = P.foldl' f z (hmValues m)

foldrWithKey' :: (k -> a -> b -> b) -> b -> Map k a -> b
foldrWithKey' f z m = P.foldl' (\r (k, v) -> f k v r) z (reverse (hmToList m))

foldlWithKey' :: (a -> k -> b -> a) -> a -> Map k b -> a
foldlWithKey' f z m = P.foldl' (\r (k, v) -> f r k v) z (hmToList m)

elems :: Map k v -> [v]
elems m = hmValues m

keys :: Map k v -> [k]
keys m = hmKeys m

assocs :: Map k a -> [(k, a)]
assocs m = hmToList m

keysSet :: Hashable k => Map k a -> Set k
keysSet m = S.fromDistinctAscList (hmKeys m)

toList :: Map k v -> [(k, v)]
toList m = hmToList m

toAscList :: Map k a -> [(k, a)]
toAscList m = hmToList m

toDescList :: Map k a -> [(k, a)]
toDescList m = reverse (hmToList m)

filter :: Hashable k => (v -> Bool) -> Map k v -> Map k v
filter p m = hmFromList (P.filter (\(_, v) -> p v) (hmToList m))

filterKeys :: Hashable k => (k -> Bool) -> Map k a -> Map k a
filterKeys p m = hmFromList (P.filter (\(k, _) -> p k) (hmToList m))

filterWithKey :: Hashable k => (k -> a -> Bool) -> Map k a -> Map k a
filterWithKey p m = hmFromList (P.filter (\(k, v) -> p k v) (hmToList m))

restrictKeys :: Hashable k => Map k a -> Set k -> Map k a
restrictKeys m s = hmFromList (P.filter (\(k, _) -> S.member k s) (hmToList m))

withoutKeys :: Hashable k => Map k a -> Set k -> Map k a
withoutKeys m s = hmFromList (P.filter (\(k, _) -> S.notMember k s) (hmToList m))

partition :: Hashable k => (a -> Bool) -> Map k a -> (Map k a, Map k a)
partition p m = partitionWithKey (\_ v -> p v) m

partitionWithKey :: Hashable k => (k -> a -> Bool) -> Map k a -> (Map k a, Map k a)
partitionWithKey p m = (hmFromList (pick True), hmFromList (pick False))
  where
    tagged = P.map (\(k, v) -> (p k v, (k, v))) (hmToList m)
    pick want = P.map snd (P.filter (\t -> fst t == want) tagged)

takeWhileAntitone :: Hashable k => (k -> Bool) -> Map k a -> Map k a
takeWhileAntitone p m = hmFromList (takeWhile (\(k, _) -> p k) (hmToList m))

dropWhileAntitone :: Hashable k => (k -> Bool) -> Map k a -> Map k a
dropWhileAntitone p m = hmFromList (dropWhile (\(k, _) -> p k) (hmToList m))

spanAntitone :: Hashable k => (k -> Bool) -> Map k a -> (Map k a, Map k a)
spanAntitone p m = (takeWhileAntitone p m, dropWhileAntitone p m)

mapMaybe :: Hashable k => (a -> Maybe b) -> Map k a -> Map k b
mapMaybe f m = mapMaybeWithKey (\_ x -> f x) m

mapMaybeWithKey :: Hashable k => (k -> a -> Maybe b) -> Map k a -> Map k b
mapMaybeWithKey f m = hmFromList (go (hmToList m))
  where
    go [] = []
    go ((k, x) : rest) = case f k x of
        Nothing -> go rest
        Just y -> (k, y) : go rest

mapEither :: Hashable k => (a -> Either b c) -> Map k a -> (Map k b, Map k c)
mapEither f m = mapEitherWithKey (\_ x -> f x) m

mapEitherWithKey :: Hashable k => (k -> a -> Either b c) -> Map k a -> (Map k b, Map k c)
mapEitherWithKey f m = (hmFromList (lefts tagged), hmFromList (rights tagged))
  where
    tagged = P.map (\(k, x) -> (k, f k x)) (hmToList m)
    lefts [] = []
    lefts ((k, r) : rest) = case r of
        Left b -> (k, b) : lefts rest
        Right _ -> lefts rest
    rights [] = []
    rights ((k, r) : rest) = case r of
        Left _ -> rights rest
        Right c -> (k, c) : rights rest

split :: Hashable k => k -> Map k a -> (Map k a, Map k a)
split k m = (hmFromList (P.take r es), hmFromList (P.drop (r + hit k m) es))
  where
    es = hmToList m
    r = rank k m

splitLookup :: Hashable k => k -> Map k a -> (Map k a, Maybe a, Map k a)
splitLookup k m = (hmFromList (P.take r es), hmLookup k m, hmFromList (P.drop (r + hit k m) es))
  where
    es = hmToList m
    r = rank k m

isSubmapOf :: (Hashable k, Eq a) => Map k a -> Map k a -> Bool
isSubmapOf m1 m2 = isSubmapOfBy (\x y -> x == y) m1 m2

isSubmapOfBy :: Hashable k => (a -> b -> Bool) -> Map k a -> Map k b -> Bool
isSubmapOfBy f m1 m2 = hmSize m1 <= hmSize m2 && go (hmToList m1)
  where
    go [] = True
    go ((k, x) : rest) = case hmLookup k m2 of
        Nothing -> False
        Just y -> if f x y then go rest else False

isProperSubmapOf :: (Hashable k, Eq a) => Map k a -> Map k a -> Bool
isProperSubmapOf m1 m2 = isProperSubmapOfBy (\x y -> x == y) m1 m2

isProperSubmapOfBy :: Hashable k => (a -> b -> Bool) -> Map k a -> Map k b -> Bool
isProperSubmapOfBy f m1 m2 = hmSize m1 < hmSize m2 && isSubmapOfBy f m1 m2

lookupIndex :: Hashable k => k -> Map k a -> Maybe Int
lookupIndex k m = if hmMember k m then Just (rank k m) else Nothing

findIndex :: Hashable k => k -> Map k a -> Int
findIndex k m = if hmMember k m then rank k m else error "Map.findIndex: element is not in the map"

elemAt :: Int -> Map k a -> (k, a)
elemAt i m = if i < 0 then error "Map.elemAt: index out of range" else case P.drop i (hmToList m) of
    [] -> error "Map.elemAt: index out of range"
    (e : _) -> e

updateAt :: Hashable k => (k -> a -> Maybe a) -> Int -> Map k a -> Map k a
updateAt f i m = if i < 0 || i >= hmSize m then error "Map.updateAt: index out of range" else case elemAt i m of
    (k, x) -> case f k x of
        Nothing -> hmDelete k m
        Just y -> hmInsert k y m

deleteAt :: Hashable k => Int -> Map k a -> Map k a
deleteAt i m = if i < 0 || i >= hmSize m then error "Map.deleteAt: index out of range" else hmDelete (fst (elemAt i m)) m

take :: Hashable k => Int -> Map k a -> Map k a
take n m = hmFromList (P.take n (hmToList m))

drop :: Hashable k => Int -> Map k a -> Map k a
drop n m = hmFromList (P.drop n (hmToList m))

splitAt :: Hashable k => Int -> Map k a -> (Map k a, Map k a)
splitAt n m = (take n m, drop n m)

lookupMin :: Map k a -> Maybe (k, a)
lookupMin m = headMaybe (hmToList m)

lookupMax :: Map k a -> Maybe (k, a)
lookupMax m = headMaybe (reverse (hmToList m))

findMin :: Map k a -> (k, a)
findMin m = case hmToList m of
    [] -> error "Map.findMin: empty map has no minimal element"
    (e : _) -> e

findMax :: Map k a -> (k, a)
findMax m = case reverse (hmToList m) of
    [] -> error "Map.findMax: empty map has no maximal element"
    (e : _) -> e

deleteMin :: Hashable k => Map k a -> Map k a
deleteMin m = case hmKeys m of
    [] -> m
    (k : _) -> hmDelete k m

deleteMax :: Hashable k => Map k a -> Map k a
deleteMax m = case reverse (hmKeys m) of
    [] -> m
    (k : _) -> hmDelete k m

deleteFindMin :: Hashable k => Map k a -> ((k, a), Map k a)
deleteFindMin m = case hmToList m of
    [] -> (error "Map.deleteFindMin: can not return the minimal element of an empty map", m)
    (e : _) -> (e, hmDelete (fst e) m)

deleteFindMax :: Hashable k => Map k a -> ((k, a), Map k a)
deleteFindMax m = case reverse (hmToList m) of
    [] -> (error "Map.deleteFindMax: can not return the maximal element of an empty map", m)
    (e : _) -> (e, hmDelete (fst e) m)

updateMin :: Hashable k => (a -> Maybe a) -> Map k a -> Map k a
updateMin f m = updateMinWithKey (\_ x -> f x) m

updateMax :: Hashable k => (a -> Maybe a) -> Map k a -> Map k a
updateMax f m = updateMaxWithKey (\_ x -> f x) m

updateMinWithKey :: Hashable k => (k -> a -> Maybe a) -> Map k a -> Map k a
updateMinWithKey f m = case hmToList m of
    [] -> m
    ((k, _) : _) -> updateWithKey f k m

updateMaxWithKey :: Hashable k => (k -> a -> Maybe a) -> Map k a -> Map k a
updateMaxWithKey f m = case reverse (hmToList m) of
    [] -> m
    ((k, _) : _) -> updateWithKey f k m

minView :: Hashable k => Map k a -> Maybe (a, Map k a)
minView m = case hmToList m of
    [] -> Nothing
    ((k, x) : _) -> Just (x, hmDelete k m)

maxView :: Hashable k => Map k a -> Maybe (a, Map k a)
maxView m = case reverse (hmToList m) of
    [] -> Nothing
    ((k, x) : _) -> Just (x, hmDelete k m)

minViewWithKey :: Hashable k => Map k a -> Maybe ((k, a), Map k a)
minViewWithKey m = case hmToList m of
    [] -> Nothing
    (e : _) -> Just (e, hmDelete (fst e) m)

maxViewWithKey :: Hashable k => Map k a -> Maybe ((k, a), Map k a)
maxViewWithKey m = case reverse (hmToList m) of
    [] -> Nothing
    (e : _) -> Just (e, hmDelete (fst e) m)
