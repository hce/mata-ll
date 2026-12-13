module Data.List
    ( List
    , (++), head, last, tail, init, uncons, unsnoc, singleton, null, length
    , compareLength
    , map, reverse, intersperse, intercalate, transpose
    , subsequences, permutations
    , foldl, foldl', foldl1, foldl1', foldr, foldr1
    , concat, concatMap, and, or, any, all, sum, product, maximum, minimum
    , scanl, scanl', scanl1, scanr, scanr1
    , mapAccumL, mapAccumR
    , iterate, iterate', repeat, replicate, cycle, unfoldr
    , take, drop, splitAt, takeWhile, dropWhile, dropWhileEnd, span, break
    , stripPrefix, group, inits, tails
    , isPrefixOf, isSuffixOf, isInfixOf, isSubsequenceOf
    , elem, notElem, lookup
    , find, filter, partition
    , (!?), (!!), elemIndex, elemIndices, findIndex, findIndices
    , zip, zip3, zip4, zip5, zip6, zip7
    , zipWith, zipWith3, zipWith4, zipWith5, zipWith6, zipWith7
    , unzip, unzip3, unzip4, unzip5, unzip6, unzip7
    , lines, words, unlines, unwords
    , nub, delete, (\\), union, intersect
    , sort, sortOn, sortBy, insert
    , nubBy, deleteBy, deleteFirstsBy, unionBy, intersectBy, groupBy
    , insertBy, maximumBy, minimumBy
    , genericLength, genericTake, genericDrop, genericSplitAt
    , genericIndex, genericReplicate
    ) where

import Data.Foldable (find, maximumBy, minimumBy)
import Data.Traversable (mapAccumL, mapAccumR)

-- The export list is GHC's Data.List (base 4.22) without `inits1` and
-- `tails1`, whose results are lists of NonEmpty (a type of
-- Data.List.NonEmpty, which mata-ll does not bundle). The list functions
-- of the Prelude are re-exported, as in GHC; the definitions below are
-- GHC.Internal.Data.OldList's and GHC.Internal.List's, clause for clause
-- unless a comment says why not. `List` is GHC's name of the list type.

type List a = [a]

infix 5 \\
infixl 9 !?

uncons :: [a] -> Maybe (a, [a])
uncons [] = Nothing
uncons (x : xs) = Just (x, xs)

