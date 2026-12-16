-- MLL Prelude
-- This module is auto-imported into every MLL program.

-- FFI primitives
putStrLn :: String -> LuaIO "print" ()
putStr :: String -> LuaIO "io.write" ()
sqrt :: Number -> LuaPure "math.sqrt" Number

-- Console input, GHC-style. Reads one line from stdin WITHOUT the trailing
-- newline (io.read's default "l" format already strips it, matching GHC's
-- getLine). ffi_getLine is the raw internal binding: at end of input
-- io.read() returns nil, which LuaTry surfaces as Left rather than letting
-- a nil String escape. getLine turns that Left into a clean, catchable
-- error — mata-ll's analog of GHC's getLine throwing an isEOFError
-- exception (catch it with try/catch).
ffi_getLine :: LuaTry "io.read" (Either String String)

getLine :: IO String
getLine = do
    r <- ffi_getLine
    case r of
        Left _  -> error "Prelude.getLine: end of input"
        Right s -> pure s

-- Process control
data ExitValue = Normal | Err Int

-- Testing
assert :: Bool -> String -> IO ()
assert True _ = putStrLn "."
assert False msg = error msg

-- Common data types
data Any = AnyString String | AnyInt Int | AnyNumber Number | AnyBool Bool | AnyNull

data Either a b = Left a | Right b
    deriving (Show, Eq, Ord)

data Ordering = LT | EQ | GT
    deriving (Show, Eq, Ord, Enum, Bounded)

-- Eq and Ord for the map type — and so for Data.Map's Map and Data.Set's
-- Set, which are aliases of it — are containers' instances
-- (Data.Map.Internal / Data.Set.Internal), with containers' contexts.
-- In the library's classic formulation (later versions walk the two
-- trees with an iterator and compute the same answers, the size test
-- included):
--     instance (Eq k, Eq a) => Eq (Map k a) where
--         t1 == t2 = (size t1 == size t2) && (toAscList t1 == toAscList t2)
--     instance (Ord k, Ord v) => Ord (Map k v) where
--         compare m1 m2 = compare (toAscList m1) (toAscList m2)
-- hmToList IS toAscList: it enumerates in ascending key order — the key
-- type's own `compare` (scalar keys sort natively, a structural key by
-- the compare every write stamps on the map) — so two maps holding the
-- same entries are equal whatever order they were built in,
-- and the order between maps is the lexicographic order of their ascending
-- entry lists — a proper prefix is smaller, the empty map smallest. The
-- size test comes first as in containers: maps of different sizes are
-- unequal without one entry being compared. `compare` is the only Ord
-- method defined, as in containers; `<`, `<=`, `>`, `>=`, `max` and `min`
-- are the class defaults over it. A Set is a map to True, so its entry
-- list compares exactly as its element list does (containers' Set
-- instances are the same two definitions over the elements).
instance (Eq k, Eq v) => Eq (HashMap k v) where
    a == b = hmSize a == hmSize b && hmToList a == hmToList b

instance (Ord k, Ord v) => Ord (HashMap k v) where
    compare a b = compare (hmToList a) (hmToList b)

-- Show for the map type is containers' (`showsPrec d m = showParen (d >
-- 10) $ showString "fromList " . shows (toList m)`): the ascending entry
-- list behind `fromList`, parenthesized as an application, the keys and
-- values shown by their own instances.
instance (Show k, Show v) => Show (HashMap k v) where
    showsPrec d m rest =
        let body = "fromList " <> show (hmToList m)
        in if d > 10 then "(" <> body <> (")" <> rest) else body <> rest

-- Semigroup and Monoid are containers' too: `<>` is the left-biased union
-- (an entry of the left map wins), `mempty` the empty map, `mconcat` the
-- union of the list from the left. The key class is Hashable where
-- containers has Ord, as everywhere in Data.Map.
instance Hashable k => Semigroup (HashMap k v) where
    (<>) a b = foldl' (\m kv -> hmInsert (fst kv) (snd kv) m) b (hmToList a)
    stimes n x = case compare n 0 of
        LT -> error "stimesIdempotentMonoid: negative multiplier"
        EQ -> hmEmpty
        GT -> x

instance Hashable k => Monoid (HashMap k v) where
    mempty = hmEmpty
    mconcat ms = foldl' (<>) hmEmpty ms

-- Functor, Foldable and Traversable over a map's VALUES, in ascending key
-- order (`hmValues` and `hmToList` enumerate in the key type's order: a
-- fold never sees the hash order). Foldable has the methods containers
-- defines for `Map k` — the folds, `length` the size, `null`, `toList` the
-- values, `elem`, `maximum`/`minimum` (containers' messages on the empty
-- map), strict `sum`/`product` — over the ascending value list; the rest
-- are the class defaults. Functor and Traversable rebuild the map, which
-- needs the key type's encoder, so they carry `Hashable k` where
-- containers' instances have no context (as `Data.Map.map` does here).
instance Hashable k => Functor (HashMap k) where
    fmap f m = hmFromList (map (\kv -> (fst kv, f (snd kv))) (hmToList m))

instance Foldable (HashMap k) where
    fold m = mconcat (hmValues m)
    foldMap f m = list_foldMap f (hmValues m)
    foldr f z m = foldr f z (hmValues m)
    foldl f z m = foldl f z (hmValues m)
    foldr' f z m = foldr' f z (hmValues m)
    foldl' f z m = foldl' f z (hmValues m)
    toList m = hmValues m
    null m = hmSize m == 0
    length m = hmSize m
    elem x m = elem x (hmValues m)
    maximum m = case hmValues m of
        [] -> error "Data.Foldable.maximum (for Data.Map): empty map"
        (v : vs) -> foldl' max v vs
    minimum m = case hmValues m of
        [] -> error "Data.Foldable.minimum (for Data.Map): empty map"
        (v : vs) -> foldl' min v vs
    sum m = foldl' (\acc x -> acc + x) 0 (hmValues m)
    product m = foldl' (\acc x -> acc * x) 1 (hmValues m)

instance Hashable k => Traversable (HashMap k) where
    traverse f m = fmap (\vs -> hmFromList (zip (hmKeys m) vs)) (traverse f (hmValues m))

-- Identity and combinators
id :: a -> a
id x = x

const :: a -> b -> a
const x _ = x

flip :: (a -> b -> c) -> b -> a -> c
flip f b a = f a b

-- GHC's Prelude `subtract`: the section-friendly spelling of (-), so
-- `subtract 1` is the function `(- 1)` cannot be.
subtract :: Num a => a -> a -> a
subtract x y = y - x

-- The show combinators (GHC's Prelude): the building blocks of a
-- hand-written `showsPrec`. `shows` is showsPrec at precedence 0.
type ShowS = String -> String

shows :: Show a => a -> ShowS
shows x s = showsPrec 0 x s

showString :: String -> ShowS
showString str s = str <> s

showParen :: Bool -> ShowS -> ShowS
showParen b p s = if b then "(" <> p (")" <> s) else p s

-- Foldable instances for the builtin containers. `[]` in an instance head
-- is the bare, unapplied list constructor (kind Type -> Type), and
-- `Either c` is the partially applied Either — both must match the kind of
-- Foldable's class variable, which the compiler checks.
--
-- The list instance is base's (Data.Foldable: every method but foldMap' is
-- GHC.List's own function), so nothing a list fold did before the class
-- had these methods changes: `length`, `sum`, `product`, `maximum` and
-- `minimum` are STRICT left folds (over the lazy `foldl` they built an O(n)
-- thunk chain that overflowed the Lua stack on large unfused lists: 2.4e5
-- elements on Lua 5.4, ~3e4 on LuaJIT); `maximum`/`minimum` are `foldl1'
-- max` / `foldl1' min`, the Ord instance's own `max`/`min` called as `max
-- acc x`, so a tie yields the LAST of equal maxima and the FIRST of equal
-- minima, and their empty-list error is GHC.List's (`Prelude.maximum:
-- empty list`); `fold` is `mconcat` of the list and `foldMap` the
-- monoid's `list_foldMap` (see the Monoid class: `mconcat` of the mapped
-- list unless the monoid walks the list itself), which reaches the
-- monoid's own mconcat — lists concatenate through concat and Strings
-- through one table.concat instead of a nested force per element; `elem`
-- and `null` look no further than they must, so both work on an infinite
-- list.
-- foldl' is GHC.List's definition (base's `foldr (\v fn -> oneShot (\z ->
-- z `seq` fn (k z v))) id xs z0`, written as the direct loop): at every
-- cell the INCOMING accumulator is forced before `f` is applied, and `f z
-- x` is handed to the next step unevaluated, where it is the incoming
-- accumulator and gets forced in turn. So the seed is forced whenever the
-- structure is non-empty — `foldl' (\_ x -> x) undefined [1]` raises as
-- under GHC — and on `[]` it is returned untouched (`length [foldl' (+)
-- undefined []]` is 1). foldr' is GHC.List's too (`foldl f' id xs z0
-- where f' k x z = k $! f x z`, as a walk of the reversed list): every
-- application is forced before the element to its left is combined.
instance Foldable [] where
    foldr _ acc [] = acc
    foldr f acc (x:xs) = f x (foldr f acc xs)
    foldl _ acc [] = acc
    foldl f acc (x:xs) = foldl f (f acc x) xs
    foldl' _ acc [] = acc
    foldl' f acc (x:xs) = acc `seq` foldl' f (f acc x) xs
    foldr' f z0 xs = go (reverse xs) z0
      where
        go [] z = z
        go (y : ys) z = let v = f y z in v `seq` go ys v
    foldr1 f xs = case xs of
        [] -> error "Prelude.foldr1: empty list"
        _ -> go xs
      where
        go [x] = x
        go (x : rest) = f x (go rest)
        go [] = error "Prelude.foldr1: empty list"
    foldl1 f xs = case xs of
        [] -> error "Prelude.foldl1: empty list"
        (x : rest) -> foldl f x rest
    foldMap f xs = list_foldMap f xs
    fold xs = mconcat xs
    toList xs = xs
    null xs = case xs of
        [] -> True
        _ -> False
    length t = foldl' (\n _ -> n + 1) 0 t
    elem a xs = go xs
      where
        go [] = False
        go (x : rest) = if a == x then True else go rest
    maximum xs = case xs of
        [] -> error "Prelude.maximum: empty list"
        (x : rest) -> foldl' max x rest
    minimum xs = case xs of
        [] -> error "Prelude.minimum: empty list"
        (x : rest) -> foldl' min x rest
    sum t = foldl' (\acc x -> acc + x) 0 t
    product t = foldl' (\acc x -> acc * x) 1 t

