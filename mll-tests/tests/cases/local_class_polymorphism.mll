-- A local binding is polymorphic in type variables with class
-- constraints as a top-level one is: a function binding of a closed
-- group is generalized WITH the constraints its body raises (`g x = show
-- x` is `Show a => a -> String`), and a local signature may have a
-- context — each use owes the constraint at its own type, and the body
-- may assume it (Q23, and the deviation "a context on a local signature"
-- this removes). The compiler makes one copy of such a binding per type
-- it is used at; this case runs them in a monomorphic function, in a
-- polymorphic function that is specialized, and in one compiled with
-- dictionary passing (`depth`, polymorphic recursion past the copy
-- limit). A use at a literal defaults on its own (`bump 2` is at
-- Integer although `bump n` is at Int), which is where GHC's answer
-- differs from a shared monomorphic binding's. A variable the
-- enclosing signature binds with a written `forall`, and a variable of
-- the enclosing instance head, scope over the local signatures (`scoped`,
-- `Pretty (T a)`; the class variable in a default method, `twice`), and
-- over the type ascriptions; a local signature's
-- own written `forall` scopes over ITS body the same way (`nestedScope`)
-- and rebinds a name the enclosing one bound (`rebind`).
class Shape a where
  area :: a -> Int
  name :: a -> String

data Sq = Sq Int
data Rc = Rc Int Int

instance Shape Sq where
  area (Sq n) = n * n
  name _ = "sq"

instance Shape Rc where
  area (Rc a b) = a * b
  name _ = "rc"

class Pretty a where
  pretty :: a -> String
  twice :: a -> String
  twice x = go x
    where
      go :: a -> String
      go v = pretty v <> pretty (v :: a)

data T a = T a

instance Pretty Int where
  pretty n = "#" <> show n

instance Pretty a => Pretty (T a) where
  pretty (T x) = wrap x <> both x x
    where
      wrap :: a -> String
      wrap v = "T(" <> pretty v <> ")"
      both :: Pretty b => a -> b -> String
      both u v = pretty u <> pretty v

data Box = forall a. Show a => MkBox a

data T1 = T1 [Bool] deriving Show

unboxed :: Box -> String
unboxed (MkBox x) = go x <> go [x]
  where go y = show y

unboxedLet :: Box -> Int -> String
unboxedLet b n = case b of
  MkBox x -> let go y = show y in go x <> go (x, n) <> go n

inferred :: Int -> String
inferred n = a <> b <> c
  where
    a = g n <> g True
    b = g "s" <> g [n]
    c = g (Just (n, False))
    g x = "<" <> show x <> ">"

defaults :: Int -> String
defaults n = show (bump 9223372036854775807) <> " " <> show (bump n) <> " " <> show (bump 1.5)
  where bump k = k + 1

userClass :: Int -> (String, Int)
userClass n = (describe (Sq n) <> describe (Rc n 2), total (Sq n) + total (Rc 1 n))
  where
    describe s = name s <> show (area s)
    total s = area s + area s

withSignature :: Int -> String
withSignature x = go x <> go True <> go [x]
  where
    go :: Show b => b -> String
    go = show

outerVariable :: Show a => a -> Int -> String
outerVariable x n = both n <> both "s"
  where
    both :: Show b => b -> String
    both y = show x <> show y

twoClasses :: Int -> String
twoClasses n =
  let tw :: (Show a, Num a) => a -> String
      tw v = show (v + 1)
  in tw n <> tw 1.5 <> tw 2

scoped :: forall a. (Show a, Ord a) => a -> a -> String
scoped x y = pick x y <> " " <> label (x, y)
  where
    pick :: a -> a -> String
    pick u v = if u < v then show u else show v
    label :: Show b => b -> String
    label b = show b <> "/" <> show x

recursive :: Int -> (Int, Int)
recursive n = (count [n, n, n], count [True, False])
  where
    count xs = case xs of
      [] -> 0
      (y : ys) -> (if y == y then 1 else 0) + count ys

mutual :: Int -> (Bool, Bool)
mutual n = (isEven [n, n], isEven [(), (), ()])
  where
    isEven xs = case xs of { [] -> True; (y : ys) -> y == y && isOdd ys }
    isOdd xs = case xs of { [] -> False; (y : ys) -> y == y && isEven ys }

nestedUse :: Int -> String
nestedUse n = k n <> k True
  where
    g x = show x
    k z = let h w = g [w] <> g (w, z) in h z

