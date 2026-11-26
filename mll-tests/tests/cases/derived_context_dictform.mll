-- U1 (2026-10 fresh-eyes review) and its Functor twin: a derived method
-- that reaches a field's instance through the instance context — the
-- VALUE methods `minBound`/`maxBound` of a parameterized product, `fmap`
-- over a field `f a` of a parameter `f` — must find it where nothing is
-- specialized. `data F16 f a = F16 (f a) deriving Functor` had no
-- context, so under polymorphic recursion its fmap called an unbound Lua
-- global. The derived context is inferred from what the methods demand
-- (`Functor f` here, `Bounded a` for a field `a`), and the dictionary
-- form is built from it.

data F16 f a = F16 (f a) deriving (Functor)
data FP a = FP [a] (Maybe a) (Int, a) (Int -> a) deriving (Functor)
data Box a = Box a deriving (Show, Eq, Ord, Bounded, Functor)
data Pr a b = Pr a b deriving (Show, Eq, Ord, Bounded, Functor)

class Total f where
  total :: f Int -> Int
instance Total Maybe where
  total (Just n) = n
  total Nothing = 0
instance Total Box where
  total (Box n) = n
instance Total f => Total (F16 f) where
  total (F16 x) = total x

go :: (Functor f, Total f) => Int -> f Int -> Int
go 0 x = total (fmap (+ 1) x)
go n x = go (n - 1) (F16 x)

bnd :: (Bounded a, Show a) => Int -> a -> String
bnd 0 x = show [minBound, x, maxBound]
bnd n x = bnd (n - 1) (Box x)

bnd2 :: (Bounded a, Show a) => Int -> a -> String
bnd2 0 x = show [minBound, x, maxBound]
bnd2 n x = bnd2 (n - 1) (Pr x True)


main :: IO ()
main = do
  print (go 0 (Just 1), go 3 (Just 1), go 2 (Box 5))
  putStrLn (bnd 0 True)
  putStrLn (bnd 2 False)
  putStrLn (bnd2 2 LT)
