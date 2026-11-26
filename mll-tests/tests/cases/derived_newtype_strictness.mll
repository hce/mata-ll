-- U17, strictness: the derived Eq, Ord and showsPrec of a newtype claimed
-- to evaluate their operands, as those of a data type do. A newtype
-- constructor match evaluates nothing: `N x == N y` is `x == y`, exactly
-- as strict as the field's own `==` — here one that looks at neither
-- side, so every comparison of two undefined values has an answer.

data L = L
instance Show L where
  show _ = "L"
instance Eq L where
  (==) _ _ = True
instance Ord L where
  compare _ _ = EQ
  (<=) _ _ = True

newtype N = N L deriving (Show, Eq, Ord)
newtype P a = P a deriving (Show, Eq, Ord)
newtype R = R { unR :: L } deriving (Show, Eq, Ord)

probe :: String -> IO String -> IO ()
probe name act = do
  r <- try act
  case r of
    Left _ -> putStrLn (name <> ": raised")
    Right s -> putStrLn (name <> ": " <> s)

ev :: String -> IO String
ev s = if s == s then pure s else pure s

main :: IO ()
main = do
  probe "show" (ev (show (undefined :: N)))
  probe "show-inner" (ev (show (N undefined)))
  probe "showsPrec" (ev (showsPrec 11 (undefined :: N) ""))
  probe "show-rec" (ev (show (undefined :: R)))
  probe "eq" (ev (show ((undefined :: N) == undefined)))
  probe "ne" (ev (show ((undefined :: N) /= undefined)))
  probe "eq-p" (ev (show ((undefined :: P L) == undefined)))
  probe "eq-p-int" (ev (show ((undefined :: P Int) == P 1)))
  probe "compare" (ev (show (compare (undefined :: N) undefined)))
  probe "lt" (ev (show ((undefined :: N) < undefined)))
  probe "le" (ev (show ((undefined :: N) <= undefined)))
  probe "gt" (ev (show ((undefined :: N) > undefined)))
  probe "ge" (ev (show ((undefined :: N) >= undefined)))
  probe "max" (ev (show (max (undefined :: N) undefined)))
  probe "min" (ev (show (min (undefined :: N) undefined)))
  probe "cmp-p" (ev (show (compare (undefined :: P L) undefined)))
  probe "case" (ev (case (undefined :: N) of N _ -> "ok"))
