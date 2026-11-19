-- A case alternative's right-hand side is a declaration's right-hand side
-- with `->` for `=` (Haskell 2010 §3.13, §4.4.3): a body or a guard chain,
-- then one optional `where` block. The block scopes over every guard and
-- guarded body of its alternative and sees the variables the alternative's
-- pattern binds; it is lazy, shared by the guards, and not in scope of the
-- alternative a failed guard chain falls through to. A `where` indented
-- past the alternatives belongs to the alternative, one at or left of
-- their column to what encloses the case. (F12l)
data Pair = Int :+: Int

data Rec = Rec { rx :: Int, ry :: Int }

basic :: Maybe Int -> Int
basic m = case m of
  Just n | n > k -> n - k
         | otherwise -> k
    where k = 10
  Nothing -> z
    where z = 0 - 1

scoped :: Maybe Int -> Int
scoped m = case m of
  Just n | n > k -> n - k
         | n > j -> j
    where k = n * 2
          j = 1
  Just n -> n + 100
  Nothing -> z where z = 0 - 1

both :: Int -> Int
both x = case x of
  1 -> a
  2 -> b
    where b = 20
  _ -> a + c
    where c = 5
  where a = 10

lastDeeper :: Int -> Int
lastDeeper x = case x of
  1 -> 1
  n -> n + w
   where w = 100

oneLine :: Maybe Int -> Int
oneLine m = case m of
  Just n -> n + k where k = 1
  Nothing -> 0

inline :: Int -> Int
inline x = case x of n | n > 0 -> u where u = n * 3
                     _ -> 0

lazyGroup :: Int -> Int
lazyGroup x = case x of
  n | n > 0 -> ok
    | n < 0 -> bad
    where ok = n + 1
          bad = undefined
          unused = error "never demanded"
  _ -> 0

shadow :: Int -> Int -> Int
shadow x y = case x of
  n | n > y -> y
    | otherwise -> n
    where y = 3

nested :: Maybe (Maybe Int) -> Int
nested m = case m of
  Just inner -> case inner of
    Just n | n > lim -> lim
           | otherwise -> n + off
      where lim = 10 + off
    Nothing -> off + one
      where one = 1
    where off = 2
  Nothing -> none
    where none = 0 - 5

report :: Int -> IO ()
report x = do
  let y = x + base
  case y of
    n | n > big -> putStrLn ("big " <> show n)
      | even n -> putStrLn ("even " <> show half)
      where half = div n 2
            big = base * 10
    _ -> putStrLn "odd"
  print base
  where base = 3

rich :: Int -> Int
rich x = case x of
  n | n > 0 -> go n <+> a <+> b
    | otherwise -> a <+> b
    where
      go :: Int -> Int
      go v | v > lim = lim
           | otherwise = v * w
        where w = 2
              lim = 50
      (a, b) = (n + 1, n + 2)
      infixl 6 <+>
      u <+> v = u * 10 + v

patternGuards :: Maybe Int -> Maybe Int -> Int
patternGuards a b = case (a, b) of
  (x, y) | Just v <- x, v > lim -> v
         | Just w <- y -> w + lim
    where lim = 5
  (Just v, _) -> 0 - v
  _ -> 0

recordPat :: Rec -> Int
recordPat r = case r of
  Rec { rx = a, ry = b } | a > s -> s
                         | otherwise -> a
    where s = b * 2

conOp :: Pair -> Int
conOp p = case p of
  a :+: b | a > d -> d
          | b > d -> 0 - d
    where d = a + b
  _ :+: b -> b

bangPat :: (Int, Int) -> Int
bangPat t = case t of
  (!a, b) | a > s -> s
          | otherwise -> a
    where s = b + 1

lazyPat :: Maybe (Int, Int) -> Int
lazyPat m = case m of
  Just ~(a, b) | a > 0 -> s
               | otherwise -> 0 - s
    where s = a + b
  Nothing -> 0

lazyShadowed :: (Int, Int) -> Int
lazyShadowed t = case t of
  ~(a, b) | b > 0 -> a
          | otherwise -> a + b
    where a = 7

strictBinding :: Int -> Int
strictBinding x = case x of
  n | n > 5 -> 1
    | otherwise -> k
    where !k = n * 2

braced :: Int -> Int
braced x = case x of { 1 -> 1; n | n > t -> t | otherwise -> n where t = 4 }

inParens :: Int -> Int
inParens x = (case x of n | n > v -> v where v = 2
                        _ -> 0) + 1

viaLet :: Int -> Int
viaLet x =
  let r = case x of
        n | n > c -> c
          | otherwise -> n
          where c = 6
  in r + 1

semicolons :: Maybe Int -> Int
semicolons m = (case m of Nothing -> 0; Just n -> n) + 1

semiBlocks :: Int -> Int
semiBlocks x = let a = 1; b = 2 in a + b + c + d + x
  where c = 3; d = 4

main :: IO ()
main = do
  print (basic (Just 15), basic (Just 3), basic Nothing)
  print (map scoped [Just 5, Just (-3), Just (-1), Just 0, Nothing])
  print (map both [1, 2, 3], map lastDeeper [1, 2], oneLine (Just 1), oneLine Nothing)
  print (map inline [2, 0], map lazyGroup [4, 0], shadow 5 100, shadow 2 100)
  print (map nested [Just (Just 50), Just (Just 4), Just Nothing, Nothing])
  report 40
  report 1
  report 2
  print (map rich [3, 60, 0 - 4])
  print (patternGuards (Just 9) Nothing, patternGuards (Just 1) (Just 2), patternGuards (Just 1) Nothing, patternGuards Nothing Nothing)
  print (recordPat (Rec { rx = 9, ry = 2 }), recordPat (Rec { rx = 1, ry = 2 }))
  print (conOp (5 :+: (0 - 2)), conOp ((0 - 5) :+: 2), conOp (1 :+: 1))
  print (bangPat (5, 1), bangPat (1, 5), lazyPat (Just (1, 2)), lazyPat (Just (0, 2)), lazyPat Nothing)
  print (lazyShadowed (1, 2), lazyShadowed (1, 0), map strictBinding [1, 9])
  print (map braced [1, 3, 9], map inParens [1, 5], map viaLet [3, 9])
  print (semicolons (Just 2), semicolons Nothing, [case b of True -> 1; False -> 0 | b <- [True, False]], semiBlocks 0)
  do print 1; print 2
