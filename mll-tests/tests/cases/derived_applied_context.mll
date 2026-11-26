-- A derived instance whose field is a parameter applied to arguments
-- (`data T f a = T (f a) deriving (Show, Eq, Ord)`) has GHC's inferred
-- context `Show (f a)`: the class at a type variable applied to type
-- variables. It was registered with the ill-kinded context `Show f`,
-- which a specialized `show` got past, `==` was refused by at the use
-- and a dictionary-passing body crashed on. An instance context holds
-- such constraints now, and each has its own dictionary. Shapes: one
-- field, two fields with a nested application (`g (f a)`), a record, a
-- field beside plain ones, a newtype, written instances and functions
-- with the same contexts; specialized, through an existential, under
-- polymorphic recursion in the element and in `f`, and past the
-- specialization limit for Show, Eq and Ord.

data Color = Red | Green deriving (Show, Eq, Ord)
data T f a = T (f a) deriving (Show, Eq, Ord, Functor)
data U f g a = U (f a) (g (f a)) deriving (Show, Eq, Ord, Functor)
data R f a = R { rf :: f a, rn :: Int } deriving (Show, Eq, Ord)
data M f a = M (f a) a [a] deriving (Show, Eq, Ord)
newtype N f a = N (f a) deriving (Show, Eq, Ord, Functor)

data W f a = W (f a)
instance Show (f a) => Show (W f a) where
  show (W x) = "W<" <> show x <> ">"
instance Eq (f a) => Eq (W f a) where
  (==) (W x) (W y) = x == y
instance Ord (f a) => Ord (W f a) where
  compare (W x) (W y) = compare y x

showT :: Show (f a) => T f a -> String
showT t = "<" <> show t <> ">"

cmpU :: (Ord (f a), Ord (g (f a))) => U f g a -> U f g a -> Ordering
cmpU x y = compare x y

data Some = forall a. (Show a, Ord a) => Some a

viaSome :: Some -> String
viaSome (Some x) =
  show (T [x]) <> " " <> show (T (Just x) == T Nothing) <> " " <> show (compare (U [x] (Just [x])) (U [] Nothing))
    <> " " <> show (R { rf = Just x, rn = 1 }) <> " " <> show (M [x] x [x, x] < M [x] x []) <> " " <> showT (T (Just x))
    <> " " <> show (W [x], W (Just x) < W Nothing, N [x], max (N (Just x)) (N Nothing))

deep :: (Show a, Ord a) => Int -> a -> String
deep 0 x =
  show (T (Just x)) <> " " <> show (U [x] (Just [x])) <> " " <> show (T [x] == T [x], compare (T (Just x)) (T Nothing))
    <> " " <> show (cmpU (U [x] (Just [x])) (U [x] Nothing), W [x], W [x] == W [], N (Just x) <= N (Just x))
deep n x = deep (n - 1) [x]

class Sh f where
  sh :: f Int -> String
instance Sh Maybe where
  sh = show
instance Sh f => Sh (T f) where
  sh (T x) = "T " <> sh x

grow :: (Sh f, Show (f Int), Ord (f Int)) => Int -> f Int -> String
grow 0 x = sh x <> " | " <> show x <> " | " <> show (compare x x, x == x, max x x)
grow n x = grow (n - 1) (T x)

growF :: (Functor f, Sh f) => Int -> f Int -> String
growF 0 x = sh (fmap (+ 1) x)
growF n x = growF (n - 1) (T x)

