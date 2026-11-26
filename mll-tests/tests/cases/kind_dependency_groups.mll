-- Kinds are solved for all declarations together and do not depend on
-- the order they are written in (review U21): a type used above its
-- declaration, a class declared above its superclass and a family whose
-- equations name a type declared below it all get the kinds their
-- dependencies determine. `Rose`'s first parameter is `Type -> Type` from
-- its own field, `Even` and `Odd` decide each other's, `Sized`'s variable
-- has its kind from `Container`.
data Forest = Forest (Rose [] Int)

data Rose f a = Rose a (f (Rose f a))

data Even a = EZ | ES a (Odd a)

data Odd a = OS a (Even a)

data Holder = Holder (Wrap Maybe) (Phantom Int)

data Wrap f = Wrap (f Int)

data Phantom a = Phantom

type Label = Tagged Int

data Tagged a = Tagged String a

class Container f => Sized f where
  size :: f a -> Int

class Container f where
  items :: f a -> [a]

instance Container Maybe where
  items Nothing = []
  items (Just x) = [x]

instance Sized Maybe where
  size m = length (items m)

type family Payload t where
  Payload (Rose f a) = a
  Payload (Tagged a) = a

evens :: Even a -> Int
evens EZ = 0
evens (ES _ o) = 1 + odds o

odds :: Odd a -> Int
odds (OS _ e) = 1 + evens e

total :: Forest -> Int
total (Forest r) = go r
  where
    go (Rose x kids) = x + sum (map go kids)

held :: Holder -> Int
held (Holder (Wrap m) Phantom) = size m

label :: Label -> String
label (Tagged s n) = s <> show n

payload :: Payload (Rose Maybe Bool)
payload = True

main :: IO ()
main = do
  print (total (Forest (Rose 1 [Rose 2 [], Rose 3 [Rose 4 []]])))
  print (evens (ES True (OS False (ES True (OS True EZ)))))
  print (held (Holder (Wrap (Just 5)) Phantom))
  putStrLn (label (Tagged "n" 7))
  print payload
