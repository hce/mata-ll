-- Q123, Q159 (2026-10 fresh-eyes review): a constructor's context is at
-- any type — on a variable that reaches the result type (`Ev ::
-- Applicative f => Ev f`, `MkG :: Functor f => f a -> G (f a)`), at a
-- compound type (`Show (f a)`), on a data parameter in the forall form —
-- and means what GHC means by it: applying the constructor owes the
-- constraint, the value carries the dictionary, and a match gives it to
-- the alternative. Every world: copies per type (`pureWith` at Maybe and
-- at lists), the shared form of a constraint-free function past the
-- specialization cap (`depth`: `pure` and `fmap` read the stored
-- dictionary), the dictionary form of a constrained one (`grow`), a call
-- of a constrained function answered by the stored dictionary (`go`), a
-- rigid index refined by the match (`same`: `b ~ f a` with `Functor f`
-- from the value), a literal pattern under the context (`isZero`), a
-- superclass of the context (`sameO`), do-notation (`inM`), the
-- constructor rebuilt from its own match (`again`) or used unsaturated,
-- and a context at a type-family application (`FE`, `FH`).
data Ev f where
  Ev :: Applicative f => Ev f

data G a where
  MkG :: Functor f => f a -> G (f a)

data S f a where
  MkS :: Show (f a) => f a -> S f a

data U a = forall b. Show a => MkU a b

data Q a where
  MkQ :: (Eq a, Num a) => a -> Q a

data O a where
  MkO :: Ord a => a -> a -> O a

data M m where
  M :: Monad m => M m

data T = T Int deriving (Show, Eq)

type family F a where
  F Int = Bool
  F Bool = [Int]

data FE where
  FE :: Show (F a) => a -> F a -> FE

data FH a where
  FH :: Show (F a) => F a -> FH a

showFE :: FE -> String
showFE (FE _ y) = show y

showFH :: FH a -> String
showFH (FH y) = show [y]

deepFH :: Int -> FH a -> b -> String
deepFH 0 h _ = showFH h
deepFH n h b = deepFH (n - 1) h [b]

pureWith :: Ev f -> a -> f a
pureWith Ev x = pure x

mk :: Applicative f => Ev f
mk = Ev

again :: Ev f -> Ev f
again Ev = Ev

twice :: Applicative f => f Int -> f Int
twice v = (+) <$> v <*> v

go :: Ev f -> f Int
go Ev = twice (pure 1)

fmapEv :: Ev f -> (a -> b) -> f a -> f b
fmapEv Ev g v = fmap g v

depth :: Int -> Ev f -> a -> f Int
depth 0 Ev _ = pure 0
depth n e x = fmapEv e (+ 1) (depth (n - 1) e [x])

grow :: Show a => Int -> Ev f -> a -> f String
grow 0 Ev x = pure (show x)
grow n e x = grow (n - 1) e [x]

bump :: G (f Int) -> f Int
bump (MkG x) = fmap (+ 1) x

same :: G b -> b
same (MkG x) = fmap id x

showS :: S f a -> String
showS (MkS x) = show x

showU :: U a -> String
showU (MkU x _) = show x

isZero :: Q a -> Bool
isZero (MkQ 0) = True
isZero (MkQ _) = False

plusOne :: Q a -> a
plusOne (MkQ n) = n + 1

sameO :: O a -> Bool
sameO (MkO x y) = x == y && not (x < y)

inM :: M m -> Int -> m Int
inM M n = do
  a <- return n
  b <- return (a + 1)
  return (a * b)

lam :: Ev f -> f Int
lam = \e -> case e of Ev -> pure 7

viaWhere :: Ev f -> Int -> f Int
viaWhere e n = h e
  where h Ev = pure (n + 1)

main :: IO ()
main = do
  print (pureWith (Ev :: Ev Maybe) (3 :: Int))
  print (pureWith (Ev :: Ev []) (T 4))
  print (map (\e -> pureWith e (5 :: Int)) [Ev, mk, again Ev :: Ev Maybe])
  print (go (Ev :: Ev Maybe))
  print (go (mk :: Ev []))
  print (depth 20 (Ev :: Ev Maybe) "x")
  print (depth 20 (Ev :: Ev []) True)
  print (grow 20 (Ev :: Ev Maybe) (T 1))
  print (grow 2 (Ev :: Ev []) (T 2))
  print (bump (MkG (Just (3 :: Int))))
  print (bump (MkG [1 :: Int, 2]))
  print (same (MkG (Just (T 5))))
  print (map same (map MkG [Just (T 6), Nothing]))
  putStrLn (showS (MkS (Just (T 7))))
  putStrLn (showS (MkS [T 8]))
  putStrLn (showU (MkU (T 9) True))
  print (isZero (MkQ (0 :: Int)), isZero (MkQ (2.5 :: Number)), isZero (MkQ (0 :: Integer)))
  print (plusOne (MkQ (41 :: Int)), plusOne (MkQ (0.5 :: Number)))
  print (sameO (MkO (T 1 == T 1) True), sameO (MkO "a" "b"))
  print (inM (M :: M Maybe) 3)
  print (inM (M :: M []) 4)
  r <- inM M 5
  print r
  print (lam (Ev :: Ev Maybe), viaWhere (Ev :: Ev []) 1)
  putStrLn (showFE (FE (1 :: Int) True))
  putStrLn (showFE (FE True [1, 2]))
  putStrLn (showFH (FH True :: FH Int))
  putStrLn (deepFH 20 (FH [4] :: FH Bool) ())
