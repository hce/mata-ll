-- A written instance context may constrain a head variable applied to
-- arguments (`instance Show (f a) => Show (T f a)`), like a function's
-- (`showT :: Show (f a) => …`): used directly, through the class default
-- of the method the instance leaves out, and under polymorphic recursion
-- that grows `f`.

data T f a = T (f a)

showT :: Show (f a) => T f a -> String
showT (T x) = "T " <> showsPrec 11 x ""

eqT :: Eq (f a) => T f a -> T f a -> Bool
eqT (T x) (T y) = x == y

class Sh f where
  sh :: f Int -> String
instance Sh Maybe where
  sh = show
instance Sh f => Sh (T f) where
  sh (T x) = "T " <> sh x

go :: (Sh f, Show (f Int)) => Int -> f Int -> String
go 0 x = sh x <> " " <> showsPrec 11 x ""
go n x = go (n - 1) (T x)

instance Show (f a) => Show (T f a) where
  show t = showT t

main :: IO ()
main = do
  putStrLn (showT (T (Just 1)))
  putStrLn (showT (T [True]))
  print (eqT (T (Just 1)) (T Nothing), eqT (T [1]) (T [1]))
  putStrLn (go 2 (Just 1))
  print (T (Just 2), [T [1]])
