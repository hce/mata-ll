-- U17 (2026-10 fresh-eyes review): a newtype derived Show, Eq and Ord
-- only. Every derive runs over a newtype as over a data type with that
-- one constructor: Bounded, Functor (a function, a list, a tuple, a
-- phantom parameter, a parameter `f`, a continuation), specialized and
-- under polymorphic recursion. Matching a newtype constructor evaluates
-- nothing, so `fmap (const 1) undefined` is defined at a newtype.

newtype Id a = Id a deriving (Show, Eq, Ord, Functor, Bounded)
newtype Wrap = Wrap Bool deriving (Show, Eq, Ord, Bounded)
newtype Fn a = Fn (Int -> a) deriving (Functor)
newtype Rec a = Rec { unRec :: [a] } deriving (Show, Eq, Ord, Functor)
newtype Tup a = Tup (a, a) deriving (Show, Functor, Bounded)
newtype Ph a = Ph Int deriving (Show, Eq, Ord, Bounded, Functor)
newtype Comp f a = Comp (f a) deriving (Functor)
newtype Cont a = Cont ((a -> Int) -> Int) deriving (Functor)

probe :: String -> IO String -> IO ()
probe name act = do
  r <- try act
  case r of
    Left _ -> putStrLn (name <> ": raised")
    Right s -> putStrLn (name <> ": " <> s)

ev :: String -> IO String
ev s = if s == s then pure s else pure s

class Total f where
  total :: f Int -> Int
instance Total Maybe where
  total (Just n) = n
  total Nothing = 0
instance Total f => Total (Comp f) where
  total (Comp x) = total x
instance Total Id where
  total (Id n) = n

go :: (Functor f, Total f) => Int -> f Int -> Int
go 0 x = total (fmap (+ 1) x)
go n x = go (n - 1) (Comp x)

bnd :: (Bounded a, Show a) => Int -> a -> String
bnd 0 x = show [minBound, x, maxBound]
bnd n x = bnd (n - 1) (Id x)

main :: IO ()
main = do
  print (fmap (+ (1 :: Int)) (Id 3), minBound :: Id Bool, maxBound :: Id (Id Bool))
  print (minBound :: Wrap, maxBound :: Wrap)
  case fmap show (Fn (\n -> n + 1)) of Fn g -> putStrLn (g 4)
  print (fmap (+ 1) (Rec [1, 2 :: Int]), unRec (fmap show (Rec [True])))
  print (fmap not (Tup (True, False)), minBound :: Tup Bool, maxBound :: Tup Bool)
  print (fmap show (Ph 3 :: Ph Bool), minBound :: Ph (Int -> Int), Ph 1 < (Ph 2 :: Ph (IO ())))
  case fmap (+ 1) (Comp (Just (1 :: Int))) of Comp m -> print m
  case fmap show (Cont (\k -> k (5 :: Int) + 1)) of Cont c -> print (c (\s -> 10))
  print (go 0 (Just 1), go 3 (Just 1), go 2 (Id 5))
  putStrLn (bnd 2 False)
  probe "fmap-undef" (ev (case fmap (\x -> (1 :: Int)) (undefined :: Id Int) of Id n -> show n))
  probe "fmap-const" (ev (case fmap (\x -> (1 :: Int)) (Id (undefined :: Int)) of Id n -> show n))
  probe "tup-undef" (ev (case fmap not (Tup undefined) of Tup _ -> "whnf"))
  probe "bounded-undef" (ev (case (minBound :: Id Int) of Id _ -> "whnf"))
  probe "showsPrec-d" (ev (showsPrec undefined (Id True) ""))
