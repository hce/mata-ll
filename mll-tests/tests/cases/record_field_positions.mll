-- A field's position belongs to the CONSTRUCTOR: `v` is component 0 of `A`,
-- component 1 of `B` and component 2 of `C`, and `N` has no `v`. The
-- selector, record patterns, record construction and record update each
-- find the field where the value's constructor has it; an update applies to
-- the constructors that have every updated field and keeps the others'
-- components; selectors are first-class functions. Also a polymorphic record
-- type, a type whose fields are at one position in every constructor, a
-- record type next to a positional constructor, a newtype record
-- (construction, pattern, update, selector), field puns in construction and
-- update, and chained updates. An update is typed as the constructor match
-- it stands for, so it may change the type in the variables only updated
-- fields mention, on one constructor and on several. (F12d, Q2, Q86, Q14)
data S
  = A { v :: Int }
  | B { w :: Int, v :: Int }
  | C { u :: String, w :: Int, v :: Int }
  | N
  deriving (Show, Eq, Ord)

data T a b = TA { key :: a, val :: b } | TB { val :: b, key :: a, extra :: Int } deriving Show

data Same = S1 { tag :: Int, body :: String } | S2 { tag :: Int, body :: String } deriving Show

data Q = Q Int | R { rx :: Int, ry :: Int } deriving Show

newtype W = W { unW :: Int } deriving (Show, Eq)

newtype Box a = Box { unBox :: [a] } deriving Show

data P = P { px :: Int, py :: Int } deriving Show

data Pair a b = Pair { pfst :: a, psnd :: b } deriving Show

data Two a = Two { one :: a, two :: a } deriving Show

data Ph a p = Ph { pv :: a, pn :: Int } deriving Show

data M a = M1 { mval :: a } | M2 { mval :: a, mk :: Int } deriving Show

getV :: S -> Int
getV A { v = x } = x
getV B { v = x } = x
getV C { v = x } = x
getV N {} = -1

getW :: S -> Maybe Int
getW B { w = x } = Just x
getW C { w = x } = Just x
getW _ = Nothing

setV :: Int -> S -> S
setV n s = s { v = n }

setBoth :: S -> S
setBoth s = s { w = 7, v = 8 }

swapKey :: T a b -> T b a
swapKey TA { key = k, val = x } = TB { key = x, val = k, extra = 0 }
swapKey TB { key = k, val = x, extra = e } = TA { val = k, key = x }

bump :: T a Int -> T a Int
bump t = t { val = val t + 1 }

rekey :: a -> T a b -> T a b
rekey k t = t { key = k }

retag :: Ph Int Int -> Ph String Bool
retag t = t { pv = "s" }

rephantom :: Ph Int Int -> Ph Int Bool
rephantom t = t { pn = 1 }

bothTwo :: Two Int -> Two String
bothTwo t = t { one = "a", two = "b" }

mkP :: Int -> Int -> P
mkP px py = P { px, py }

main :: IO ()
main = do
  let ss = [A 1, B 2 3, C "c" 4 5]
  print (map v ss, map getV (ss ++ [N]), map getW (ss ++ [N]))
  print (map w [B 2 3, C "c" 4 5], u (C "see" 0 0))
  print [A { v = 1 }, B { v = 3, w = 2 }, C { v = 5, u = "c", w = 4 }]
  print (map (setV 100) ss)
  print (map setBoth [B 2 3, C "c" 4 5])
  print ((C "c" 4 5) { u = "d" }, (B 2 3) { w = 9 } { v = 10 })
  print (setV 0 (B 1 2) == B 1 0, setV 0 (B 1 2) < C "a" 0 0, compare (A 3) (setV 3 (A 0)))
  print (sum (map v ss), zipWith (\f s -> f s) [v, w, v] [A 10, B 20 30, C "x" 40 50])
  print (swapKey (TA 1 "one"), swapKey (TB "two" 2 9))
  print (map key [TA 1 "a", TB "b" 2 0], map val [TA 1 "a", TB "b" 2 0], extra (TB "b" 2 5))
  print (bump (TA "k" 1), bump (TB 10 "k" 3), rekey "z" (TA "k" 1), rekey "z" (TB 10 "k" 3))
  print (map tag [S1 1 "a", S2 2 "b"], map body [S1 1 "a", S2 2 "b"], (S2 2 "b") { body = "c", tag = 3 })
  print ((R { rx = 1, ry = 2 }) { rx = 5 }, (R 1 2) { ry = 6 }, rx (R 3 4) + ry (R 3 4))
  print (W { unW = 3 }, (W 4) { unW = 5 }, unW (W 6), W 7 == (W 0) { unW = 7 })
  print (Box { unBox = [1, 2] }, (Box [1]) { unBox = ["s"] }, unBox (Box [True]))
  let p = mkP 1 2
      px = 50
  print (p, p { px }, p { py = 0, px })
  print (unW ((\W { unW = n } -> W { unW = n + 1 }) (W 1)))
  print ((Pair 1 True) { pfst = "x" }, (Pair 1 True) { psnd = [1.5] }, (Pair 1 True) { psnd = (), pfst = Just 2 })
  print (retag (Ph 1 2), rephantom (Ph 1 2), bothTwo (Two 1 2), (Two 1 2) { one = 5 })
  print ((M1 1) { mval = "one" }, (M2 1 2) { mval = [True] }, (M2 1 2) { mk = 3 })
