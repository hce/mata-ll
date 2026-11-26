-- A type-family equation matches exactly the types GHC's matches (review
-- U14): every monotype is a pattern. A function type matches a function
-- type of the same multiplicity (the equation with `a -> b` used to match
-- nothing, without a word), and a multiplicity variable on the arrow
-- matches either; a tuple, a list and an applied constructor match by
-- structure; a type variable applied to an argument (`f a`) matches every
-- type that is an application — a constructor application, a list, an
-- action, and a tuple or a function type, `(,) a` and `(->) a` applied to
-- their last component; a wildcard is a variable of its
-- own; a variable written twice matches equal types only; an application
-- with more arguments than the family takes applies the reduct to the
-- rest. A closed family takes the first equation that applies: a later
-- one fires on an argument that is apart from every earlier equation, or
-- not apart from one that would give the same result (`And x 'True` is
-- `x` by the second equation: the first agrees wherever both apply).
data Nat = Z | S Nat

type family Arg f where
  Arg (a -> b) = a

type family Res f where
  Res (a -> b) = b

type family Fst t where
  Fst (a, b) = a

type family Third t where
  Third (a, b, c) = c

type family Elem c where
  Elem [a] = a
  Elem (Maybe a) = a
  Elem (Either a b) = b

type family Unwrap t where
  Unwrap (f a) = a

type family Head t where
  Head (f a) = f

type family IsFun t where
  IsFun (a -> b) = Bool
  IsFun a = Int

type family Arity t where
  Arity (a -> b) = 'S (Arity b)
  Arity a = 'Z

type family Same a b where
  Same a a = Bool
  Same a b = Int

type family Wild a b where
  Wild Int _ = Bool
  Wild _ Bool = String
  Wild _ _ = Int

type family Inner t where
  Inner (Maybe (_, a)) = a
  Inner _ = ()

type family IOArg t where
  IOArg (IO a) = a

type family UnitF t where
  UnitF () = Int

type family Curry t where
  Curry ((a, b) -> c) = a -> b -> c

type family Pred n where
  Pred ('S n) = n

type family Lin t where
  Lin (a %1 -> b) = Bool
  Lin (a -> b) = Int
  Lin a = String

type family AnyArrow t where
  AnyArrow (a %m -> b) = (b, a)

type family SameArrow t where
  SameArrow (a %m -> b) = b %m -> a

type family Last t where
  Last (f a) = a
  Last b = Bool

type family And a b where
  And 'True b = b
  And a 'True = a
  And 'False 'False = 'False

data SNat n where
  SZ :: SNat 'Z
  SS :: SNat n -> SNat ('S n)

toInt :: SNat n -> Int
toInt SZ = 0
toInt (SS m) = 1 + toInt m

data BoolW b where
  WT :: BoolW 'True
  WF :: BoolW 'False

tagW :: BoolW b -> String
tagW WT = "t"
tagW WF = "f"

n1 :: SNat (Arity (Int -> Bool -> String))
n1 = SS (SS SZ)

n2 :: SNat (Arity Int)
n2 = SZ

n3 :: SNat (Pred ('S ('S 'Z)))
n3 = SS SZ

a1 :: Arg (Int -> Bool)
a1 = 5

a2 :: Res (Int -> Bool)
a2 = True

a3 :: Fst (Int, String)
a3 = 7

a4 :: Third (Int, String, Bool)
a4 = False

a5 :: Elem [Int]
a5 = 9

a6 :: Elem (Maybe String)
a6 = "m"

a7 :: Elem (Either Int Bool)
a7 = True

a8 :: Unwrap (Maybe Int)
a8 = 11

a9 :: Head (Maybe Int) String
a9 = Just "h"

b1 :: IsFun (Int -> Int)
b1 = True

b2 :: IsFun Int
b2 = 13

b3 :: Same Int Int
b3 = False

b4 :: Same Int Bool
b4 = 15

b5 :: Wild Int String
b5 = True

b6 :: Wild String Bool
b6 = "w"

b7 :: Wild String String
b7 = 17

b8 :: IOArg (IO Int)
b8 = 19

b9 :: UnitF ()
b9 = 21

c1 :: Curry ((Int, Int) -> Int)
c1 x y = x * y

c2 :: Arg (Res (Int -> String -> Bool))
c2 = "nested"

c3 :: Unwrap (Either Int Bool)
c3 = True

c4 :: Unwrap [Int]
c4 = 23

c5 :: Arg ((Int -> Int) -> Bool)
c5 n = n + 100

c6 :: Unwrap (IO Int)
c6 = 25

c7 :: Head [Int] Bool
c7 = [True, False]

c8 :: Inner (Maybe (Int, String))
c8 = "inner"

c9 :: Inner Int
c9 = ()

l1 :: Lin (Int -> Int)
l1 = 27

l2 :: Lin (Int %1 -> Int)
l2 = True

l3 :: Lin Int
l3 = "not a function"

u1 :: Unwrap (Int, Bool)
u1 = True

u2 :: Unwrap (Int -> Bool)
u2 = False

u3 :: Unwrap (Int, Bool, String)
u3 = "third"

u4 :: Head (Int, Bool) String
u4 = (1, "pair")

u5 :: Head (Int -> Bool) String
u5 n = show n

u6 :: Last (Int, String)
u6 = "last"

u7 :: Last Int
u7 = True

m1 :: AnyArrow (Int -> Bool)
m1 = (True, 31)

m2 :: AnyArrow (Int %1 -> String)
m2 = ("linear", 32)

m3 :: SameArrow (Int -> Bool)
m3 b = if b then 33 else 34

sameSelf :: a -> Same a a
sameSelf _ = True

sameLists :: a -> Same [a] [a]
sameLists _ = False

listIsNoFun :: [a] -> IsFun [a]
listIsNoFun _ = 29

funIsFun :: a -> b -> IsFun (a -> b)
funIsFun _ _ = True

keep :: BoolW x -> BoolW (And x 'True) -> BoolW x
keep _ p = p

main :: IO ()
main = do
  print (a1 + 1 :: Int)
  print a2
  print (a3 + 1 :: Int)
  print a4
  print (a5 + 1 :: Int)
  putStrLn a6
  print a7
  print (a8 + 1 :: Int)
  print a9
  print b1
  print (b2 + 1 :: Int)
  print b3
  print (b4 + 1 :: Int)
  print b5
  putStrLn b6
  print (b7 + 1 :: Int)
  print (b8 + 1 :: Int)
  print (b9 + 1 :: Int)
  print (c1 6 7)
  putStrLn c2
  print c3
  print (c4 + 1 :: Int)
  print (c5 1)
  print (c6 + 1 :: Int)
  print c7
  putStrLn c8
  print c9
  print (l1 + 1 :: Int)
  print l2
  putStrLn l3
  print u1
  print u2
  putStrLn u3
  print u4
  putStrLn (u5 35)
  putStrLn u6
  print u7
  print m1
  print m2
  print (m3 True)
  print (toInt n1)
  print (toInt n2)
  print (toInt n3)
  print (sameSelf "x")
  print (sameLists "x")
  print (listIsNoFun [True])
  print (funIsFun True "s")
  putStrLn (tagW (keep WT WT))
  putStrLn (tagW (keep WF WF))
