-- An equality between a type-family application and another type is
-- settled when it can be, not where it is met (reviews Q90, Q130). `F a ~
-- Bool` is neither true nor false while `a` is unknown: it waits beside
-- the class constraints, is looked at again whenever a variable it
-- mentions is solved, and holds once the application reduces. So the
-- order an expression is written in does not decide whether it types: an
-- argument of type `F a` before the argument that fixes `a`, through
-- `flip`, `.`, `$`, a section, a lambda, a let- or where-bound
-- intermediate, an annotation outside or inside; a constructor field of
-- type `F a` checked before the result type is known; a class at an
-- application solved late (`Show`, `Eq`, `Ord`, `Num` of a literal); an
-- application that turns out to be a FUNCTION type and is called with all
-- its arguments; an application under a list, under another family, on
-- both sides. A GADT match's refinement holds for an equality raised
-- inside the alternative, also when the variable is solved to the refined
-- index only after it. A local binding whose type is tied by such an
-- equality stays monomorphic in the variable, as in GHC.
type family F a where
  F Int = Bool
  F Bool = Int
  F [a] = [F a]
  F () = Bool

type family Fn a where
  Fn Int = Int -> Int -> Int
  Fn Bool = Bool -> Bool
  Fn [a] = a -> [a]

type family Elem c where
  Elem [a] = a

type family Lab a where
  Lab Bool = String
  Lab Int = Bool

data T a = T (F a)

data W a = W a (F a)

data V a = V (F a) a

data G a where
  GI :: G Int
  GB :: G Bool

data E a where
  EI :: Int -> E Int
  EB :: Bool -> E Bool

data Tag a where
  TagI :: F Int -> Tag Int
  TagB :: F Bool -> Tag Bool

class Pick a where
  pick :: a -> F a -> F a
  fn :: a -> Fn a

instance Pick Int where
  pick n b = if n > 0 then b else not b
  fn n x y = n + x + y

instance Pick Bool where
  pick b n = if b then n else 0 - n
  fn b c = b && c

instance Pick [a] where
  pick _ ys = ys
  fn xs x = x : xs

t :: T Int
t = T True

unT :: T Int -> Bool
unT (T b) = b

h :: a -> F a -> F a
h _ v = v

hf :: F a -> a -> F a
hf v _ = v

g :: F Int -> F Bool -> Int
g b n = if b then n else 0

pairUp :: a -> F a -> (a, F a)
pairUp x y = (x, y)

swapUp :: F a -> a -> (a, F a)
swapUp y x = (x, y)

tw :: T [Int]
tw = T [True, False]

lenT :: T [Int] -> Int
lenT (T bs) = length bs

mk :: F a -> T a
mk = T

viaLet :: Int
viaLet =
  let r = hf 7 True
  in r + 1

viaWhere :: Bool
viaWhere = not r
  where
    r = hf False (3 :: Int)

viaFlip :: Int
viaFlip = flip h 4 False + 1

viaCompose :: Bool
viaCompose = (not . hf True) (5 :: Int)

viaDollar :: Int
viaDollar = hf 9 $ False

viaSection :: [Int]
viaSection = map (hf 1) [True, False]

viaLambda :: Bool
viaLambda = (\v x -> hf v x) False (1 :: Int)

outer :: Bool
outer = (hf True (2 :: Int) :: Bool)

inner :: Bool
inner = hf (True :: Bool) (2 :: Int)

called :: Int
called = fn (1 :: Int) (h True 3) (fn (4 :: Int) 5 6)

calledLate :: Int
calledLate = apply (fn (10 :: Int)) 20 30
  where
    apply f a b = f a b

addAll :: Int -> Fn Int
addAll n x y = n * 100 + x * 10 + y

mkFn :: a -> Fn a -> Fn a
mkFn _ f = f

late1 :: Int
late1 = (\x -> fn x 20 30) (10 :: Int)

late2 :: Bool
late2 = (\x -> fn x False) True

late3 :: [Int]
late3 = (\x -> fn x 1) [2, 3]

late4 :: Int
late4 = (\f x -> f x 2 3) fn (1 :: Int)

late5 :: Int
late5 = go (4 :: Int)
  where
    go x = let f = fn x in f 5 6

late6 :: Int
late6 = flip (\a b -> mkFn b (addAll 3) a 7) (9 :: Int) 1

late7 :: [Int]
late7 = map (\k -> k 1 2) [fn (3 :: Int), addAll 4, mkFn (5 :: Int) (\a b -> a - b)]

late8 :: Int
late8 = twice (\x -> fn x 1 1) (0 :: Int)
  where
    twice f v = f (f v)

dflt :: G a -> F a
dflt GI = True
dflt GB = 7

viaG :: G a -> a -> F a
viaG GI n = hf (n > 0) n
viaG GB b = hf (if b then 1 else 0) b

inCase :: G a -> a -> F a
inCase w x = case w of
  GI -> hf True x
  GB -> hf 3 x

lateIndex :: G a -> a -> String
lateIndex w x = case w of
  GI -> show (hf False x)
  GB -> show (hf 4 x)