-- Maybe and Either are base's instances (foldMap, foldr and foldl at
-- Maybe; foldMap, foldr, length and null at Either), and every other
-- method is the class default — written out at the one element such a
-- structure has, so that a fold over a Maybe is a match on it and not a
-- walk through the monoids the general defaults fold in. Each equation is
-- what its default computes: `foldl'` and `foldr'` force the seed and
-- hand the application on (Data.Foldable: `f' x k = \z -> z `seq` k (f z
-- x)`), `sum` and `product` are the strict left fold from `0` and `1`
-- (the default's `foldMap'` at the Sum and Product monoids, unfolded),
-- `maximum`, `minimum`, `foldr1` and `foldl1` hand back the element
-- without comparing or combining anything, `elem` is one `==`, and the
-- empty-structure errors are the defaults' texts.
instance Foldable Maybe where
    foldMap _ Nothing = mempty
    foldMap f (Just x) = f x
    foldr _ acc Nothing = acc
    foldr f acc (Just x) = f x acc
    foldl _ acc Nothing = acc
    foldl f acc (Just x) = f acc x
    foldl' _ acc Nothing = acc
    foldl' f acc (Just x) = acc `seq` f acc x
    fold Nothing = mempty
    fold (Just m) = m
    foldr' _ z Nothing = z
    foldr' f z (Just x) = z `seq` f x z
    foldr1 _ Nothing = error "foldr1: empty structure"
    foldr1 _ (Just x) = x
    foldl1 _ Nothing = error "foldl1: empty structure"
    foldl1 _ (Just x) = x
    elem _ Nothing = False
    elem a (Just x) = a == x
    maximum Nothing = error "maximum: empty structure"
    maximum (Just x) = x
    minimum Nothing = error "minimum: empty structure"
    minimum (Just x) = x
    sum t = foldl' (\acc x -> acc + x) 0 t
    product t = foldl' (\acc x -> acc * x) 1 t

-- Folding an Either folds over Right and ignores Left, like GHC.
instance Foldable (Either c) where
    foldMap _ (Left _) = mempty
    foldMap f (Right x) = f x
    foldr _ acc (Left _) = acc
    foldr f acc (Right x) = f x acc
    foldl _ acc (Left _) = acc
    foldl f acc (Right x) = f acc x
    foldl' _ acc (Left _) = acc
    foldl' f acc (Right x) = acc `seq` f acc x
    length (Left _) = 0
    length (Right _) = 1
    null (Left _) = True
    null (Right _) = False
    fold (Left _) = mempty
    fold (Right m) = m
    foldr' _ z (Left _) = z
    foldr' f z (Right x) = z `seq` f x z
    foldr1 _ (Left _) = error "foldr1: empty structure"
    foldr1 _ (Right x) = x
    foldl1 _ (Left _) = error "foldl1: empty structure"
    foldl1 _ (Right x) = x
    elem _ (Left _) = False
    elem a (Right x) = a == x
    maximum (Left _) = error "maximum: empty structure"
    maximum (Right x) = x
    minimum (Left _) = error "minimum: empty structure"
    minimum (Right x) = x
    sum t = foldl' (\acc x -> acc + x) 0 t
    product t = foldl' (\acc x -> acc * x) 1 t

-- The monoids the Foldable class defaults fold in (see the class in the
-- compiler's registry, typechecker/prelude.rs): base's `Endo`, `Max`,
-- `Min`, `Sum` and `Product` with base's Semigroup and Monoid instances.
-- base keeps them in Data.Monoid and Data.Functor.Utils, which GHC's
-- Prelude does not export; the names here say what they are for and leave
-- `Sum`, `Product`, `Max` and `Min` to programs. A default calls the
-- instance's own `foldMap` or `foldMap'` at one of these, exactly as
-- base's does: `foldr f z t = appEndo (foldMap (Endo . f) t) z`, `sum =
-- getSum . foldMap' Sum`, `maximum = fromMaybe (error …) . getMax .
-- foldMap' (Max . Just)`. FoldMax and FoldMin keep the FIRST of two
-- elements neither of which is the greater (`x >= y`) or the smaller
-- (`x <= y`), as base's do.
newtype FoldEndo b = FoldEndo (b -> b)

appFoldEndo :: FoldEndo b -> b -> b
appFoldEndo (FoldEndo f) = f

instance Semigroup (FoldEndo b) where
    (<>) (FoldEndo f) (FoldEndo g) = FoldEndo (\x -> f (g x))

instance Monoid (FoldEndo b) where
    mempty = FoldEndo (\x -> x)

newtype FoldMax a = FoldMax (Maybe a)

getFoldMax :: FoldMax a -> Maybe a
getFoldMax (FoldMax m) = m

instance Ord a => Semigroup (FoldMax a) where
    (<>) m (FoldMax Nothing) = m
    (<>) (FoldMax Nothing) n = n
    (<>) (FoldMax (Just x)) (FoldMax (Just y)) = if x >= y then FoldMax (Just x) else FoldMax (Just y)

instance Ord a => Monoid (FoldMax a) where
    mempty = FoldMax Nothing
    mconcat ms = foldl' (<>) mempty ms

newtype FoldMin a = FoldMin (Maybe a)

getFoldMin :: FoldMin a -> Maybe a
getFoldMin (FoldMin m) = m

instance Ord a => Semigroup (FoldMin a) where
    (<>) m (FoldMin Nothing) = m
    (<>) (FoldMin Nothing) n = n
    (<>) (FoldMin (Just x)) (FoldMin (Just y)) = if x <= y then FoldMin (Just x) else FoldMin (Just y)

instance Ord a => Monoid (FoldMin a) where
    mempty = FoldMin Nothing
    mconcat ms = foldl' (<>) mempty ms

newtype FoldSum a = FoldSum a

getFoldSum :: FoldSum a -> a
getFoldSum (FoldSum x) = x

instance Num a => Semigroup (FoldSum a) where
    (<>) (FoldSum x) (FoldSum y) = FoldSum (x + y)

instance Num a => Monoid (FoldSum a) where
    mempty = FoldSum 0
    mconcat ms = foldl' (<>) mempty ms

newtype FoldProduct a = FoldProduct a

getFoldProduct :: FoldProduct a -> a
getFoldProduct (FoldProduct x) = x

instance Num a => Semigroup (FoldProduct a) where
    (<>) (FoldProduct x) (FoldProduct y) = FoldProduct (x * y)

instance Num a => Monoid (FoldProduct a) where
    mempty = FoldProduct 1
    mconcat ms = foldl' (<>) mempty ms

reverse :: [a] -> [a]
reverse xs = go [] xs
    where
        go acc [] = acc
        go acc (x:rest) = go (x:acc) rest

-- List operations
-- concatMap is concat of the mapped list view. (List comprehensions
-- desugar to it, so a filtering comprehension is a concat of mostly
-- empty fragments.)
concatMap :: Foldable t => (a -> [b]) -> t a -> [b]
concatMap f t = concat (map f (foldr (\x xs -> x : xs) [] t))

-- Longest prefix of elements satisfying the predicate. Lazy in the spine,
-- so it works on infinite lists (e.g. `takeWhile (< 5) [1..]`).
takeWhile :: (a -> Bool) -> [a] -> [a]
takeWhile _ [] = []
takeWhile p (x:xs) = if p x then x : takeWhile p xs else []

-- The remainder after takeWhile.
dropWhile :: (a -> Bool) -> [a] -> [a]
dropWhile _ [] = []
dropWhile p (x:xs) = if p x then dropWhile p xs else x : xs

-- Last element / everything but the last. Both error on the empty list.
last :: [a] -> a
last []       = error "last: empty list"
last [x]      = x
last (_ : xs) = last xs

init :: [a] -> [a]
init []       = error "init: empty list"
init [_]      = []
init (x : xs) = x : init xs

-- Flatten a list of lists, lazily (GHC's foldr (++) []). An empty
-- fragment is skipped by a self tail call: as `[] ++ rest` inside a foldr
-- step it would force the rest from within the step, one nested force per
-- empty fragment, and a long run of them would overflow the Lua stack
-- where GHC runs in constant stack. `ys ++ go xss` suspends the rest, so
-- the walk resumes only when the consumer reaches the end of `ys`.
concat :: Foldable t => t [a] -> [a]
concat t = go (foldr (\x xs -> x : xs) [] t)
  where
    go [] = []
    go (xs : xss) = case xs of
        [] -> go xss
        (y : ys) -> y : (ys ++ go xss)

-- n copies of x (empty when n <= 0).
replicate :: Int -> a -> [a]
replicate n x = if n <= 0 then [] else x : replicate (n - 1) x

-- Infinite lists, as in GHC. `repeat x` is one shared cyclic cell (the
-- tail refers to the list itself), so it costs no allocation per element
-- consumed; `cycle` ties the knot the same way.
repeat :: a -> [a]
repeat x = xs
  where xs = x : xs

cycle :: [a] -> [a]
cycle [] = error "Prelude.cycle: empty list"
cycle xs = ys
  where ys = xs ++ ys

-- The infinite list [x, f x, f (f x), ...]. Lazy in the spine.
iterate :: (a -> a) -> a -> [a]
iterate f x = x : iterate f (f x)

-- Longest prefix satisfying p, paired with the remainder. GHC's span is
-- `span _ xs@[] = (xs, xs); span p xs@(x:xs') | p x = let (ys, zs) = span
-- p xs' in (x : ys, zs) | otherwise = ([], xs)`: the list is matched and
-- `p x` decided BEFORE the pair exists (`span p ⊥` and `span (\_ -> ⊥)
-- [1]` are ⊥, where a pair of two traversals was defined), `p` runs once
-- per element, and the remainder IS the list's own suffix. Written
-- literally, the second component of a long satisfying prefix is a chain
-- of `zs` selectors one Lua frame deep per element (GHC enters a selector
-- thunk as a jump; `__force` recurses), so the two components are
-- instead two constant-stack walks that share the decisions through
-- `decided`, the list of `p x` suspended per cell by `map` and memoized
-- in the cell: `prefix` emits one cell per satisfying element and
-- `suffix` is a tail-recursive skip that returns the original suffix.
-- Both walk the list and its decisions side by side, so each component
-- demands the list's cells and `p` on them exactly where GHC's does and
-- an element's value is never demanded.
span :: (a -> Bool) -> [a] -> ([a], [a])
span p xs = case decided of
    [] -> ([], [])
    (b : _) -> if b then (prefix xs decided, suffix xs decided) else ([], xs)
  where
    decided = map p xs
    prefix (y : ys) (c : cs) = if c then y : prefix ys cs else []
    prefix _ _ = []
    suffix ys@(_ : ys') (c : cs) = if c then suffix ys' cs else ys
    suffix ys _ = ys

-- Pair up two lists element-wise, stopping at the shorter. Lazy in the spine.
-- Association-list lookup: the first pair whose key matches (GHC's
-- `lookup`, in the Prelude). Data.Map's `lookup` is the alias-qualified one.
lookup :: Eq a => a -> [(a, b)] -> Maybe b
lookup _ [] = Nothing
lookup k ((k2, v) : rest) = if k == k2 then Just v else lookup k rest

zip :: [a] -> [b] -> [(a, b)]
zip [] _ = []
zip _ [] = []
zip (x : xs) (y : ys) = (x, y) : zip xs ys

-- Inverse of zip. GHC's definition: a foldr whose step matches the pair
-- and builds both conses at once, taking the unzipped rest LAZILY (GHC's
-- `~(as, bs)`, here `fst r`/`snd r` in the suspended tails). Each tail is
-- one step of the fold, so walking either component runs in constant
-- stack and works on an infinite list; a strict match on the rest would
-- unzip the whole list, one nested call per element, before returning.
unzip :: [(a, b)] -> ([a], [b])
unzip xs = foldr (\(a, b) r -> (a : fst r, b : snd r)) ([], []) xs

-- Conjunction / disjunction, and whether any / all elements satisfy p:
-- base's definitions, `foldMap` at the Bool monoids of `||` and `&&`
-- (`or = getAny . foldMap Any`, `any p = getAny . foldMap (Any . p)`, and
-- All for the other two), so the structure is walked by its own `foldMap`.
-- Short-circuiting and lazy: `or (repeat True)` and `any (\x -> x > 3)
-- [1 ..]` terminate, and elements after the deciding one are never
-- forced. The two monoids are FoldAny and FoldAll (base's Any and All;
-- `Any` is the name of mata-ll's dynamic value type). Their `<>` is lazy
-- in the right operand, and their `mconcat` is a self tail call over the
-- list instead of the default's right-nested `<>`: that one forces the
-- rest from inside each step, one nested force per element, and overflows
-- the Lua stack on a long list where GHC runs in constant stack. Their
-- `list_foldMap` — what a list's `foldMap` is at these monoids — is the
-- same walk over the list itself, applying the function as it goes: no
-- mapped list is built, so `any p xs` at a list is one loop calling `p`.
newtype FoldAny = FoldAny Bool

getFoldAny :: FoldAny -> Bool
getFoldAny (FoldAny b) = b

instance Semigroup FoldAny where
    (<>) (FoldAny a) (FoldAny b) = FoldAny (a || b)

instance Monoid FoldAny where
    mempty = FoldAny False
    mconcat bs = go bs
      where
        go [] = FoldAny False
        go (FoldAny b : rest) = if b then FoldAny True else go rest
    list_foldMap f xs = go xs
      where
        go [] = FoldAny False
        go (x : rest) = if getFoldAny (f x) then FoldAny True else go rest

newtype FoldAll = FoldAll Bool

getFoldAll :: FoldAll -> Bool
getFoldAll (FoldAll b) = b

instance Semigroup FoldAll where
    (<>) (FoldAll a) (FoldAll b) = FoldAll (a && b)

instance Monoid FoldAll where
    mempty = FoldAll True
    mconcat bs = go bs
      where
        go [] = FoldAll True
        go (FoldAll b : rest) = if b then go rest else FoldAll False
    list_foldMap f xs = go xs
      where
        go [] = FoldAll True
        go (x : rest) = if getFoldAll (f x) then go rest else FoldAll False

and :: Foldable t => t Bool -> Bool
and t = getFoldAll (foldMap (\x -> FoldAll x) t)

or :: Foldable t => t Bool -> Bool
or t = getFoldAny (foldMap (\x -> FoldAny x) t)

any :: Foldable t => (a -> Bool) -> t a -> Bool
any p t = getFoldAny (foldMap (\x -> FoldAny (p x)) t)

all :: Foldable t => (a -> Bool) -> t a -> Bool
all p t = getFoldAll (foldMap (\x -> FoldAll (p x)) t)

-- Parity predicates over any Integral, defined via `rem` exactly as GHC:
-- `rem` truncates toward zero, so the sign of a negative argument never
-- reaches the comparison against 0 with a nonzero remainder of the wrong
-- sign — (-3) `rem` 2 is -1, and -1 == 0 is False, as required.
even :: Integral a => a -> Bool
even n = n `rem` 2 == 0

odd :: Integral a => a -> Bool
odd n = n `rem` 2 /= 0

-- General Integral-to-Num conversion, GHC's definition verbatim: lift to
-- Integer, lower with the target's fromInteger (so Integer -> Int wraps,
-- like GHC on a 64-bit machine).
fromIntegral :: (Integral a, Num b) => a -> b
fromIntegral n = fromInteger (toInteger n)

-- Rounding, with GHC's names and semantics but the result type fixed at
-- Int (the RealFrac generalization is deferred with the rest of the
-- numeric tower's upper rungs — see CAVEATS). The result is always an
-- Int, as GHC's `fromInteger . floor`: for a finite Number the exact
-- integer reduced modulo 2^64 into Int's range (`floor 1e19` is
-- -8446744073709551616, `floor 1e300` is 0), and 0 for NaN and the
-- infinities. The runtime primitives wrap Lua's math.floor/math.ceil,
-- which return a FLOAT when no integer fits; `floor` is the same
-- primitive LMath declares (an identical FFI re-declaration is not an
-- import collision), and LMath's Lua-named `ceil` is `ceiling`'s.
floor :: Number -> LuaPure "__mll_floor" Int
ceiling :: Number -> LuaPure "__mll_ceil" Int

-- Toward zero, as GHC.
truncate :: Number -> Int
truncate x = if x >= 0.0 then floor x else ceiling x

-- Round half to even, as GHC: a tie (fractional part exactly 0.5) goes
-- to the even neighbour. The fractional part is computed in doubles from
-- the floored double itself (`floor_Number`), never from the Int — the
-- Int is wrapped past 2^63 and `fromIntegral` of it would not give x
-- back. For |x| >= 2^52 a double is integral, so f is 0 and x rounds to
-- itself (0 for NaN and the infinities, whose f is NaN and fails both
-- comparisons). Below 2^52 the subtraction is exact for every x outside
-- (-0.5, 0) (Sterbenz: |x| and |floor x| are within a factor of two, or
-- the floor is 0); inside it the exact difference 1 + x lies above 0.5
-- and may round, but no lower than 0.5 itself — a tie then goes to the
-- even neighbour of n = -1, which is the 0 the exact fraction also picks.
round :: Number -> Int
round x =
    let n = floor x
        f = x - floor_Number x
    in if f < 0.5 then n
       else if f > 0.5 then n + 1
       else if even n then n else n + 1

-- The floored value as a Number: math.floor's own result, re-floated at
-- the FFI boundary (on Lua 5.3+ math.floor returns the integer subtype
-- when the result fits; a Number is a double on every host).
floor_Number :: Number -> LuaPure "math.floor" Number

-- GHC 9.14.1's Data.List.sort/sortBy (base 4.22, GHC.Internal.Data.OldList:
-- the natural mergesort with the four-way merge of GHC issue #24280),
-- clause for clause; mata-ll puts them in the Prelude like the other list
-- functions. Both are `sort_gt` under a "greater than" predicate: `sort`
-- under `(>)` and `sortBy cmp` under `cmp x y == GT` — base's spellings,
-- and they differ: at Number a NaN is never `>` anything but `compare` on
-- a NaN is GT, so `sort` and `sortBy compare` order a NaN-bearing list
-- differently under GHC, and here. The input is cut into monotone runs
-- (a strictly descending run is reversed as it is collected, an ascending
-- one kept), lists of up to four elements and the merge passes go through
-- the fused three- and four-way merges, and `merge` takes from the LEFT
-- run unless its head is greater, which keeps equal elements in input
-- order. Every predicate call is base's, with base's argument order, in
-- base's sequence, so a comparator that is no total order — NaN, a
-- comparator that is never EQ, `\_ _ -> GT` — yields GHC's permutation;
-- a stable sort of any other shape agrees with GHC only on total orders.
--
-- Two spellings differ from base without changing a single predicate call
-- or result: base collects an ascending run in a difference list
-- (`ascending b (\ys -> as (a:ys)) bs`) whose application nests one call
-- per element, a Lua call per element when the run is built, so an
-- already sorted input of 10^5 elements would overflow the host's stack;
-- here the run is a consed accumulator reversed at the end — the same
-- list. And base's bang patterns (`let !x = merge4 a b c d`) are `seq`.
sortBy :: (a -> a -> Ordering) -> [a] -> [a]
sortBy cmp = sort_gt (\x y -> cmp x y == GT)

sort :: Ord a => [a] -> [a]
sort = sort_gt (\x y -> x > y)

-- base's `actualSort`.
sort_gt :: (a -> a -> Bool) -> [a] -> [a]
sort_gt gt ns = case ns of
    []           -> []
    [a]          -> [a]
    [a, b]       -> merge [a] [b]
    [a, b, c]    -> merge3 [a] [b] [c]
    [a, b, c, d] -> merge4 [a] [b] [c] [d]
    _            -> merge_all (sequences ns)
  where
    sequences (a : b : xs)
        | gt a b    = descending b [a] xs
        | otherwise = ascending b [a] xs
    sequences xs = [xs]

    descending a acc (b : bs)
        | gt a b = descending b (a : acc) bs
    descending a acc bs = (a : acc) : sequences bs

    ascending a acc (b : bs)
        | not (gt a b) = ascending b (a : acc) bs
    ascending a acc bs = let x = reverse (a : acc) in seq x (x : sequences bs)

    merge_all [x] = x
    merge_all xs = merge_all (reduce_once xs)

    reduce_once [] = []
    reduce_once [a] = [a]
    reduce_once [a, b] = [merge a b]
    reduce_once [a, b, c] = [merge3 a b c]
    reduce_once [a, b, c, d, e] = [merge a b, merge3 c d e]
    reduce_once [a, b, c, d, e, f] = [merge3 a b c, merge3 d e f]
    reduce_once (a : b : c : d : xs) = let x = merge4 a b c d in seq x (x : reduce_once xs)

    merge l@(a : l') r@(b : r')
        | gt a b    = b : merge l r'
        | otherwise = a : merge l' r
    merge [] r = r
    merge l [] = l

    -- merge3 l r cs is merge (merge l r) cs, fused
    merge3 l@(a : l') r@(b : r') cs
        | gt a b    = merge3X b l r' cs
        | otherwise = merge3X a l' r cs
    merge3 [] r cs = merge r cs
    merge3 l [] cs = merge l cs

    merge3X x l r cs@(c : cs')
        | gt x c    = c : merge3X x l r cs'
        | otherwise = x : merge3 l r cs
    merge3X x l r [] = x : merge l r

    merge3Y l@(a : l') y r cs
        | gt a y    = y : merge3 l r cs
        | otherwise = a : merge3Y l' y r cs
    merge3Y [] x r cs = x : merge r cs

    -- merge4 l r cs ds is merge (merge l r) (merge cs ds), fused
    merge4 l@(a : l') r@(b : r') cs ds
        | gt a b    = merge4X b l r' cs ds
        | otherwise = merge4X a l' r cs ds
    merge4 [] r cs ds = merge3 r cs ds
    merge4 l [] cs ds = merge3 l cs ds

    merge4X x l r cs@(c : cs') ds@(d : ds')
        | gt c d    = merge4XY x l r d cs ds'
        | otherwise = merge4XY x l r c cs' ds
    merge4X x l r [] ds = merge3X x l r ds
    merge4X x l r cs [] = merge3X x l r cs

    merge4Y l@(a : l') r@(b : r') y cs ds
        | gt a b    = merge4XY b l r' y cs ds
        | otherwise = merge4XY a l' r y cs ds
    merge4Y l [] y cs ds = merge3Y l y cs ds
    merge4Y [] r y cs ds = merge3Y r y cs ds

    merge4XY x l r y cs ds
        | gt x y    = y : merge4X x l r cs ds
        | otherwise = x : merge4Y l r y cs ds

-- The Semigroup and Monoid classes. Ordinary source classes: the compiler
-- synthesizes each method's class constraint from these declarations (like
-- any user class), which is what makes an undetermined `mempty` an ambiguity
-- error at compile time. `mappend` is the named form of `(<>)`; both concat.
infixr 6 <>
class Semigroup a where
    (<>) :: a -> a -> a
    -- `stimes n x` is `x` combined with itself `n` times: base's method
    -- and base's default, repeated squaring over a positive multiplier.
    -- (base's third method, `sconcat`, takes a NonEmpty, a type mata-ll
    -- does not have.)
    stimes :: Integral b => b -> a -> a
    stimes y0 x0 = if y0 <= 0 then error "stimes: positive multiplier expected" else f x0 y0
      where
        f x y
            | y `rem` 2 == 0 = f (x <> x) (y `quot` 2)
            | y == 1 = x
            | otherwise = g (x <> x) (y `quot` 2) x
        g x y z
            | y `rem` 2 == 0 = g (x <> x) (y `quot` 2) z
            | y == 1 = x <> z
            | otherwise = g (x <> x) (y `quot` 2) (x <> z)

-- GHC's defaults: mappend is the named form of the superclass (<>), and
-- mempty and mconcat define each other (base: `mempty = mconcat []`,
-- `{-# MINIMAL mempty | mconcat #-}` — the pragma lives in the compiler,
-- beside the builtin classes' minimal definitions). A user instance that
-- defines only mempty (the common, GHC-idiomatic shape) still gets a
-- working mappend — and with it foldMap/mconcat — and one that defines
-- only mconcat gets mempty.
class Semigroup a => Monoid a where
    mempty  :: a
    mempty = mconcat []
    mappend :: a -> a -> a
    mappend x y = x <> y
    -- Fold a list of monoid values into one. A class method with GHC's
    -- default, exactly as in base — so an instance may override it with a
    -- shape that builds better than the right-nested fold (String does:
    -- see its instance below).
    mconcat :: [a] -> a
    mconcat xs = foldr mappend mempty xs
    -- The list instance of `foldMap`, selected by the monoid's type (as
    -- `list_traverse` is the list instance of `traverse`, selected by the
    -- applicative's): `mconcat` of the mapped list by default — the
    -- right-nested combination of base's `foldr (mappend . f) mempty` for
    -- every lawful monoid, through the instance's own `mconcat` — and one
    -- direct walk of the list at the monoids whose `mconcat` is a walk
    -- that stops early (the Bool monoids of `any`/`all`/`or`/`and`, the
    -- First monoid of `find`): there the mapped list is an allocation per
    -- element the walk can do without. Not a GHC method; a user instance
    -- need not define it.
    list_foldMap :: (b -> a) -> [b] -> a
    list_foldMap f xs = mconcat (map f xs)

-- Semigroup and Monoid instances for the builtin containers.
--
-- String is opaque (Lua's string type), NOT `[Char]`, so it has no `++`:
-- its append is the runtime string-concatenation primitive `semigroup_String`
-- (Lua `..`), which the compiler exposes for exactly this purpose. Lists have
-- both `++` and, per GHC, `<>` — the `Semigroup [a]` instance below makes the
-- two synonyms, and also keeps polymorphic Semigroup/Monoid code (foldMap,
-- mconcat) resolving at list types.
instance Semigroup String where
    (<>) x y = semigroup_String x y
    stimes n x = if n < 0 then error "stimes: [], negative multiplier" else rep n
      where
        rep i = if i == 0 then "" else semigroup_String x (rep (i - 1))

instance Semigroup [a] where
    (<>) xs ys = xs ++ ys
    stimes n x = if n < 0 then error "stimes: [], negative multiplier" else rep n
      where
        rep i = if i == 0 then [] else x ++ rep (i - 1)

instance Monoid String where
    mempty = ""
    mappend x y = semigroup_String x y
    -- The default (foldr mappend mempty) copies the suffix at every step —
    -- O(total bytes^2) for a flat concatenation. The primitive collects the
    -- forced elements and joins once with table.concat; forcing is
    -- identical whenever the result is demanded (String is WHNF-atomic).
    mconcat xs = string_mconcat_prim xs

instance Monoid [a] where
    mempty = []
    mappend xs ys = xs ++ ys
    mconcat xss = concat xss

-- base's Semigroup and Monoid instances for the Prelude's other types
-- (GHC.Internal.Base): Ordering (the first that is not EQ), the unit, Maybe
-- (the semigroup of the element with Nothing as the added identity),
-- Either (the first Right, else the last Left; a Semigroup only), and the
-- tuples of two to five components, componentwise.
instance Semigroup Ordering where
    (<>) LT _ = LT
    (<>) EQ y = y
    (<>) GT _ = GT
    stimes n x = case compare n 0 of
        LT -> error "stimes: Ordering, negative multiplier"
        EQ -> EQ
        GT -> x

instance Monoid Ordering where
    mempty = EQ

instance Semigroup () where
    (<>) _ _ = ()
    stimes _ _ = ()

instance Monoid () where
    mempty = ()
    mconcat _ = ()

instance Semigroup a => Semigroup (Maybe a) where
    (<>) Nothing b = b
    (<>) a Nothing = a
    (<>) (Just a) (Just b) = Just (a <> b)
    stimes _ Nothing = Nothing
    stimes n (Just a) = case compare n 0 of
        LT -> error "stimes: Maybe, negative multiplier"
        EQ -> Nothing
        GT -> Just (stimes n a)

instance Semigroup a => Monoid (Maybe a) where
    mempty = Nothing

instance Semigroup (Either a b) where
    (<>) (Left _) b = b
    (<>) a _ = a
    stimes n x = if n <= 0 then error "stimes: positive multiplier expected" else x

-- An action is combined by running both and combining the results
-- (base: `(<>) = liftA2 (<>)`, `mempty = pure mempty`).
instance Semigroup a => Semigroup (IO a) where
    (<>) x y = liftA2 (<>) x y

instance Monoid a => Monoid (IO a) where
    mempty = pure mempty

instance (Semigroup a, Semigroup b) => Semigroup (a, b) where
    (<>) (a, b) (a', b') = (a <> a', b <> b')
    stimes n (a, b) = (stimes n a, stimes n b)

instance (Monoid a, Monoid b) => Monoid (a, b) where
    mempty = (mempty, mempty)

instance (Semigroup a, Semigroup b, Semigroup c) => Semigroup (a, b, c) where
    (<>) (a, b, c) (a', b', c') = (a <> a', b <> b', c <> c')
    stimes n (a, b, c) = (stimes n a, stimes n b, stimes n c)

instance (Monoid a, Monoid b, Monoid c) => Monoid (a, b, c) where
    mempty = (mempty, mempty, mempty)

instance (Semigroup a, Semigroup b, Semigroup c, Semigroup d) => Semigroup (a, b, c, d) where
    (<>) (a, b, c, d) (a', b', c', d') = (a <> a', b <> b', c <> c', d <> d')
    stimes n (a, b, c, d) = (stimes n a, stimes n b, stimes n c, stimes n d)

instance (Monoid a, Monoid b, Monoid c, Monoid d) => Monoid (a, b, c, d) where
    mempty = (mempty, mempty, mempty, mempty)

instance (Semigroup a, Semigroup b, Semigroup c, Semigroup d, Semigroup e) => Semigroup (a, b, c, d, e) where
    (<>) (a, b, c, d, e) (a', b', c', d', e') = (a <> a', b <> b', c <> c', d <> d', e <> e')
    stimes n (a, b, c, d, e) = (stimes n a, stimes n b, stimes n c, stimes n d, stimes n e)

instance (Monoid a, Monoid b, Monoid c, Monoid d, Monoid e) => Monoid (a, b, c, d, e) where
    mempty = (mempty, mempty, mempty, mempty, mempty)

-- The MonadFail class, as in GHC's base: what a do-block does when a
-- failable bind pattern (`Just x <- action`) does not match. The compiler
-- desugars such a bind to a case whose fall-through arm calls `fail` with
-- GHC's message, so the block's monad decides what a mismatch means:
-- the list monad drops the element, Maybe yields Nothing, IO raises. A
-- monad without an instance (Either, ST, a user State monad) rejects
-- the bind at compile time, exactly as under GHC. An ordinary source
-- class like Semigroup: a user monad gets an instance by writing one.
class Monad m => MonadFail m where
    fail :: String -> m a

instance MonadFail [] where
    fail _ = []

instance MonadFail Maybe where
    fail _ = Nothing

-- IO raises GHC's IOException text, `user error (<message>)`, when the
-- action is RUN, not when it is built: `fail_IO` is the runtime primitive
-- that builds the raising action, so `try`/`catch` see it like any other
-- exception. The scoped `LuaIO s` monad has the same instance, registered
-- by the compiler beside its Monad instance (its constructor has no bare
-- spelling in an instance head).
instance MonadFail IO where
    fail msg = fail_IO msg



-- Functor instances
fmap_IO :: (a -> b) -> IO a -> IO b
fmap_IO f action = action >>= \x -> pure (f x)

fmap_Maybe :: (a -> b) -> Maybe a -> Maybe b
fmap_Maybe _ Nothing = Nothing
fmap_Maybe f (Just x) = Just (f x)

fmap_Either :: (a -> b) -> Either c a -> Either c b
fmap_Either _ (Left x) = Left x
fmap_Either f (Right x) = Right (f x)

-- `<$` at the builtin functors: the class default, `fmap (const x)`.
replace_IO :: a -> IO b -> IO a
replace_IO x m = fmap_IO (const x) m

replace_List :: a -> [b] -> [a]
replace_List x m = map (const x) m

replace_Maybe :: a -> Maybe b -> Maybe a
replace_Maybe x m = fmap_Maybe (const x) m

replace_Either :: a -> Either c b -> Either c a
replace_Either x m = fmap_Either (const x) m

-- Applicative instances
ap_IO :: IO (a -> b) -> IO a -> IO b
ap_IO mf mx = mf >>= \f -> mx >>= \x -> pure (f x)

pure_Maybe :: a -> Maybe a
pure_Maybe x = Just x

ap_Maybe :: Maybe (a -> b) -> Maybe a -> Maybe b
ap_Maybe (Just f) (Just x) = Just (f x)
ap_Maybe _ _ = Nothing

pure_List :: a -> [a]
pure_List x = [x]

ap_List :: [a -> b] -> [a] -> [b]
ap_List [] _ = []
ap_List (f:fs) xs = concatMap_ap (map f xs) (ap_List fs xs)
    where concatMap_ap [] rest = rest
          concatMap_ap (y:ys) rest = y : concatMap_ap ys rest

-- liftA2 instance implementations. liftA2 is an Applicative class
-- method (see the compiler's class registry for why it is a real
-- method and not <$>/<*> sugar: the IO runtime cannot carry a
-- function-valued action result).
liftA2_IO :: (a -> b -> c) -> IO a -> IO b -> IO c
liftA2_IO g ma mb = ma >>= \x -> mb >>= \y -> pure (g x y)

liftA2_Maybe :: (a -> b -> c) -> Maybe a -> Maybe b -> Maybe c
liftA2_Maybe g (Just x) (Just y) = Just (g x y)
liftA2_Maybe _ _ _ = Nothing

liftA2_List :: (a -> b -> c) -> [a] -> [b] -> [c]
liftA2_List g xs ys = concatMap (\x -> map (g x) ys) xs

liftA2_Either :: (a -> b -> c) -> Either e a -> Either e b -> Either e c
liftA2_Either g (Right x) (Right y) = Right (g x y)
liftA2_Either _ (Left e) _ = Left e
liftA2_Either _ _ (Left e) = Left e

-- The sequencing methods `*>` and `<*` of the builtin applicatives. `*>`
-- is base's at each instance: `thenIO` at IO (ST and LuaIO share the
-- runtime), and at Maybe and lists the same function as the Monad
-- instance's `>>` (then_Maybe, then_List below; base defines `>>` as
-- `*>` for all three). Either takes the class default, which at Either
-- is then_Either. `<*` is the class default `liftA2 const` at every
-- instance, through the instance's own liftA2.
then_IO :: IO a -> IO b -> IO b
then_IO a b = a >> b

before_IO :: IO a -> IO b -> IO a
before_IO ma mb = ma >>= \x -> mb >>= \_ -> pure x

before_Maybe :: Maybe a -> Maybe b -> Maybe a
before_Maybe a b = liftA2_Maybe (\x _ -> x) a b

before_List :: [a] -> [b] -> [a]
before_List xs ys = liftA2_List (\x _ -> x) xs ys

before_Either :: Either e a -> Either e b -> Either e a
before_Either a b = liftA2_Either (\x _ -> x) a b

pure_Either :: a -> Either c a
pure_Either x = Right x

ap_Either :: Either c (a -> b) -> Either c a -> Either c b
ap_Either (Right f) (Right x) = Right (f x)
ap_Either (Left e) _ = Left e
ap_Either _ (Left e) = Left e

-- Traversable instances for the builtin containers (heads at kind
-- Type -> Type, like Foldable's).
-- Built on liftA2 rather than <$>/<*> so the applicative never carries
-- a function-valued intermediate (which the IO runtime cannot represent).
-- The list instance is the Applicative method `list_traverse` (see the
-- compiler's class registry): GHC's foldr over liftA2 by default, an
-- accumulating loop in the applicatives that override it below.
instance Traversable [] where
    traverse f xs = list_traverse f xs

-- The list traversals of IO (also LuaIO and ST), Maybe and Either. Each
-- runs the step for one element, then continues through the bind as a
-- tail call with the result consed onto an accumulator, and reverses at
-- the end: the effects (or the first failure) come in list order and the
-- rest of the list is not looked at after a failure, exactly as under
-- liftA2, and the result list is complete when the traversal returns, as
-- it is there. The results themselves stay unevaluated.
-- The list applicative keeps GHC's definition (the class default's): its
-- traversal is lazy in the rest, which a loop would not be.
list_traverse_List :: (a -> [b]) -> [a] -> [[b]]
list_traverse_List g xs = foldr (\x ys -> liftA2_List (\y zs -> y : zs) (g x) ys) [[]] xs

list_traverse_IO :: (a -> IO b) -> [a] -> IO [b]
list_traverse_IO g xs = go [] xs
  where
    go acc [] = pure (reverse acc)
    go acc (y : ys) = g y >>= \r -> go (r : acc) ys

list_traverse_Maybe :: (a -> Maybe b) -> [a] -> Maybe [b]
list_traverse_Maybe g xs = go [] xs
  where
    go acc [] = Just (reverse acc)
    go acc (y : ys) = case g y of
        Nothing -> Nothing
        Just r -> go (r : acc) ys

list_traverse_Either :: (a -> Either e b) -> [a] -> Either e [b]
list_traverse_Either g xs = go [] xs
  where
    go acc [] = Right (reverse acc)
    go acc (y : ys) = case g y of
        Left e -> Left e
        Right r -> go (r : acc) ys

instance Traversable Maybe where
    traverse _ Nothing = pure Nothing
    traverse f (Just x) = fmap (\y -> Just y) (f x)

-- Traversing an Either visits Right and passes Left through, like GHC.
instance Traversable (Either c) where
    traverse _ (Left e) = pure (Left e)
    traverse f (Right x) = fmap (\y -> Right y) (f x)

-- base's instances for the pair as a container of its SECOND component
-- (`(,) a` is the pair constructor applied to the first component's
-- type): Functor, Foldable (one element: `length (x, y)` is 1) and
-- Traversable; and with a Monoid on the first component the writer
-- Applicative and Monad, which combine the first components from left to
-- right.
instance Functor ((,) a) where
    fmap f (x, y) = (x, f y)

instance Foldable ((,) a) where
    foldMap f (_, y) = f y
    foldr f z (_, y) = f y z
    length _ = 1
    null _ = False

instance Traversable ((,) a) where
    traverse f (x, y) = fmap (\y' -> (x, y')) (f y)

instance Monoid a => Applicative ((,) a) where
    pure x = (mempty, x)
    (<*>) (u, f) (v, x) = (u <> v, f x)
    liftA2 f (u, x) (v, y) = (u <> v, f x y)

instance Monoid a => Monad ((,) a) where
    (>>=) (u, a) k = case k a of
        (v, b) -> (u <> v, b)

-- And the larger tuples base gives instances: Functor over the last
-- component up to the 7-tuple, the writer Applicative and Monad for
-- triples and quadruples.
instance Functor ((,,) a b) where
    fmap f (a, b, c) = (a, b, f c)

instance (Monoid a, Monoid b) => Applicative ((,,) a b) where
    pure x = (mempty, mempty, x)
    (<*>) (a, b, f) (a', b', x) = (a <> a', b <> b', f x)

instance (Monoid a, Monoid b) => Monad ((,,) a b) where
    (>>=) (u, v, a) k = case k a of
        (u', v', b) -> (u <> u', v <> v', b)

instance Functor ((,,,) a b c) where
    fmap f (a, b, c, d) = (a, b, c, f d)

instance (Monoid a, Monoid b, Monoid c) => Applicative ((,,,) a b c) where
    pure x = (mempty, mempty, mempty, x)
    (<*>) (a, b, c, f) (a', b', c', x) = (a <> a', b <> b', c <> c', f x)

instance (Monoid a, Monoid b, Monoid c) => Monad ((,,,) a b c) where
    (>>=) (u, v, w, a) k = case k a of
        (u', v', w', b) -> (u <> u', v <> v', w <> w', b)

instance Functor ((,,,,) a b c d) where
    fmap f (a, b, c, d, e) = (a, b, c, d, f e)

instance Functor ((,,,,,) a b c d e) where
    fmap fun (a, b, c, d, e, f) = (a, b, c, d, e, fun f)

instance Functor ((,,,,,,) a b c d e f) where
    fmap fun (a, b, c, d, e, f, g) = (a, b, c, d, e, f, fun g)

-- Monad instances for Maybe
bind_Maybe :: Maybe a -> (a -> Maybe b) -> Maybe b
bind_Maybe Nothing _ = Nothing
bind_Maybe (Just x) f = f x

then_Maybe :: Maybe a -> Maybe b -> Maybe b
then_Maybe Nothing _ = Nothing
then_Maybe (Just _) b = b

-- Monad instance for Either e (GHC's: Left short-circuits, Right binds)
bind_Either :: Either e a -> (a -> Either e b) -> Either e b
bind_Either (Left e) _ = Left e
bind_Either (Right x) f = f x

then_Either :: Either e a -> Either e b -> Either e b
then_Either (Left e) _ = Left e
then_Either (Right _) b = b

-- Monad instance for [] (list bind and then)
bind_List :: [a] -> (a -> [b]) -> [b]
bind_List xs f = concatMap f xs

then_List :: [a] -> [b] -> [b]
then_List xs ys = concatMap (\_ -> ys) xs

-- Enum instance for Int
succ_Int :: Int -> Int
succ_Int n = n + 1

pred_Int :: Int -> Int
pred_Int n = n - 1

toEnum_Int :: Int -> Int
toEnum_Int n = n

fromEnum_Int :: Int -> Int
fromEnum_Int n = n

-- GHC.Enum's Int instance, transcribed (`eftInt`, `efdInt`, `efdtIntUp`,
-- `efdtIntDn`). The walks are bounded by construction: `enumFrom x` is
-- `enumFromTo x maxBound`, `enumFromThen x1 x2` runs to maxBound (upward)
-- or minBound (downward), and every walk tests its limit BEFORE the
-- addition that would pass it — `eftInt` stops on `x == y`, `efdtIntUp`
-- on `x > y - delta` — so no step ever computes `maxBound + 1`: on an
-- integer host that wraps to minBound and `n > m` then never holds, and
-- on a doubles-only host the addition is absorbed, both infinite loops
-- (N11). An Int range therefore terminates for every pair of bounds,
-- including the bounds themselves. The cons tails stay suspended, as in
-- base: `take 5 [1 ..]` walks five cells.
enumFrom_Int :: Int -> [Int]
enumFrom_Int n = enumFromTo_Int n maxBound

enumFromThen_Int :: Int -> Int -> [Int]
enumFromThen_Int x1 x2 = enumFromThenTo_Int x1 x2 (if x2 >= x1 then maxBound else minBound)

enumFromTo_Int :: Int -> Int -> [Int]
enumFromTo_Int n m = if n > m then [] else enumFromToUp_Int n m

-- `eftInt`'s `go`: `n <= m` holds at entry, so the equality is the exit and
-- the increment never leaves the range.
enumFromToUp_Int :: Int -> Int -> [Int]
enumFromToUp_Int x m = if x == m then [x] else x : enumFromToUp_Int (x + 1) m

-- GHC.Enum's direction rule (`enumFromThenTo x1 x2 y | x2 >= x1 = efdtIntUp
-- ..`): the walk is upward when the step is zero or positive and stops
-- once it passes the limit, so `[x, x .. y]` is infinitely many `x` when
-- `x <= y` and `[]` otherwise; only a negative step walks down.
enumFromThenTo_Int :: Int -> Int -> Int -> [Int]
enumFromThenTo_Int x1 x2 y =
    if x2 >= x1 then enumFromThenToUp_Int x1 x2 y else enumFromThenToDn_Int x1 x2 y

-- `efdtIntUp`: a limit below the second element leaves `[x1]` or `[]`;
-- otherwise `y >= x2 = x1 + delta`, so `y - delta` cannot wrap, and the
-- walk emits its last element when `x > y - delta` instead of computing
-- `x + delta` past the limit.
enumFromThenToUp_Int :: Int -> Int -> Int -> [Int]
enumFromThenToUp_Int x1 x2 y =
    if y < x2
    then if y < x1 then [] else [x1]
    else x1 : enumFromThenToUpGo_Int x2 (x2 - x1) (y - (x2 - x1))

enumFromThenToUpGo_Int :: Int -> Int -> Int -> [Int]
enumFromThenToUpGo_Int x delta lim =
    if x > lim then [x] else x : enumFromThenToUpGo_Int (x + delta) delta lim

-- `efdtIntDn`, the mirror: `y <= x2 = x1 + delta` with `delta < 0`, so
-- `y - delta` cannot wrap either.
enumFromThenToDn_Int :: Int -> Int -> Int -> [Int]
enumFromThenToDn_Int x1 x2 y =
    if y > x2
    then if y > x1 then [] else [x1]
    else x1 : enumFromThenToDnGo_Int x2 (x2 - x1) (y - (x2 - x1))

enumFromThenToDnGo_Int :: Int -> Int -> Int -> [Int]
enumFromThenToDnGo_Int x delta lim =
    if x < lim then [x] else x : enumFromThenToDnGo_Int (x + delta) delta lim

-- Enum instance for Bool: the semantics (and error texts) a derived
-- instance has — Bool is a builtin type, so it cannot carry a deriving
-- clause. The stepped ranges walk Int indices, like a derived instance.
succ_Bool :: Bool -> Bool
succ_Bool False = True
succ_Bool True = error "succ: already at maxBound for Bool"

pred_Bool :: Bool -> Bool
pred_Bool True = False
pred_Bool False = error "pred: already at minBound for Bool"

toEnum_Bool :: Int -> Bool
toEnum_Bool 0 = False
toEnum_Bool 1 = True
toEnum_Bool _ = error "toEnum: index out of range for Bool"

fromEnum_Bool :: Bool -> Int
fromEnum_Bool False = 0
fromEnum_Bool True = 1

enumFrom_Bool :: Bool -> [Bool]
enumFrom_Bool a = enumFromTo_Bool a True

enumFromTo_Bool :: Bool -> Bool -> [Bool]
enumFromTo_Bool False True = [False, True]
enumFromTo_Bool a b = if a == b then [a] else []

enumFromThen_Bool :: Bool -> Bool -> [Bool]
enumFromThen_Bool a b =
    enumFromThenTo_Bool a b (if fromEnum_Bool b >= fromEnum_Bool a then True else False)

enumFromThenTo_Bool :: Bool -> Bool -> Bool -> [Bool]
enumFromThenTo_Bool a b c =
    map toEnum_Bool (enumFromThenTo_Int (fromEnum_Bool a) (fromEnum_Bool b) (fromEnum_Bool c))

-- Enum instance for Integer (arbitrary precision). Mirrors Enum Int; the
-- arithmetic and comparisons dispatch to the Integer runtime helpers, and the
-- Int<->Integer conversions go through toInteger / fromInteger.
succ_Integer :: Integer -> Integer
succ_Integer n = n + 1

pred_Integer :: Integer -> Integer
pred_Integer n = n - 1

toEnum_Integer :: Int -> Integer
toEnum_Integer n = toInteger n

fromEnum_Integer :: Integer -> Int
fromEnum_Integer n = fromInteger n

enumFrom_Integer :: Integer -> [Integer]
enumFrom_Integer n = n : enumFrom_Integer (n + 1)

enumFromThen_Integer :: Integer -> Integer -> [Integer]
enumFromThen_Integer n m = enumFromThenHelper_Integer n (m - n)

enumFromThenHelper_Integer :: Integer -> Integer -> [Integer]
enumFromThenHelper_Integer x step = x : enumFromThenHelper_Integer (x + step) step

enumFromTo_Integer :: Integer -> Integer -> [Integer]
enumFromTo_Integer n m = if n > m then [] else n : enumFromTo_Integer (n + 1) m

enumFromThenTo_Integer :: Integer -> Integer -> Integer -> [Integer]
enumFromThenTo_Integer n next m = enumFromThenToHelper_Integer n (next - n) m

-- The same direction rule as the Int helper (base's `enumDeltaToInteger x
-- delta lim | delta >= 0 = up_list ..`): a zero step walks upward.
enumFromThenToHelper_Integer :: Integer -> Integer -> Integer -> [Integer]
enumFromThenToHelper_Integer x step m =
    if step >= 0
    then if x > m then [] else x : enumFromThenToHelper_Integer (x + step) step m
    else if x < m then [] else x : enumFromThenToHelper_Integer (x + step) step m

-- Enum instance for (): GHC's `instance Enum ()` — the one value is index
-- 0, `succ`/`pred` fail, `[() ..]` and `[() .. ()]` are `[()]`, and the
-- stepped forms `[(), () ..]` / `[(), () .. ()]` are the infinite list of
-- units (base: `let many = ():many in many`). The error texts follow the
-- derived instances' (`succ_Bool` above), not base's "Prelude.Enum.().succ:
-- bad argument".
succ_Unit :: () -> ()
succ_Unit _ = error "succ: already at maxBound for ()"

pred_Unit :: () -> ()
pred_Unit _ = error "pred: already at minBound for ()"

toEnum_Unit :: Int -> ()
toEnum_Unit 0 = ()
toEnum_Unit _ = error "toEnum: index out of range for ()"

fromEnum_Unit :: () -> Int
fromEnum_Unit _ = 0

enumFrom_Unit :: () -> [()]
enumFrom_Unit _ = [()]

enumFromThen_Unit :: () -> () -> [()]
enumFromThen_Unit a b = a : enumFromThen_Unit a b

enumFromTo_Unit :: () -> () -> [()]
enumFromTo_Unit _ _ = [()]

enumFromThenTo_Unit :: () -> () -> () -> [()]
enumFromThenTo_Unit a b c = a : enumFromThenTo_Unit a b c

-- Bounded instance for (): GHC's `minBound = maxBound = ()`.
minBound_Unit :: ()
minBound_Unit = ()

maxBound_Unit :: ()
maxBound_Unit = ()

-- Enum instance for Number: GHC's `instance Enum Double` (base
-- GHC.Internal.Float / GHC.Internal.Real). `succ`/`pred` add and subtract
-- one, `toEnum` converts the Int, `fromEnum` truncates toward zero, and
-- the ranges are base's numericEnumFrom family, element for element:
--   numericEnumFrom n       = [n + k | k <- [0, 1 ..]]
--   numericEnumFromThen n m = [n + k * (m - n) | k <- [0, 1 ..]]
-- — the k-th element is computed from n and k, NOT by repeated addition
-- (the two differ in the last bits: `[0.1, 0.2 .. 1.0]` ends in 1.0 this
-- way and 0.9999999999999999 the other) — and the bounded forms stop at
-- the limit plus half a step: `enumFromTo n m` keeps elements `<= m + 1/2`
-- (`[1.5 .. 3]` is `[1.5, 2.5, 3.5]`), `enumFromThenTo e1 e2 e3` keeps
-- `<= e3 + (e2 - e1) / 2` when stepping up and `>= e3 + (e2 - e1) / 2`
-- when stepping down (a zero step repeats e1 forever, as in GHC).
succ_Number :: Number -> Number
succ_Number x = x + 1

pred_Number :: Number -> Number
pred_Number x = x - 1

toEnum_Number :: Int -> Number
toEnum_Number n = fromIntegral n

fromEnum_Number :: Number -> Int
fromEnum_Number x = truncate x

enumFrom_Number :: Number -> [Number]
enumFrom_Number n = numericEnumFromHelper_Number n 0

numericEnumFromHelper_Number :: Number -> Number -> [Number]
numericEnumFromHelper_Number n k = (n + k) : numericEnumFromHelper_Number n (k + 1)

enumFromThen_Number :: Number -> Number -> [Number]
enumFromThen_Number n m = numericEnumFromThenHelper_Number n (m - n) 0

numericEnumFromThenHelper_Number :: Number -> Number -> Number -> [Number]
numericEnumFromThenHelper_Number n step k =
    (n + k * step) : numericEnumFromThenHelper_Number n step (k + 1)

enumFromTo_Number :: Number -> Number -> [Number]
enumFromTo_Number n m = takeWhile (\x -> x <= m + 0.5) (enumFrom_Number n)

enumFromThenTo_Number :: Number -> Number -> Number -> [Number]
enumFromThenTo_Number e1 e2 e3 =
    takeWhile predicate (enumFromThen_Number e1 e2)
  where
    mid = (e2 - e1) / 2
    predicate x = if e2 >= e1 then x <= e3 + mid else x >= e3 + mid

-- Bounded instances for tuples: GHC's `instance (Bounded a, Bounded b) =>
-- Bounded (a, b)` and so on up to the 15-tuple, each bound the tuple of
-- its components' bounds.
instance (Bounded a, Bounded b) => Bounded (a, b) where
    minBound = (minBound, minBound)
    maxBound = (maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c) => Bounded (a, b, c) where
    minBound = (minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c, Bounded d) => Bounded (a, b, c, d) where
    minBound = (minBound, minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c, Bounded d, Bounded e) => Bounded (a, b, c, d, e) where
    minBound = (minBound, minBound, minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound, maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c, Bounded d, Bounded e, Bounded f) => Bounded (a, b, c, d, e, f) where
    minBound = (minBound, minBound, minBound, minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound, maxBound, maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c, Bounded d, Bounded e, Bounded f, Bounded g) => Bounded (a, b, c, d, e, f, g) where
    minBound = (minBound, minBound, minBound, minBound, minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c, Bounded d, Bounded e, Bounded f, Bounded g, Bounded h) => Bounded (a, b, c, d, e, f, g, h) where
    minBound = (minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c, Bounded d, Bounded e, Bounded f, Bounded g, Bounded h, Bounded i) => Bounded (a, b, c, d, e, f, g, h, i) where
    minBound = (minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c, Bounded d, Bounded e, Bounded f, Bounded g, Bounded h, Bounded i, Bounded j) => Bounded (a, b, c, d, e, f, g, h, i, j) where
    minBound = (minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c, Bounded d, Bounded e, Bounded f, Bounded g, Bounded h, Bounded i, Bounded j, Bounded k) => Bounded (a, b, c, d, e, f, g, h, i, j, k) where
    minBound = (minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c, Bounded d, Bounded e, Bounded f, Bounded g, Bounded h, Bounded i, Bounded j, Bounded k, Bounded l) => Bounded (a, b, c, d, e, f, g, h, i, j, k, l) where
    minBound = (minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c, Bounded d, Bounded e, Bounded f, Bounded g, Bounded h, Bounded i, Bounded j, Bounded k, Bounded l, Bounded m) => Bounded (a, b, c, d, e, f, g, h, i, j, k, l, m) where
    minBound = (minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c, Bounded d, Bounded e, Bounded f, Bounded g, Bounded h, Bounded i, Bounded j, Bounded k, Bounded l, Bounded m, Bounded n) => Bounded (a, b, c, d, e, f, g, h, i, j, k, l, m, n) where
    minBound = (minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound)

instance (Bounded a, Bounded b, Bounded c, Bounded d, Bounded e, Bounded f, Bounded g, Bounded h, Bounded i, Bounded j, Bounded k, Bounded l, Bounded m, Bounded n, Bounded o) => Bounded (a, b, c, d, e, f, g, h, i, j, k, l, m, n, o) where
    minBound = (minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound, minBound)
    maxBound = (maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound, maxBound)

-- Read instances: one runtime lexer with GHC's Text.Read.Lex grammar
-- (surrounding space, any depth of parentheses, `-` before a number,
-- radix prefixes, a Haskell string literal at String); anything else
-- raises GHC's "Prelude.read: no parse".
read_Int :: String -> LuaPure "__mll_read_int" Int

read_Number :: String -> LuaPure "__mll_read_number" Number

read_Bool :: String -> LuaPure "__mll_read_bool" Bool

read_String :: String -> LuaPure "__mll_read_string" String

-- Ordering and the unit are read by the same lexer (the identifier LT, EQ
-- or GT; the lexemes `(` and `)`), which answers with the constructor's
-- index. base's readers for the compound types (Maybe, Either, lists,
-- tuples) are built from their components' `readsPrec`, which mata-ll's
-- Read does not have (HASKDIFF).
ffi_read_ordering :: String -> LuaPure "__mll_read_ordering" Int
ffi_read_unit :: String -> LuaPure "__mll_read_unit" Int

instance Read Ordering where
    read s = case ffi_read_ordering s of
        0 -> LT
        1 -> EQ
        _ -> GT

instance Read () where
    read s = ffi_read_unit s `seq` ()

ffi_tonumber :: String -> LuaPure "tonumber" Int
ffi_tonumber_float :: String -> LuaPure "tonumber" Number

infixr 8 ^

-- Exponentiation by squaring: `x ^ n` = x multiplied by itself n times, using
-- the Num `*` (so it is exact at Integer). The exponent is an Int; a negative
-- exponent is an error, as in GHC. `powAcc b k acc = acc * b^k`.
(^) :: Num a => a -> Int -> a
x ^ n =
    if n < 0 then error "Negative exponent"
    else powAcc x n 1

powAcc :: Num a => a -> Int -> a -> a
powAcc b k acc =
    if k == 0 then acc
    else powAcc (b * b) (k `div` 2) (if k `mod` 2 == 1 then acc * b else acc)

-- Fixities of the operators the compiler provides and of the named
-- (backtick) operators, matching the GHC Prelude. The symbolic operators
-- defined in this file declare theirs next to their definitions.
infixr 9 .
infixl 9 !!
infixl 7 *, /, `div`, `mod`, `quot`, `rem`
infixl 6 +, -
infixr 5 :, ++
infix  4 ==, /=, <, <=, >=, >, `elem`, `notElem`
infixl 4 <$>, <*>, *>, <*
infixr 3 &&
infixr 2 ||
infixl 1 >>, >>=
infixr 0 $, `seq`

-- Monadic combinators
-- Result-discarding traversal (works in any monad), over the structure's
-- list view. Each step continues through `>>=` into a self call rather
-- than `f x >> rest` with a suspended rest: a `>>` that returns its second
-- argument (Maybe's, Either's, an Identity's) would force that rest from
-- inside the step, one nested force per element, and overflow the Lua
-- stack on a long list. Through the bind the continuation is a tail call
-- in every monad whose bind tail-calls it (IO's runner, Maybe, Either).
-- `m >>= \_ -> k` is `m >> k` by the Monad laws, and the default `>>`.
mapM_ :: (Foldable t, Monad m) => (a -> m b) -> t a -> m ()
mapM_ f t = go (foldr (\x xs -> x : xs) [] t)
  where
    go ys = case ys of
        [] -> pure ()
        (x : xs) -> f x >>= \_ -> go xs

-- Conditional execution (non-strict evaluation makes this safe:
-- the action is thunked and only forced when the condition is true)
when :: Applicative f => Bool -> f () -> f ()
when cond action = if cond then action else pure ()

-- Convenience
print :: Show a => a -> IO ()
print x = putStrLn (show x)

-- Tuple accessors
fst :: (a, b) -> a
fst (x, _) = x

snd :: (a, b) -> b
snd (_, y) = y


-- Complement of `elem`, Foldable-generic like it.
notElem :: (Eq a, Foldable t) => a -> t a -> Bool
notElem a t = not (elem a t)

-- ---------------------------------------------------------------------------
-- The rest of GHC's Prelude that is expressible here, with GHC's definitions.
-- The PSE dogfood (2026-09-12) wrote `either`/`maybe` and found them absent;
-- the program corpus had been dodging the gap with local `either'` copies.
-- ---------------------------------------------------------------------------

-- Case analysis for Either and Maybe.
either :: (a -> c) -> (b -> c) -> Either a b -> c
either f _ (Left x) = f x
either _ g (Right y) = g y

maybe :: b -> (a -> b) -> Maybe a -> b
maybe def _ Nothing = def
maybe _ f (Just x) = f x

-- Tuple/function shape conversions.
curry :: ((a, b) -> c) -> a -> b -> c
curry f x y = f (x, y)

uncurry :: (a -> b -> c) -> (a, b) -> c
uncurry f p = f (fst p) (snd p)

-- `asTypeOf` is `const` with a signature that unifies its arguments' types.
asTypeOf :: a -> a -> a
asTypeOf x _ = x

-- Iterate f until the predicate holds, starting with x itself.
until :: (a -> Bool) -> (a -> a) -> a -> a
until p f x = if p x then x else until p f (f x)

-- Strict application: the argument is forced before the call.
infixr 0 $!
($!) :: (a -> b) -> a -> b
f $! x = x `seq` f x

-- Bind with the arguments flipped.
infixr 1 =<<
(=<<) :: Monad m => (a -> m b) -> m a -> m b
f =<< m = m >>= f

-- `<$` (replace every element of a Functor with one value) is a Functor
-- method, as in GHC, with base's default `fmap . const`; the builtin
-- functors' are `replace_*` beside their `fmap_*`.
infixl 4 <$

-- Evaluate each action, discarding the results (Foldable-generic like mapM_).
sequence_ :: (Foldable t, Monad m) => t (m a) -> m ()
sequence_ t = mapM_ (\x -> x) t

-- Greatest common divisor and least common multiple over any Integral,
-- GHC's definitions: `gcd` is never negative, `gcd 0 0` is 0, and `lcm`
-- of anything with 0 is 0.
gcd :: Integral a => a -> a -> a
gcd x y = go (abs x) (abs y)
  where
    go a 0 = a
    go a b = go b (a `rem` b)

lcm :: Integral a => a -> a -> a
lcm _ 0 = 0
lcm 0 _ = 0
lcm x y = abs ((x `quot` gcd x y) * y)

-- Prefix/suffix split at an index. GHC's definition, not the Report's
-- `(take n xs, drop n xs)`: strict in n, and for n > 0 in the list to
-- WHNF, while the pair's parts stay lazy (`head (fst (splitAt 3 (1 : ⊥)))`
-- is 1).
splitAt :: Int -> [a] -> ([a], [a])
splitAt n ls
  | n <= 0 = ([], ls)
  | otherwise = splitAt' n ls
  where
    splitAt' _ [] = ([], [])
    splitAt' 1 (x : xs) = ([x], xs)
    splitAt' m (x : xs) = (x : fst r, snd r)
      where
        r = splitAt' (m - 1) xs

-- Longest prefix NOT satisfying p, paired with the remainder (the dual of span).
break :: (a -> Bool) -> [a] -> ([a], [a])
break p xs = span (\x -> not (p x)) xs

-- Running folds. `scanl` and `scanr` keep the seed as the first/last
-- element; the `1` variants start from the list's own first/last element
-- and are empty on an empty list.
-- scanl is GHC's definition clause for clause: the seed is emitted FIRST
-- and the list is matched inside the suspended tail, so `scanl f q ⊥` is
-- `q : ⊥`, `take 2 (scanl (+) 0 (1 : ⊥))` is `[0, 1]`, and the knot `ps =
-- scanl (+) 1 ps` ties (the cell exists before `ps` is inspected). A
-- clause per list shape would match the list before producing the seed.
scanl :: (b -> a -> b) -> b -> [a] -> [b]
scanl f q ls = q : (case ls of
    [] -> []
    (x:xs) -> scanl f (f q x) xs)

scanl1 :: (a -> a -> a) -> [a] -> [a]
scanl1 _ [] = []
scanl1 f (x:xs) = scanl f x xs

-- GHC's definitions: the scanned rest `qs` is bound lazily (GHC's
-- `qs@(q:_)` in a where), so the result's spine is one step of the scan
-- per cell, constant stack to walk and productive on an infinite list.
-- Only an element's VALUE demands the next one. (The head of the rest is
-- taken with a local match rather than `head`, so `head` stays a name no
-- Prelude code depends on: a user program may redefine it at a narrower
-- type. The rest is never empty; its `[]` arm is unreachable.)
scanr :: (a -> b -> b) -> b -> [a] -> [b]
scanr _ acc [] = [acc]
scanr f acc (x:xs) = next qs : qs
  where
    qs = scanr f acc xs
    next (q : _) = f x q
    next [] = error "Prelude.scanr: empty rest"

scanr1 :: (a -> a -> a) -> [a] -> [a]
scanr1 _ [] = []
scanr1 _ [x] = [x]
scanr1 f (x:xs) = next qs : qs
  where
    qs = scanr1 f xs
    next (q : _) = f x q
    next [] = error "Prelude.scanr1: empty rest"

-- Three-way zips, stopping at the shortest list.
zip3 :: [a] -> [b] -> [c] -> [(a, b, c)]
zip3 (x : xs) (y : ys) (z : zs) = (x, y, z) : zip3 xs ys zs
zip3 _ _ _ = []

zipWith3 :: (a -> b -> c -> d) -> [a] -> [b] -> [c] -> [d]
zipWith3 f (x : xs) (y : ys) (z : zs) = f x y z : zipWith3 f xs ys zs
zipWith3 _ _ _ _ = []

-- GHC's definition, lazy in the unzipped rest like `unzip`.
unzip3 :: [(a, b, c)] -> ([a], [b], [c])
unzip3 xs = foldr (\(a, b, c) r -> (a : first r, b : second r, c : third r)) ([], [], []) xs
  where
    first (as, _, _) = as
    second (_, bs, _) = bs
    third (_, _, cs) = cs

-- GHC's name for a path; a String like any other.
type FilePath = String

-- `error` under the name base gives the variant that carries no call
-- stack: a mata-ll error never carries one, so the two are one function.
errorWithoutStackTrace :: String -> a
errorWithoutStackTrace msg = error msg

-- Fractional power with a negative exponent allowed: base's `x ^^ n = if
-- n >= 0 then x ^ n else recip (x ^ negate n)`, the exponent an Int like
-- `(^)`'s. Written with `(^)`'s own loop, `1 / p` for `recip p` (the
-- class default of `recip`) and `0 - n`, so that `(^)`, `recip` and
-- `negate` stay names no Prelude code depends on: a program may define
-- its own.
infixr 8 ^^
(^^) :: Fractional a => a -> Int -> a
x ^^ n = if n >= 0 then powAcc x n 1 else 1 / powAcc x (0 - n) 1

-- Lines and words of a String, GHC's four functions. A String is the
-- opaque Lua string, so the two splitting ones are runtime scans rather
-- than list functions: `lines` cuts at every "\n" (a final newline ends
-- the last line and starts no empty one), `words` cuts at runs of white
-- space and never yields an empty word. White space is the six ASCII
-- characters GHC's `isSpace` accepts below U+0080 (space, \t, \n, \r,
-- \f, \v); a String is bytes, so the Unicode spaces `isSpace` also
-- accepts (U+00A0, U+2003, ...) are ordinary bytes here (HASKDIFF).
-- `unlines` ends every line with "\n"; `unwords` joins with single
-- spaces.
lines :: String -> LuaPure "__mll_lines" [String]
words :: String -> LuaPure "__mll_words" [String]

unlines :: [String] -> String
unlines ls = mconcat (go ls)
  where
    go [] = []
    go (l : rest) = l : "\n" : go rest

unwords :: [String] -> String
unwords [] = ""
unwords (w : ws) = mconcat (w : go ws)
  where
    go [] = []
    go (v : rest) = " " : v : go rest

-- `readIO` is `read` as an IO action: a String that does not parse fails
-- when the action RUNS, where `read` raises wherever its result is
-- demanded. The error is `read`'s own string ("Prelude.read: no parse");
-- GHC's is the IOError `user error (Prelude.readIO: no parse)`. `readLn`
-- reads a line (getLine's definition, on the raw binding) and parses it.
-- Neither is written with `try`, `fail` or `getLine`, which stay names a
-- program may define for itself; `read` is the one name they depend on.
readIO :: Read a => String -> IO a
readIO s = pure () >>= \_ -> let x = read s in x `seq` pure x

readLn :: Read a => IO a
readLn = ffi_getLine >>= \r -> case r of
    Left _  -> error "Prelude.getLine: end of input"
    Right s -> readIO s

-- head, tail, map, filter, take, drop, zipWith are implemented in the
-- Lua runtime to support lazy cons cells (infinite lists).
