-- A variable bound by `forall` has the kind its uses in the body give it,
-- like a variable quantified implicitly: `forall f a. Functor f => f a ->
-- f a` binds a type constructor `f`. In a top-level and a local
-- signature, a class method's and a GADT constructor's, a rank-2 field
-- and a type synonym. A binder shadows an outer variable of its name, at
-- a kind of its own, and the context behind a quantifier is the
-- signature's context. The binder used to fix the kind `Type`, so the
-- signature was two kind errors, and a context written behind a `forall`
-- was dropped (U13).

describe :: forall a. Show a => a -> String
describe x = "<" <> show x <> ">"

class Container f where
  empty :: forall a. f a
  insert :: forall a. a -> f a -> f a
  cmap :: forall a b. (a -> b) -> f a -> f b

instance Container [] where
  empty = []
  insert x xs = x : xs
  cmap = map

data Box f = Box (forall a. f a -> Int)

data G a where
  MkG :: forall f a. f a -> G (f a)

type Nat f g = forall a. f a -> g a

app :: forall f a. Functor f => f a -> f a
app x = fmap id x

twice :: forall m a b. Monad m => (a -> m b) -> m a -> m b
twice k m = m >>= k

runBox :: forall f a. Box f -> f a -> Int
runBox (Box g) x = g x

applyNat :: Nat Maybe [] -> Maybe Int -> [Int]
applyNat n m = n m

toList' :: Maybe a -> [a]
toList' (Just x) = [x]
toList' Nothing = []

unG :: G (Maybe Int) -> Maybe Int
unG (MkG x) = x

len :: forall t a. Foldable t => t a -> Int
len xs = foldr (\_ n -> n + 1) 0 xs

outer :: Int -> [Int]
outer n = go [n]
  where
    go :: forall f a. f a -> f a
    go x = x

shadow :: forall f. (forall f. f -> f) -> f Int -> f Int
shadow _ x = x

main :: IO ()
main = do
  print (app (Just 1))
  print (twice (\x -> Just (x + 1)) (Just 1))
  print (runBox (Box length) [1, 2, 3])
  print (applyNat toList' (Just 4))
  print (unG (MkG (Just 5)))
  print (len [1, 2, 3])
  print (outer 7)
  print (insert 1 (cmap (+ 1) (insert 2 empty)) :: [Int])
  print (shadow id (Just 1))
  putStrLn (describe 5)
