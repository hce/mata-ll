module Data.Foldable
    ( Foldable(..)
    , foldMap, foldr1, foldl1, null, length, elem
    , maximum, minimum, sum, product
    , fold, foldMap', foldr', toList
    , foldrM, foldlM
    , traverse_, for_, sequenceA_
    , mapM_, forM_, sequence_
    , concat, concatMap, and, or, any, all
    , maximumBy, minimumBy
    , notElem, find
    ) where

-- The export list is GHC's Data.Foldable (base 4.22) without `asum` and
-- `msum`, which need the Alternative and MonadPlus classes mata-ll does
-- not have. The class has three methods here (foldr, foldl, foldl'); the
-- other names GHC makes methods (foldMap, foldr1, foldl1, null, length,
-- elem, maximum, minimum, sum, product — in the Prelude — and fold,
-- foldMap', foldr', toList below) are functions over them with the class
-- defaults' definitions, so an instance cannot override them (HASKDIFF).

-- The elements of a Foldable structure as a list, from left to right.
-- Not in the Prelude (GHC's Prelude does not export it either), so
-- programs that define their own toList keep compiling.
toList :: Foldable t => t a -> [a]
toList t = foldr (\x xs -> x : xs) [] t

fold :: (Foldable t, Monoid m) => t m -> m
fold t = foldMap (\x -> x) t

-- base's default: a left fold strict in the accumulated monoid value.
foldMap' :: (Foldable t, Monoid m) => (a -> m) -> t a -> m
foldMap' f t = foldl' (\acc a -> acc <> f a) mempty t

-- base's default, `foldl f' id xs z0 where f' k x z = k $! f x z`: the
-- right fold whose every application is forced before the next element to
-- its left is combined. The continuation is entered by a tail call.
foldr' :: Foldable t => (a -> b -> b) -> b -> t a -> b
foldr' f z0 t = go (reverse (toList t)) z0
  where
    go [] z = z
    go (x : xs) z = let v = f x z in v `seq` go xs v

-- Monadic folds, base's definitions unfolded over the list view
-- (`foldlM f z0 xs = foldr c return xs z0 where c x k z = f z x >>= k` is
-- this loop): the continuation is the bind's tail call, so a long
-- structure runs in constant stack in every monad whose bind tail-calls it.
foldlM :: (Foldable t, Monad m) => (b -> a -> m b) -> b -> t a -> m b
foldlM f z0 t = go z0 (toList t)
  where
    go z [] = pure z
    go z (x : xs) = f z x >>= \z' -> go z' xs

foldrM :: (Foldable t, Monad m) => (a -> b -> m b) -> b -> t a -> m b
foldrM f z0 t = go z0 (reverse (toList t))
  where
    go z [] = pure z
    go z (x : xs) = f x z >>= \z' -> go z' xs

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

-- base's definitions: a strict left fold that keeps, of two elements the
-- comparison does not call GT, the LATER one for maximumBy and the EARLIER
-- one for minimumBy — the last of equal maxima, the first of equal minima.
maximumBy :: Foldable t => (a -> a -> Ordering) -> t a -> a
maximumBy cmp t = case toList t of
    [] -> error "maximumBy: empty structure"
    (x : xs) -> foldl' (\m y -> case cmp m y of
        GT -> m
        _ -> y) x xs

minimumBy :: Foldable t => (a -> a -> Ordering) -> t a -> a
minimumBy cmp t = case toList t of
    [] -> error "minimumBy: empty structure"
    (x : xs) -> foldl' (\m y -> case cmp m y of
        GT -> y
        _ -> m) x xs

-- The leftmost element satisfying the predicate; nothing after it is
-- looked at (base's `First` monoid over foldMap, as a walk of the list
-- view).
find :: Foldable t => (a -> Bool) -> t a -> Maybe a
find p t = go (toList t)
  where
    go [] = Nothing
    go (x : xs) = if p x then Just x else go xs
