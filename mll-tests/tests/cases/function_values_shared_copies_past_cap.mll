-- function_values_shared_copies with every polymorphic function used at
-- 18 further types (K1..K18): the 18th distinct instantiation moves a
-- function to its shared generic copy, and a use that binds a type
-- variable to a function type where the body can tell takes the copy at
-- its arrow shape. The lines after the first 252 are the lines of
-- function_values_shared_copies: a program prints the same below the cap
-- and above it (Q60).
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

data K1 = K1 Int deriving Show
data K2 = K2 Int deriving Show
data K3 = K3 Int deriving Show
data K4 = K4 Int deriving Show
data K5 = K5 Int deriving Show
data K6 = K6 Int deriving Show
data K7 = K7 Int deriving Show
data K8 = K8 Int deriving Show
data K9 = K9 Int deriving Show
data K10 = K10 Int deriving Show
data K11 = K11 Int deriving Show
data K12 = K12 Int deriving Show
data K13 = K13 Int deriving Show
data K14 = K14 Int deriving Show
data K15 = K15 Int deriving Show
data K16 = K16 Int deriving Show
data K17 = K17 Int deriving Show
data K18 = K18 Int deriving Show

main :: IO ()
main = do
  print (length (two (\x -> x) (K1 1)))
  print (length (two (\x -> x) (K2 2)))
  print (length (two (\x -> x) (K3 3)))
  print (length (two (\x -> x) (K4 4)))
  print (length (two (\x -> x) (K5 5)))
  print (length (two (\x -> x) (K6 6)))
  print (length (two (\x -> x) (K7 7)))
  print (length (two (\x -> x) (K8 8)))
  print (length (two (\x -> x) (K9 9)))
  print (length (two (\x -> x) (K10 10)))
  print (length (two (\x -> x) (K11 11)))
  print (length (two (\x -> x) (K12 12)))
  print (length (two (\x -> x) (K13 13)))
  print (length (two (\x -> x) (K14 14)))
  print (length (two (\x -> x) (K15 15)))
  print (length (two (\x -> x) (K16 16)))
  print (length (two (\x -> x) (K17 17)))
  print (length (two (\x -> x) (K18 18)))
  print (applyTo (K1 1) (\_ -> 0))
  print (applyTo (K2 2) (\_ -> 0))
  print (applyTo (K3 3) (\_ -> 0))
  print (applyTo (K4 4) (\_ -> 0))
  print (applyTo (K5 5) (\_ -> 0))
  print (applyTo (K6 6) (\_ -> 0))
  print (applyTo (K7 7) (\_ -> 0))
  print (applyTo (K8 8) (\_ -> 0))
  print (applyTo (K9 9) (\_ -> 0))
  print (applyTo (K10 10) (\_ -> 0))
  print (applyTo (K11 11) (\_ -> 0))
  print (applyTo (K12 12) (\_ -> 0))
  print (applyTo (K13 13) (\_ -> 0))
  print (applyTo (K14 14) (\_ -> 0))
  print (applyTo (K15 15) (\_ -> 0))
  print (applyTo (K16 16) (\_ -> 0))
  print (applyTo (K17 17) (\_ -> 0))
  print (applyTo (K18 18) (\_ -> 0))
  print (length (konst (K1 1)))
  print (length (konst (K2 2)))
  print (length (konst (K3 3)))
  print (length (konst (K4 4)))
  print (length (konst (K5 5)))
  print (length (konst (K6 6)))
  print (length (konst (K7 7)))
  print (length (konst (K8 8)))
  print (length (konst (K9 9)))
  print (length (konst (K10 10)))
  print (length (konst (K11 11)))
  print (length (konst (K12 12)))
  print (length (konst (K13 13)))
  print (length (konst (K14 14)))
  print (length (konst (K15 15)))
  print (length (konst (K16 16)))
  print (length (konst (K17 17)))
  print (length (konst (K18 18)))
  print (runFn (wrapFn (K1 1)) 0)
  print (runFn (wrapFn (K2 2)) 0)
  print (runFn (wrapFn (K3 3)) 0)
  print (runFn (wrapFn (K4 4)) 0)
  print (runFn (wrapFn (K5 5)) 0)
  print (runFn (wrapFn (K6 6)) 0)
  print (runFn (wrapFn (K7 7)) 0)
  print (runFn (wrapFn (K8 8)) 0)
  print (runFn (wrapFn (K9 9)) 0)
  print (runFn (wrapFn (K10 10)) 0)
  print (runFn (wrapFn (K11 11)) 0)
  print (runFn (wrapFn (K12 12)) 0)
  print (runFn (wrapFn (K13 13)) 0)
  print (runFn (wrapFn (K14 14)) 0)
  print (runFn (wrapFn (K15 15)) 0)
  print (runFn (wrapFn (K16 16)) 0)
  print (runFn (wrapFn (K17 17)) 0)
  print (runFn (wrapFn (K18 18)) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K1 1)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K2 2)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K3 3)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K4 4)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K5 5)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K6 6)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K7 7)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K8 8)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K9 9)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K10 10)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K11 11)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K12 12)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K13 13)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K14 14)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K15 15)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K16 16)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K17 17)))) 0)
  print (runFn (mapFn (\x -> [x]) (Fn (\_ -> (K18 18)))) 0)
  print (fst (both (\x -> [x]) ((K1 1), (K1 1))))
  print (fst (both (\x -> [x]) ((K2 2), (K2 2))))
  print (fst (both (\x -> [x]) ((K3 3), (K3 3))))
  print (fst (both (\x -> [x]) ((K4 4), (K4 4))))
  print (fst (both (\x -> [x]) ((K5 5), (K5 5))))
  print (fst (both (\x -> [x]) ((K6 6), (K6 6))))
  print (fst (both (\x -> [x]) ((K7 7), (K7 7))))
  print (fst (both (\x -> [x]) ((K8 8), (K8 8))))
  print (fst (both (\x -> [x]) ((K9 9), (K9 9))))
  print (fst (both (\x -> [x]) ((K10 10), (K10 10))))
  print (fst (both (\x -> [x]) ((K11 11), (K11 11))))
  print (fst (both (\x -> [x]) ((K12 12), (K12 12))))
  print (fst (both (\x -> [x]) ((K13 13), (K13 13))))
  print (fst (both (\x -> [x]) ((K14 14), (K14 14))))
  print (fst (both (\x -> [x]) ((K15 15), (K15 15))))
  print (fst (both (\x -> [x]) ((K16 16), (K16 16))))
  print (fst (both (\x -> [x]) ((K17 17), (K17 17))))
  print (fst (both (\x -> [x]) ((K18 18), (K18 18))))
  print (twice (\x -> x) (K1 1))
  print (twice (\x -> x) (K2 2))
  print (twice (\x -> x) (K3 3))
  print (twice (\x -> x) (K4 4))
  print (twice (\x -> x) (K5 5))
  print (twice (\x -> x) (K6 6))
  print (twice (\x -> x) (K7 7))
  print (twice (\x -> x) (K8 8))
  print (twice (\x -> x) (K9 9))
  print (twice (\x -> x) (K10 10))
  print (twice (\x -> x) (K11 11))
  print (twice (\x -> x) (K12 12))
  print (twice (\x -> x) (K13 13))
  print (twice (\x -> x) (K14 14))
  print (twice (\x -> x) (K15 15))
  print (twice (\x -> x) (K16 16))
  print (twice (\x -> x) (K17 17))
  print (twice (\x -> x) (K18 18))
  print (compose (\x -> x) (\x -> [x]) (K1 1))
  print (compose (\x -> x) (\x -> [x]) (K2 2))
  print (compose (\x -> x) (\x -> [x]) (K3 3))
  print (compose (\x -> x) (\x -> [x]) (K4 4))
  print (compose (\x -> x) (\x -> [x]) (K5 5))
  print (compose (\x -> x) (\x -> [x]) (K6 6))
  print (compose (\x -> x) (\x -> [x]) (K7 7))
  print (compose (\x -> x) (\x -> [x]) (K8 8))
  print (compose (\x -> x) (\x -> [x]) (K9 9))
  print (compose (\x -> x) (\x -> [x]) (K10 10))
  print (compose (\x -> x) (\x -> [x]) (K11 11))
  print (compose (\x -> x) (\x -> [x]) (K12 12))
  print (compose (\x -> x) (\x -> [x]) (K13 13))
  print (compose (\x -> x) (\x -> [x]) (K14 14))
  print (compose (\x -> x) (\x -> [x]) (K15 15))
  print (compose (\x -> x) (\x -> [x]) (K16 16))
  print (compose (\x -> x) (\x -> [x]) (K17 17))
  print (compose (\x -> x) (\x -> [x]) (K18 18))
  print (pick True (K1 1) (K1 1))
  print (pick True (K2 2) (K2 2))
  print (pick True (K3 3) (K3 3))
  print (pick True (K4 4) (K4 4))
  print (pick True (K5 5) (K5 5))
  print (pick True (K6 6) (K6 6))
  print (pick True (K7 7) (K7 7))
  print (pick True (K8 8) (K8 8))
  print (pick True (K9 9) (K9 9))
  print (pick True (K10 10) (K10 10))
  print (pick True (K11 11) (K11 11))
  print (pick True (K12 12) (K12 12))
  print (pick True (K13 13) (K13 13))
  print (pick True (K14 14) (K14 14))
  print (pick True (K15 15) (K15 15))
  print (pick True (K16 16) (K16 16))
  print (pick True (K17 17) (K17 17))
  print (pick True (K18 18) (K18 18))
  print (choose 0 (K1 1) (K1 1) (K1 1))
  print (choose 0 (K2 2) (K2 2) (K2 2))
  print (choose 0 (K3 3) (K3 3) (K3 3))
  print (choose 0 (K4 4) (K4 4) (K4 4))
  print (choose 0 (K5 5) (K5 5) (K5 5))
  print (choose 0 (K6 6) (K6 6) (K6 6))
  print (choose 0 (K7 7) (K7 7) (K7 7))
  print (choose 0 (K8 8) (K8 8) (K8 8))
  print (choose 0 (K9 9) (K9 9) (K9 9))
  print (choose 0 (K10 10) (K10 10) (K10 10))
  print (choose 0 (K11 11) (K11 11) (K11 11))
  print (choose 0 (K12 12) (K12 12) (K12 12))
  print (choose 0 (K13 13) (K13 13) (K13 13))
  print (choose 0 (K14 14) (K14 14) (K14 14))
  print (choose 0 (K15 15) (K15 15) (K15 15))
  print (choose 0 (K16 16) (K16 16) (K16 16))
  print (choose 0 (K17 17) (K17 17) (K17 17))
  print (choose 0 (K18 18) (K18 18) (K18 18))
  print (firstOf [(K1 1)])
  print (firstOf [(K2 2)])
  print (firstOf [(K3 3)])
  print (firstOf [(K4 4)])
  print (firstOf [(K5 5)])
  print (firstOf [(K6 6)])
  print (firstOf [(K7 7)])
  print (firstOf [(K8 8)])
  print (firstOf [(K9 9)])
  print (firstOf [(K10 10)])
  print (firstOf [(K11 11)])
  print (firstOf [(K12 12)])
  print (firstOf [(K13 13)])
  print (firstOf [(K14 14)])
  print (firstOf [(K15 15)])
  print (firstOf [(K16 16)])
  print (firstOf [(K17 17)])
  print (firstOf [(K18 18)])
  print (length (fill 2 (K1 1)))
  print (length (fill 2 (K2 2)))
  print (length (fill 2 (K3 3)))
  print (length (fill 2 (K4 4)))
  print (length (fill 2 (K5 5)))
  print (length (fill 2 (K6 6)))
  print (length (fill 2 (K7 7)))
  print (length (fill 2 (K8 8)))
  print (length (fill 2 (K9 9)))
  print (length (fill 2 (K10 10)))
  print (length (fill 2 (K11 11)))
  print (length (fill 2 (K12 12)))
  print (length (fill 2 (K13 13)))
  print (length (fill 2 (K14 14)))
  print (length (fill 2 (K15 15)))
  print (length (fill 2 (K16 16)))
  print (length (fill 2 (K17 17)))
  print (length (fill 2 (K18 18)))
  print (thread [] (K1 1))
  print (thread [] (K2 2))
  print (thread [] (K3 3))
  print (thread [] (K4 4))
  print (thread [] (K5 5))
  print (thread [] (K6 6))
  print (thread [] (K7 7))
  print (thread [] (K8 8))
  print (thread [] (K9 9))
  print (thread [] (K10 10))
  print (thread [] (K11 11))
  print (thread [] (K12 12))
  print (thread [] (K13 13))
  print (thread [] (K14 14))
  print (thread [] (K15 15))
  print (thread [] (K16 16))
  print (thread [] (K17 17))
  print (thread [] (K18 18))
  print (length (lazyTwo (\x -> x) (K1 1)))
  print (length (lazyTwo (\x -> x) (K2 2)))
  print (length (lazyTwo (\x -> x) (K3 3)))
  print (length (lazyTwo (\x -> x) (K4 4)))
  print (length (lazyTwo (\x -> x) (K5 5)))
  print (length (lazyTwo (\x -> x) (K6 6)))
  print (length (lazyTwo (\x -> x) (K7 7)))
  print (length (lazyTwo (\x -> x) (K8 8)))
  print (length (lazyTwo (\x -> x) (K9 9)))
  print (length (lazyTwo (\x -> x) (K10 10)))
  print (length (lazyTwo (\x -> x) (K11 11)))
  print (length (lazyTwo (\x -> x) (K12 12)))
  print (length (lazyTwo (\x -> x) (K13 13)))
  print (length (lazyTwo (\x -> x) (K14 14)))
  print (length (lazyTwo (\x -> x) (K15 15)))
  print (length (lazyTwo (\x -> x) (K16 16)))
  print (length (lazyTwo (\x -> x) (K17 17)))
  print (length (lazyTwo (\x -> x) (K18 18)))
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