localOperator :: Int -> ((Int, Number, Integer), (Int, Number), [Bool])
localOperator n = ((n <+> 2, 1.5 <+> 2.5, 3 <+> 4), (n `plus` 1, 0.5 `plus` 0.25), zipWith same [n, 2] [3, 2])
  where
    infixl 6 <+>
    u <+> v = u * 10 + v
    plus u v = u + v
    same u v = (u `eq` v) && ((u, v) `eq` (u, v))
    eq u v = u == v

polymorphicOuter :: (Show a, Eq a) => a -> [a] -> String
polymorphicOuter x xs = tag x <> tag xs <> tag (x == x)
  where tag v = "[" <> show v <> "]"

depth :: Show a => Int -> a -> String
depth n x = if n == 0 then wrap x else depth (n - 1) [x]
  where wrap v = "{" <> show v <> "}" <> render (n, n == 0)
        render v = show v

unusedHelper :: Int -> Int
unusedHelper n = n + 1
  where spare v = show v <> show (v + 1)

restricted :: Int -> (Int, Integer)
restricted n = (n + one, two * two)
  where
    one = 1
    two = 2

inDoBlock :: Int -> IO ()
inDoBlock n = do
  let inc x = x + 1
      sh :: Show c => c -> String
      sh v = show v <> "!"
  print (inc n)
  print (inc 1.5)
  putStrLn (sh n <> sh (inc 2))
  let k x = return x
  r <- k n
  print (r, k 4 :: Maybe Int)

values :: Int -> (Int, Number, Integer)
values n = (zero + n, zero + 1.5, zero + 2)
  where
    zero :: Num a => a
    zero = 0

guarded :: Int -> (String, String)
guarded n = (cls n, cls 2.5)
  where
    cls v
      | v > lim = "big" <> tag v
      | otherwise = "small" <> tag v
      where lim = 2
            tag w = "(" <> show w <> ")"

mixed :: Int -> (Int, Int)
mixed n = (down [n, n], down "ab")
  where
    down :: Eq a => a -> Int
    down x = if x == x then step x else 0
    step x = if x == x then 1 else down x

shadowing :: Int -> [String]
shadowing n = map (\g -> g <> sh n) ["a", "b"] <> [case n of sh -> show sh, sh True]
  where sh v = "<" <> show v <> ">"

firstClass :: Int -> ([String], [String])
firstClass n = (map sh [n, 1], map (sh . fst) [(True, n)])
  where sh v = show v <> "."

ascribed :: forall a. Show a => a -> String
ascribed x = show (y :: a)
  where y = x

nestedScope :: Int -> (String, String)
nestedScope n = (outer n, outer True)
  where
    outer :: forall b. Show b => b -> String
    outer v = inner v <> ann
      where
        inner :: b -> String
        inner w = show w <> show (w :: b)
        ann = show ([v] :: [b])

rebind :: forall a. Show a => a -> String
rebind x = go x <> go () <> keep x
  where
    go :: forall a. Show a => a -> String
    go y = show (y :: a)
    keep :: a -> String
    keep y = show [y, x]

scopedLet :: forall a. (Show a, Num a) => a -> String
scopedLet x =
  let twice :: a -> a
      twice y = y + (x :: a)
  in show (twice x)

main :: IO ()
main = do
  putStrLn (inferred 3)
  putStrLn (defaults 9223372036854775807)
  print (userClass 3)
  putStrLn (withSignature 3)
  putStrLn (outerVariable [()] 1)
  putStrLn (twoClasses 1)
  putStrLn (scoped 3 2)
  putStrLn (scoped "b" "c")
  print (recursive 3)
  print (mutual 3)
  putStrLn (nestedUse 3)
  print (localOperator 3)
  putStrLn (polymorphicOuter 3 [4, 5])
  putStrLn (polymorphicOuter "s" [])
  putStrLn (depth 2 True)
  putStrLn (depth 20 (1 :: Int))
  print (unusedHelper 3)
  print (restricted 3)
  inDoBlock 3
  putStrLn (pretty (T (T (3 :: Int))))
  putStrLn (twice (3 :: Int) <> twice (T (4 :: Int)))
  putStrLn (unboxed (MkBox (T1 [False])))
  putStrLn (unboxedLet (MkBox (T1 [True])) 4)
  print (values 3)
  print (guarded 3)
  print (mixed 3)
  print (shadowing 3)
  print (firstClass 3)
  putStrLn (ascribed 3)
  print (nestedScope 3)
  putStrLn (rebind 3)
  putStrLn (scopedLet 4)
