-- showsPrec evaluates its precedence only where a parenthesis could be
-- written: GHC's derived `showsPrec d Red` has no `showParen`, and a
-- Bool, a String, a list, a tuple, `Nothing`, a non-negative Double and
-- a show-only instance never look at `d`; Int and Integer always do, a
-- constructor with fields does. Specialized, through a dictionary and
-- through an existential.

data Col = Red | Green deriving (Show)
data S = SA Int | SC deriving (Show)
data Op = Int :+: Int | OpN deriving (Show)
data R = R { rx :: Int } | RN deriving (Show)
newtype N = N Int deriving (Show)
data Box a = Box a | BN deriving (Show)
data V = V Int
instance Show V where
  show (V n) = "V" <> show n

probe :: String -> IO String -> IO ()
probe name act = do
  r <- try act
  case r of
    Left _ -> putStrLn (name <> ": raised")
    Right s -> putStrLn (name <> ": " <> s)

ev :: String -> IO String
ev s = if s == s then pure s else pure s

viaDict :: Show a => a -> String
viaDict x = showsPrec undefined x ""

data Some = forall a. Show a => Some a

viaSome :: Some -> String
viaSome (Some x) = showsPrec undefined x ""

main :: IO ()
main = do
  probe "int" (ev (showsPrec undefined (5 :: Int) ""))
  probe "int-neg" (ev (showsPrec undefined (-5 :: Int) ""))
  probe "integer" (ev (showsPrec undefined (5 :: Integer) ""))
  probe "integer-neg" (ev (showsPrec undefined (-5 :: Integer) ""))
  probe "number" (ev (showsPrec undefined (1.5 :: Number) ""))
  probe "number-neg" (ev (showsPrec undefined (-1.5 :: Number) ""))
  probe "bool" (ev (showsPrec undefined True ""))
  probe "string" (ev (showsPrec undefined "s" ""))
  probe "unit" (ev (showsPrec undefined () ""))
  probe "list" (ev (showsPrec undefined [1 :: Int] ""))
  probe "tuple" (ev (showsPrec undefined (1 :: Int, True) ""))
  probe "nothing" (ev (showsPrec undefined (Nothing :: Maybe Int) ""))
  probe "just" (ev (showsPrec undefined (Just (1 :: Int)) ""))
  probe "ordering" (ev (showsPrec undefined LT ""))
  probe "left" (ev (showsPrec undefined (Left 1 :: Either Int Int) ""))
  probe "enum" (ev (showsPrec undefined Red ""))
  probe "sum-nullary" (ev (showsPrec undefined SC ""))
  probe "sum-con" (ev (showsPrec undefined (SA 1) ""))
  probe "op-nullary" (ev (showsPrec undefined OpN ""))
  probe "op" (ev (showsPrec undefined (1 :+: 2) ""))
  probe "rec-nullary" (ev (showsPrec undefined RN ""))
  probe "rec" (ev (showsPrec undefined (R 1) ""))
  probe "newtype" (ev (showsPrec undefined (N 1) ""))
  probe "param-nullary" (ev (showsPrec undefined (BN :: Box Int) ""))
  probe "param" (ev (showsPrec undefined (Box 1 :: Box Int) ""))
  probe "written" (ev (showsPrec undefined (V 1) ""))
  probe "dict-int" (ev (viaDict (5 :: Int)))
  probe "dict-enum" (ev (viaDict Green))
  probe "dict-con" (ev (viaDict (SA 1)))
  probe "dict-list" (ev (viaDict [BN, Box Red]))
  probe "some-enum" (ev (viaSome (Some Green)))
  probe "some-nullary" (ev (viaSome (Some (BN :: Box Int))))
  probe "some-con" (ev (viaSome (Some (Box Red))))
  probe "some-written" (ev (viaSome (Some (V 2))))
  probe "some-list" (ev (viaSome (Some [Just Red])))
  probe "shows" (ev (shows Red (shows (SA 1) "")))
  probe "value-undef" (ev (showsPrec 0 (undefined :: Col) ""))
