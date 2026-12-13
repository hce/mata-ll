module Data.Traversable
    ( Traversable(..)
    , sequenceA, mapM, sequence
    , for, forM, forAccumM
    , mapAccumL, mapAccumR, mapAccumM
    , fmapDefault, foldMapDefault
    ) where

-- The export list is GHC's Data.Traversable (base 4.22), all of it. The
-- class has the one method `traverse`; sequenceA, mapM and sequence are
-- the Prelude's functions over it with the class defaults' definitions
-- (HASKDIFF). The accumulating maps and the two defaults are base's:
-- `traverse` in a small applicative defined here — the state transformers
-- StateL (state threaded left to right) and StateR (right to left), a
-- state transformer over a monad, the identity and the constant functor.
-- Every pair a state step yields is taken apart lazily, as base's `let
-- (s', v) = k s` does, so the mapped structure is produced as far as it
-- is demanded and works on an infinite list.

for :: (Traversable t, Applicative f) => t a -> (a -> f b) -> f (t b)
for t f = traverse f t

-- forM = flip mapM: result-collecting traversal with args swapped, so the
-- action can be written as a trailing lambda block.
forM :: (Traversable t, Monad m) => t a -> (a -> m b) -> m (t b)
forM xs f = mapM f xs

newtype StateL s a = StateL (s -> (s, a))

runStateL :: StateL s a -> s -> (s, a)
runStateL (StateL k) = k

instance Functor (StateL s) where
    fmap f (StateL k) = StateL (\s -> let r = k s in (fst r, f (snd r)))

instance Applicative (StateL s) where
    pure x = StateL (\s -> (s, x))
    liftA2 f (StateL kx) (StateL ky) = StateL (\s ->
        let rx = kx s
            ry = ky (fst rx)
        in (fst ry, f (snd rx) (snd ry)))

newtype StateR s a = StateR (s -> (s, a))

runStateR :: StateR s a -> s -> (s, a)
runStateR (StateR k) = k

instance Functor (StateR s) where
    fmap f (StateR k) = StateR (\s -> let r = k s in (fst r, f (snd r)))

instance Applicative (StateR s) where
    pure x = StateR (\s -> (s, x))
    liftA2 f (StateR kx) (StateR ky) = StateR (\s ->
        let ry = ky s
            rx = kx (fst ry)
        in (fst rx, f (snd rx) (snd ry)))

mapAccumL :: Traversable t => (s -> a -> (s, b)) -> s -> t a -> (s, t b)
mapAccumL f s t = runStateL (traverse (\a -> StateL (\s' -> f s' a)) t) s

mapAccumR :: Traversable t => (s -> a -> (s, b)) -> s -> t a -> (s, t b)
mapAccumR f s t = runStateR (traverse (\a -> StateR (\s' -> f s' a)) t) s

newtype StateM s m a = StateM (s -> m (s, a))

runStateM :: StateM s m a -> s -> m (s, a)
runStateM (StateM k) = k

instance Monad m => Functor (StateM s m) where
    fmap f (StateM k) = StateM (\s -> k s >>= \r -> pure (fst r, f (snd r)))

instance Monad m => Applicative (StateM s m) where
    pure x = StateM (\s -> pure (s, x))
    liftA2 f (StateM kx) (StateM ky) = StateM (\s ->
        kx s >>= \rx -> ky (fst rx) >>= \ry -> pure (fst ry, f (snd rx) (snd ry)))
    -- The list traversal as a loop through the monad's bind (the shape the
    -- Prelude gives IO, Maybe and Either): every step's pair is taken
    -- before the next step runs, as liftA2's binds above take it, and the
    -- results are collected in an accumulator instead of one pending
    -- `liftA2` per element.
    list_traverse g xs = StateM (\s0 -> walk [] s0 xs)
      where
        walk acc s [] = pure (s, reverse acc)
        walk acc s (y : ys) = runStateM (g y) s >>= \r -> walk (snd r : acc) (fst r) ys

mapAccumM :: (Monad m, Traversable t) => (s -> a -> m (s, b)) -> s -> t a -> m (s, t b)
mapAccumM f s t = runStateM (traverse (\a -> StateM (\s' -> f s' a)) t) s

forAccumM :: (Monad m, Traversable t) => s -> t a -> (s -> a -> m (s, b)) -> m (s, t b)
forAccumM s t f = mapAccumM f s t

newtype Id a = Id a

runId :: Id a -> a
runId (Id x) = x

instance Functor Id where
    fmap f (Id x) = Id (f x)

instance Applicative Id where
    pure x = Id x
    liftA2 f (Id x) (Id y) = Id (f x y)

fmapDefault :: Traversable t => (a -> b) -> t a -> t b
fmapDefault f t = runId (traverse (\x -> Id (f x)) t)

newtype Const m a = Const m

getConst :: Const m a -> m
getConst (Const x) = x

instance Functor (Const m) where
    fmap _ (Const x) = Const x

instance Monoid m => Applicative (Const m) where
    pure _ = Const mempty
    liftA2 _ (Const x) (Const y) = Const (x <> y)

foldMapDefault :: (Traversable t, Monoid m) => (a -> m) -> t a -> m
foldMapDefault f t = getConst (traverse (\x -> Const (f x)) t)
