-- Constructor operators (Haskell 2010 sections 3.2, 3.17.1, 4.2.1, 11.4): a
-- constructor whose name is symbolic (`:+:`) or which is written infix
-- (`` `Tag` ``) is declared between its two fields or in prefix form, applied
-- and matched infix and prefix, grouped by its fixity in expression AND
-- pattern chains (next to `:` and to ordinary operators), usable in sections
-- and first-class, strict in flagged operands, and shown by a derived Show
-- with showsPrec: infix when declared infix, both operands one above the
-- constructor's precedence, in parentheses above it. (F12c)
infixl 6 :+:
infixl 7 :*:
infixr 5 :&
infixr 6 :&&
infix 4 :=
infixl 5 `Pr`
infixl 5 :#
infixr 4 :>
infixl 6 :+
infixr 5 :::
infixl 4 <+>

data E = Lit Int | E :+: E | E :*: E | Neg E deriving (Show, Eq, Ord)

data Pair a b = a :& b deriving (Show, Eq)

data P = P Int Int deriving Show

data T = Int `Tag` String | Nil deriving Show

data L a = End | a :&& L a deriving (Show, Eq, Ord)

data K = Int := Int | K :|: K deriving (Show, Eq)

data Pre = (:%) Int Int | Plain Int deriving (Show, Eq, Ord)

data Rec = (:@) { re :: Int, im :: Int } | Int :~ Int deriving (Show, Eq)

data Tree = Leaf | Tree `Node` Tree deriving (Show, Eq)

data Pr = Pr Int Int deriving Show

data N = Int :# Int deriving Show

data A = Int :> [Int] deriving Show

data S = !Int :! !Int | SNil deriving Show

data W a b = a :-> b | b :<- a deriving (Show, Eq, Ord)

data M = Maybe Int :? [Int] deriving Show

data Z = (:.) | (:..) | Z :/ Z deriving (Show, Eq, Ord)

data V = (:<) | (:>>) deriving (Show, Eq, Ord, Bounded, Enum)

newtype Wrap = (:!!) Int deriving (Show, Eq)

data G where
  GL :: Int -> G
  (:+) :: G -> G -> G
  (:-) :: G -> G -> G
  deriving Show

data Ex = forall a. Show a => a :&: Int | forall b. Show b => MkEx b

data HL = HNil | Int ::: HL deriving (Show, Eq, Ord)

eval :: E -> Int
eval (Lit n) = n
eval (a :+: b) = eval a + eval b
eval (a :*: b) = eval a * eval b
eval (Neg a) = negate (eval a)

shape :: E -> Int
shape (a :+: b :*: c) = eval a + eval b * eval c + 1000
shape (a :*: b :+: c) = eval a * eval b + eval c + 2000
shape _ = 0

firsts :: Pair a (Pair b c) -> (a, b)
firsts (a :& b :& _) = (a, b)

third :: Pair a (Pair b (Pair c d)) -> c
third (_ :& _ :& c :& _) = c

heads :: [L Int] -> Int
heads (a :&& _ : rest) = a + heads rest
heads (End : rest) = heads rest
heads [] = 0

mixed :: A -> Int
mixed (n :> x : _) = n + x
mixed (n :> []) = n

viaLambda :: Pair Int Int -> Int
viaLambda = \(a :& b) -> a * b

viaLet :: Pair Int String -> Int
viaLet p = let (a :& _) = p in a

viaWhere :: E -> Int
viaWhere e = x + y
  where
    (Lit x :+: Lit y) = e

prefixPat :: E -> Int
prefixPat ((:+:) (Lit a) (Lit b)) = a - b
prefixPat _ = 0

consPrefix :: [Int] -> Int
consPrefix ((:) x _) = x
consPrefix _ = -1

neg :: K -> String
neg (1 := -1) = "one"
neg (-2 := _) = "minus two"
neg (_ := n) = show n
neg (_ :|: _) = "or"

asBang :: Pair Int Int -> Int
asBang whole@(!a :& _) = a + (case whole of _ :& b -> b)

lazily :: Pair Int Int -> Int
lazily ~(a :& _) = a

