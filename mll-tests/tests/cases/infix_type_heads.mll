-- Infix type constructors in declaration heads (`data a :*: b`, `data (f :+:
-- g)`, `type a :-> b`, `newtype a :~> b`) next to the prefix form, instance
-- heads over them, and type chains grouped by the declared fixities, with a
-- constructor operator sharing its type's spelling and fixity. (F12c, Q12)
infixr 6 :*:
infixr 5 :+:
infixr 1 :->
infixr 2 :~>
infix 4 :=:

data a :*: b = a :*: b deriving (Show, Eq)

data (f :+: g) = InL f | InR g deriving Show

data (:=:) a b = Same a b deriving Show

type a :-> b = a -> b

type (a :|: b) = Either a b

newtype a :~> b = Nat (a -> b)

newtype (:#) a = Hash a deriving Show

class Sz a where
  sz :: a -> Int

instance Sz Int where
  sz _ = 1

instance Sz Bool where
  sz _ = 2

instance (Sz a, Sz b) => Sz (a :*: b) where
  sz (a :*: b) = sz a + sz b

instance (Sz a, Sz b) => Sz (a :+: b) where
  sz (InL a) = sz a
  sz (InR b) = 10 + sz b

apply :: Int :-> Int :-> Int
apply a b = a - b

run :: a :~> b -> a -> b
run (Nat f) = f

pickE :: Int :|: Bool -> Int
pickE (Left n) = n
pickE (Right _) = 0

assoc :: Int :*: Bool :*: Int -> Int
assoc (a :*: _ :*: c) = a + c

mixedT :: Int :*: Bool :+: Int -> Int
mixedT (InL (a :*: _)) = a
mixedT (InR n) = n

same :: Int :=: Bool -> Int
same (Same n _) = n

main :: IO ()
main = do
  print (1 :*: True :*: "s", sz ((1 :: Int) :*: True :*: (3 :: Int)))
  print (sz (InR True :: Int :+: Bool), sz (InL (1 :*: 2) :: Int :*: Int :+: Int))
  print (InL 1 :: Int :+: Bool :+: Int)
  print (apply 5 3, run (Nat (+ 1)) 4, pickE (Left 7), pickE (Right True))
  print (assoc (1 :*: True :*: 3), mixedT (InL (4 :*: False)), mixedT (InR 9))
  print (same (Same 3 True), Same 1 "x", Hash 5)
