module Main where

-- Q158 (2026-10 fresh-eyes review): a signature's context is a set of
-- givens at whatever type it is written at, and a wanted is looked up
-- among them before any instance is tried. `total :: Size (Pair a b) =>
-- …` owes its body `Size (Pair a b)` and nothing else; it used to be
-- reduced through the `Pair` instance to `Size a` and `Size b`, which
-- the signature never promised ("No instance for 'Size a'"). Shapes: a
-- given at a data type, at a list, at a ground type, at a type-family
-- application beside one at a constructor, a superclass through a
-- compound given (`Ord (Pair a b)` answers `==`), a wanted that an
-- instance reduces TO the given (`Size [Pair a b]`, `Size (Maybe (Pair
-- a b))`), a caller that passes its own given on, a caller that owes the
-- callee's given from an instance, a where-bound and a let-bound helper
-- that use the given; the dictionary-passing world
-- (polymorphic recursion in an unrelated variable, polymorphic
-- recursion that grows the given's own type so the dictionary for
-- `Size [[a]]` is the list instance over the parameter for `Size [a]`,
-- more instantiations of one function than the specialization limit)
-- and an existential.

class Size a where
    size :: a -> Int

data Pair a b = Pair a b deriving (Show, Eq, Ord)

type family Elem c where
    Elem [e] = e
    Elem (Maybe e) = e

instance Size Int where
    size n = n

instance Size Bool where
    size b = if b then 1 else 0

instance Size a => Size [a] where
    size xs = sum (map size xs)

instance (Size a, Size b) => Size (Pair a b) where
    size (Pair a b) = size a + size b

instance Size a => Size (Maybe a) where
    size Nothing = 0
    size (Just x) = 1 + size x

total :: Size (Pair a b) => Pair a b -> Int
total p = size p

nested :: Size (Pair a b) => Pair a b -> Int
nested p = size [p, p] + size (Just p)

passOn :: Size (Pair a b) => Pair a b -> Int
passOn p = total p + nested p

fromParts :: (Size a, Size b) => a -> b -> Int
fromParts a b = total (Pair a b)

polyrec :: Size (Pair a b) => Int -> c -> Pair a b -> Int
polyrec 0 _ p = size p
polyrec n c p = polyrec (n - 1) [c] p + size [p]

grow :: (Size [a], Show a) => Int -> a -> String
grow 0 x = show x <> ":" <> show (size [x, x])
grow n x = grow (n - 1) [x]

cmp :: Ord (Pair a b) => Pair a b -> Pair a b -> String
cmp p q = if p == q then "eq" else (if p < q then "lt" else "gt")

showF :: (Show (f a), Functor f) => f a -> String
showF x = show x

shl :: Show [a] => a -> String
shl x = show [x, x]

ground :: Show Int => Int -> String
ground n = show n

firstOf :: (Show (Elem c), Show [Elem c]) => Elem c -> c -> String
firstOf e _ = show e <> show [e]

helper :: Size (Pair a b) => Pair a b -> Int
helper p = go 3 + twice [p]
  where
    go n = size p + n
    twice x = size x + size (Just x)

letg :: Size [a] => a -> Int
letg x =
    let both y = size [x] + size y
    in both [[x]] + both [[x], [x, x]]

many :: Size [a] => a -> Int
many x = size [x, x, x]

data Some = forall a. Size a => Some a

viaSome :: Some -> Int
viaSome (Some x) = size x

main :: IO ()
main = do
    print (total (Pair (1 :: Int) True))
    print (nested (Pair (1 :: Int) [True, True]))
    print (passOn (Pair [1 :: Int, 2] (Just True)))
    print (fromParts (4 :: Int) [Just True])
    print (polyrec 3 True (Pair (2 :: Int) (Just (3 :: Int))))
    putStrLn (grow 2 (1 :: Int))
    putStrLn (grow 1 True)
    putStrLn (cmp (Pair (1 :: Int) "a") (Pair 1 "b"))
    putStrLn (cmp (Pair True (2 :: Int)) (Pair True 2))
    putStrLn (showF (Just (1 :: Int)))
    putStrLn (showF [True])
    putStrLn (shl (1 :: Int))
    putStrLn (shl "s")
    putStrLn (ground 4)
    putStrLn (firstOf (1 :: Int) [2])
    putStrLn (firstOf "m" (Just "n"))
    print (viaSome (Some (Pair (1 :: Int) (2 :: Int))))
    print (map viaSome [Some (3 :: Int), Some [Pair True True]])
    print (helper (Pair (1 :: Int) True))
    print (letg (2 :: Int))
    print (many (1 :: Int))
    print (many True)
    print (many [1 :: Int])
    print (many [True])
    print (many (Just (1 :: Int)))
    print (many (Just True))
    print (many (Pair (1 :: Int) True))
    print (many (Pair True (1 :: Int)))
    print (many (Pair (1 :: Int) (2 :: Int)))
    print (many (Pair True True))
    print (many [[1 :: Int]])
    print (many [[True]])
    print (many [Just (1 :: Int)])
    print (many [Just True])
    print (many (Just [1 :: Int]))
    print (many (Just [True]))
    print (many (Just (Just (1 :: Int))))
    print (many (Just (Just True)))
    print (many [Pair (1 :: Int) True])
    print (many (Just (Pair True True)))
    print (many (Pair [1 :: Int] True))
    print (many (Pair (Just True) [True]))
    print (many [[[1 :: Int]]])

-- expect: 2
-- expect: 10
-- expect: 21
-- expect: 6
-- expect: 24
-- expect: [[1]]:2
-- expect: [True]:2
-- expect: lt
-- expect: eq
-- expect: Just 1
-- expect: [True]
-- expect: [1,1]
-- expect: ["s","s"]
-- expect: 4
-- expect: 1[1]
-- expect: "m"["m"]
-- expect: 3
-- expect: [3,2]
-- expect: 10
-- expect: 12
-- expect: 3
-- expect: 3
-- expect: 3
-- expect: 3
-- expect: 6
-- expect: 6
-- expect: 6
-- expect: 6
-- expect: 9
-- expect: 6
-- expect: 3
-- expect: 3
-- expect: 6
-- expect: 6
-- expect: 6
-- expect: 6
-- expect: 9
-- expect: 9
-- expect: 6
-- expect: 9
-- expect: 6
-- expect: 9
-- expect: 3
