-- A written instance context at an applied head variable may have
-- concrete arguments (`Show (f Int)`), which a derived context never has:
-- each constraint is its own dictionary, found by its type.

data W f a = W (f Int) [f a]
instance (Show (f Int), Show (f a)) => Show (W f a) where
  show (W x ys) = "W " <> showsPrec 11 x "" <> " " <> show ys
deep :: Show a => Int -> a -> String
deep 0 x = show (W (Just 1) [Just x])
deep n x = deep (n - 1) [x]

main :: IO ()
main = do
  print (W (Just 1) [Just True], W [2] [[()]])
  putStrLn (deep 2 "s")
