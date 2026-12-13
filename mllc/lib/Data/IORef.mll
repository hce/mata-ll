module Data.IORef
    ( IORef
    , newIORef, readIORef, writeIORef
    , modifyIORef, modifyIORef'
    , atomicModifyIORef, atomicModifyIORef', atomicWriteIORef
    ) where

-- The IORef type and its five core operations are compiler intrinsics
-- living in the auto-imported Prelude namespace (like the STArray family);
-- this module re-exports them under GHC's module name so `import
-- Data.IORef (...)` compiles unchanged on both sides of the oracle.
--
-- Laziness is GHC's: writeIORef doesn't force the stored value, modifyIORef
-- stores the unevaluated `f old` (the classic space-leak shape — prefer
-- modifyIORef' for counters and accumulators), and modifyIORef' forces the
-- new value to WHNF before the store. `instance Eq (IORef a)` is pointer
-- identity.
--
-- The atomic family is base's, read on a host with one thread: nothing can
-- run between the read and the write of one IO action, so each is atomic
-- as it stands. Their laziness is base's too — atomicModifyIORef stores
-- the unevaluated new value and returns the unevaluated result (neither
-- `f old` nor the pair is forced); atomicModifyIORef' stores it the same
-- way and then forces the pair, the new value and the result to WHNF, in
-- that order, before it returns (so when one of them raises, the
-- reference already holds the new value's suspension, as under GHC);
-- atomicWriteIORef is writeIORef. mkWeakIORef is absent: the host has no weak reference with a
-- finalizer (see HASKDIFF).

atomicModifyIORef :: IORef a -> (a -> (a, b)) -> IO b
atomicModifyIORef ref f = do
    old <- readIORef ref
    let r = f old
    writeIORef ref (fst r)
    pure (snd r)

atomicModifyIORef' :: IORef a -> (a -> (a, b)) -> IO b
atomicModifyIORef' ref f = do
    old <- readIORef ref
    let r = f old
    writeIORef ref (fst r)
    case r of
        (new, b) -> new `seq` b `seq` pure b

atomicWriteIORef :: IORef a -> a -> IO ()
atomicWriteIORef ref x = writeIORef ref x
