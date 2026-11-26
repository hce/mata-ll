-- A class constraint at a type-family application that does not reduce
-- is solved by a given at that very type and by nothing else (review U4).
-- `Show (F a)` in a signature's context is the caller's to provide, at
-- the type the caller picks — where the application reduces and an
-- instance decides: through a list, a tuple and Maybe around it, a
-- superclass of the declared class (`Ord (F a)` gives `Eq (F a)`), a
-- where-bound helper, a second function that declares the same
-- constraint and hands it on, a polymorphic recursion, more types than
-- the specialization limit (`everywhere`). The same holds of a constraint
-- at a type variable applied to arguments (`Show (f a)`).
-- An instance method's type is the class signature's with the family
-- reduced at the instance. A family application nothing reduces is still
-- a type: a value may have it as long as no class is asked of it.
type family F a where
  F Int = Bool
  F Bool = Int
  F [a] = F a
  F (a, b) = F a

type family Fn a where
  Fn Int = Int -> Int
  Fn Bool = Bool

showF :: Show (F a) => a -> F a -> String
showF _ y = show y

showMore :: Show (F a) => a -> F a -> String
showMore _ y = show [y] <> show (y, Just y) <> go y
  where
    go v = show v <> "!"

same :: (Show (F a), Eq (F a)) => a -> F a -> F a -> String
same x p q = if p == q then showF x p else "differ"

ordered :: Ord (F a) => a -> F a -> F a -> Bool
ordered _ p q = p == q || [p] < [q]

countdown :: Show (F a) => Int -> a -> F a -> String
countdown 0 x y = showF x y
countdown n x y = countdown (n - 1) [x] y

data Pair f a = Pair (f a) (f a)

showBoth :: Show (f a) => Pair f a -> String
showBoth (Pair x y) = show x <> "/" <> show y

eqBoth :: Eq (f a) => Pair f a -> Bool
eqBoth (Pair x y) = x == y

class Step a where
  step :: a -> Fn a

instance Step Int where
  step x y = x + y

instance Step Bool where
  step b = not b

everywhere :: [String]
everywhere =
  [ same (1 :: Int) False False
  , same True 7 7
  , same [1 :: Int] True True
  , same [True] 8 8
  , same [[1 :: Int]] False False
  , same [[True]] 9 9
  , same (1 :: Int, ()) True True
  , same (True, ()) 10 10
  , same (1 :: Int, True) False False
  , same (True, True) 11 11
  , same ([1 :: Int], ()) True True
  , same ([True], ()) 12 12
  , same (1 :: Int, "s") False False
  , same (True, "s") 13 13
  , same ((1 :: Int, ()), ()) True True
  , same ((True, ()), ()) 14 14
  , same [(1 :: Int, ())] False False
  , same [(True, ())] 15 15
  , same (1 :: Int, [()]) True True
  , same (True, [()]) 16 17
  ]

neverReduces :: F String
neverReduces = undefined

keepIt :: a -> F a -> F a
keepIt _ y = y

main :: IO ()
main = do
  putStrLn (showF (1 :: Int) True)
  putStrLn (showF True 7)
  putStrLn (showF [[True]] 8)
  putStrLn (showMore (1 :: Int) False)
  putStrLn (showMore True 9)
  putStrLn (same True 7 7)
  putStrLn (same (2 :: Int) True False)
  print (ordered (1 :: Int) False True)
  print (ordered True 3 2)
  putStrLn (countdown 3 (2 :: Int) False)
  putStrLn (countdown 2 True 11)
  putStrLn (showBoth (Pair (Just (1 :: Int)) Nothing))
  putStrLn (showBoth (Pair [True] []))
  print (eqBoth (Pair (Just "a") (Just "a")))
  print (step (5 :: Int) 6)
  print (step True)
  print (keepIt (1 :: Int) True)
  mapM_ putStrLn everywhere
  putStrLn "ok"