guarded :: Maybe (Pair Int Int) -> Int
guarded m
  | Just (a :& b) <- m, a > b = a
  | Just (_ :& b) <- m = b
  | otherwise = 0

btick :: Pr -> Int
btick (a `Pr` b) = a - b

depth :: Tree -> Int
depth Leaf = 0
depth (l `Node` r) = 1 + max (depth l) (depth r)

(<+>) :: E -> E -> E
Lit a :+: Lit b <+> Lit c = Lit (a + b + c)
x <+> _ = x

pick :: N -> Int
pick (a :# b) | a > b = a
              | otherwise = b

recDiff :: Rec -> Int
recDiff (a :@ b) = a - b
recDiff (a :~ b) = a + b

showEx :: Ex -> String
showEx (a :&: n) = show a <> "&" <> show n
showEx (MkEx b) = show b

gev :: G -> Int
gev (GL n) = n
gev (a :+ b) = gev a + gev b
gev (a :- b) = gev a - gev b

hsum :: HL -> Int
hsum HNil = 0
hsum (x ::: xs) = x + hsum xs

build :: Int -> E -> E
build 0 e = e
build i e = build (i - 1) (e :+: Lit i)

main :: IO ()
main = do
  print (Lit 1 :+: Lit 2 :*: Lit 3)
  print (eval (Lit 1 :+: Lit 2 :*: Lit 3), eval (Neg (Lit 1 :+: Lit 2)))
  print (Neg (Lit 1 :+: Lit 2), [Lit 1 :*: Lit (-2)])
  print (1 :& "x" :& True)
  print (firsts (1 :& "x" :& True))
  print (case 1 :& 2 of a :& b -> a + b)
  print (1 `P` 2, 3 `Tag` "t")
  print (zipWith (:&) [1, 2] [True, False])
  print (map (:+: Lit 0) [Lit 1], map (Lit 9 :*:) [Lit 2])
  print ((:&) 1 2, Lit 1 :+: Lit 2 == Lit 1 :+: Lit 2, Lit 1 :+: Lit 2 < Lit 3)
  case 3 `P` 4 of
    a `P` b -> print (a, b)
  print (shape (Lit 1 :+: Lit 2 :*: Lit 3), shape (Lit 1 :*: Lit 2 :+: Lit 3), shape ((Lit 1 :+: Lit 2) :*: Lit 3))
  print (Lit 1 :+: Lit 2 :*: Lit 3 == Lit 1 :+: (Lit 2 :*: Lit 3), Lit 1 :+: Lit 2 :+: Lit 3 == (Lit 1 :+: Lit 2) :+: Lit 3)
  print ((Lit 1 :+: Lit 2) :*: Lit 3, Lit 1 :+: (Lit 2 :+: Lit 3), Neg (Lit 1) :*: Neg (Neg (Lit 2)))
  print (third (1 :& "b" :& True :& ()), heads [1 :&& End, End, 5 :&& 6 :&& End])
  print (mixed (1 :> 2 : [3]), mixed (5 :> []), 1 :> 2 : 3 : [])
  print (viaLambda (3 :& 4), viaLet (5 :& "x"), viaWhere (Lit 3 :+: Lit 4))
  print (prefixPat (Lit 9 :+: Lit 4), prefixPat (Lit 1), consPrefix [7, 8], consPrefix [])
  print (neg (1 := -1), neg (-2 := 5), neg (3 := -4), neg ((1 := 2) :|: (3 := 4)))
  print (asBang (3 :& 4), lazily (5 :& 6), lazily (7 :& undefined))
  print (guarded (Just (5 :& 2)), guarded (Just (1 :& 2)), guarded Nothing)
  print (btick (10 `Pr` 3), btick (Pr 1 2), depth (Leaf `Node` (Leaf `Node` Leaf)))
  print (Lit 1 :+: Lit 2 <+> Lit 3, Lit 1 <+> Lit 2)
  print (pick (1 :# 2), pick (4 :# 3), 1 + 2 :# 3 * 4)
  print (1 `Pr` 2 + 3, (1 + 2) `Pr` 3)
  print (map (`Pr` 1) [2], map (1 `Pr`) [3], ((:&) 1) 2)
  print (let f = (:+:) in f (Lit 1) (Lit 2), let g = (Lit 1 :+:) in g (Lit 5))
  print [a + b | a :& b <- [1 :& 2, 3 :& 4]]
  r <- return (1 :& 2)
  a :& b <- return (3 :& 4)
  print (r, a + b)
  print (case 1 :& 2 :& 3 of x :& y :& z -> x + y + z)
  print (case (1 :& 2, 3) of (x :& y, z) -> x + y + z)
  print (build 5 (Lit 0))
  print (1 :&& 2 :&& End, Just (1 :&& End), [1] :&& End, Just 1 :&& End)
  print ((1 :& 2) :&& End, (1 :&& End) :& 2, 1 :&& End < 1 :&& 2 :&& End, End < 1 :&& End)
  print (1 := 2, (1 := 2) :|: (3 := 4), (1 := 2) :|: (3 := 4) :|: (5 := 6))
  print ((1 := 2) :|: ((3 := 4) :|: (5 := 6)), Just (1 := -2), [-1 := 2])
  print ((:%) 1 2, 1 :% 2, Just (1 :% (-2)), [Plain 1, 2 :% 3], Just (Plain 1))
  print (compare (2 :% 1) (Plain 0), 1 :% 2 < 1 :% 3)
  let rec = (:@) { re = 1, im = 2 }
  print (rec, Just rec, rec { im = 5 }, 3 :~ 4)
  print (re rec + im rec, rec == 1 :@ 2, (:@) { im = 2, re = 1 } == rec, recDiff rec, recDiff (3 :~ 4))
  print (Leaf `Node` Leaf `Node` Leaf, Leaf `Node` (Leaf `Node` Leaf), Just (Leaf `Node` Leaf))
  print (1 `Tag` "a", Just (Tag 1 "b"), [Nil, 2 `Tag` "c"])
  print (1 :! 2, Just (3 :! (-4)), SNil)
  print (1 :-> "a", "b" :<- 2, Just (1 :-> True), 1 :-> 2 < 2 :<- 1)
  print (Just 15 :? [2], Just (Just (-15) :? []), Nothing :? [-1])
  print ((:.), (:..), (:.) :/ (:..), Just (:.), (:.) == (:.), compare (:.) (:..))
  print ((:<), [minBound .. maxBound :: V], succ (:<), (:<) < (:>>), fromEnum (:>>))
  print ((:!!) 3, Just ((:!!) 3), (:!!) 3 == (:!!) 3)
  print (GL 1 :+ GL 2 :+ GL 3, GL 1 :- GL 2, Just (GL 1 :+ GL 2), Just (GL 1 :- GL 2))
  print (gev (GL 1 :+ GL 2 :- GL 4), showEx (True :&: 3), showEx (MkEx [1, 2]))
  print (1 ::: 2 ::: HNil, hsum (1 ::: 2 ::: 3 ::: HNil), 1 ::: HNil < 2 ::: HNil)
  print (showsPrec 6 (Lit 1 :+: Lit 2) "", showsPrec 7 (Lit 1 :+: Lit 2) "", showsPrec 8 (Lit 1 :*: Lit 2) "!")
  print (showsPrec 5 (1 :& 2) "", showsPrec 6 (1 :& 2) "", showsPrec 5 (1 `Pr` 2) "", showsPrec 11 (1 `Pr` 2) "")
  print (showsPrec 5 (1 `Tag` "a") "", showsPrec 10 (1 `Tag` "a") "", showsPrec 11 Nil "x")
  print (showsPrec 10 (1 :% 2) "", showsPrec 11 (1 :% 2) "", showsPrec 11 (Plain 1) "x", showsPrec 11 (:.) "")
  print (showsPrec 10 (1 :@ 2) "", showsPrec 11 (1 :@ 2) "", showsPrec 4 (3 :~ 4) "", showsPrec 10 (3 :~ 4) "")
  print (show (Lit 1 :+: Lit 2) <> "!", show [1 :& 2] <> "!", show (Just (1 :& 2), 3 :& 4))
