module Main where

-- Q26 (2026-10 fresh-eyes review): a class method's own context is
-- carried at every type GHC2021 allows it at. A constraint on the CLASS
-- variable (`eqm :: Eq a => a -> a -> Bool`, ConstrainedClassMethods) is
-- owed by a use at the type it picks and is a given at the instance's
-- type inside each instance's body (`Eq [a]` at `instance Key [a]`, so a
-- default body `x == y` needs no `Eq a` in the instance's context); a
-- constraint at a compound type (`showIt :: Show (f a) => f a ->
-- String`, `lst :: Show [a] => a -> String`, FlexibleContexts) likewise.
-- Both were rejected at the class declaration. Shapes: default bodies
-- that use the context, explicit bodies, a superclass through the
-- context (`ordm`'s `Ord a` answers `==`), a nullary method (`zero ::
-- Num a => a`), a context on the class variable and on the method's own
-- (`pairUp`), instances at concrete and at parameterized types, an
-- instance whose type lacks the class (`Key Blob` has no `Eq`, `Ord`,
-- `Num` or `Show`: still an instance, as in GHC, and its other methods
-- work); the specialized world, the dictionary-passing world
-- (polymorphic recursion, an existential, a method used at more types
-- than the specialization limit).

class Container f where
    toL :: f a -> [a]
    showIt :: Show (f a) => f a -> String
    showIt x = "<" <> show x <> ">"
    same :: Eq (f a) => f a -> f a -> Bool
    same x y = x == y

instance Container Maybe where
    toL Nothing = []
    toL (Just x) = [x]

instance Container [] where
    toL xs = xs
    showIt xs = "L" <> show xs

class Key a where
    eqm :: Eq a => a -> a -> Bool
    eqm x y = x == y
    ordm :: Ord a => a -> a -> String
    ordm x y = if x < y then "lt" else (if x == y then "eq" else "ge")
    label :: a -> String
    zero :: Num a => a
    zero = 0
    pairUp :: (Show a, Show b) => a -> b -> String
    pairUp x y = show x <> "&" <> show y
    lst :: Show [a] => a -> String
    lst x = show [x, x]

data Blob = Blob

instance Key Blob where
    label _ = "blob"

instance Key Int where
    label n = "i" <> show n

instance Key Bool where
    label b = if b then "t" else "f"
    eqm _ _ = True

instance Key a => Key [a] where
    label xs = mconcat (map label xs)

instance Key a => Key (Maybe a) where
    label Nothing = "n"
    label (Just x) = "j" <> label x
    ordm _ _ = "maybe"

data Pair a b = Pair a b deriving (Show, Eq)

instance (Key a, Key b) => Key (Pair a b) where
    label (Pair a b) = label a <> label b
    eqm (Pair a _) (Pair b _) = label a == label b

deep :: (Key a, Ord a, Show a) => Int -> a -> String
deep 0 x = label x <> (if eqm x x then "=" else "/") <> ordm x x <> pairUp x [x] <> lst x
deep n x = deep (n - 1) [x]

plain :: Key a => Int -> a -> String
plain 0 x = label x
plain n x = plain (n - 1) [x]

data Some = forall a. (Key a, Ord a, Show a) => Some a

unpack :: Some -> String
unpack (Some x) = label x <> ordm x x <> (if eqm x x then "=" else "/") <> lst x <> pairUp x True

data Any = forall a. Key a => Any a

viaC :: (Container f, Show (f a), Eq (f a)) => f a -> String
viaC x = showIt x <> (if same x x then "=" else "/") <> show (length (toL x))

deepC :: (Container f, Show (f a), Eq (f a)) => Int -> b -> f a -> String
deepC 0 _ x = showIt x <> (if same x x then "=" else "/")
deepC n y x = deepC (n - 1) [y] x

main :: IO ()
main = do
    putStrLn (showIt (Just (1 :: Int)))
    putStrLn (showIt [True, False])
    print (same (Just "a") (Just "b"))
    print (same [1 :: Int] [1])
    print (eqm (1 :: Int) 2)
    print (eqm True False)
    print (eqm [1 :: Int] [1])
    putStrLn (ordm (1 :: Int) 2)
    putStrLn (ordm (Just True) Nothing)
    putStrLn (ordm [True] [False])
    print (zero + (1 :: Int))
    putStrLn (pairUp (1 :: Int) "s")
    putStrLn (pairUp [True] (2 :: Int))
    putStrLn (lst (Just (3 :: Int)))
    putStrLn (deep 0 (5 :: Int))
    putStrLn (deep 2 True)
    putStrLn (deep 1 (Just (1 :: Int)))
    putStrLn (unpack (Some (7 :: Int)))
    putStrLn (unpack (Some [Just True]))
    mapM_ (putStrLn . unpack) [Some False, Some [1 :: Int, 2]]
    putStrLn (viaC (Just True))
    putStrLn (viaC [1 :: Int, 2])
    putStrLn (deepC 2 True (Just "x"))
    putStrLn (deepC 3 True [Just (1 :: Int)])
    putStrLn (label Blob)
    putStrLn (label [Blob, Blob])
    putStrLn (plain 2 Blob)
    mapM_ (\(Any x) -> putStrLn (label x)) [Any Blob, Any [Just Blob]]
    print (eqm (Just (1 :: Int)) Nothing)
    print (eqm (Just True) (Just True))
    print (eqm (Pair (1 :: Int) True) (Pair 1 False))
    print (eqm (Pair True (1 :: Int)) (Pair False 1))
    print (eqm [[1 :: Int]] [[1]])
    print (eqm [[True]] [[False]])
    print (eqm [Just (1 :: Int)] [Just 1])
    print (eqm [Just True] [Nothing])
    print (eqm (Just [1 :: Int]) (Just [1]))
    print (eqm (Just [True]) (Just []))
    print (eqm (Just (Just (1 :: Int))) (Just (Just 1)))
    print (eqm (Just (Just True)) (Just Nothing))
    print (eqm [Pair (1 :: Int) True] [Pair 1 True])
    print (eqm (Just (Pair True True)) (Just (Pair True True)))
    print (eqm (Pair [1 :: Int] True) (Pair [1] False))
    print (eqm (Pair (Just True) [True]) (Pair Nothing [True]))
    print (eqm [[[1 :: Int]]] [[[1]]])
    print (eqm [[[True]]] [[[True]]])
    print (eqm [[Just (2 :: Int)]] [[Just 2]])
    print (eqm [Just [True]] [Just [False]])

-- expect: <Just 1>
-- expect: L[True,False]
-- expect: False
-- expect: True
-- expect: False
-- expect: True
-- expect: True
-- expect: lt
-- expect: maybe
-- expect: ge
-- expect: 1
-- expect: 1&"s"
-- expect: [True]&2
-- expect: [Just 3,Just 3]
-- expect: i5=eq5&[5][5,5]
-- expect: t=eq[[True]]&[[[True]]][[[True]],[[True]]]
-- expect: ji1=eq[Just 1]&[[Just 1]][[Just 1],[Just 1]]
-- expect: i7eq=[7,7]7&True
-- expect: jteq=[[Just True],[Just True]][Just True]&True
-- expect: feq=[False,False]False&True
-- expect: i1i2eq=[[1,2],[1,2]][1,2]&True
-- expect: <Just True>=1
-- expect: L[1,2]=2
-- expect: <Just "x">=
-- expect: L[Just 1]=
-- expect: blob
-- expect: blobblob
-- expect: blob
-- expect: blob
-- expect: jblob
-- expect: False
-- expect: True
-- expect: True
-- expect: False
-- expect: True
-- expect: False
-- expect: True
-- expect: False
-- expect: True
-- expect: False
-- expect: True
-- expect: False
-- expect: True
-- expect: True
-- expect: True
-- expect: False
-- expect: True
-- expect: True
-- expect: True
-- expect: False
