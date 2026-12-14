-- A local signature is checked like a top-level one: the class
-- constraints its body raises are reduced through the instances before
-- they are held against the signature's variables, so a signature at an
-- applied type — `go :: Int -> ST s Int` with a body that uses `pure` —
-- owes nothing for `s` (`Applicative (ST s)` asks nothing of it); it was
-- rejected with "No instance for 'Applicative s'" (Q138). The local `s`
-- is the binding's own variable unless the enclosing signature binds it
-- with a written `forall`, which scopes over the body (GHC's
-- ScopedTypeVariables). Also pinned: `fmap` at a partially applied
-- two-parameter newtype over a function (Q122).
newtype St s a = St (s -> (a, s))

instance Functor (St s) where
  fmap f (St g) = St (\s -> case g s of (a, s1) -> (f a, s1))

instance Applicative (St s) where
  pure a = St (\s -> (a, s))
  St f <*> St g = St (\s -> case f s of (h, s1) -> case g s1 of (a, s2) -> (h a, s2))

instance Monad (St s) where
  St g >>= f = St (\s -> case g s of (a, s1) -> case f a of St h -> h s1)

runSt :: St s a -> s -> (a, s)
runSt (St g) = g

tick :: St Int Int
tick = St (\s -> (s, s + 1))

newtype Rd r a = Rd (r -> a)

instance Functor (Rd r) where
  fmap f (Rd g) = Rd (\x -> f (g x))

runRd :: Rd r a -> r -> a
runRd (Rd g) = g

ask :: Rd r r
ask = Rd (\x -> x)

viaWhere :: Int -> ST s Int
viaWhere x = go x
  where
    go :: Int -> ST s Int
    go k = pure (k + 1)

scopedForall :: forall s. Int -> ST s Int
scopedForall x = go x
  where
    go :: Int -> ST s Int
    go k = do
      arr <- newSTArray 1 k
      v <- readSTArray arr 0
      writeSTArray arr 0 (v * 2)
      readSTArray arr 0

viaLet :: Int -> ST s Int
viaLet x =
  let go :: Int -> ST s Int
      go k = pure (k + 1)
  in go x

inIO :: Int -> IO Int
inIO x = go x
  where
    go :: Int -> IO Int
    go k = pure (k + 1)

noSignature :: Int -> ST s Int
noSignature x = go x
  where
    go k = pure (k + 1)

userMonad :: Int -> St s Int
userMonad x = go x
  where
    go :: Int -> St s Int
    go k = pure (k + 1)

userMonadDo :: Int -> St Int Int
userMonadDo x = go x
  where
    go :: Int -> St Int Int
    go k = do
      a <- tick
      b <- tick
      pure (a + b + k)

anyMonad :: Int -> (Maybe Int, [Int])
anyMonad x = (go x, go x)
  where
    go :: Monad m => Int -> m Int
    go k = do
      a <- pure k
      return (a + 1)

readerLocal :: Int -> Int
readerLocal e = runRd inc e
  where
    inc = fmap (\n -> n + 1) ask

main :: IO ()
main = do
  print (runST (viaWhere 4), runST (scopedForall 4), runST (viaLet 5), runST (noSignature 6))
  r <- inIO 4
  print r
  print (fst (runSt (userMonad 4) "s"), runSt (userMonadDo 4) 10)
  print (anyMonad 7)
  print (runRd (fmap (\x -> x + 1) (Rd (\_ -> 1))) undefined)
  let m = fmap (\n -> n * 2) ask
  print (runRd m (21 :: Int), readerLocal 1)
