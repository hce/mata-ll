-- `<$` is a Functor method with base's default `fmap . const`, and
-- Traversable has GHC's four methods (traverse, sequenceA, mapM,
-- sequence) with the minimal definition `traverse | sequenceA`: an
-- instance that gives `sequenceA` alone is complete, and one may define
-- `<$`, `mapM` or `sequence` itself. A derived Functor and the builtin
-- functors have `<$` too; the methods work specialized, through a
-- `Functor f =>` / `Traversable t =>` function and past the
-- specialization limit.
-- Before, `<$`, `sequenceA`, `mapM` and `sequence` were Prelude functions
-- no instance could define, and `traverse` was required.

data Pair a = Pair a a deriving (Show)

instance Functor Pair where
    fmap f (Pair a b) = Pair (f a) (f b)

instance Foldable Pair where
    foldr f z (Pair a b) = f a (f b z)

instance Traversable Pair where
    sequenceA (Pair a b) = liftA2 Pair a b

data Loud a = Loud a deriving (Show)

instance Functor Loud where
    fmap f (Loud a) = Loud (f a)
    (<$) x _ = Loud x

instance Foldable Loud where
    foldMap f (Loud a) = f a

instance Traversable Loud where
    traverse f (Loud a) = fmap Loud (f a)
    mapM f (Loud a) = f a >>= \_ -> f a >>= \y -> pure (Loud y)
    sequence (Loud a) = a >>= \x -> pure (Loud x)

data Tree a = Leaf | Node (Tree a) a (Tree a) deriving (Show, Functor)

data AnyT = forall t. (Traversable t, Show (t Int), Show (t String)) => AnyT (t Int)

over :: AnyT -> String
over (AnyT t) = show (traverse (\x -> if x > 0 then Just (x + 1) else Nothing) t)
    <> " " <> show (mapM (\x -> [show x]) t) <> " " <> show (fmap (* 2) t) <> " " <> show ("r" <$ t)
    <> " " <> show (sequenceA (fmap (\x -> [x]) t)) <> " " <> show (sum t)

blank :: Functor f => f a -> f ()
blank x = () <$ x

each :: (Traversable t, Monad m) => (a -> m b) -> t a -> m (t b)
each f t = mapM f t

main :: IO ()
main = do
    print (7 <$ Pair 1 2, 7 <$ Loud 1, 7 <$ Node Leaf 1 Leaf, 7 <$ [1, 2], 7 <$ Just 1, 7 <$ (Right 1 :: Either String Int))
    print (blank (Pair 1 2), blank (Loud 1), blank [1, 2], blank (Just 1), blank (Node Leaf 1 Leaf), blank ("k", 1))
    r <- "io" <$ pure 1
    print r
    print (traverse (\x -> Just (x + 1)) (Pair 1 2), traverse (\x -> if x > 1 then Just x else Nothing) (Pair 1 2))
    print (sequenceA (Pair [1, 2] [3]), mapM (\x -> [x, x * 10]) (Pair 1 2), sequence (Pair (Just 1) (Just 2)))
    print (traverse (\x -> [x, x + 1]) (Loud 1), sequenceA (Loud (Just 1)), sequence (Loud [1, 2]))
    print (mapM (\x -> [x, x + 1]) (Loud 1), traverse (\x -> [x, x + 1]) (Loud 1))
    _ <- mapM print (Loud "twice")
    q <- traverse (\x -> do { print x; pure (x * 2) }) (Pair 1 2)
    print q
    w <- each (\x -> do { print x; pure (show x) }) (Pair 3 4)
    print w
    print (each (\x -> Just x) [1, 2], each (\x -> [x]) (Just 1), each (\x -> Right x :: Either String Int) (Pair 1 2))
    print (sequenceA [Just 1, Just 2], sequenceA [Just 1, Nothing], sequence [[1, 2], [3]], mapM (\x -> Just x) [1, 2])
    print (sequenceA (Just [1, 2]), sequence (Right (Just 1) :: Either String (Maybe Int)), mapM (\x -> [x]) (Left "l" :: Either String Int))
    putStrLn (over (AnyT (Pair 1 2)))
    putStrLn (over (AnyT (Loud 0)))
    putStrLn (over (AnyT [1, 2]))
    putStrLn (over (AnyT (Just 3)))
    putStrLn (over (AnyT ("k", 4)))
