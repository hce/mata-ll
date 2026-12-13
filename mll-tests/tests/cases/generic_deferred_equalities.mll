-- `to (from x)` and every other way of writing the round trip through a
-- type's representation (review Q90). `to :: Rep a -> a` is applied to a
-- value whose type is the representation `Rep P` reduces to; whether
-- `Rep a` is that type is not known until `a` is — from the result type,
-- a signature, an annotation, `asTypeOf` — so the equality waits and is
-- decided then, whatever the order: the application direct, through a
-- let- or where-bound intermediate, `.`, `$`, `flip`, a lambda, a
-- where-bound `apply`, an annotation outside. Inside a function generic
-- in `a` the two sides are the same application `Rep a` and stay
-- abstract; an existential's hidden type round-trips under its `Generic`
-- given. A generic consumer (`gshow`) reads the representation the
-- derive produced, also of a value that went through `to . from` first.
-- The expected output is GHC's for the same program over GHC.Generics
-- (`M1`-tagged wrappers, `Rep a x`).
import Data.Generics

data P = P Int Bool deriving (Show, Generic)

data Col = Red | Green | Blue deriving (Show, Generic)

data Rec = Rec { name :: String, age :: Int } deriving (Show, Generic)

data Box = forall a. (Show a, Generic a) => Box a

class GShow f where
  gshowRep :: f -> String

instance GShow U1 where
  gshowRep _ = ""

instance Show c => GShow (K1 c) where
  gshowRep (K1 x) = " " <> show x

instance (GShow a, GShow b) => GShow (a :+: b) where
  gshowRep (L1 x) = gshowRep x
  gshowRep (R1 y) = gshowRep y

instance (GShow a, GShow b) => GShow (a :*: b) where
  gshowRep (Prod a b) = gshowRep a <> gshowRep b

instance GShow f => GShow (D1 d f) where
  gshowRep (D1 x) = gshowRep x

instance (Constructor c, GShow f) => GShow (C1 c f) where
  gshowRep c@(C1 x) = conName c <> gshowRep x

instance GShow f => GShow (S1 s f) where
  gshowRep (S1 x) = gshowRep x

gshow :: (Generic a, GShow (Rep a)) => a -> String
gshow x = gshowRep (from x)

gshowVia :: (Generic a, GShow (Rep a)) => a -> String
gshowVia x = gshow (to (from x) `asTypeOf` x)

rt :: P -> P
rt x = to (from x)

rt2 :: P -> P
rt2 x = let r = from x in to r

rt3 :: P -> P
rt3 x = (to . from) x

rt4 :: P -> P
rt4 x = to $ from x

rt5 :: P -> P
rt5 = to . from

rt6 :: P -> P
rt6 x = to r
  where
    r = from x

rt7 :: P -> P
rt7 x = flip const (from x) (to (from x))

rt8 :: P -> P
rt8 x = (\r -> to r) (from x)

rt9 :: P -> P
rt9 x = apply to (from x)
  where
    apply f v = f v

poly :: Generic a => a -> a
poly x = to (from x)

poly2 :: Generic a => a -> a
poly2 x = let r = from x in to r

poly3 :: Generic a => a -> a
poly3 = to . from

twice :: Generic a => a -> a
twice x = to (from (poly (asTypeOf (to (from x)) x)))

unbox :: Box -> String
unbox (Box v) = show (poly v) <> "/" <> show (asTypeOf (to (from v)) v) <> "/" <> show (twice v)

main :: IO ()
main = do
  print (rt (P 1 True))
  print (rt2 (P 2 False))
  print (to (from (P 3 True)) :: P)
  print (rt3 (P 4 True))
  print (rt4 (P 5 True))
  print (rt5 (P 6 True))
  print (rt6 (P 7 True))
  print (rt7 (P 8 True))
  print (rt8 (P 9 True))
  print (rt9 (P 10 True))
  print (poly Green, poly (Rec "a" 1), poly2 Blue, poly3 (P 11 False))
  print (twice (Rec "b" 2))
  print (map (to . from) [Red, Green, Blue] :: [Col])
  print ((to (from Red) :: Col), (to (from (Rec "c" 3)) :: Rec))
  print (asTypeOf (to (from Blue)) Red)
  putStrLn (unbox (Box (P 12 True)))
  putStrLn (unbox (Box Red))
  putStrLn (gshow (Rec "d" 4) <> "; " <> gshowVia Blue <> "; " <> gshow (rt (P 13 False)))

-- expect: P 1 True
-- expect: P 2 False
-- expect: P 3 True
-- expect: P 4 True
-- expect: P 5 True
-- expect: P 6 True
-- expect: P 7 True
-- expect: P 8 True
-- expect: P 9 True
-- expect: P 10 True
-- expect: (Green,Rec {name = "a", age = 1},Blue,P 11 False)
-- expect: Rec {name = "b", age = 2}
-- expect: [Red,Green,Blue]
-- expect: (Red,Rec {name = "c", age = 3})
-- expect: Blue
-- expect: P 12 True/P 12 True/P 12 True
-- expect: Red/Red/Red
-- expect: Rec "d" 4; Blue; P 13 False
