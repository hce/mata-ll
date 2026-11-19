-- A data declaration's constructor list is optional (Haskell 2010 §4.2.1):
-- `data Void` is a type with an empty constructor set — named in signatures,
-- a type argument, a phantom index, parameterised, written with GADT
-- syntax, given instances by hand and derived ones (Show, Eq, Ord, Functor:
-- a method that consumes a value evaluates it, `==` and `compare` answer
-- without looking). The case without alternatives eliminates it
-- (`case v of {}`, and with layout a `case v of` whose next line is not
-- indented past the enclosing block): it is exhaustive at such a type and
-- at a GADT index no constructor returns, has any result type and evaluates
-- its scrutinee. (F12n)
data Void

data Phantom a

data Open
data Closed

newtype Door s = Door Int deriving Show

data Tagged t a = Tagged a deriving (Show, Eq)

data Opt a = None | Some a deriving Show

data V deriving (Show, Eq, Ord)
data P a deriving (Show, Eq, Ord, Functor)

data G where
data H a where
  deriving Show

data Nat = Z | S Nat

data Fin n where
  FZ :: Fin ('S n)
  FS :: Fin n -> Fin ('S n)

class Describe a where
  describe :: a -> String

instance Describe Void where
  describe v = case v of {}

instance Describe (Phantom a) where
  describe _ = "phantom"

instance Show Void where
  show v = absurd v

absurd :: Void -> a
absurd v = case v of {}

absurdLayout :: Void -> Int
absurdLayout v = case v of

keep :: Opt Void -> Int
keep None = 0
keep (Some v) = absurd v

fromRight :: Either Void a -> a
fromRight (Right a) = a
fromRight (Left v) = absurd v

open :: Door Closed -> Door Open
open (Door n) = Door (n + 1)

size :: [Void] -> Int
size = length

mapped :: [P Int] -> Int
mapped ps = length (map (fmap (+ 1)) ps)

elimP :: P a -> b
elimP p = case p of {}

elimG :: G -> (Int, String)
elimG g = (case g of)

inWhere :: Void -> Int
inWhere v = go + 1
  where
    go = case v of

nested :: Either Void Int -> Int
nested e = case e of { Right n -> n; Left v -> case v of {} }

inLambda :: [Void] -> [Int]
inLambda vs = map (\v -> case v of {}) vs

inDo :: Maybe Void -> IO ()
inDo m = do
  case m of
    Nothing -> putStrLn "nothing"
    Just v -> case v of
  putStrLn "done"

noFin :: Fin 'Z -> a
noFin x = case x of {}

count :: Fin ('S 'Z) -> Int
count f = case f of
  FZ -> 0
  FS n -> noFin n

main :: IO ()
main = do
  print (keep None, fromRight (Right 3), size [], open (Door 1), nested (Right 4))
  print (Tagged 1 :: Tagged Void Int, Tagged 2 == (Tagged 2 :: Tagged Open Int), [None, Some 5])
  print (length ([] :: [V]), ([] :: [V]) == [], show ([] :: [P Int]), (Left 3 :: Either Int V), compare ([] :: [V]) [])
  print ((undefined :: V) == undefined, (undefined :: V) /= undefined, compare (undefined :: V) undefined)
  print ((undefined :: V) < undefined, (undefined :: V) <= undefined, (undefined :: P Int) > undefined, (undefined :: P Int) >= undefined)
  print (mapped [], describe (undefined :: Phantom Int), map describe ([] :: [Void]), inLambda [], show ([] :: [H Int]))
  print (map show ([] :: [Void]), length [absurdLayout, inWhere], length [elimP :: P Int -> Int], length [elimG])
  print (fst (1 :: Int, absurd undefined :: Int), length [absurd undefined :: Int], const 2 (elimP (undefined :: P Int) :: Int))
  print (count FZ, length [noFin :: Fin 'Z -> Int])
  inDo Nothing
