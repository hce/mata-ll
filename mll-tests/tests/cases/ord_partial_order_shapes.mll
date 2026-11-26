-- Ord at a partial order through recursion, records and wrappers (review
-- U2): a derived `<` that recurses into its own type on the last field and
-- compares it by `compare` on an earlier one, a recursive type whose last
-- field is a list of itself (the list's `<` is a class default over
-- `compare`), a newtype over a list of itself and one over a Maybe (the
-- wrapped type's methods), a record, and a single nullary constructor —
-- at the types themselves and through an `Ord a` constraint.

newtype L = L [L] deriving (Show, Eq, Ord)
data Tree = Leaf | Node Tree Number Tree deriving (Show, Eq, Ord)
data Rose a = Rose a [Rose a] deriving (Show, Eq, Ord)
newtype Wrap a = Wrap (Maybe a) deriving (Show, Eq, Ord)
data U = U deriving (Show, Eq, Ord)
data Rec = Rec { ra :: Number, rb :: Int } | Other deriving (Show, Eq, Ord)

nan :: Number
nan = 0.0 / 0.0

rel :: Ord a => a -> a -> String
rel x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y)

relTree :: Tree -> Tree -> String
relTree x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relRose :: Rose Number -> Rose Number -> String
relRose x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relWrap :: Wrap Number -> Wrap Number -> String
relWrap x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

relRec :: Rec -> Rec -> String
relRec x y = show (x < y, x <= y, x > y, x >= y, compare x y, x == y, x /= y, max x y, min x y)

main :: IO ()
main = do
  putStrLn (rel (L [L [], L [L []]]) (L [L [], L []]))
  putStrLn (rel (L []) (L []))
  putStrLn (relTree (Node Leaf nan Leaf) (Node Leaf 1.0 Leaf))
  putStrLn (relTree (Node Leaf 1.0 (Node Leaf nan Leaf)) (Node Leaf 1.0 (Node Leaf 1.0 Leaf)))
  putStrLn (relTree (Node (Node Leaf nan Leaf) 1.0 Leaf) (Node (Node Leaf 1.0 Leaf) 1.0 Leaf))
  putStrLn (rel (Node (Node Leaf nan Leaf) 1.0 Leaf) (Node (Node Leaf 1.0 Leaf) 1.0 Leaf))
  putStrLn (relRose (Rose nan []) (Rose 1.0 []))
  putStrLn (relRose (Rose 1.0 [Rose nan []]) (Rose 1.0 [Rose 1.0 []]))
  putStrLn (rel (Rose 1.0 [Rose nan []]) (Rose 1.0 [Rose 1.0 []]))
  putStrLn (relWrap (Wrap (Just nan)) (Wrap (Just 1.0)))
  putStrLn (rel (Wrap (Just nan)) (Wrap (Just 1.0)))
  putStrLn (rel U U)
  putStrLn (relRec (Rec nan 1) (Rec 1.0 1))
  putStrLn (relRec (Rec 1.0 1) Other)
  putStrLn (relRec (Rec { ra = 1.0, rb = 2 }) (Rec { ra = 1.0, rb = 1 }))
