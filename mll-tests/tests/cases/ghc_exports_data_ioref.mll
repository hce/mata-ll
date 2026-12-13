-- Data.IORef exports what GHC's Data.IORef exports on a host with one thread: the type IORef and the atomic family next to the five core functions, with base's laziness.
import Data.IORef (IORef, newIORef, readIORef, writeIORef, modifyIORef, modifyIORef', atomicModifyIORef, atomicModifyIORef', atomicWriteIORef)

bump :: IORef Int -> IO Int
bump ref = atomicModifyIORef' ref (\n -> (n + 1, n))

main :: IO ()
main = do
    ref <- newIORef (10 :: Int)
    a <- bump ref
    b <- bump ref
    c <- readIORef ref
    print (a, b, c)
    old <- atomicModifyIORef ref (\n -> (n * 2, show n))
    now <- readIORef ref
    print (old, now)
    atomicWriteIORef ref 5
    modifyIORef ref (\n -> n + 1)
    modifyIORef' ref (\n -> n * 3)
    readIORef ref >>= print
    lazy <- newIORef (0 :: Int)
    atomicModifyIORef lazy (\_ -> (undefined, ()))
    atomicWriteIORef lazy 1
    readIORef lazy >>= print
    r1 <- atomicModifyIORef lazy (\n -> (n + 1, undefined :: Int))
    readIORef lazy >>= print
    e1 <- try (atomicModifyIORef' lazy (\_ -> (undefined, ())))
    print (either (\_ -> "strict variant forced the new value") (\_ -> "not forced") e1)
    e1r <- try (readIORef lazy >>= print)
    print (either (\_ -> "and the reference holds it") (\_ -> "and the reference kept the old value") e1r)
    writeIORef lazy 2
    e2 <- try (atomicModifyIORef' lazy (\n -> (n + 1, undefined :: Int)) >>= \_ -> pure ())
    print (either (\_ -> "strict variant forced the result") (\_ -> "not forced") e2)
    readIORef lazy >>= print
    e3 <- try (atomicModifyIORef' lazy undefined)
    print (either (\_ -> "strict variant forced the pair") (\_ -> "not forced") e3)
    writeIORef lazy 3
    readIORef lazy >>= print
    writeIORef lazy 7
    refs <- newIORef [lazy]
    inner <- readIORef refs
    mapM_ (\r -> readIORef r >>= print) inner
    print (ref == ref, ref == lazy)
