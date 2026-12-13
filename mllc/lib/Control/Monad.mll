module Control.Monad
    ( Functor(..), Monad(..), MonadFail(..)
    , (<$)
    , mapM, mapM_, forM, forM_, sequence, sequence_
    , (=<<), (>=>), (<=<), forever, void
    , join, guard, when, unless
    , filterM, mapAndUnzipM, zipWithM, zipWithM_
    , foldM, foldM_, replicateM, replicateM_
    , liftM, liftM2, liftM3, liftM4, liftM5, ap
    , (<$!>)
    ) where

import Data.Foldable (forM_, foldlM, sequenceA_)
import Data.Traversable (forM)

-- The export list is GHC's Control.Monad (base 4.22) without the
-- MonadPlus class and what needs it or Alternative (mzero, mplus, msum,
-- mfilter); `guard`, which is `Alternative f => Bool -> f ()` in GHC, is
-- kept at the list instance (HASKDIFF). Everything else is base's
-- definition.

infixr 1 >=>, <=<
infixl 4 <$!>

(>=>) :: Monad m => (a -> m b) -> (b -> m c) -> a -> m c
(>=>) f g x = f x >>= g

(<=<) :: Monad m => (b -> m c) -> (a -> m b) -> a -> m c
(<=<) g f x = f x >>= g

-- base's `let a' = a *> a' in a'`: the action tied to itself.
forever :: Applicative f => f a -> f b
forever a = a'
  where a' = a *> a'

void :: Functor f => f a -> f ()
void x = () <$ x

join :: Monad m => m (m a) -> m a
join x = x >>= \inner -> inner

-- DEVIATION (see HASKDIFF.md): GHC's guard is `Alternative f => Bool ->
-- f ()`; mata-ll has no Alternative class, so guard is fixed at the list
-- instance. For the Maybe equivalent write `if c then Just () else
-- Nothing`.
guard :: Bool -> [()]
guard True = [()]
guard False = []

unless :: Applicative f => Bool -> f () -> f ()
unless cond action = if cond then pure () else action

-- base's `foldr (\x -> liftA2 (\flg -> if flg then (x :) else id) (p x))
-- (pure [])`, as the list traversal of `p` followed by the selection: the
-- same effects in the same order and, `fmap` distributing over `liftA2`,
-- the same result in every lawful applicative. The traversal is the
-- applicative's own (a loop at IO, Maybe and Either), so a long list does
-- not nest one `liftA2` per element there.
filterM :: Applicative m => (a -> m Bool) -> [a] -> m [a]
filterM p xs = fmap (\flags -> select flags xs) (traverse p xs)
  where
    select (flg : flgs) (y : ys) = if flg then y : select flgs ys else select flgs ys
    select _ _ = []

mapAndUnzipM :: Applicative m => (a -> m (b, c)) -> [a] -> m ([b], [c])
mapAndUnzipM f xs = fmap unzip (traverse f xs)

zipWithM :: Applicative m => (a -> b -> m c) -> [a] -> [b] -> m [c]
zipWithM f xs ys = sequenceA (zipWith f xs ys)

zipWithM_ :: Applicative m => (a -> b -> m c) -> [a] -> [b] -> m ()
zipWithM_ f xs ys = sequenceA_ (zipWith f xs ys)

foldM :: (Foldable t, Monad m) => (b -> a -> m b) -> b -> t a -> m b
foldM f z t = foldlM f z t

foldM_ :: (Foldable t, Monad m) => (b -> a -> m b) -> b -> t a -> m ()
foldM_ f z t = foldlM f z t >> pure ()

-- base's `loop cnt = liftA2 (:) f (loop (cnt - 1))`, which is the list
-- traversal of `cnt` copies of the action.
replicateM :: Applicative m => Int -> m a -> m [a]
replicateM cnt f = sequenceA (replicate cnt f)

replicateM_ :: Applicative m => Int -> m a -> m ()
replicateM_ cnt0 f = loop cnt0
  where
    loop cnt = if cnt <= 0 then pure () else f *> loop (cnt - 1)

liftM :: Monad m => (a1 -> r) -> m a1 -> m r
liftM f m1 = m1 >>= \x1 -> pure (f x1)

liftM2 :: Monad m => (a1 -> a2 -> r) -> m a1 -> m a2 -> m r
liftM2 f m1 m2 = m1 >>= \x1 -> m2 >>= \x2 -> pure (f x1 x2)

liftM3 :: Monad m => (a1 -> a2 -> a3 -> r) -> m a1 -> m a2 -> m a3 -> m r
liftM3 f m1 m2 m3 = m1 >>= \x1 -> m2 >>= \x2 -> m3 >>= \x3 -> pure (f x1 x2 x3)

liftM4 :: Monad m => (a1 -> a2 -> a3 -> a4 -> r) -> m a1 -> m a2 -> m a3 -> m a4 -> m r
liftM4 f m1 m2 m3 m4 =
    m1 >>= \x1 -> m2 >>= \x2 -> m3 >>= \x3 -> m4 >>= \x4 -> pure (f x1 x2 x3 x4)

liftM5 :: Monad m => (a1 -> a2 -> a3 -> a4 -> a5 -> r) -> m a1 -> m a2 -> m a3 -> m a4 -> m a5 -> m r
liftM5 f m1 m2 m3 m4 m5 =
    m1 >>= \x1 -> m2 >>= \x2 -> m3 >>= \x3 -> m4 >>= \x4 -> m5 >>= \x5 -> pure (f x1 x2 x3 x4 x5)

ap :: Monad m => m (a -> b) -> m a -> m b
ap m1 m2 = m1 >>= \x1 -> m2 >>= \x2 -> pure (x1 x2)

-- Strict fmap in a monad: the mapped value is forced before it is
-- returned.
(<$!>) :: Monad m => (a -> b) -> m a -> m b
(<$!>) f m = m >>= \x -> let z = f x in z `seq` pure z