-- base's `foldr (\x -> Just . maybe ([], x) (\(~(a, b)) -> (x : a, b)))
-- Nothing`: `Just` as soon as the list is seen to be non-empty, the two
-- parts lazy. Spelled through init and last, which demand the list exactly
-- as that fold's two components do and walk it in constant stack (the
-- fold's second component is a chain of selectors one force deep per
-- element).
unsnoc :: [a] -> Maybe ([a], a)
unsnoc [] = Nothing
unsnoc xs = Just (init xs, last xs)

singleton :: a -> [a]
singleton x = [x]

compareLength :: [a] -> Int -> Ordering
compareLength xs n = if n < 0 then GT else go xs n
  where
    go [] m = if m > 0 then LT else EQ
    go (_ : ys) m = if m > 0 then go ys (m - 1) else GT

-- GHC's definitions: `intersperse` emits the first element and hands the
-- rest to `prependToAll`, which puts the separator before every further
-- element. An `[x]` clause would have to match the TAIL before producing
-- `x`, so `take 1 (intersperse 0 (1 : ⊥))` raised where GHC gives `[1]`.
intersperse :: a -> [a] -> [a]
intersperse _ [] = []
intersperse sep (x:xs) = x : prependToAll sep xs

prependToAll :: a -> [a] -> [a]
prependToAll _ [] = []
prependToAll sep (x:xs) = sep : x : prependToAll sep xs

intercalate :: [a] -> [[a]] -> [a]
intercalate sep xs = concat (intersperse sep xs)

transpose :: [[a]] -> [[a]]
transpose [] = []
transpose ([] : xss) = transpose xss
transpose ((x : xs) : xss) = (x : map fst parts) : transpose (xs : map snd parts)
  where
    parts = nonEmptyParts xss

nonEmptyParts :: [[a]] -> [(a, [a])]
nonEmptyParts [] = []
nonEmptyParts ([] : rest) = nonEmptyParts rest
nonEmptyParts ((h : t) : rest) = (h, t) : nonEmptyParts rest

subsequences :: [a] -> [[a]]
subsequences xs = [] : nonEmptySubsequences xs

nonEmptySubsequences :: [a] -> [[a]]
nonEmptySubsequences [] = []
nonEmptySubsequences (x : xs) = [x] : foldr (\ys r -> ys : (x : ys) : r) [] (nonEmptySubsequences xs)

permutations :: [a] -> [[a]]
permutations xs0 = xs0 : perms xs0 []
  where
    perms [] _ = []
    perms (t : ts) is = foldr interleave (perms ts (t : is)) (permutations is)
      where
        interleave xs r = snd (interleave' (\x -> x) xs r)
        interleave' _ [] r = (ts, r)
        interleave' f (y : ys) r =
            let p = interleave' (\zs -> f (y : zs)) ys r
            in (y : fst p, f (t : y : fst p) : snd p)

foldl1' :: (a -> a -> a) -> [a] -> a
foldl1' _ [] = error "Prelude.foldl1': empty list"
foldl1' f (x : xs) = foldl' f x xs

scanl' :: (b -> a -> b) -> b -> [a] -> [b]
scanl' f q ls = q `seq` (q : (case ls of
    [] -> []
    (x : xs) -> scanl' f (f q x) xs))

iterate' :: (a -> a) -> a -> [a]
iterate' f x = let x' = f x in x' `seq` (x : iterate' f x')

unfoldr :: (b -> Maybe (a, b)) -> b -> [a]
unfoldr f b = case f b of
    Nothing -> []
    Just (a, b2) -> a : unfoldr f b2

dropWhileEnd :: (a -> Bool) -> [a] -> [a]
dropWhileEnd p xs = foldr (\x r -> if p x && null r then [] else x : r) [] xs

stripPrefix :: Eq a => [a] -> [a] -> Maybe [a]
stripPrefix [] ys = Just ys
stripPrefix (x : xs) (y : ys) = if x == y then stripPrefix xs ys else Nothing
stripPrefix _ _ = Nothing

group :: Eq a => [a] -> [[a]]
group xs = groupBy (\x y -> x == y) xs

groupBy :: (a -> a -> Bool) -> [a] -> [[a]]
groupBy _ [] = []
groupBy eq (x:xs) = let sp = span (eq x) xs
                     in (x : fst sp) : groupBy eq (snd sp)

-- The initial segments, shortest first: `[]` before the list is looked
-- at, then one segment per cell reached. Each segment is `take` of the
-- list itself (base keeps a queue; the segments are the same lists and
-- equally lazy), so walking the result does not nest one `map` per
-- element. The segment length is forced as the walk goes: left suspended
-- it would be one pending `+ 1` per cell walked.
inits :: [a] -> [[a]]
inits xs = [] : go 1 xs
  where
    go n ys = case ys of
        [] -> []
        (_ : rest) -> take n xs : (let n' = n + 1 in n' `seq` go n' rest)

tails :: [a] -> [[a]]
tails xs = xs : (case xs of
    [] -> []
    (_ : rest) -> tails rest)

isPrefixOf :: Eq a => [a] -> [a] -> Bool
isPrefixOf [] _ = True
isPrefixOf _ [] = False
isPrefixOf (x : xs) (y : ys) = if x == y then isPrefixOf xs ys else False

-- base's definition: drop from the haystack as many elements as it is
-- longer than the needle, then compare front to back.
isSuffixOf :: Eq a => [a] -> [a] -> Bool
isSuffixOf ns hs = case dropLengthMaybe ns hs of
    Nothing -> False
    Just delta -> ns == dropLength delta hs
  where
    dropLength (_ : xs) (_ : ys) = dropLength xs ys
    dropLength [] ys = ys
    dropLength _ [] = []
    dropLengthMaybe [] r = Just r
    dropLengthMaybe _ [] = Nothing
    dropLengthMaybe (_ : xs) (_ : ys) = dropLengthMaybe xs ys

isInfixOf :: Eq a => [a] -> [a] -> Bool
isInfixOf needle haystack = any (isPrefixOf needle) (tails haystack)

isSubsequenceOf :: Eq a => [a] -> [a] -> Bool
isSubsequenceOf [] _ = True
isSubsequenceOf _ [] = False
isSubsequenceOf a@(x : a') (y : b) = if x == y then isSubsequenceOf a' b else isSubsequenceOf a b

-- GHC's partition is a foldr whose step decides `p x` and passes the
-- other component through lazily (`~(ts, fs)`); each component is then
-- `filter` of the list by the shared decisions. Here the two components
-- are those filters over the list tagged with its decisions (`p` runs once
-- per element and both sides share the result), so each side is walked
-- in constant stack however long a run of elements goes to the other
-- side; the pass-through selector chain of the literal foldr would be
-- forced one nested call per such element. The pair itself is defined
-- exactly when GHC's is: on the list's first cell and its decision.
partition :: (a -> Bool) -> [a] -> ([a], [a])
partition p xs = case tagged of
    [] -> ([], [])
    ((b, _) : _) -> seq b (pick True, pick False)
  where
    tagged = map (\x -> (p x, x)) xs
    pick want = map snd (filter (\t -> fst t == want) tagged)

(!?) :: [a] -> Int -> Maybe a
(!?) xs n = if n < 0 then Nothing else go xs n
  where
    go [] _ = Nothing
    go (y : ys) k = if k == 0 then Just y else go ys (k - 1)

elemIndex :: Eq a => a -> [a] -> Maybe Int
elemIndex x xs = findIndex (\y -> x == y) xs

elemIndices :: Eq a => a -> [a] -> [Int]
elemIndices x xs = findIndices (\y -> x == y) xs

findIndex :: (a -> Bool) -> [a] -> Maybe Int
findIndex p xs = case findIndices p xs of
    [] -> Nothing
    (i : _) -> Just i

findIndices :: (a -> Bool) -> [a] -> [Int]
findIndices p xs = go 0 xs
  where
    go _ [] = []
    go i (y : ys) = let i' = i + 1 in i' `seq` (if p y then i : go i' ys else go i' ys)

zip4 :: [a] -> [b] -> [c] -> [d] -> [(a, b, c, d)]
zip4 as bs cs ds = zipWith4 (\a b c d -> (a, b, c, d)) as bs cs ds

zip5 :: [a] -> [b] -> [c] -> [d] -> [e] -> [(a, b, c, d, e)]
zip5 as bs cs ds es = zipWith5 (\a b c d e -> (a, b, c, d, e)) as bs cs ds es

zip6 :: [a] -> [b] -> [c] -> [d] -> [e] -> [f] -> [(a, b, c, d, e, f)]
zip6 as bs cs ds es fs = zipWith6 (\a b c d e f -> (a, b, c, d, e, f)) as bs cs ds es fs

zip7 :: [a] -> [b] -> [c] -> [d] -> [e] -> [f] -> [g] -> [(a, b, c, d, e, f, g)]
zip7 as bs cs ds es fs gs = zipWith7 (\a b c d e f g -> (a, b, c, d, e, f, g)) as bs cs ds es fs gs

zipWith4 :: (a -> b -> c -> d -> e) -> [a] -> [b] -> [c] -> [d] -> [e]
zipWith4 z (a : as) (b : bs) (c : cs) (d : ds) = z a b c d : zipWith4 z as bs cs ds
zipWith4 _ _ _ _ _ = []

zipWith5 :: (a -> b -> c -> d -> e -> f) -> [a] -> [b] -> [c] -> [d] -> [e] -> [f]
zipWith5 z (a : as) (b : bs) (c : cs) (d : ds) (e : es) = z a b c d e : zipWith5 z as bs cs ds es
zipWith5 _ _ _ _ _ _ = []

zipWith6 :: (a -> b -> c -> d -> e -> f -> g) -> [a] -> [b] -> [c] -> [d] -> [e] -> [f] -> [g]
zipWith6 z (a : as) (b : bs) (c : cs) (d : ds) (e : es) (f : fs) =
    z a b c d e f : zipWith6 z as bs cs ds es fs
zipWith6 _ _ _ _ _ _ _ = []

zipWith7 :: (a -> b -> c -> d -> e -> f -> g -> h) -> [a] -> [b] -> [c] -> [d] -> [e] -> [f] -> [g] -> [h]
zipWith7 z (a : as) (b : bs) (c : cs) (d : ds) (e : es) (f : fs) (g : gs) =
    z a b c d e f g : zipWith7 z as bs cs ds es fs gs
zipWith7 _ _ _ _ _ _ _ _ = []

-- base's definitions, lazy in the unzipped rest like the Prelude's unzip
-- and unzip3: each tail is one step of the fold.
unzip4 :: [(a, b, c, d)] -> ([a], [b], [c], [d])
unzip4 xs = foldr (\(a, b, c, d) r -> (a : s1 r, b : s2 r, c : s3 r, d : s4 r)) ([], [], [], []) xs
  where
    s1 (x, _, _, _) = x
    s2 (_, x, _, _) = x
    s3 (_, _, x, _) = x
    s4 (_, _, _, x) = x

unzip5 :: [(a, b, c, d, e)] -> ([a], [b], [c], [d], [e])
unzip5 xs = foldr (\(a, b, c, d, e) r -> (a : s1 r, b : s2 r, c : s3 r, d : s4 r, e : s5 r)) ([], [], [], [], []) xs
  where
    s1 (x, _, _, _, _) = x
    s2 (_, x, _, _, _) = x
    s3 (_, _, x, _, _) = x
    s4 (_, _, _, x, _) = x
    s5 (_, _, _, _, x) = x

unzip6 :: [(a, b, c, d, e, f)] -> ([a], [b], [c], [d], [e], [f])
unzip6 xs = foldr (\(a, b, c, d, e, f) r -> (a : s1 r, b : s2 r, c : s3 r, d : s4 r, e : s5 r, f : s6 r)) ([], [], [], [], [], []) xs
  where
    s1 (x, _, _, _, _, _) = x
    s2 (_, x, _, _, _, _) = x
    s3 (_, _, x, _, _, _) = x
    s4 (_, _, _, x, _, _) = x
    s5 (_, _, _, _, x, _) = x
    s6 (_, _, _, _, _, x) = x

unzip7 :: [(a, b, c, d, e, f, g)] -> ([a], [b], [c], [d], [e], [f], [g])
unzip7 xs = foldr (\(a, b, c, d, e, f, g) r -> (a : s1 r, b : s2 r, c : s3 r, d : s4 r, e : s5 r, f : s6 r, g : s7 r)) ([], [], [], [], [], [], []) xs
  where
    s1 (x, _, _, _, _, _, _) = x
    s2 (_, x, _, _, _, _, _) = x
    s3 (_, _, x, _, _, _, _) = x
    s4 (_, _, _, x, _, _, _) = x
    s5 (_, _, _, _, x, _, _) = x
    s6 (_, _, _, _, _, x, _) = x
    s7 (_, _, _, _, _, _, x) = x

nub :: Eq a => [a] -> [a]
nub xs = nubBy (\x y -> x == y) xs

-- base's definition: an element is kept unless `eq seen y` holds for an
-- element already kept — the kept element is the FIRST argument — and the
-- kept elements are tried most recent first.
nubBy :: (a -> a -> Bool) -> [a] -> [a]
nubBy eq l = elim l []
  where
    elim [] _ = []
    elim (y : ys) seen = if elemBy y seen then elim ys seen else y : elim ys (y : seen)
    elemBy _ [] = False
    elemBy y (x : xs) = if eq x y then True else elemBy y xs

delete :: Eq a => a -> [a] -> [a]
delete x ys = deleteBy (\a b -> a == b) x ys

deleteBy :: (a -> a -> Bool) -> a -> [a] -> [a]
deleteBy _ _ [] = []
deleteBy eq x (y : ys) = if eq x y then ys else y : deleteBy eq x ys

deleteFirstsBy :: (a -> a -> Bool) -> [a] -> [a] -> [a]
deleteFirstsBy eq xs ys = foldl (\acc y -> deleteBy eq y acc) xs ys

(\\) :: Eq a => [a] -> [a] -> [a]
(\\) xs ys = foldl (\acc y -> delete y acc) xs ys

union :: Eq a => [a] -> [a] -> [a]
union xs ys = unionBy (\a b -> a == b) xs ys

unionBy :: (a -> a -> Bool) -> [a] -> [a] -> [a]
unionBy eq xs ys = xs ++ foldl (\acc x -> deleteBy eq x acc) (nubBy eq ys) xs

intersect :: Eq a => [a] -> [a] -> [a]
intersect xs ys = intersectBy (\a b -> a == b) xs ys

intersectBy :: (a -> a -> Bool) -> [a] -> [a] -> [a]
intersectBy _ [] _ = []
intersectBy _ _ [] = []
intersectBy eq xs ys = filter (\x -> any (eq x) ys) xs

insert :: Ord a => a -> [a] -> [a]
insert e ls = insertBy compare e ls

insertBy :: (a -> a -> Ordering) -> a -> [a] -> [a]
insertBy _ x [] = [x]
insertBy cmp x ys@(y : ys') = case cmp x y of
    GT -> y : insertBy cmp x ys'
    _ -> x : ys

-- base's decorate-sort-undecorate: `f` runs once per element, and the key
-- is forced when the pair is built.
sortOn :: Ord b => (a -> b) -> [a] -> [a]
sortOn f xs = map snd (sortBy (\p q -> compare (fst p) (fst q)) (map (\x -> let y = f x in y `seq` (y, x)) xs))

-- base's `genericLength (_ : l) = 1 + genericLength l` is a right-nested
-- sum; this is the same sum accumulated from the left with every partial
-- sum forced (what base's own rewrite rules make of it at Int and
-- Integer), in constant stack. The two agree for every Num whose `+` is
-- strict and associative with `fromInteger`'s literals.
genericLength :: Num i => [a] -> i
genericLength xs = foldl' (\n _ -> n + 1) 0 xs

genericTake :: Integral i => i -> [a] -> [a]
genericTake n xs = if n <= 0 then [] else case xs of
    [] -> []
    (y : ys) -> y : genericTake (n - 1) ys

genericDrop :: Integral i => i -> [a] -> [a]
genericDrop n xs = if n <= 0 then xs else case xs of
    [] -> []
    (_ : ys) -> genericDrop (n - 1) ys

genericSplitAt :: Integral i => i -> [a] -> ([a], [a])
genericSplitAt n xs = if n <= 0 then ([], xs) else case xs of
    [] -> ([], [])
    (y : ys) -> let r = genericSplitAt (n - 1) ys in (y : fst r, snd r)

genericIndex :: Integral i => [a] -> i -> a
genericIndex [] _ = error "List.genericIndex: index too large."
genericIndex (x : xs) n =
    if n == 0 then x
    else if n > 0 then genericIndex xs (n - 1)
    else error "List.genericIndex: negative argument."

genericReplicate :: Integral i => i -> a -> [a]
genericReplicate n x = genericTake n (repeat x)
