-- Ord and Eq where the order is not total (review U2): a `Number` NaN is
-- below nothing, above nothing and equal to nothing, while `compare` calls
-- it GT in both directions — so an instance's answer at a NaN shows which
-- of the component's methods it asked, and with which operand first. GHC's
-- answers follow from its definitions: the class defaults read `<=` (`x <
-- y = not (y <= x)`, `max x y = if x <= y then y else x`), a derived
-- instance of up to three constructors generates `<` and writes `<=`, `>`
-- and `>=` over it, one of four or more is `compare` and the defaults, a
-- newtype has the wrapped type's methods, Maybe, Either and the tuples are
-- derived, the list is `compare` and the defaults. Every type is asked
-- three ways: in a function at that type, through an `Ord a` constraint,
-- and inside a list, a Maybe and a pair built over the constrained `a`.

import qualified Data.Map as M

data W = W Number deriving (Show, Eq, Ord)
data W2 = W2 Number Number deriving (Show, Eq, Ord)
data S = SA Number | SB Number Int | SC deriving (Show, Eq, Ord)
data F = FA Number | FB Number | FC Number | FD Number deriving (Show, Eq, Ord)
data G a = G Int a deriving (Show, Eq, Ord)
newtype N = N Number deriving (Show, Eq, Ord)
newtype NP a = NP a deriving (Show, Eq, Ord)

data M = M Number deriving (Show)
instance Eq M where
  M a == M b = a == b
instance Ord M where
  compare (M a) (M b) = compare a b

data L = L Number deriving (Show)
instance Eq L where
  L a == L b = a == b
instance Ord L where
  L a <= L b = a <= b

newtype NM = NM M deriving (Show, Eq, Ord)

nan :: Number
nan = 0.0 / 0.0

rel :: Ord a => a -> a -> String
rel x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y)

sel :: (Ord a, Show a) => a -> a -> String
sel x y = show (max x y, min x y)

both :: (Ord a, Show a) => String -> a -> a -> IO ()
both label x y = do
  putStrLn (label <> " " <> rel x y <> " " <> sel x y)
  putStrLn (label <> " flipped " <> rel y x <> " " <> sel y x)
  putStrLn (label <> " self " <> rel x x <> " " <> sel x x)
  putStrLn (label <> " in list " <> rel [x] [y] <> " " <> sel [y] [x])
  putStrLn (label <> " in Maybe " <> rel (Just x) (Just y) <> " " <> sel (Just y) (Just x))
  putStrLn (label <> " in pair " <> rel (x, y) (y, y) <> " " <> rel (y, x) (y, y) <> " " <> sel (y, x) (y, y))
  putStrLn (label <> " sorted " <> show (sort [y, x, y]) <> " " <> show (sortBy compare [y, x, y]))
  putStrLn (label <> " extremes " <> show (maximum [x, y], maximum [y, x], minimum [x, y], minimum [y, x]))

relNumber :: Number -> Number -> String
relNumber x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relW :: W -> W -> String
relW x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relW2 :: W2 -> W2 -> String
relW2 x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relS :: S -> S -> String
relS x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relF :: F -> F -> String
relF x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relG :: G Number -> G Number -> String
relG x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relN :: N -> N -> String
relN x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relNP :: NP Number -> NP Number -> String
relNP x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relM :: M -> M -> String
relM x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relL :: L -> L -> String
relL x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relNM :: NM -> NM -> String
relNM x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relMaybe :: Maybe Number -> Maybe Number -> String
relMaybe x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relEither :: Either Number Number -> Either Number Number -> String
relEither x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relPair :: (Number, Int) -> (Number, Int) -> String
relPair x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relPairLast :: (Int, Number) -> (Int, Number) -> String
relPairLast x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relTriple :: (Int, Number, Number) -> (Int, Number, Number) -> String
relTriple x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relList :: [Number] -> [Number] -> String
relList x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relNested :: Maybe (Int, [Number]) -> Maybe (Int, [Number]) -> String
relNested x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relMap :: M.Map Int Number -> M.Map Int Number -> String
relMap x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y)

at :: String -> (a -> a -> String) -> a -> a -> IO ()
at label f x y = do
  putStrLn (label <> " " <> f x y)
  putStrLn (label <> " flipped " <> f y x)
  putStrLn (label <> " self " <> f x x)

main :: IO ()
main = do
  at "Number" relNumber nan 1.0
  at "W" relW (W nan) (W 1.0)
  at "W2 first" relW2 (W2 nan 1.0) (W2 1.0 1.0)
  at "W2 last" relW2 (W2 1.0 nan) (W2 1.0 1.0)
  at "S one field" relS (SA nan) (SA 1.0)
  at "S first of two" relS (SB nan 1) (SB 1.0 1)
  at "S constructors" relS (SA nan) (SB nan 1)
  at "S nullary" relS SC (SB nan 1)
  at "F" relF (FB nan) (FB 1.0)
  at "F constructors" relF (FA nan) (FD nan)
  at "G" relG (G 1 nan) (G 1 1.0)
  at "N" relN (N nan) (N 1.0)
  at "NP" relNP (NP nan) (NP 1.0)
  at "M" relM (M nan) (M 1.0)
  at "L" relL (L nan) (L 1.0)
  at "NM" relNM (NM (M nan)) (NM (M 1.0))
  at "Maybe" relMaybe (Just nan) (Just 1.0)
  at "Maybe Nothing" relMaybe Nothing (Just nan)
  at "Either" relEither (Right nan) (Right 1.0)
  at "Either sides" relEither (Left nan) (Right nan)
  at "pair first" relPair (nan, 1) (1.0, 1)
  at "pair last" relPairLast (1, nan) (1, 1.0)
  at "triple middle" relTriple (1, nan, 1.0) (1, 1.0, 1.0)
  at "triple last" relTriple (1, 1.0, nan) (1, 1.0, 1.0)
  at "list" relList [nan] [1.0]
  at "list tail" relList [1.0, nan] [1.0, 1.0]
  at "list prefix" relList [nan] [nan, 1.0]
  at "nested" relNested (Just (1, [nan])) (Just (1, [1.0]))
  at "map" relMap (M.fromList [(1, nan)]) (M.fromList [(1, 1.0)])
  both "Number" nan 1.0
  both "W" (W nan) (W 1.0)
  both "W2" (W2 1.0 nan) (W2 1.0 1.0)
  both "S" (SB nan 1) (SB 1.0 1)
  both "F" (FC nan) (FC 1.0)
  both "G" (G 1 nan) (G 1 1.0)
  both "N" (N nan) (N 1.0)
  both "NP" (NP nan) (NP 1.0)
  both "M" (M nan) (M 1.0)
  both "L" (L nan) (L 1.0)
  both "NM" (NM (M nan)) (NM (M 1.0))
  both "Maybe" (Just nan) (Just 1.0)
  both "Either" (lft nan) (lft 1.0)
  both "pair" (nan, 1 :: Int) (1.0, 1)
  both "list" [nan] [1.0]
  both "G of W" (G 1 (W nan)) (G 1 (W 1.0))

lft :: Number -> Either Number Number
lft = Left
