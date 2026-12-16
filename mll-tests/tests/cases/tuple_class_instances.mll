-- A pair is a container of its SECOND component, as in base: `(,) a` —
-- the pair constructor applied to the first component's type — has
-- Functor, Foldable (one element: `length (x, y)` is 1) and Traversable
-- instances, and with a Monoid on the first component the writer
-- Applicative and Monad. So `fmap`, `sum`, `traverse` and their generic
-- kin accept a pair; a class over a container's element type meets a
-- tuple as its constructor applied to all components but the last. The
-- larger tuples have base's too: Functor up to the 7-tuple, Applicative
-- and Monad for triples and quadruples. An instance head may name the
-- constructor (`instance C ((,) a)`), and so may a signature.
-- Before: "Cannot unify 'a b' with '(String, c)'".

import Data.Foldable (toList, traverse_, fold, foldl')

class Container f where
    first :: f a -> Maybe a

instance Container ((,) e) where
    first (_, x) = Just x

instance Container [] where
    first [] = Nothing
    first (x : _) = Just x

second :: (,) a b -> b
second (_, y) = y

total :: Foldable t => t Int -> Int
total t = sum t + length t

bump :: Functor f => f Int -> f Int
bump x = fmap (+ 1) x

logged :: Int -> (String, Int)
logged n = ("<" <> show n <> ">", n * 2)

main :: IO ()
main = do
    print (fmap (+ 1) ("a", 2), (+ 1) <$> ("a", 2), 7 <$ ("a", 2))
    print (sum (1, 5), product (2, 5), length (1, 2), null (1, 2), elem 2 (1, 2), elem 1 (1, 2))
    print (toList ("x", 3), maximum (3, 4), minimum (3, 4), foldr (:) [] ("k", 1), foldl' (+) 10 ("k", 1))
    print (foldMap show ("k", 12), fold ("k", "v"), foldr1 (+) (0, 9), concatMap (\x -> [x, x]) ("k", 1))
    print (any even ("k", 1), all odd ("k", 1), total (7, 5), bump ("b", 1))
    traverse_ print ("k", "printed")
    mapM_ print ("k", 2)
    print (traverse (\x -> Just (x + 1)) ("a", 2), traverse (\x -> [x, x * 10]) ("a", 2))
    print (traverse (\_ -> Nothing :: Maybe Int) ("a", 2), sequenceA ("a", Just 1), mapM (\x -> [x]) ("a", 2))
    r <- traverse (\x -> do { print x; pure (x * 2) }) ("io", 21)
    print r
    print (pure 3 :: (String, Int))
    print (("a", (+ 1)) <*> ("b", 2), liftA2 (+) ("a", 1) ("b", 2), ("a", 1) *> ("b", 2), ("a", 1) <* ("b", 2))
    print (("a", 1) >>= \x -> ("b", x + 1), ("a", 1) >> ("b", 2), (return 5 :: ([Int], Int)))
    print (do { x <- logged 1; y <- logged x; pure (x + y) })
    print (mapM logged [1, 2, 3], traverse logged (Just 4), sequence [("a", 1), ("b", 2)])
    print (first ("k", 3), first [4, 5], first ([] :: [Int]), second ("k", 8))
    print (fmap (+ 1) ("a", "b", 3), fmap show (1, 2, 3, 4), fmap (* 2) (1, 2, 3, 4, 5))
    print (fmap (* 2) (1, 2, 3, 4, 5, 6), fmap (* 2) (1, 2, 3, 4, 5, 6, 7), 0 <$ ("a", "b", 3))
    print (pure 1 :: (String, [Int], Int), ("a", [1], (+ 1)) <*> ("b", [2], 2))
    print (("a", [1], 1) >>= \x -> ("b", [x], x + 1), (pure 1 :: (String, String, [Int], Int)))
    print (("a", "x", [1], (+ 1)) <*> ("b", "y", [2], 2), ("a", "x", [1], 1) >>= \x -> ("b", "y", [x], x + 1))
    print (fmap (fmap (+ 1)) [("a", 1), ("b", 2)], fmap (fmap (+ 1)) (Just ("a", 1)), sum (fmap snd [("a", 1), ("b", 2)]))
    print (fmap length ("k", [1, 2, 3]), length ("k", [1, 2, 3]), sum (snd <$> Just ("j", 2)), length [("a", 2), ("b", 4)])
