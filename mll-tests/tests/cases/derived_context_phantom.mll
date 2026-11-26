-- Q27: a derived instance's context is what its fields' instances need,
-- not "the class at every parameter in a field". A phantom parameter
-- needs nothing, directly (`P`) or through a field whose own instance
-- needs nothing (`T (Ph a)`), so `print P` is not ambiguous and `T Ph 1`
-- shows at a function type.

data P a = P deriving (Show, Eq, Ord)
data Ph a = Ph deriving (Show, Eq, Ord)
data T a = T (Ph a) Int deriving (Show, Eq, Ord)

main :: IO ()
main = do
  print P
  print (P == P)
  print (T Ph 1 :: T (Int -> Int))
  print ((T Ph 1 :: T (Int -> Int)) == T Ph 2)
