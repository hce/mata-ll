module Data.Foldable
    ( Foldable(..)
    , foldrM, foldlM
    , traverse_, for_, sequenceA_
    , mapM_, forM_, sequence_
    , concat, concatMap, and, or, any, all
    , maximumBy, minimumBy
    , notElem, find
    ) where

-- The export list is GHC's Data.Foldable (base 4.22) without `asum` and
-- `msum`, which need the Alternative and MonadPlus classes mata-ll does
-- not have. The class is the Prelude's, with GHC's seventeen methods:
-- `Foldable(..)` exports them all, the four GHC's Prelude leaves out
-- (fold, foldMap', foldr', toList) included.

-- The list view of a structure through its own `foldr` (what the class
-- default of `toList` is; an instance's own `toList` is not asked).
elements :: Foldable t => t a -> [a]
elements t = foldr (\x xs -> x : xs) [] t

-- Monadic folds, base's definitions unfolded over the list view
-- (`foldlM f z0 xs = foldr c return xs z0 where c x k z = f z x >>= k` is
-- this loop): the continuation is the bind's tail call, so a long
-- structure runs in constant stack in every monad whose bind tail-calls it.
foldlM :: (Foldable t, Monad m) => (b -> a -> m b) -> b -> t a -> m b
foldlM f z0 t = go z0 (elements t)
  where
    go z [] = pure z
    go z (x : xs) = f z x >>= \z' -> go z' xs

-- base's `foldl c return xs z0 where c k x z = f x z >>= k`: the
-- structure's own left fold builds the chain, which then runs from the
-- right, each step continuing through the bind.
foldrM :: (Foldable t, Monad m) => (a -> b -> m b) -> b -> t a -> m b
foldrM f z0 t = foldl (\k x z -> f x z >>= k) return t z0

-- base's `foldr c (pure ())  where c x k = f x *> k`: Applicative only,
-- the effects from left to right, the results dropped.
traverse_ :: (Foldable t, Applicative f) => (a -> f b) -> t a -> f ()
traverse_ f t = foldr (\x k -> f x *> k) (pure ()) t

for_ :: (Foldable t, Applicative f) => t a -> (a -> f b) -> f ()
for_ t f = traverse_ f t

sequenceA_ :: (Foldable t, Applicative f) => t (f a) -> f ()
sequenceA_ t = foldr (\m k -> m *> k) (pure ()) t

-- forM_ = flip mapM_: result-discarding traversal with args swapped, so the
-- action can be written as a trailing lambda block.
forM_ :: (Foldable t, Monad m) => t a -> (a -> m b) -> m ()
forM_ xs f = mapM_ f xs

-- base's definitions: the structure's strict left fold over a Maybe
-- accumulator that keeps, of two elements the comparison does not call
-- GT, the LATER one for maximumBy and the EARLIER one for minimumBy — the
-- last of equal maxima, the first of equal minima.
maximumBy :: Foldable t => (a -> a -> Ordering) -> t a -> a
maximumBy cmp t = case foldl' pick Nothing t of
    Nothing -> error "maximumBy: empty structure"
    Just m -> m
  where
    pick mx y = case mx of
        Nothing -> Just y
        Just x -> case cmp x y of
            GT -> mx
            _ -> Just y

minimumBy :: Foldable t => (a -> a -> Ordering) -> t a -> a
minimumBy cmp t = case foldl' pick Nothing t of
    Nothing -> error "minimumBy: empty structure"
    Just m -> m
  where
    pick mx y = case mx of
        Nothing -> Just y
        Just x -> case cmp x y of
            GT -> Just y
            _ -> mx

-- The leftmost element satisfying the predicate; nothing after it is
-- looked at. base's definition: the structure's `foldMap` at the First
-- monoid (the leftmost Just), whose `mconcat` — reached by a list's
-- `foldMap` — stops at the first Just by a self tail call.
newtype First a = First (Maybe a)

getFirst :: First a -> Maybe a
getFirst (First m) = m

instance Semigroup (First a) where
    (<>) (First a) b = case a of
        Nothing -> b
        Just _ -> First a

instance Monoid (First a) where
    mempty = First Nothing
    mconcat ms = go ms
      where
        go [] = First Nothing
        go (First m : rest) = case m of
            Nothing -> go rest
            Just _ -> First m
    list_foldMap f xs = go xs
      where
        go [] = First Nothing
        go (x : rest) = case getFirst (f x) of
            Nothing -> go rest
            found -> First found

find :: Foldable t => (a -> Bool) -> t a -> Maybe a
find p t = getFirst (foldMap (\x -> First (if p x then Just x else Nothing)) t)
