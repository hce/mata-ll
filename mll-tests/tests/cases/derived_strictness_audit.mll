-- What the derived Show, Eq, Ord and Enum methods evaluate, against GHC:
-- the precedence of a nullary constructor's showsPrec, both operands of
-- `==` and `compare` before any field, fields left to right with the
-- first difference deciding, cross-constructor pairs by constructor
-- alone, a strict field at construction, and every Enum range form and
-- error of an enumeration.

data Col = Red | Green | Blue deriving (Show, Eq, Ord, Enum, Bounded)
data U = U deriving (Show, Eq, Ord, Enum, Bounded)
data P = P Int Bool deriving (Show, Eq, Ord, Bounded)
data S = SA Int | SB Bool Int | SC deriving (Show, Eq, Ord)
data R = R { rx :: Int, ry :: Bool } deriving (Show, Eq, Ord, Bounded)
data St = St !Int Bool deriving (Show, Eq, Ord, Bounded)
data Op = Int :+: Int | Int `Tg` Bool deriving (Show, Eq, Ord)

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
  probe "showsPrec-d-nullary" (ev (showsPrec undefined Red ""))
  probe "showsPrec-d-unit" (ev (showsPrec undefined U ""))
  probe "showsPrec-d-product" (ev (showsPrec undefined (P 1 True) ""))
  probe "showsPrec-d-sum-nullary" (ev (showsPrec undefined SC ""))
  probe "showsPrec-d-sum" (ev (showsPrec undefined (SA 1) ""))
  probe "showsPrec-d-record" (ev (showsPrec undefined (R 1 True) ""))
  probe "showsPrec-d-infix" (ev (showsPrec undefined (1 :+: 2) ""))
  probe "show-field-undef" (ev (show (P undefined True)))
  probe "eq-unit-l" (ev (show ((undefined :: U) == U)))
  probe "eq-unit-r" (ev (show (U == (undefined :: U))))
  probe "eq-enum-l" (ev (show ((undefined :: Col) == Red)))
  probe "eq-enum-r" (ev (show (Red == (undefined :: Col))))
  probe "eq-prod-short" (ev (show (P 1 undefined == P 2 undefined)))
  probe "eq-prod-first-undef" (ev (show (P undefined True == P 2 False)))
  probe "eq-prod-second" (ev (show (P 1 undefined == P 1 True)))
  probe "eq-sum-diff-con-fields" (ev (show (SA undefined == SB undefined undefined)))
  probe "eq-sum-diff-r-undef" (ev (show (SA 1 == undefined)))
  probe "eq-sum-nullary-r-undef" (ev (show (SC == undefined)))
  probe "ne-prod-short" (ev (show (P 1 undefined /= P 2 undefined)))
  probe "cmp-unit-l" (ev (show (compare (undefined :: U) U)))
  probe "cmp-unit-r" (ev (show (compare U (undefined :: U))))
  probe "cmp-prod-short" (ev (show (compare (P 1 undefined) (P 2 undefined))))
  probe "cmp-prod-second" (ev (show (compare (P 1 undefined) (P 1 True))))
  probe "cmp-sum-diff" (ev (show (compare (SA undefined) (SB undefined undefined))))
  probe "cmp-sum-r-undef" (ev (show (compare (SA 1) undefined)))
  probe "lt-prod-short" (ev (show (P 1 undefined < P 2 undefined)))
  probe "le-prod-short" (ev (show (P 1 undefined <= P 2 undefined)))
  probe "gt-prod-short" (ev (show (P 1 undefined > P 2 undefined)))
  probe "ge-prod-short" (ev (show (P 3 undefined >= P 2 undefined)))
  probe "lt-sum-diff" (ev (show (SA undefined < SB undefined undefined)))
  probe "max-prod" (ev (show (max (P 1 True) (P 1 False))))
  probe "min-prod" (ev (show (min (P 1 True) (P 1 False))))
  probe "max-eq-picks" (ev (show (max (St 1 True) (St 1 True))))
  probe "strict-con" (ev (case St undefined True of St _ b -> show b))
  probe "succ-last" (ev (show (succ Blue)))
  probe "pred-first" (ev (show (pred Red)))
  probe "toEnum-bad" (ev (show (toEnum 7 :: Col)))
  probe "toEnum-neg" (ev (show (toEnum (-1) :: Col)))
  probe "enumFrom" (ev (show [Green ..]))
  probe "enumFromThen" (ev (show [Blue, Green ..]))
  probe "enumFromThen-up" (ev (show [Red, Blue ..]))
  probe "enumFromThen-same" (ev (show (take 3 [Green, Green ..])))
  probe "enumFromTo" (ev (show [Blue .. Red]))
  probe "enumFromThenTo" (ev (show [Blue, Green .. Red]))
  probe "enumFromThenTo-same" (ev (show (take 2 [Red, Red .. Blue])))
  probe "enumFromThenTo-down-empty" (ev (show [Red, Green .. Red]))
  probe "unit-enum" (ev (show ([U ..], succ U)))
  probe "unit-enum2" (ev (show ([minBound .. maxBound :: U], fromEnum U, toEnum 0 :: U)))
  probe "succ-undef" (ev (show (succ (undefined :: Col))))
  probe "fromEnum" (ev (show (map fromEnum [Red, Green, Blue])))
  probe "show-neg" (ev (show (P (-1) True) <> show (R (-1) False) <> show ((-1) :+: (-2)) <> show (SA (-3))))
  probe "showsPrec-11" (ev (showsPrec 11 (P 1 True) "" <> showsPrec 11 Red "" <> showsPrec 11 (R 1 True) "" <> showsPrec 6 (1 :+: 2) "" <> showsPrec 7 (1 :+: 2) "" <> showsPrec 10 (1 `Tg` True) ""))
  probe "show-list" (ev (show [P 1 True] <> show (Just (P 1 True)) <> show (Just Red) <> show [Just (1 :+: 2)]))
