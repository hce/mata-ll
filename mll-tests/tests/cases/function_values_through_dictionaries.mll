-- Class methods at function-typed type variables — fmap, pure, <*>,
-- liftA2, *>, <*, >>=, >>, foldr, foldl, traverse, a user class's methods,
-- defaults and superclass methods — at every way a method is reached: a
-- specialized use, a class-constrained function, an existential's and a
-- GADT-syntax package's captured dictionary, a dictionary composed for an
-- instance with a context (Wrap), a polymorphic recursion (deepen,
-- nestShow, nestMap). The instances are a user type giving the minimal
-- methods (Box: pure and <*>, foldr, traverse), Maybe, list, Either e, a
-- State-like newtype whose payload is a function (St), a Reader-like one
-- whose payload's RESULT is the type parameter (Rd: a `Rd r (a -> b)` is a
-- function of two parameters) and two user classes (Container, with
-- defaults and a subclass; Alt, with a method that is a value: a nullary
-- method's dictionary field is kept per arrow shape too). The crossing
-- functions have one to four parameters and are lambdas, sections,
-- constructors and partially applied functions; results that are
-- functions are called by the caller; the lazyApp lines and the undefined
-- lines hold laziness. A dictionary holds a method once per arrow shape
-- it is read at; function_values_through_dictionaries_past_cap is the
-- same program above the specialization cap (Q60).
data Box a = Box a deriving Show

instance Functor Box where
  fmap f (Box a) = Box (f a)

instance Applicative Box where
  pure = Box
  Box f <*> Box a = Box (f a)

instance Monad Box where
  Box a >>= k = k a

instance Foldable Box where
  foldr f z (Box a) = f a z

instance Traversable Box where
  traverse f (Box a) = fmap Box (f a)

newtype Rd r a = Rd (r -> a)

runRd :: Rd r a -> r -> a
runRd (Rd f) r = f r

instance Functor (Rd r) where
  fmap f (Rd g) = Rd (\r -> f (g r))

instance Applicative (Rd r) where
  pure a = Rd (\_ -> a)
  Rd f <*> Rd g = Rd (\r -> f r (g r))

instance Monad (Rd r) where
  Rd g >>= k = Rd (\r -> runRd (k (g r)) r)

newtype Wrap f a = Wrap (f a)

unwrap :: Wrap f a -> f a
unwrap (Wrap x) = x

instance Functor f => Functor (Wrap f) where
  fmap g (Wrap x) = Wrap (fmap g x)

instance Applicative f => Applicative (Wrap f) where
  pure x = Wrap (pure x)
  Wrap g <*> Wrap x = Wrap (g <*> x)

instance Monad f => Monad (Wrap f) where
  Wrap x >>= k = Wrap (x >>= \a -> unwrap (k a))

class Container f where
  cmap :: (a -> b) -> f a -> f b
  cunit :: a -> f a
  czip :: (a -> b -> c) -> f a -> f b -> f c
  cpair :: f a -> f b -> f (a, b)
  cpair = czip (\x y -> (x, y))
  capply :: f (a -> b) -> f a -> f b
  capply = czip (\g x -> g x)
  cflip :: f a -> f (a -> b) -> f b
  cflip xs fs = capply fs xs

class Container f => Pointed f where
  cextract :: f a -> a
  cjoinWith :: (a -> b -> c) -> f a -> f b -> c
  cjoinWith g a b = cextract (capply (cmap g a) b)

instance Container Box where
  cmap f (Box a) = Box (f a)
  cunit = Box
  czip f (Box a) (Box b) = Box (f a b)

instance Pointed Box where
  cextract (Box a) = a

instance Container Maybe where
  cmap _ Nothing = Nothing
  cmap f (Just a) = Just (f a)
  cunit = Just
  czip f (Just a) (Just b) = Just (f a b)
  czip _ _ _ = Nothing

instance Container [] where
  cmap = map
  cunit x = [x]
  czip = zipWith

instance Container (Rd r) where
  cmap f (Rd g) = Rd (\r -> f (g r))
  cunit a = Rd (\_ -> a)
  czip f (Rd g) (Rd h) = Rd (\r -> f (g r) (h r))

instance Container f => Container (Wrap f) where
  cmap g (Wrap x) = Wrap (cmap g x)
  cunit x = Wrap (cunit x)
  czip g (Wrap x) (Wrap y) = Wrap (czip g x y)

data SomeApp = forall f. Applicative f => SomeApp (f Int -> String) (f Int) (f Int)

data SomeMonad = forall m. Monad m => SomeMonad (m Int -> String) (m Int)

data SomeCont = forall f. Container f => SomeCont (f Int -> String) (f Int) (f Int)

data SomePointed = forall f. Pointed f => SomePointed (f Int) (f Int)

data SomeFold = forall t. Foldable t => SomeFold (t Int)

data SomeTrav = forall t. Traversable t => SomeTrav (t Int -> String) (t Int)

data PackG where
  PackG :: Applicative f => (f Int -> String) -> f Int -> f Int -> PackG

data PackC where
  PackC :: Container f => (f Int -> String) -> f Int -> f Int -> PackC

runApp :: SomeApp -> [String]
runApp (SomeApp sh a b) =
  [ sh (liftA2 (\x _ -> x) a b)
  , sh (fmap (\x y -> x + y) a <*> b)
  , sh (pure (\x y -> x * y) <*> a <*> b)
  , sh (fmap (\g -> g 100) (fmap (\x y -> x - y) a))
  , sh (fmap (\g -> g 1 2) (liftA2 (\x y z w -> x + y + z + w) a b))
  , sh (a *> b)
  , sh (a <* b)
  , sh (fmap (\g -> g 5) (a *> fmap (\x y -> x * y) b))
  , sh (fmap (\g -> g 5) (fmap (\x y -> x * y) a <* b))
  , sh (fmap (\g -> g 5) (pure (\y -> y + 1) <* a))
  , sh (liftA2 (\g x -> g x 1) (fmap (\x y z -> x + y + z) a) b)
  ]

runMonad :: SomeMonad -> [String]
runMonad (SomeMonad sh m) =
  [ sh (m >>= \x -> return (x + 1))
  , sh (fmap (\x y -> x + y) m >>= \g -> fmap g m)
  , sh (return (\x y -> x * y) >>= \g -> m >>= \x -> return (g x x))
  , sh ((m >>= \x -> return (\y z -> x + y + z)) >>= \g -> return (g 1 2))
  , sh (m >> return (\x -> x) >>= \g -> return (g 9))
  ]

runCont :: SomeCont -> [String]
runCont (SomeCont sh a b) =
  [ sh (cmap (\g -> g 100) (cmap (\x y -> x - y) a))
  , sh (capply (cmap (\x y -> x + y) a) b)
  , sh (cflip b (cmap (\x y -> x * y) a))
  , sh (cmap (\p -> fst p + snd p) (cpair a b))
  , sh (capply (capply (cunit (\x y -> x * 10 + y)) a) b)
  , sh (cmap (\g -> g 1 2) (czip (\x y z w -> x + y + z + w) a b))
  ]

runPointed :: SomePointed -> [Int]
runPointed (SomePointed a b) =
  [ cjoinWith (\x y -> x + y) a b
  , cjoinWith (\x y z -> x + y + z) a b 100
  , cextract (cmap (\x y -> x * y) a) 7
  ]

runFold :: SomeFold -> [Int]
runFold (SomeFold t) =
  [ foldr (\x k acc -> k (acc * 10 + x)) (\acc -> acc) t 0
  , foldl (\k x acc -> k (acc * 10 + x)) (\acc -> acc) t 0
  , foldr (\x k -> \a b -> k (a + x) (b * 2)) (\a b -> a + b) t 0 1
  , sum (map (\g -> g 1) (foldr (\x acc -> (\y -> x + y) : acc) [] t))
  ]

runTrav :: SomeTrav -> [String]
runTrav (SomeTrav sh t) =
  [ show (fmap sh (traverse (\x -> Just (x + 1)) t))
  , show (fmap (\u -> sh (fmap (\g -> g 1) u)) (traverse (\x -> Just (\y -> x + y)) t))
  , show (map (\u -> sh (fmap (\g -> g 1 2) u)) (traverse (\x -> [\y z -> x + y + z, \y z -> x * y * z]) t))
  ]

withG :: PackG -> String
withG (PackG sh a b) = sh (fmap (\g -> g 1) (liftA2 (\x y z -> x * 100 + y * 10 + z) a b))

withC :: PackC -> String
withC (PackC sh a b) = sh (capply (cmap (\x y -> x * 10 + y) a) b)

data Nest a = Flat a | Deep (Nest [a])

deepen :: Applicative f => Int -> f a -> (a -> String) -> f String
deepen 0 x sh = fmap (\g -> g "!") (fmap (\a s -> sh a <> s) x)
deepen n x sh = deepen (n - 1) (fmap (\a -> [a, a]) x) (\as -> foldr (\a s -> sh a <> s) "" as)

nestShow :: Show a => Nest a -> (String -> String) -> String
nestShow (Flat x) k = k (show x)
nestShow (Deep n) k = nestShow n (\s -> k ("D" <> s))

nestMap :: Show a => (a -> b -> String) -> Nest a -> b -> String
nestMap f (Flat x) b = f x b
nestMap f (Deep n) b = nestMap (\xs y -> foldr (\x s -> f x y <> s) "" xs) n b

showBox :: Box Int -> String
showBox (Box n) = show n

newtype St s a = St (s -> (a, s))

runSt :: St s a -> s -> (a, s)
runSt (St f) s = f s

instance Functor (St s) where
  fmap f (St g) = St (\s -> case g s of (a, s1) -> (f a, s1))

instance Applicative (St s) where
  pure a = St (\s -> (a, s))
  St f <*> St g = St (\s -> case f s of (h, s1) -> case g s1 of (a, s2) -> (h a, s2))

instance Monad (St s) where
  St g >>= k = St (\s -> case g s of (a, s1) -> runSt (k a) s1)

tick :: St Int Int
tick = St (\s -> (s, s + 1))

ask :: Rd r r
ask = Rd (\r -> r)

data Tree a = Leaf | Node (Tree a) a (Tree a)

instance Foldable Tree where
  foldr _ z Leaf = z
  foldr f z (Node l x r) = foldr f (f x (foldr f z r)) l

tree :: Tree Int
tree = Node (Node Leaf 1 Leaf) 2 (Node Leaf 3 Leaf)

lift3 :: Applicative f => (a -> b -> c -> d) -> f a -> f b -> f c -> f d
lift3 g a b c = fmap g a <*> b <*> c

viaPure :: Applicative f => (a -> b -> c) -> f a -> f b -> f c
viaPure g a b = pure g <*> a <*> b

viaLift :: Applicative f => (a -> b -> c -> d) -> f a -> f b -> f (c -> d)
viaLift g a b = liftA2 g a b

seqR :: Applicative f => f a -> f (b -> c) -> f (b -> c)
seqR a b = a *> b

seqL :: Applicative f => f (b -> c) -> f a -> f (b -> c)
seqL a b = a <* b

bindFn :: Monad m => m (a -> b -> c) -> m a -> m (b -> c)
bindFn mf mx = mf >>= \f -> mx >>= \x -> return (f x)

joinFn :: Monad m => m a -> (a -> m (b -> c)) -> m b -> m c
joinFn ma k mb = ma >>= k >>= \g -> mb >>= \b -> return (g b)

foldFn :: Foldable t => t a -> (a -> b -> b) -> b -> b
foldFn t f z = foldr (\x k acc -> k (f x acc)) (\acc -> acc) t z

foldComp :: Foldable t => (a -> b -> b) -> t a -> b -> b
foldComp f t = foldr (\x k -> \acc -> f x (k acc)) (\acc -> acc) t

foldlFn :: Foldable t => t a -> (b -> a -> b) -> b -> b
foldlFn t f z = foldl (\k x acc -> k (f acc x)) (\acc -> acc) t z

travFn :: (Traversable t, Applicative f) => (a -> f (b -> c)) -> t a -> f (t (b -> c))
travFn g t = traverse g t

applyAll :: Functor f => f (a -> b) -> a -> f b
applyAll fs x = fmap (\g -> g x) fs

data Pair a b = Pair a b deriving Show

add3 :: Int -> Int -> Int -> Int
add3 x y z = x + y * 10 + z * 100

choose :: Int -> a -> a -> a -> a
choose 0 x _ _ = x
choose 1 _ y _ = y
choose _ _ _ z = z

mapF :: Functor f => (a -> b) -> f a -> f b
mapF g x = fmap g x

lazyApp :: SomeApp -> [String]
lazyApp (SomeApp sh a b) =
  [ sh (fmap (\g -> g undefined) (fmap (\x _ -> x) a))
  , sh (fmap (\g -> g undefined 1) (liftA2 (\x _ _ z -> x + z) a b))
  , sh (fmap (\g -> g undefined) (pure (\_ _ -> 1) <*> a))
  , sh (fmap (\_ -> 0) (fmap (\_ _ -> undefined) a) <* b)
  ]

class Alt f where
  none :: f a
  orElse :: f a -> f a -> f a
  unit :: a -> f a
  amap :: (a -> b) -> f a -> f b
  firstOr :: a -> f a -> f a
  firstOr x y = orElse y (unit x)

instance Alt Maybe where
  none = Nothing
  orElse Nothing y = y
  orElse x _ = x
  unit = Just
  amap _ Nothing = Nothing
  amap f (Just x) = Just (f x)

instance Alt [] where
  none = []
  orElse xs ys = xs ++ ys
  unit x = [x]
  amap = map

instance Alt (Rd r) where
  none = Rd (\_ -> error "none")
  orElse _ y = y
  unit x = Rd (\_ -> x)
  amap f (Rd g) = Rd (\r -> f (g r))

data SomeAlt = forall f. Alt f => SomeAlt (f Int -> String) (f Int)

useAlt :: SomeAlt -> [String]
useAlt (SomeAlt sh x) =
  [ sh (amap (\g -> g 1 2) (orElse none (unit (\a b -> a + b))))
  , sh (amap (\g -> g 1 2) (firstOr (\a b -> a * b + 5) none))
  , sh (amap (\g -> g 3) (orElse (amap (\a b -> a - b) x) none))
  , sh (amap (\g -> g 3 4) (amap (\a b c -> a + b + c) x))
  ]

pick :: Alt f => f (a -> b -> c) -> a -> b -> f c
pick fs a b = amap (\g -> g a b) (orElse fs none)

twiceAlt :: Alt f => (a -> a -> a) -> f a -> f (a -> a)
twiceAlt g x = orElse (amap g x) (amap (\a _ -> a) x)

main :: IO ()
main = do
  print (runApp (SomeApp showBox (Box 1) (Box 2)))
  print (runApp (SomeApp show (Just 3) (Just 4)))
  print (runApp (SomeApp show [5, 6] [7, 8]))
  print (runApp (SomeApp show (Right 3 :: Either String Int) (Right 4)))
  print (runApp (SomeApp show (Right 3) (Left "stop")))
  print (runApp (SomeApp (\r -> show (runRd r 10)) (Rd (\r -> r + 1)) (Rd (\r -> r * 2))))
  print (runApp (SomeApp (\w -> show (unwrap w)) (Wrap (Just 1)) (Wrap (Just 2))))
  print (runApp (SomeApp (\w -> show (unwrap w)) (Wrap [1, 2]) (Wrap [3])))
  print (runApp (SomeApp (\w -> show (runRd (unwrap w) 10)) (Wrap (Rd (\r -> r + 1))) (Wrap (Rd (\r -> r * 2)))))
  print (runMonad (SomeMonad showBox (Box 4)))
  print (runMonad (SomeMonad show (Just 4)))
  print (runMonad (SomeMonad show [4, 5]))
  print (runMonad (SomeMonad show (Right 4 :: Either String Int)))
  print (runMonad (SomeMonad (\r -> show (runRd r 3)) (Rd (\r -> r + 1))))
  print (runMonad (SomeMonad (\w -> show (unwrap w)) (Wrap (Just 4))))
  print (runCont (SomeCont showBox (Box 1) (Box 2)))
  print (runCont (SomeCont show (Just 3) (Just 4)))
  print (runCont (SomeCont show [5, 6] [7, 8]))
  print (runCont (SomeCont (\r -> show (runRd r 10)) (Rd (\r -> r + 1)) (Rd (\r -> r * 2))))
  print (runCont (SomeCont (\w -> show (unwrap w)) (Wrap [1, 2]) (Wrap [3, 4])))
  print (runCont (SomeCont (\w -> showBox (unwrap w)) (Wrap (Box 1)) (Wrap (Box 2))))
  print (runPointed (SomePointed (Box 3) (Box 4)))
  print (runFold (SomeFold [1, 2, 3]))
  print (runFold (SomeFold (Just 4)))
  print (runFold (SomeFold (Box 5)))
  print (runTrav (SomeTrav show [1, 2]))
  print (runTrav (SomeTrav show (Just 3)))
  print (runTrav (SomeTrav showBox (Box 4)))
  putStrLn (withG (PackG showBox (Box 1) (Box 2)))
  putStrLn (withG (PackG show [1, 2] [3]))
  putStrLn (withG (PackG (\w -> show (unwrap w)) (Wrap (Just 1)) (Wrap (Just 2))))
  putStrLn (withC (PackC showBox (Box 1) (Box 2)))
  putStrLn (withC (PackC show [1, 2] [3, 4]))
  putStrLn (withC (PackC (\w -> show (unwrap w)) (Wrap (Just 1)) (Wrap (Just 2))))
  print (deepen 2 (Box 1) show)
  print (deepen 3 [1, 2] show)
  print (deepen 1 (Just 7) show)
  putStrLn (nestShow (Deep (Deep (Flat [[1, 2], [3]]))) (\s -> s <> "."))
  putStrLn (nestMap (\x y -> show x <> y) (Deep (Deep (Flat [[1, 2], [3]]))) "-")
  print (lift3 (\x y z -> x + y * z) (Box 1) (Box 2) (Box 3))
  print (lift3 (\x y z -> x + y * z) (Just 1) (Just 2) (Just 3))
  print (lift3 (\x y z -> x + y * z) [1, 2] [3] [4, 5])
  print (lift3 (\x y z -> x + y * z) (Right 1 :: Either String Int) (Right 2) (Right 3))
  print (lift3 (\x y z -> x + y * z) (Right 1) (Left "no") (Right 3))
  print (fst (runSt (lift3 (\x y z -> x + y * 10 + z * 100) tick tick tick) 1))
  print (runRd (lift3 (\x y z -> x + y * 10 + z * 100) ask (fmap (+ 1) ask) (fmap (* 2) ask)) 3)
  print (viaPure (\x y -> x - y) (Box 10) (Box 3))
  print (viaPure (\x y -> x - y) [10, 20] [1, 2])
  print (viaPure (\x y -> x - y) (Just 10) (Just 3))
  print (viaPure (\x y -> x <> y) (Right "a" :: Either Int String) (Right "b"))
  print (runSt (viaPure (\x y -> x - y) tick tick) 5)
  print (runRd (viaPure (\x y -> x - y) ask (pure 1)) 5)
  print (applyAll (viaLift (\x y z -> x + y + z) (Box 1) (Box 2)) 3)
  print (applyAll (viaLift (\x y z -> x + y + z) [1, 2] [10]) 3)
  print (applyAll (viaLift (\x y z -> x + y + z) (Just 1) (Just 2)) 3)
  print (fst (runSt (applyAll (viaLift (\x y z -> x + y + z) tick tick) 100) 1))
  print (runRd (applyAll (viaLift (\x y z -> x + y + z) ask ask) 100) 1)
  print (applyAll (seqR (Box 0) (Box (\x -> x + 1))) 1)
  print (applyAll (seqR [0, 0] [\x -> x + 1, \x -> x * 5]) 2)
  print (applyAll (seqL (Just (\x -> x + 1)) (Just "z")) 1)
  print (applyAll (seqL (Just (\x -> x + 1)) (Nothing :: Maybe Int)) 1)
  print (runSt (applyAll (seqL (fmap (\s x -> s + x) tick) tick) 10) 1)
  print (runRd (applyAll (seqR ask (fmap (\r x -> r * x) ask)) 10) 4)
  print (applyAll (bindFn (Box (\x y -> x * y)) (Box 6)) 7)
  print (applyAll (bindFn [\x y -> x * y, \x y -> x + y] [1, 2]) 7)
  print (applyAll (bindFn (Just (\x y -> x * y)) (Just 6)) 7)
  print (runSt (applyAll (bindFn (fmap (\s x y -> s + x + y) tick) tick) 7) 1)
  print (runRd (applyAll (bindFn (fmap (\r x y -> r + x + y) ask) ask) 7) 1)
  print (joinFn (Box 2) (\a -> Box (\b -> a * b)) (Box 21))
  print (joinFn [1, 2] (\a -> [\b -> a * b, \b -> a + b]) [10])
  print (joinFn (Just 2) (\a -> Just (\b -> a * b)) (Just 21))
  print (runSt (joinFn tick (\a -> St (\s -> (\b -> a * b + s, s))) tick) 3)
  print (runRd (joinFn ask (\a -> Rd (\r -> \b -> a * b + r)) ask) 3)
  print (foldFn [1, 2, 3] (\x acc -> x - acc) 0)
  print (foldFn tree (\x acc -> x - acc) 0)
  print (foldFn (Just 5) (\x acc -> x - acc) 1)
  print (foldComp (\x acc -> x - acc) [1, 2, 3] 0)
  print (foldComp (\x acc -> x - acc) tree 0)
  print (foldlFn [1, 2, 3] (\acc x -> acc * 10 + x) 0)
  print (foldlFn tree (\acc x -> acc * 10 + x) 0)
  print (fmap (map (\g -> g 1)) (travFn (\x -> Just (\y -> x + y)) [1, 2, 3]))
  print (fmap (map (\g -> g 1)) (travFn (\x -> Box (\y -> x + y)) [1, 2, 3]))
  print (fmap (fmap (\g -> g 1)) (travFn (\x -> [\y -> x + y, \y -> x * y]) (Just 4)))
  print (map (\g -> g 1) (fst (runSt (travFn (\x -> fmap (\s y -> x + s + y) tick) [10, 20]) 100)))
  print (mapF (\x -> x + 1) (Box 1))
  print (applyAll (mapF (\x y -> x + y) (Box 1)) 2)
  print (applyAll (applyAll (mapF (\x y z -> x + y + z) (Box 1)) 2) 3)
  print (applyAll (mapF (\x y -> x + y) [1, 2]) 2)
  print (applyAll (applyAll (mapF (\x y z -> x + y + z) [1, 2]) 2) 3)
  print (applyAll (applyAll (mapF add3 (Just 1)) 2) 3)
  print (applyAll (mapF (+) (Just 1)) 2)
  print (applyAll (mapF Pair (Just 1)) "p")
  print (applyAll (mapF (choose 1 0) [7, 8]) 9)
  print (runRd (applyAll (mapF (\x y -> x + y) ask) 2) 40)
  print (runRd (mapF (\x y z -> x + y + z) ask) 1 2 3)
  print (runRd (cunit add3) 0 1 2 3)
  print (runRd (pure Pair) 0 1 "q")
  print (runRd (viaLift add3 ask ask) 1 5)
  print (fst (runSt (mapF (\x y z -> x + y + z) tick) 1) 2 3)
  print (viaPure (+) (Box 1) (Box 2))
  print (viaPure Pair [1, 2] ["a"])
  print (lift3 (choose 2) (Just 1) (Just 2) (Just 3))
  print (lift3 add3 [1, 2] [3] [4])
  print (applyAll (viaLift add3 (Right 1 :: Either String Int) (Right 2)) 3)
  print (applyAll (viaLift (\_ _ z -> z) (Box undefined) (Box undefined)) 3)
  print (length (viaLift (\_ _ _ -> 1) [undefined, undefined] [undefined]))
  print (applyAll (mapF (\_ y -> y) (Just undefined)) 5)
  print (runRd (applyAll (mapF (\_ y -> y) (Rd (\_ -> undefined))) 5) ())
  print (lazyApp (SomeApp showBox (Box 1) (Box 2)))
  print (lazyApp (SomeApp show (Just 3) (Just 4)))
  print (lazyApp (SomeApp show [5, 6] [7, 8]))
  print (lazyApp (SomeApp (\r -> show (runRd r 10)) (Rd (\r -> r + 1)) (Rd (\r -> r * 2))))
  print (lazyApp (SomeApp (\w -> show (unwrap w)) (Wrap (Just 1)) (Wrap (Just 2))))
  print (useAlt (SomeAlt show (Just 10)))
  print (useAlt (SomeAlt show [10, 20]))
  print (pick (Just (\a b -> a + b)) 1 2)
  print (pick [\a b -> a + b, \a b -> a * b] 3 4)
  print (amap (\g -> g 5) (twiceAlt (\a b -> a - b) (Just 9)))
  print (amap (\g -> g 5) (twiceAlt (\a b -> a - b) [9, 8]))
  print (runRd (twiceAlt (\a b -> a - b) (Rd (\r -> r + 1))) 10 5)
