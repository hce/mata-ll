-- A function value is one Lua function with a parameter per arrow of its
-- type, and a polymorphic function that binds a type variable to a
-- function type must be compiled knowing so wherever its body can tell:
-- its own result (applyTo), the result of a function it is handed (two,
-- both, compose, mapFn) or builds (konst, wrapFn), a data type's field
-- (Fn), a list's element function (thread, firstOf, fill). The crossing
-- value is a lambda of one, two and three parameters, a partially applied
-- function, a section, a constructor, a multi-clause function; results
-- that are functions are called by the caller; the last lines hold
-- laziness (nothing is forced on the way through). Each function here is
-- used at few types and specialized per use;
-- function_values_shared_copies_past_cap is the same program with every
-- function past the specialization cap, where one shared copy per arrow
-- shape serves all uses (Q60).
data Fn a b = Fn (a -> b)

data Pair a b = Pair a b deriving Show

two :: (a -> b) -> a -> [b]
two f x = [f x, f x]

applyTo :: a -> (a -> b) -> b
applyTo x f = f x

konst :: a -> [b -> a]
konst x = [\_ -> x, \_ -> x]

wrapFn :: a -> Fn Int a
wrapFn x = Fn (\_ -> x)

runFn :: Fn a b -> a -> b
runFn (Fn f) x = f x

mapFn :: (b -> c) -> Fn a b -> Fn a c
mapFn g (Fn f) = Fn (\x -> g (f x))

both :: (a -> b) -> (a, a) -> (b, b)
both f (x, y) = (f x, f y)

twice :: (a -> a) -> a -> a
twice f x = f (f x)

compose :: (b -> c) -> (a -> b) -> a -> c
compose f g x = f (g x)

pick :: Bool -> a -> a -> a
pick True x _ = x
pick False _ y = y

choose :: Int -> a -> a -> a -> a
choose 0 x _ _ = x
choose 1 _ y _ = y
choose _ _ _ z = z

add3 :: Int -> Int -> Int -> Int
add3 x y z = x + y * 10 + z * 100

firstOf :: [a] -> a
firstOf (x : _) = x
firstOf [] = error "empty"

fill :: Int -> a -> [a]
fill 0 _ = []
fill n x = x : fill (n - 1) x

thread :: [a -> a] -> a -> a
thread [] x = x
thread (f : fs) x = thread fs (f x)

lazyTwo :: (a -> b) -> a -> [b]
lazyTwo f x = [f x, f x]

main :: IO ()
main = do
  print (two (\x -> x + 1) 1)
  print (map (\g -> g 10) (two (\x y -> x + y) 1))
  print (map (\g -> g 10 100) (two (\x y z -> x + y + z) 1))
  print (map (\g -> g 10 100) (two add3 1))
  print (map (\g -> g 5) (two (add3 1) 2))
  print (map (\g -> g 2) (two (+) 40))
  print (map (\g -> g 2) (two Pair 40))
  print (map (\g -> g 9) (two (choose 1 7) 8))
  print (applyTo 3 (\x y -> x * y) 4)
  print (applyTo 3 (\x y z -> x * y + z) 4 5)
  print (map (\g -> g 0 5) (konst (\x -> x * 2)))
  print (map (\g -> g 0 5 6) (konst (\x y -> x * 2 + y)))
  print (map (\g -> g "u" 1 2) (konst Pair))
  print (runFn (wrapFn (\x -> x + 1)) 0 41)
  print (runFn (wrapFn add3) 0 1 2 3)
  print (runFn (mapFn (\x y -> x - y) (Fn (\x -> x * 2))) 10 1)
  print (runFn (mapFn (\g -> g 1) (Fn (\x y -> x + y))) 10)
  print (runFn (Fn (\x y z -> x + y + z)) 1 2 3)
  print (case both (\x y -> x + y) (1, 2) of (f, g) -> f 10 + g 100)
  print (twice (\f x -> f (f x)) (\x -> x + 3) 0)
  print (twice (\f x y -> f y x) (\x y -> x - y) 10 3)
  print (compose (\x y -> x + y) (\x -> x * 2) 5 1)
  print (compose (\f -> f 1) (\x y -> x + y) 5)
  print (compose (\x y z -> x + y + z) (\x -> x * 2) 5 1 2)
  print (pick True (\x y -> x + y) (\x y -> x * y) 3 4)
  print (pick False (\x y -> x + y) (\x y -> x * y) 3 4)
  print (choose 2 (+) (-) (*) 6 7)
  print (firstOf [\x y -> x - y] 9 4)
  print (map (\g -> g 1 2) (fill 2 (\x y -> x + y)))
  print (thread [\f x -> f x + 1, \f x -> f x * 2] (\x -> x) 5)
  print (length (lazyTwo (\_ _ -> 1) undefined))
  print (map (\g -> g undefined) (lazyTwo (\_ _ -> 1) undefined))
  print (map (\g -> g 1) (lazyTwo (\_ y -> y) undefined))
  print (applyTo undefined (\_ y -> y) 4)
  print (runFn (wrapFn (\_ -> 1)) 0 undefined)
