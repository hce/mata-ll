-- The Semigroup and Monoid instances base gives the Prelude's types:
-- Ordering (the first that is not EQ), the unit, Maybe (the element's
-- semigroup with Nothing as the identity), Either (the first Right, else
-- the last Left: a Semigroup only), tuples of two to five components
-- (componentwise) and IO actions (run both, combine the results) — beside
-- String and lists. `stimes`, the class's second method, has base's
-- default (repeated squaring, a positive multiplier) and base's
-- definition at each instance; a user instance gets the default, or
-- defines its own. Through `mconcat`, `foldMap` and a `Monoid a =>`
-- function, specialized and by dictionary.
-- Before: "No instance for 'Semigroup Ordering'" (and the others), and
-- `stimes` did not exist.

import Data.Foldable (fold)

newtype MaxI = MaxI Int deriving (Show)
instance Semigroup MaxI where
    (<>) (MaxI a) (MaxI b) = MaxI (if a >= b then a else b)

newtype Count = Count Int deriving (Show)
instance Semigroup Count where
    (<>) (Count a) (Count b) = Count (a + b)
    stimes n (Count a) = Count (fromIntegral n * a + 1000)
instance Monoid Count where
    mempty = Count 0

newtype Trace = Trace String deriving (Show)
instance Semigroup Trace where
    (<>) (Trace a) (Trace b) = Trace ("(" <> a <> b <> ")")

data AnyM = forall a. (Monoid a, Show a) => AnyM [a]

squash :: AnyM -> String
squash (AnyM xs) = show (mconcat xs) <> " " <> show (foldr (<>) mempty xs) <> " " <> show (stimes 2 (mconcat xs))

twice :: Monoid a => a -> a
twice x = x <> mempty <> x

comparing :: Ord b => (a -> b) -> a -> a -> Ordering
comparing f x y = compare (f x) (f y)

main :: IO ()
main = do
    print (LT <> GT, EQ <> GT, GT <> LT, EQ <> EQ, mempty :: Ordering, mconcat [EQ, EQ, LT, GT])
    print (comparing fst (1, "b") (1, "a") <> comparing snd (1, "b") (1, "a"), comparing fst (0, "b") (1, "a") <> comparing snd (0, "b") (1, "a"))
    print (() <> (), mempty :: (), mconcat [(), ()])
    print (Just [1] <> Nothing <> Just [2], Nothing <> Just "x", (Nothing :: Maybe String) <> Nothing, mempty :: Maybe [Int])
    print (mconcat [Just "a", Nothing, Just "b"], Just (MaxI 3) <> Just (MaxI 5), fold [Just [1], Just [2]])
    print (Left "a" <> (Right 1 :: Either String Int), (Right 1 :: Either String Int) <> Right 2, Left "a" <> (Left "b" :: Either String Int), (Right 1 :: Either String Int) <> Left "z")
    print (("a", [1]) <> ("b", [2]), mempty :: (String, [Int]), mconcat [("a", [1]), ("b", []), ("c", [3])])
    print (("a", [1], LT) <> ("b", [2], GT), ("a", "b", "c", "d") <> ("e", "f", "g", "h"), ("a", "b", "c", "d", [1]) <> ("e", "f", "g", "h", [2]))
    print (mempty :: (String, String, String), mempty :: (String, [Int], (), Ordering), mempty :: (String, String, String, String, [Int]))
    print (twice "ab", twice [1], twice (Just "m"), twice ("p", [2]), twice LT, twice ())
    r <- (putStrLn "one" >> pure "a") <> (putStrLn "two" >> pure "b")
    print r
    e <- (mempty :: IO String)
    print e
    c <- mconcat [pure [1], putStrLn "mid" >> pure [2], pure [3]]
    print c
    foldMap (\x -> print x) [1, 2, 3]
    print (stimes 3 "ab", stimes 0 "ab", stimes 2 [1, 2], stimes 0 [1], stimes 1 [9])
    print (stimes 3 LT, stimes 0 GT, stimes 5 (), stimes 0 ())
    print (stimes 2 (Just "x"), stimes 0 (Just "x"), stimes 2 (Nothing :: Maybe String), stimes 3 (Just (MaxI 2)))
    print (stimes 3 (Left 1 :: Either Int Int), stimes 1 (Right 2 :: Either Int Int))
    print (stimes 2 ("a", [1]), stimes 3 ("a", "b", "c"), stimes 2 ("a", "b", "c", "d"), stimes 2 ("a", "b", "c", "d", "e"))
    print (stimes 1 (MaxI 4), stimes 7 (MaxI 4), stimes 3 (Count 2))
    print (stimes 1 (Trace "x"), stimes 2 (Trace "x"), stimes 3 (Trace "x"), stimes 5 (Trace "x"), stimes 6 (Trace "x"), stimes 7 (Trace "x"))
    print (stimes (3 :: Integer) "z", stimes (2 :: Int) [True])
    catch (case stimes 0 (MaxI 1) of { MaxI n -> print n }) (\e2 -> putStrLn ("caught: " <> e2))
    catch (print (stimes (-1) [1])) (\e2 -> putStrLn ("caught: " <> e2))
    catch (print (stimes (-1) "s" == "")) (\e2 -> putStrLn ("caught: " <> e2))
    catch (print (stimes (-1) LT)) (\e2 -> putStrLn ("caught: " <> e2))
    catch (print (stimes (-2) (Just "x"))) (\e2 -> putStrLn ("caught: " <> e2))
    catch (print (stimes 0 (Right 1 :: Either Int Int))) (\e2 -> putStrLn ("caught: " <> e2))
    putStrLn (squash (AnyM ["a", "b"]))
    putStrLn (squash (AnyM [LT, GT]))
    putStrLn (squash (AnyM [Just [1], Nothing, Just [2]]))
    putStrLn (squash (AnyM [("a", [1]), ("b", [2])]))
    putStrLn (squash (AnyM [(), ()]))
    putStrLn (squash (AnyM [Count 1, Count 2]))
