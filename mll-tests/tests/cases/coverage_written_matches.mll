-- The coverage check judges the match the program WROTE (review U19), and
-- a complete match stays accepted whatever the parser's lowering makes of
-- it. Every match here covers its type and is one of the shapes whose rows
-- the parser rewrites, or whose coverage is decided through a type:
--   * a function whose equations carry pattern guards and `let` guards,
--     falling through to later equations that cover what the guards refuse;
--   * the `case` twin, and a `case` alternative with guards under its own
--     `where` block;
--   * local functions in `where`, `let` and do-`let` — equations with
--     guards that fall through, pattern guards, plain equations — which
--     go through the same lowering;
--   * an instance method and a class default with pattern guards;
--   * a GADT's index reaching a nested pattern through the field of a
--     constructor, a list and a tuple (`Maybe (G Int)`, `[G Bool]`): only
--     the constructors of that index are asked for;
--   * `()` and tuple patterns beside a column that needs both of its
--     constructors, an infix constructor, a list matched to a fixed depth.
data T = A | B Int | C

data G a where
  GI :: Int -> G Int
  GB :: Bool -> G Bool
  GP :: Maybe a -> G a

data P = Int :+: Int | Int `Pair` Int | Z

class Describe a where
  describe :: a -> String
  tag :: a -> Maybe Int -> String
  tag _ m
    | Just n <- m, n > 0 = "tag+" <> show n
  tag _ (Just n) = "tag" <> show n
  tag _ Nothing = "untagged"

instance Describe T where
  describe (B k)
    | Just m <- half k = "B twice " <> show m
  describe A = "A"
  describe (B k) = "B " <> show k
  describe C = "C"

instance Describe Bool where
  describe True = "yes"
  describe False = "no"

half :: Int -> Maybe Int
half n
  | even n = Just (n `div` 2)
  | otherwise = Nothing

guarded :: T -> Int -> String
guarded A n
  | Just m <- half n = "A half " <> show m
guarded (B k) n
  | Just m <- half n, m > k = "B over by " <> show (m - k)
  | let d = k - n, d > 0 = "B under by " <> show d
guarded A _ = "A odd"
guarded (B k) _ = "B " <> show k
guarded C _ = "C"

cased :: T -> String
cased t = case t of
  B k
    | Just m <- half k -> "half " <> show m
    | let j = k + 1, j > 4 -> "big " <> show j
  A -> "a"
  B k -> "odd " <> show k
  C -> "c"

underWhere :: Maybe Int -> Int
underWhere m = case m of
  Just x
    | x > k -> x - k
    | x < k -> k - x
    where k = 3
  Just _ -> 0
  Nothing -> 0 - 1

local :: [T] -> [Int]
local ts = map go ts
  where
    go A | length ts > 4 = 1
    go (B k) | Just m <- half k = m
    go A = 0
    go (B k) = k
    go C = 0 - 1

letBound :: Maybe Int -> Bool -> Int
letBound m b =
  let pick (Just x) True = x
      pick (Just x) False = 0 - x
      pick Nothing _ = 0
  in pick m b

doBound :: [Maybe Int] -> IO ()
doBound ms = do
  let render (Just n) | n > 9 = "many"
      render (Just n) = show n
      render Nothing = "none"
  print (map render ms)

nested :: Maybe (G Int) -> Int
nested (Just (GI n)) = n
nested (Just (GP m)) = fromMaybe 0 m
nested Nothing = 0 - 1

fromMaybe :: a -> Maybe a -> a
fromMaybe d Nothing = d
fromMaybe _ (Just x) = x

flags :: [G Bool] -> Int
flags [] = 0
flags (GB b : rest) = (if b then 1 else 0) + flags rest
flags (GP _ : rest) = 10 + flags rest

paired :: (G Int, Either (G Bool) ()) -> String
paired (GI n, Left (GB b)) = show n <> show b
paired (GI n, Left (GP _)) = show n <> "p"
paired (GP _, Left _) = "pl"
paired (_, Right ()) = "r"

unit :: () -> Bool -> Int
unit () True = 1
unit () False = 0

infixes :: P -> Int
infixes (a :+: b) = a + b
infixes (a `Pair` b) = a * b
infixes Z = 0

depth :: [Int] -> Int
depth [] = 0
depth [x] = x
depth [x, y] = x + y
depth (x : y : z : _) = x + y + z

main :: IO ()
main = do
  print (map describe [A, B 4, B 3, C])
  putStrLn (describe True <> " " <> describe False)
  print [tag A (Just 2), tag A (Just 0), tag C Nothing, tag True (Just 5)]
  print [guarded A 6, guarded A 7, guarded (B 1) 6, guarded (B 9) 6, guarded (B 2) 3, guarded C 0]
  print (map cased [A, B 4, B 5, B 1, C])
  print (map underWhere [Just 5, Just 1, Just 3, Nothing])
  print (local [A, B 4, B 3, C])
  print (local [A, A, A, A, A])
  print [letBound (Just 3) True, letBound (Just 3) False, letBound Nothing True]
  doBound [Just 12, Just 3, Nothing]
  print [nested (Just (GI 7)), nested (Just (GP (Just 8))), nested (Just (GP Nothing)), nested Nothing]
  print (flags [GB True, GP Nothing, GB False, GP (Just True)])
  print [paired (GI 1, Left (GB True)), paired (GI 2, Left (GP Nothing)), paired (GP Nothing, Left (GB False)), paired (GI 3, Right ())]
  print [unit () True, unit () False]
  print (map infixes [2 :+: 3, 2 `Pair` 3, Z])
  print (map depth [[], [1], [1, 2], [1, 2, 3, 4]])
