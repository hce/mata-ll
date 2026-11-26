-- Q104: the derived methods of a type without constructors. GHC's `==`
-- and `compare` answer without evaluating either operand (`True`, `EQ`,
-- and the operators that follow), `max`/`min` return an operand, and
-- every method that consumes a value — show, showsPrec, fmap — evaluates
-- it.

data V deriving (Show, Eq, Ord)
data P a deriving (Show, Eq, Ord, Functor)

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
  probe "show" (ev (show (undefined :: V)))
  probe "showsPrec" (ev (showsPrec undefined (undefined :: V) ""))
  probe "showList" (ev (show [undefined :: V]))
  probe "eq" (ev (show ((undefined :: V) == undefined)))
  probe "ne" (ev (show ((undefined :: V) /= undefined)))
  probe "compare" (ev (show (compare (undefined :: V) undefined)))
  probe "lt" (ev (show ((undefined :: V) < undefined)))
  probe "le" (ev (show ((undefined :: V) <= undefined)))
  probe "gt" (ev (show ((undefined :: V) > undefined)))
  probe "ge" (ev (show ((undefined :: V) >= undefined)))
  probe "max" (ev (case max (undefined :: V) undefined of _ -> "lazy"))
  probe "max-forced" (ev (max (undefined :: V) undefined `seq` "forced"))
  probe "min-forced" (ev (min (undefined :: V) undefined `seq` "forced"))
  probe "fmap" (ev (fmap (\x -> x + (1 :: Int)) (undefined :: P Int) `seq` "forced"))
  probe "p-eq" (ev (show ((undefined :: P (Int -> Int)) == undefined)))
  probe "p-show" (ev (show (undefined :: P Int)))