main :: IO ()
main = do
  print (T (Just 1), T [True], T (Right 2 :: Either Int Int), U (Just 1) [Just 2], R { rf = [Red], rn = -1 })
  print (T (Just 1) == T Nothing, T [Red] /= T [Red], U [1] (Just [1]) == U [1] Nothing, M [1] 2 [3] == M [1] 2 [3])
  print (compare (T (Just 1)) (T Nothing), T [Red] < T [Green], compare (U [1] (Just [1])) (U [1] Nothing), max (T [Red]) (T [Green]))
  print (fmap (+ 1) (T (Just 1)), fmap show (U [1, 2] (Just [3])), fmap not (N [True]))
  print (W (Just 1), W [Red] == W [Red], compare (W (Just 1)) (W (Just 2)), N (Just Red), N [1] < N [2])
  putStrLn (showT (T [Red, Green]))
  print (cmpU (U (Just 1) [Just 1]) (U (Just 1) []))
  putStrLn (viaSome (Some Red))
  putStrLn (viaSome (Some "s"))
  putStrLn (deep 0 Red)
  putStrLn (deep 2 (1 :: Int))
  putStrLn (grow 0 (Just 1))
  putStrLn (grow 2 (Just 1))
  putStrLn (growF 2 (Just 1))
  print (T [Red])
  print (T [[Red]])
  print (T [[[Red]]])
  print (T [[[[Red]]]])
  print (T [[[[[Red]]]]])
  print (T [[[[[[Red]]]]]])
  print (T [[[[[[[Red]]]]]]])
  print (T [[[[[[[[Red]]]]]]]])
  print (T [[[[[[[[[Red]]]]]]]]])
  print (T [[[[[[[[[[Red]]]]]]]]]])
  print (T [[[[[[[[[[[Red]]]]]]]]]]])
  print (T [[[[[[[[[[[[Red]]]]]]]]]]]])
  print (T [[[[[[[[[[[[[Red]]]]]]]]]]]]])
  print (T [[[[[[[[[[[[[[Red]]]]]]]]]]]]]])
  print (T [[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]])
  print (T [[[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]]])
  print (T [[[[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]]]])
  print (T [[[[[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]]]]])
  print (T (Just [Red]), T (Just (Just Red)), T (Just ()), T (Just "s"), T (Just True), T (Just LT), T (Just (1 :: Int)))
  print (T [Red] == T [Red], T [[Red]] == T [[Green]], T [[[Red]]] == T [[[Red]]], T [[[[Red]]]] == T [[[[Green]]]], T [[[[[Red]]]]] == T [[[[[Red]]]]])
  print (T [[[[[[Red]]]]]] == T [[[[[[Red]]]]]], T [[[[[[[Red]]]]]]] == T [[[[[[[Green]]]]]]], T [[[[[[[[Red]]]]]]]] == T [[[[[[[[Red]]]]]]]], T [[[[[[[[[Red]]]]]]]]] == T [[[[[[[[[Green]]]]]]]]])
  print (T [[[[[[[[[[Red]]]]]]]]]] == T [[[[[[[[[[Red]]]]]]]]]], T [[[[[[[[[[[Red]]]]]]]]]]] == T [[[[[[[[[[[Green]]]]]]]]]]], T [[[[[[[[[[[[Red]]]]]]]]]]]] == T [[[[[[[[[[[[Red]]]]]]]]]]]], T [[[[[[[[[[[[[Red]]]]]]]]]]]]] == T [[[[[[[[[[[[[Green]]]]]]]]]]]]])
  print (T [[[[[[[[[[[[[[Red]]]]]]]]]]]]]] == T [[[[[[[[[[[[[[Red]]]]]]]]]]]]]], T [[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]] == T [[[[[[[[[[[[[[[Green]]]]]]]]]]]]]]], T [[[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]]] == T [[[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]]], T [[[[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]]]] == T [[[[[[[[[[[[[[[[[Green]]]]]]]]]]]]]]]]], T [[[[[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]]]]] == T [[[[[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]]]]])
  print (compare (T [Red]) (T [Green]), compare (T [[Red]]) (T [[Green]]), compare (T [[[Red]]]) (T [[[Green]]]), compare (T [[[[Red]]]]) (T [[[[Green]]]]), compare (T [[[[[Red]]]]]) (T [[[[[Green]]]]]), compare (T [[[[[[Red]]]]]]) (T [[[[[[Green]]]]]]))
  print (compare (T [[[[[[[Red]]]]]]]) (T [[[[[[[Green]]]]]]]), compare (T [[[[[[[[Red]]]]]]]]) (T [[[[[[[[Green]]]]]]]]), compare (T [[[[[[[[[Red]]]]]]]]]) (T [[[[[[[[[Green]]]]]]]]]), compare (T [[[[[[[[[[Red]]]]]]]]]]) (T [[[[[[[[[[Green]]]]]]]]]]), compare (T [[[[[[[[[[[Red]]]]]]]]]]]) (T [[[[[[[[[[[Green]]]]]]]]]]]), compare (T [[[[[[[[[[[[Red]]]]]]]]]]]]) (T [[[[[[[[[[[[Green]]]]]]]]]]]]))
  print (compare (T [[[[[[[[[[[[[Red]]]]]]]]]]]]]) (T [[[[[[[[[[[[[Green]]]]]]]]]]]]]), compare (T [[[[[[[[[[[[[[Red]]]]]]]]]]]]]]) (T [[[[[[[[[[[[[[Green]]]]]]]]]]]]]]), compare (T [[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]]) (T [[[[[[[[[[[[[[[Green]]]]]]]]]]]]]]]), compare (T [[[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]]]) (T [[[[[[[[[[[[[[[[Green]]]]]]]]]]]]]]]]), compare (T [[[[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]]]]) (T [[[[[[[[[[[[[[[[[Green]]]]]]]]]]]]]]]]]), compare (T [[[[[[[[[[[[[[[[[[Red]]]]]]]]]]]]]]]]]]) (T [[[[[[[[[[[[[[[[[[Green]]]]]]]]]]]]]]]]]]))
