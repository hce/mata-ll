-- Which methods of a component's instance each Ord and Eq method of a
-- derived, defaulted or builtin instance calls, and on which operand order
-- (review U2). `P`'s methods raise when the call they are asked for is the
-- one named in the value's first field, so a line lists every component
-- call a method makes: `W2 eq1 <=: y1`compare`x1 y2<x2` says that `<=` of
-- `data W2 = W2 P P` runs `compare y1 x1` and then `y2 < x2`. GHC fixes
-- each list: the class defaults (`<`, `>`, `>=`, `max`, `min` over `<=`,
-- `<=` over `compare`), a derived instance of one to three constructors
-- (`<` generated field by field with the last field's own `<`, and `<=`,
-- `>`, `>=` written over it), one of four or more (`compare` alone, then
-- the defaults), a newtype (the wrapped type's seven methods and its `/=`),
-- Maybe, Either and the tuples (derived), the list (`compare` alone). Run
-- at the types themselves, through an `Ord a` dictionary with the shape
-- built over the hidden `a`, and through an existential.

data P = P String String Int

note :: String -> String -> String -> a -> a
note arm s m r = if arm == s then error (m <> s) else r

instance Eq P where
  P a s x == P _ t y = note a (s <> "==" <> t) "" (x == y)
  P a s x /= P _ t y = note a (s <> "/=" <> t) "" (x /= y)

instance Ord P where
  compare (P a s x) (P _ t y) = note a (s <> "`compare`" <> t) "" (compare x y)
  P a s x < P _ t y = note a (s <> "<" <> t) "" (x < y)
  P a s x <= P _ t y = note a (s <> "<=" <> t) "" (x <= y)
  P a s x > P _ t y = note a (s <> ">" <> t) "" (x > y)
  P a s x >= P _ t y = note a (s <> ">=" <> t) "" (x >= y)
  max (P a s x) (P b t y) = note a ("max " <> s <> " " <> t) "" (if x <= y then P b t y else P a s x)
  min (P a s x) (P b t y) = note a ("min " <> s <> " " <> t) "" (if x <= y then P a s x else P b t y)

data C = C String String Int
instance Eq C where
  C a s x == C _ t y = note a (s <> "==" <> t) "" (x == y)
instance Ord C where
  compare (C a s x) (C _ t y) = note a (s <> "`compare`" <> t) "" (compare x y)

data L = L String String Int
instance Eq L where
  L a s x == L _ t y = note a (s <> "==" <> t) "" (x == y)
instance Ord L where
  L a s x <= L _ t y = note a (s <> "<=" <> t) "" (x <= y)

data W1 = W1 P deriving (Eq, Ord)
data W2 = W2 P P deriving (Eq, Ord)
data W3 = W3 P P P deriving (Eq, Ord)
data S2 = S2A P | S2B P P deriving (Eq, Ord)
data S3 = S3A P | S3B P P | S3C deriving (Eq, Ord)
data S4 = S4A P | S4B P P | S4C | S4D P deriving (Eq, Ord)
data S5 = S5A P P | S5B | S5C | S5D | S5E P deriving (Eq, Ord)
newtype N = N P deriving (Eq, Ord)
newtype NP a = NP a deriving (Eq, Ord)
data G a = G a a deriving (Eq, Ord)
data H a = HA a | HB a | HC a | HD a deriving (Eq, Ord)

data Hidden = forall a. Ord a => Hidden (String -> a) (String -> a)

methods :: [String]
methods = ["==", "/=", "`compare`", "<", "<=", ">", ">="]

cands :: [(String, String)] -> [String]
cands ps = concatMap (\(a, b) -> concatMap (\m -> [a <> m <> b, b <> m <> a]) methods <> ["max " <> a <> " " <> b, "max " <> b <> " " <> a, "min " <> a <> " " <> b, "min " <> b <> " " <> a]) ps

hit :: Bool -> String -> IO String
hit v c = do
  r <- try (v `seq` pure ())
  case r of
    Left _ -> pure (" " <> c)
    Right () -> pure ""

line :: String -> [String] -> (String -> Bool) -> IO ()
line label cs f = do
  hs <- mapM (\c -> hit (f c) c) cs
  putStrLn (label <> ":" <> mconcat hs)

ops :: Ord a => String -> [(String, String)] -> (String -> a) -> (String -> a) -> IO ()
ops label ps x y = do
  let cs = cands ps
  line (label <> " compare") cs (\c -> compare (x c) (y c) == EQ)
  line (label <> " <") cs (\c -> x c < y c)
  line (label <> " <=") cs (\c -> x c <= y c)
  line (label <> " >") cs (\c -> x c > y c)
  line (label <> " >=") cs (\c -> x c >= y c)
  line (label <> " max") cs (\c -> max (x c) (y c) `seq` True)
  line (label <> " min") cs (\c -> min (x c) (y c) `seq` True)
  line (label <> " ==") cs (\c -> x c == y c)
  line (label <> " /=") cs (\c -> x c /= y c)

shapes :: Ord a => String -> (String -> a) -> (String -> a) -> (String -> a) -> (String -> a) -> IO ()
shapes label x1 x2 y1 y2 = do
  ops (label <> " list") two (\c -> [x1 c, x2 c]) (\c -> [y1 c, y2 c])
  ops (label <> " pair") two (\c -> (x1 c, x2 c)) (\c -> (y1 c, y2 c))
  ops (label <> " triple") two (\c -> (x1 c, x1 c, x2 c)) (\c -> (y1 c, y1 c, y2 c))
  ops (label <> " Maybe") two (\c -> Just (x1 c)) (\c -> Just (y2 c))
  ops (label <> " Nothing") two (\c -> Nothing) (\c -> Just (y2 c))
  ops (label <> " Either") two (\c -> eitherOf (x1 c)) (\c -> eitherOf (y2 c))
  ops (label <> " G") two (\c -> G (x1 c) (x2 c)) (\c -> G (y1 c) (y2 c))
  ops (label <> " H") two (\c -> HC (x1 c)) (\c -> HC (y2 c))
  ops (label <> " NP") two (\c -> NP (x1 c)) (\c -> NP (y2 c))
  ops (label <> " nested") two (\c -> Just (x1 c, [x2 c])) (\c -> Just (y1 c, [y2 c]))

eitherOf :: a -> Either a a
eitherOf = Right

data Gens = forall a. Ord a => Gens (String -> a) (String -> a) (String -> a) (String -> a)

hiddenShapes :: String -> Gens -> IO ()
hiddenShapes label (Gens x1 x2 y1 y2) = shapes label x1 x2 y1 y2

hidden :: String -> [(String, String)] -> Hidden -> IO ()
hidden label ps (Hidden x y) = ops label ps x y

one :: [(String, String)]
one = [("x", "y")]

two :: [(String, String)]
two = [("x1", "y1"), ("x2", "y2")]

three :: [(String, String)]
three = [("x1", "y1"), ("x2", "y2"), ("x3", "y3")]

main :: IO ()
main = do
  ops "C lt" one (\a -> C a "x" 1) (\a -> C a "y" 2)
  ops "C eq" one (\a -> C a "x" 1) (\a -> C a "y" 1)
  ops "L lt" one (\a -> L a "x" 1) (\a -> L a "y" 2)
  ops "L eq" one (\a -> L a "x" 1) (\a -> L a "y" 1)
  ops "L gt" one (\a -> L a "x" 2) (\a -> L a "y" 1)
  ops "W1" one (\a -> W1 (P a "x" 1)) (\a -> W1 (P a "y" 2))
  ops "N" one (\a -> N (P a "x" 1)) (\a -> N (P a "y" 2))
  ops "W2 lt1" two (\a -> W2 (P a "x1" 1) (P a "x2" 1)) (\a -> W2 (P a "y1" 2) (P a "y2" 1))
  ops "W2 eq1" two (\a -> W2 (P a "x1" 1) (P a "x2" 1)) (\a -> W2 (P a "y1" 1) (P a "y2" 2))
  ops "W3 eq2" three (\a -> W3 (P a "x1" 1) (P a "x2" 1) (P a "x3" 1)) (\a -> W3 (P a "y1" 1) (P a "y2" 1) (P a "y3" 2))
  ops "S2 AA" one (\a -> S2A (P a "x" 1)) (\a -> S2A (P a "y" 2))
  ops "S2 BB" two (\a -> S2B (P a "x1" 1) (P a "x2" 1)) (\a -> S2B (P a "y1" 1) (P a "y2" 2))
  ops "S2 AB" two (\a -> S2A (P a "x1" 1)) (\a -> S2B (P a "y1" 1) (P a "y2" 2))
  ops "S3 AA" one (\a -> S3A (P a "x" 1)) (\a -> S3A (P a "y" 2))
  ops "S3 BB" two (\a -> S3B (P a "x1" 1) (P a "x2" 1)) (\a -> S3B (P a "y1" 1) (P a "y2" 2))
  ops "S4 AA" one (\a -> S4A (P a "x" 1)) (\a -> S4A (P a "y" 2))
  ops "S4 BB" two (\a -> S4B (P a "x1" 1) (P a "x2" 1)) (\a -> S4B (P a "y1" 1) (P a "y2" 2))
  ops "S4 DD" one (\a -> S4D (P a "x" 1)) (\a -> S4D (P a "y" 2))
  ops "S5 AA" two (\a -> S5A (P a "x1" 1) (P a "x2" 1)) (\a -> S5A (P a "y1" 1) (P a "y2" 2))
  ops "S5 EE" one (\a -> S5E (P a "x" 1)) (\a -> S5E (P a "y" 2))
  ops "G" two (\a -> G (P a "x1" 1) (P a "x2" 1)) (\a -> G (P a "y1" 1) (P a "y2" 2))
  ops "H" one (\a -> HB (P a "x" 1)) (\a -> HB (P a "y" 2))
  ops "G G" two (\a -> G (G (P a "x1" 1) (P a "x2" 1)) (G (P a "x1" 1) (P a "x2" 1))) (\a -> G (G (P a "y1" 1) (P a "y2" 1)) (G (P a "y1" 1) (P a "y2" 2)))
  ops "Maybe" one (\a -> Just (P a "x" 1)) (\a -> Just (P a "y" 2))
  ops "Either L" one (\a -> lft (P a "x" 1)) (\a -> lft (P a "y" 2))
  ops "Either R" one (\a -> rgt (P a "x" 1)) (\a -> rgt (P a "y" 2))
  ops "tup2 eq1" two (\a -> (P a "x1" 1, P a "x2" 1)) (\a -> (P a "y1" 1, P a "y2" 2))
  ops "tup2 lt1" two (\a -> (P a "x1" 1, P a "x2" 1)) (\a -> (P a "y1" 2, P a "y2" 2))
  ops "tup3 eq2" three (\a -> (P a "x1" 1, P a "x2" 1, P a "x3" 1)) (\a -> (P a "y1" 1, P a "y2" 1, P a "y3" 2))
  ops "list1" one (\a -> [P a "x" 1]) (\a -> [P a "y" 2])
  ops "list2 eq1" two (\a -> [P a "x1" 1, P a "x2" 1]) (\a -> [P a "y1" 1, P a "y2" 2])
  ops "list eq" one (\a -> [P a "x" 1]) (\a -> [P a "y" 1])
  ops "nested" two (\a -> Just (P a "x1" 1, [P a "x2" 1])) (\a -> Just (P a "y1" 1, [P a "y2" 2]))
  hidden "hidden C" one (Hidden (\a -> C a "x" 1) (\a -> C a "y" 2))
  hidden "hidden L" one (Hidden (\a -> L a "x" 1) (\a -> L a "y" 2))
  hidden "hidden W2" two (Hidden (\a -> W2 (P a "x1" 1) (P a "x2" 1)) (\a -> W2 (P a "y1" 1) (P a "y2" 2)))
  hidden "hidden S4" two (Hidden (\a -> S4B (P a "x1" 1) (P a "x2" 1)) (\a -> S4B (P a "y1" 1) (P a "y2" 2)))
  hidden "hidden N" one (Hidden (\a -> N (P a "x" 1)) (\a -> N (P a "y" 2)))
  hidden "hidden G" two (Hidden (\a -> G (P a "x1" 1) (P a "x2" 1)) (\a -> G (P a "y1" 1) (P a "y2" 2)))
  hidden "hidden H" one (Hidden (\a -> HB (P a "x" 1)) (\a -> HB (P a "y" 2)))
  hidden "hidden Maybe" one (Hidden (\a -> Just (P a "x" 1)) (\a -> Just (P a "y" 2)))
  hidden "hidden Either" one (Hidden (\a -> lft (P a "x" 1)) (\a -> lft (P a "y" 2)))
  hidden "hidden tup2" two (Hidden (\a -> (P a "x1" 1, P a "x2" 1)) (\a -> (P a "y1" 1, P a "y2" 2)))
  hidden "hidden list" two (Hidden (\a -> [P a "x1" 1, P a "x2" 1]) (\a -> [P a "y1" 1, P a "y2" 2]))
  hidden "hidden nested" two (Hidden (\a -> Just (P a "x1" 1, [P a "x2" 1])) (\a -> Just (P a "y1" 1, [P a "y2" 2])))
  shapes "dict P" (\a -> P a "x1" 1) (\a -> P a "x2" 1) (\a -> P a "y1" 1) (\a -> P a "y2" 2)
  shapes "dict L" (\a -> L a "x1" 1) (\a -> L a "x2" 1) (\a -> L a "y1" 1) (\a -> L a "y2" 2)
  hiddenShapes "exist P" (Gens (\a -> P a "x1" 1) (\a -> P a "x2" 1) (\a -> P a "y1" 1) (\a -> P a "y2" 2))
  hiddenShapes "exist W2" (Gens (\a -> W2 (P a "x1" 1) (P a "x1" 1)) (\a -> W2 (P a "x2" 1) (P a "x2" 1)) (\a -> W2 (P a "y1" 1) (P a "y1" 1)) (\a -> W2 (P a "y2" 1) (P a "y2" 2)))

lft :: P -> Either P P
lft = Left

rgt :: P -> Either P P
rgt = Right