isT :: Bool -> String
isT b = if b then "yes" else "no"

isP :: Int -> String
isP n = if n > 0 then "pos" else "neg"

five :: Int
five = 5

afterMatch :: G a -> a -> String
afterMatch w x = k x
  where
    k = \y -> (case w of { GI -> isT (hf True y); GB -> isP (hf five y) } :: String)

afterMatchFn :: Pick a => G a -> a -> String
afterMatchFn w x = k x
  where
    k = \y -> (case w of { GI -> isP (fn y five five); GB -> isT (fn y True) } :: String)

viaDict :: Pick a => G a -> a -> String
viaDict w x = afterMatch w x <> afterMatchFn w x

unE :: E a -> F a
unE (EI n) = hf (n > 1) n
unE (EB b) = hf 5 b

untag :: Tag a -> F a
untag (TagI b) = b
untag (TagB n) = n

showF :: Show (F a) => a -> F a -> String
showF _ y = show y

showLate :: String
showLate = showF2 True (1 :: Int) <> showF2 False (2 :: Int)
  where
    showF2 y x = showF x y

showVia :: String
showVia = show (hf True (1 :: Int)) <> show (hf 1 True)

firstOf :: c -> Elem c -> Elem c
firstOf _ e = e

ofElem :: Elem c -> c -> Elem c
ofElem e _ = e

eqLate :: Bool
eqLate = hf True (1 :: Int) == hf False (2 :: Int)

ordLate :: Bool
ordLate = hf 1 True < hf 2 False

nested :: [Bool]
nested = hf [True, False] [1 :: Int, 2]

polyLocal :: (Bool, Int)
polyLocal =
  let k = \x v -> h x v
  in (k (1 :: Int) False, k True 5)

polyLocalFn :: (Bool, Int)
polyLocalFn =
  let k x v = h x v
  in (k (1 :: Int) False, k True 5)

monoLocal :: Int -> Bool
monoLocal n =
  let r = hf True
  in r n

whereLocal :: Bool -> Int
whereLocal b = r b + 1
  where
    r = hf 2

conv2 :: F a -> F b -> a -> b -> Bool
conv2 _ _ _ _ = True

bothSides :: Bool
bothSides = (\v -> conv2 v v (1 :: Int) ()) True

bothSides2 :: Bool
bothSides2 = (\v w -> conv2 v w () (2 :: Int) && v == w) False False

deep :: Lab (F a) -> a -> Lab (F a)
deep v _ = v

underFamily :: String
underFamily = deep "s" (1 :: Int)

underFamily2 :: Bool
underFamily2 = deep True True

sameT :: T a -> T a -> Bool
sameT _ _ = True

sigLocal :: Int -> Bool
sigLocal n = k True n
  where
    k :: Bool -> Int -> Bool
    k v x = hf v x

chain :: Bool
chain = hf (hf (hf True (1 :: Int)) (2 :: Int)) (3 :: Int)

tied :: (Bool, Bool)
tied =
  let k = \x -> hf True x
  in (k (1 :: Int), k 2)

tiedWhere :: Bool
tiedWhere = k () && k ()
  where
    k x = hf False x

main :: IO ()
main = do
  print (unT t)
  print (g True 5)
  print (h (1 :: Int) False)
  print (hf False (1 :: Int))
  print (pairUp (3 :: Int) True)
  print (swapUp True (3 :: Int))
  print (swapUp 4 True)
  print (lenT tw)
  print (unT (mk False))
  print viaLet
  print viaWhere
  print viaFlip
  print viaCompose
  print viaDollar
  print viaSection
  print viaLambda
  print outer
  print inner
  print called
  print calledLate
  print (pick (2 :: Int) True, pick True 7, pick [()] [False])
  print (case W (1 :: Int) True of W n b -> (n, b))
  print (case V True (1 :: Int) of V b n -> (n, b))
  print (case V 8 False of V n b -> (b, n + 1))
  print (late1, late2, late3, late4)
  print (late5, late6, late7, late8)
  print (dflt GI, dflt GB)
  print (viaG GI 3, viaG GB True)
  print (inCase GI 0, inCase GB False)
  putStrLn (lateIndex GI 1 <> lateIndex GB True)
  putStrLn (afterMatch GI 1 <> afterMatch GB True)
  putStrLn (afterMatchFn GI 1 <> afterMatchFn GB True)
  putStrLn (viaDict GI 2 <> viaDict GB False)
  print (unE (EI 2), unE (EB True))
  print (untag (TagI True), untag (TagB 9))
  putStrLn showLate
  putStrLn showVia
  print (firstOf [1 :: Int] 2, ofElem "x" ["abc"], ofElem True [False])
  print (eqLate, ordLate)
  print nested
  print polyLocal
  print polyLocalFn
  print (monoLocal 3, whereLocal True)
  print (bothSides, bothSides2)
  putStrLn underFamily
  print underFamily2
  print (sameT (T True) (T False :: T Int), sameT (T 1 :: T Bool) (T 2))
  print (sigLocal 3, chain)
  print tied
  print tiedWhere
