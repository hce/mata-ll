-- A type-family application that is a function type at a use (review U4,
-- the arrow shapes): `Fn a` shows no arrow while `a` is unknown and is
-- `Int -> Int` at `a := Int`. A function value has one Lua parameter per
-- arrow of its type, counted on the type it has where it is used, so the
-- copy of a polymorphic function that serves such a use is compiled with
-- the application reduced: it hands a two-parameter function on as one,
-- calls it with what its type there says, and returns functions the
-- caller can apply. The same function at `a := Bool` handles plain
-- values, and one whose family application never is a function type
-- keeps a single shared copy. A class method whose result is such an
-- application is a function of the instance's full arity when it is
-- called at the instance, and is read from a dictionary — here the one an
-- existential constructor packs — by code that sees only the arrows the
-- class signature shows; both get GHC's answer, whichever way the
-- instance spells the method (`step x y` or `scale x = \y -> …`), for an
-- instance with a context as for one without.
type family Fn a where
  Fn Int = Int -> Int
  Fn Bool = Bool
  Fn (a, b) = Fn a
  Fn [a] = Int -> [a]

type family Elem c where
  Elem [a] = a

class Step a where
  step :: a -> Fn a

instance Step Int where
  step x y = x + y

instance Step Bool where
  step b = not b

class Scale a where
  scale :: a -> Fn a

instance Scale Int where
  scale x = \y -> x * y

instance Scale Bool where
  scale b = b

instance Scale a => Scale [a] where
  scale xs = \n -> take n xs

instance Step a => Step [a] where
  step xs n = drop n xs

data Stepper where
  Stepper :: Step a => a -> (Fn a -> String) -> Stepper

data Scaler where
  Scaler :: Scale a => a -> (Fn a -> String) -> Scaler

runStep :: Stepper -> String
runStep (Stepper x k) = k (step x)

runScale :: Scaler -> String
runScale (Scaler x k) = k (scale x)

data Box a = Box a (a -> Fn a)

rebox :: Box a -> Box a
rebox (Box x f) = Box x f

open :: Box Int -> Int -> Int
open (Box x f) n = f x n

two :: a -> (a -> Fn a) -> [Fn a]
two x f = [f x, f x]

applyAll :: [Int -> Int] -> Int -> [Int]
applyAll fs n = map (\f -> f n) fs

pick :: Bool -> a -> a -> a
pick b x y = if b then x else y

choose :: a -> Fn a -> Fn a -> Bool -> Fn a
choose _ p q b = pick b p q

twice :: a -> (Fn a -> Fn a) -> Fn a -> Fn a
twice _ g v = g (g v)

firstOf :: c -> (c -> Elem c) -> Elem c
firstOf xs sel = sel xs

first :: [a] -> a
first (x : _) = x
first [] = error "first: empty list"

addPair :: (Int, Bool) -> Int -> Int
addPair (n, b) m = if b then n + m else n - m

main :: IO ()
main = do
  print (applyAll (two (10 :: Int) (\x y -> x + y)) 5)
  print (two True (\b -> not b))
  print (applyAll (two (3 :: Int, True) addPair) 4)
  print (choose (0 :: Int) (\n -> n + 1) (\n -> n * 2) True 20)
  print (choose (0 :: Int) (\n -> n + 1) (\n -> n * 2) False 20)
  print (choose True True False False)
  print (twice (0 :: Int) (\f -> \n -> f (n + 1)) (\n -> n * 3) 1)
  print (twice False not True)
  putStrLn (runStep (Stepper (1 :: Int) (\f -> show (f 10))))
  putStrLn (runStep (Stepper True (\b -> show b)))
  print (step (5 :: Int) 6)
  putStrLn (runScale (Scaler (3 :: Int) (\f -> show (f 10))))
  putStrLn (runScale (Scaler False (\b -> show b)))
  print (scale (5 :: Int) 6)
  putStrLn (runScale (Scaler [1, 2, 3 :: Int] (\f -> show (f 2))))
  putStrLn (runStep (Stepper [True, False, True] (\f -> show (f 1))))
  print (step [4, 5, 6 :: Int] 2)
  print (open (rebox (Box (50 :: Int) (\x y -> x - y))) 8)
  print (firstOf [4, 5, 6 :: Int] first)
  print (firstOf ["a", "b"] first)
