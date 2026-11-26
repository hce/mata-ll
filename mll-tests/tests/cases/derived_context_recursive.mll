-- Derived contexts of mutually recursive types are solved together: `A`
-- and `B` reach `a` only through a phantom, so neither needs `Show a`;
-- `M` and `N` hold an `a`, so both do; a recursive type with and without
-- a field of its parameter.

data A a = A (B a) | AN deriving (Show, Eq, Ord)
data B a = B (A a) Int | BN (Ph a) deriving (Show, Eq, Ord)
data Ph a = Ph deriving (Show, Eq, Ord)
data M a = M (N a) | MN deriving (Show, Eq, Ord)
data N a = N (M a) a deriving (Show, Eq, Ord)
data Rec a = Rec a (Rec a) | End deriving (Show, Eq, Ord)
data PhRec a = PhRec (PhRec a) | PhEnd deriving (Show, Eq, Ord)
main :: IO ()
main = do
  print (A (B AN 1) :: A (Int -> Int))
  print (A (BN Ph) == (AN :: A (IO ())))
  print (M (N MN 1), M (N MN 1) < M (N MN (2 :: Int)))
  print (Rec 1 (Rec 2 End), PhRec PhEnd :: PhRec (Int -> Int))
  print (compare (PhRec PhEnd :: PhRec (Int -> Int)) PhEnd)
