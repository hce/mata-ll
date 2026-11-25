-- A local binder and a module-level definition of the same spelling are
-- two entities, told apart by scope alone (Haskell 2010 §3.12, §4.4.3): the
-- local one is visible inside its binder's scope and nowhere else. Every
-- definition here binds a local of its OWN name — by a case alternative, a
-- let, a where, a lambda, a parameter, a do-bind, a generator, a field
-- pattern or pun, a lazy pattern, a pattern binding, a local function — and
-- is read by a definition written before it, by one written after it and
-- by main; so is a value that mentions itself, alone or through another.
-- The same shapes in an imported module, in class and instance methods,
-- in definitions that take dictionaries, past the plain-local budget of
-- one function, and the reverse direction: a local named like ANOTHER
-- module-level definition hides that definition inside its scope only.
-- (Q83)
import OwnNameDefs

data R = R { fa :: Int, fb :: [Int] }

class Sized a where
  size :: a -> Int
  unit :: a
  grow :: a -> a
  grow grow = grow

data Box = Box Int deriving Show

instance Sized Box where
  size (Box size) = size + 1
  unit = case (Box 3, 0) of (unit, _) -> unit
  grow b = case b of Box grow -> Box (grow * 2)

instance Sized Int where
  size size = size
  unit = let unit = 7 in unit

instance Sized a => Sized [a] where
  size xs = sum [size size' | size' <- xs]
  unit = [unit]

total :: Sized a => [a] -> Int
total xs = sum (map size xs)

rec0 :: R
rec0 = R { fa = length [1, 2, 3], fb = [4, 5, 6] }

src :: ([Int], Int)
src = (map (* 2) [1, 2, 3], length [7, 8])

early :: [Int]
early = map (+ 1) vcase ++ [vlet, vwhere, vlam, vcomp !! 1, vfield, vlazy, vpat, vfun, vnest] ++ map fparam [1, 2] ++ [fcase (3, 4), flet 5, fwhere 6, flam 7, sum (fcomp [1, 2]), ffield rec0, fpun rec0, flazy (9, 10), fpat (11, 12), ffun 4, fguard 3]

earlySelf :: [Int]
earlySelf = take 3 ev ++ take 3 od ++ take 3 ones ++ take 4 fibs ++ take 3 nat ++ [fst knot, sHead str, snd tied 5, length shared] ++ take 3 heads

earlyClass :: [Int]
earlyClass = [size (Box 1), size (unit :: Box), size (grow (Box 5)), size (unit :: Int), size (grow (4 :: Int)), size [Box 1, Box 2], total [unit :: Box, grow unit]]

earlyWide :: [Int]
earlyWide = [big 1, wide, other]

pr :: ([Int], [Int])
pr = case (0 : map (+ 1) od, map (+ 1) ev) of (a, b) -> (a, b)

ev :: [Int]
ev = case pr of (ev, _) -> ev

od :: [Int]
od = case pr of (_, od) -> od

vcase :: [Int]
vcase = case src of (vcase, _) -> vcase

vlet :: Int
vlet = let vlet = snd src in vlet + 1

vwhere :: Int
vwhere = snd src + w
  where
    w = vwhere * 2
      where vwhere = 5

vlam :: Int
vlam = (\vlam -> vlam * 3) (snd src)

vcomp :: [Int]
vcomp = [vcomp * 2 | vcomp <- fst src]

vfield :: Int
vfield = case rec0 of R { fa = vfield } -> vfield + 1

vlazy :: Int
vlazy = case src of ~(_, vlazy) -> vlazy + 10

vpat :: Int
vpat = let (_, vpat) = src in vpat + 20

vfun :: Int
vfun =
  let vfun 0 = 1
      vfun n = n * vfun (n - 1)
  in vfun (snd src + 2)

vnest :: Int
vnest = case src of (_, n) -> (\vnest -> let k = vnest + n in k * 2) 4

vact :: IO Int
vact = do
  vact <- pure (snd src)
  pure (vact + 1)

fparam :: Int -> Int
fparam fparam = fparam + 1

fcase :: (Int, Int) -> Int
fcase p = case p of (fcase, q) -> fcase * q

flet :: Int -> Int
flet x = let flet = x * 2 in flet + 1

fwhere :: Int -> Int
fwhere x = fwhere + 1
  where fwhere = x * 3

flam :: Int -> Int
flam = \flam -> flam - 1

fcomp :: [Int] -> [Int]
fcomp xs = [fcomp + 1 | fcomp <- xs]

ffield :: R -> Int
ffield (R { fa = ffield }) = ffield * 2

fpun :: R -> Int
fpun (R { fa, fb }) = fa + sum fb

flazy :: (Int, Int) -> Int
flazy ~(flazy, _) = flazy + 100

fpat :: (Int, Int) -> Int
fpat p = let (fpat, _) = p in fpat + 200

ffun :: Int -> Int
ffun n = ffun n 1
  where
    ffun 0 acc = acc
    ffun k acc = ffun (k - 1) (acc * k)

fguard :: Int -> Int
fguard n
  | n > 2 = case n of fguard -> fguard * 7
  | otherwise = 0

fact :: Int -> IO Int
fact n = do
  fact <- pure (n * 2)
  pure (fact + 1)

data S = S Int S

ones :: [Int]
ones = 1 : ones

fibs :: [Int]
fibs = 0 : 1 : zipWith (+) fibs (drop 1 fibs)

nat :: [Int]
nat = map (+ 1) (0 : nat)

knot :: (Int, [Int])
knot = (length (take 2 (snd knot)), 7 : snd knot)

str :: S
str = S (length [1, 2]) str

sHead :: S -> Int
sHead (S n _) = n

tied :: (Int, Int -> Int)
tied = (length [1, 2, 3], \x -> if x == 0 then fst tied else snd tied (x - 1) + 1)

shared :: [Int]
shared = take 5 (zipWith (+) ys (0 : shared))
  where ys = lateHead : [2, 3, 4, 5, 6]

heads :: [Int]
heads = lateHead : map (+ lateHead) heads

pairs :: [(Int, Int)]
pairs = (lateHead, later) : pairs

lateHead :: Int
lateHead = length [1]

later :: Int
later = lateHead + 1

base :: Int
base = length [1, 2, 3, 4]

twice :: Int -> Int
twice x = x * 2

pick :: [Int]
pick = map (+ 1) (case (base, twice 5) of (twice, base) -> [twice, base]) ++ [base, twice 1]

inner :: Int -> Int
inner n = (case (n, n + 1) of (base, twice) -> base + twice) + base + twice n

viaLet :: Int
viaLet = r + base + twice 3
  where
    r =
      let base = 100
          twice y = y + 1
      in twice base

viaLam :: [Int]
viaLam = map (\base -> base + 1) [1, 2] ++ map (\twice -> twice) [base] ++ [twice base]

viaDo :: IO Int
viaDo = do
  base <- pure 50
  let r = twice base
  pure (r + 1)

afterDo :: IO Int
afterDo = do
  k <- viaDo
  pure (k + base + twice 2)

viaComp :: [Int]
viaComp = [twice * 2 | twice <- [1, 2]] ++ [twice b | b <- [base]]

viaPun :: R -> Int
viaPun (R { fa, fb }) = fa + length fb

afterPun :: Int
afterPun = viaPun rec0 + fa rec0 + sum (fb rec0)

other :: Int
other = length [1, 2, 3]

big :: Int -> Int
big x =
  let a0 = x + 1; a1 = a0 + 1; a2 = a1 + 1; a3 = a2 + 1; a4 = a3 + 1; a5 = a4 + 1; a6 = a5 + 1; a7 = a6 + 1
      a8 = a7 + 1; a9 = a8 + 1; a10 = a9 + 1; a11 = a10 + 1; a12 = a11 + 1; a13 = a12 + 1; a14 = a13 + 1; a15 = a14 + 1
      a16 = a15 + 1; a17 = a16 + 1; a18 = a17 + 1; a19 = a18 + 1; a20 = a19 + 1; a21 = a20 + 1; a22 = a21 + 1; a23 = a22 + 1
      a24 = a23 + 1; a25 = a24 + 1; a26 = a25 + 1; a27 = a26 + 1; a28 = a27 + 1; a29 = a28 + 1; a30 = a29 + 1; a31 = a30 + 1
      a32 = a31 + 1; a33 = a32 + 1; a34 = a33 + 1; a35 = a34 + 1; a36 = a35 + 1; a37 = a36 + 1; a38 = a37 + 1; a39 = a38 + 1
      a40 = a39 + 1; a41 = a40 + 1; a42 = a41 + 1; a43 = a42 + 1; a44 = a43 + 1; a45 = a44 + 1; a46 = a45 + 1; a47 = a46 + 1
      a48 = a47 + 1; a49 = a48 + 1; a50 = a49 + 1; a51 = a50 + 1; a52 = a51 + 1; a53 = a52 + 1; a54 = a53 + 1; a55 = a54 + 1
      a56 = a55 + 1; a57 = a56 + 1; a58 = a57 + 1; a59 = a58 + 1; a60 = a59 + 1; a61 = a60 + 1; a62 = a61 + 1; a63 = a62 + 1
      a64 = a63 + 1; a65 = a64 + 1; a66 = a65 + 1; a67 = a66 + 1; a68 = a67 + 1; a69 = a68 + 1; a70 = a69 + 1; a71 = a70 + 1
      a72 = a71 + 1; a73 = a72 + 1; a74 = a73 + 1; a75 = a74 + 1; a76 = a75 + 1; a77 = a76 + 1; a78 = a77 + 1; a79 = a78 + 1
      a80 = a79 + 1; a81 = a80 + 1; a82 = a81 + 1; a83 = a82 + 1; a84 = a83 + 1; a85 = a84 + 1; a86 = a85 + 1; a87 = a86 + 1
      a88 = a87 + 1; a89 = a88 + 1; a90 = a89 + 1; a91 = a90 + 1; a92 = a91 + 1; a93 = a92 + 1; a94 = a93 + 1; a95 = a94 + 1
      a96 = a95 + 1; a97 = a96 + 1; a98 = a97 + 1; a99 = a98 + 1; a100 = a99 + 1; a101 = a100 + 1; a102 = a101 + 1; a103 = a102 + 1
      a104 = a103 + 1; a105 = a104 + 1; a106 = a105 + 1; a107 = a106 + 1; a108 = a107 + 1; a109 = a108 + 1; a110 = a109 + 1; a111 = a110 + 1
      a112 = a111 + 1; a113 = a112 + 1; a114 = a113 + 1; a115 = a114 + 1; a116 = a115 + 1; a117 = a116 + 1; a118 = a117 + 1; a119 = a118 + 1
      a120 = a119 + 1; a121 = a120 + 1; a122 = a121 + 1; a123 = a122 + 1; a124 = a123 + 1; a125 = a124 + 1; a126 = a125 + 1; a127 = a126 + 1
      a128 = a127 + 1; a129 = a128 + 1; a130 = a129 + 1; a131 = a130 + 1; a132 = a131 + 1; a133 = a132 + 1; a134 = a133 + 1; a135 = a134 + 1
      a136 = a135 + 1; a137 = a136 + 1; a138 = a137 + 1; a139 = a138 + 1; a140 = a139 + 1; a141 = a140 + 1; a142 = a141 + 1; a143 = a142 + 1
      a144 = a143 + 1; a145 = a144 + 1; a146 = a145 + 1; a147 = a146 + 1; a148 = a147 + 1; a149 = a148 + 1; a150 = a149 + 1; a151 = a150 + 1
      a152 = a151 + 1; a153 = a152 + 1; a154 = a153 + 1; a155 = a154 + 1; a156 = a155 + 1; a157 = a156 + 1; a158 = a157 + 1; a159 = a158 + 1
      a160 = a159 + 1; a161 = a160 + 1; a162 = a161 + 1; a163 = a162 + 1; a164 = a163 + 1; a165 = a164 + 1; a166 = a165 + 1; a167 = a166 + 1
      a168 = a167 + 1; a169 = a168 + 1; a170 = a169 + 1; a171 = a170 + 1; a172 = a171 + 1; a173 = a172 + 1; a174 = a173 + 1; a175 = a174 + 1
      a176 = a175 + 1; a177 = a176 + 1; a178 = a177 + 1; a179 = a178 + 1; a180 = a179 + 1; a181 = a180 + 1; a182 = a181 + 1; a183 = a182 + 1
      a184 = a183 + 1; a185 = a184 + 1; a186 = a185 + 1; a187 = a186 + 1; a188 = a187 + 1; a189 = a188 + 1; big = a189 + 1; other = big + 1
      wide = other + 1
  in big + other + wide

wide :: Int
wide = case (big 2, other) of (wide, big) -> wide + big + other

data AnyNum = forall a. (Show a, Num a) => AnyNum a

five :: Int
five = 5

useFive :: Int -> Int
useFive x = (let five = x in five + 1) + five

caseFive :: (Int, Int) -> Int
caseFive p = (case p of (five, _) -> five * 2) + five

pid :: a -> a
pid x = x

shadowPoly :: Int -> (Int, Bool)
shadowPoly n = (let pid y = y + n in pid 1, pid True)

gen :: (Show a, Num a) => a -> String
gen gen = show (gen + 1)

genCaf :: Num a => a
genCaf = let genCaf = 3 in genCaf + 1

selfPoly :: Num a => [a]
selfPoly = 1 : map (+ 1) selfPoly

selfCase :: Num a => (a, a)
selfCase = case (genCaf, 2) of (selfCase, b) -> (b, selfCase)

viaAny :: AnyNum -> String
viaAny (AnyNum x) = gen x <> show (x + genCaf + sum (take 3 selfPoly) + fst selfCase)

earlyDict :: [String]
earlyDict = [gen (1 :: Int), gen (2 :: Integer), viaAny (AnyNum (3 :: Int)), viaAny (AnyNum (4 :: Integer))]

late :: [Int]
late = map (+ 1) vcase ++ [vlet, vwhere, vlam, vcomp !! 1, vfield, vlazy, vpat, vfun, vnest] ++ map fparam [1, 2] ++ [fcase (3, 4), flet 5, fwhere 6, flam 7, sum (fcomp [1, 2]), ffield rec0, fpun rec0, flazy (9, 10), fpat (11, 12), ffun 4, fguard 3]

main :: IO ()
main = do
  print early
  print late
  print (vcase, vlet, vwhere, vlam)
  print (vcomp, vfield, vlazy, vpat, vfun, vnest)
  print (fparam 1, fcase (3, 4), flet 5, fwhere 6, flam 7)
  print (fcomp [1, 2], ffield rec0, fpun rec0, flazy (9, 10), fpat (11, 12), ffun 4, fguard 3)
  a <- vact
  b <- fact 5
  print (a, b)
  print earlySelf
  print (take 4 ev, take 4 od)
  print (take 3 ones, take 6 fibs, take 3 nat, fst knot, take 2 (snd knot))
  print (sHead str, snd tied 5, shared, take 3 heads, take 2 pairs)
  print earlyClass
  print (unit :: Box, grow (Box 2), (unit :: [Box]))
  print (size (unit :: [Int]), total ([] :: [Box]))
  print pick
  print (inner 3, viaLet, viaLam)
  c <- viaDo
  d <- afterDo
  print (c, d, viaComp)
  print (viaPun rec0, afterPun, base, twice 4)
  print earlyWide
  print (big 1, wide, other)
  print earlyDict
  print (useFive 1, caseFive (2, 3), shadowPoly 5, five)
  print (genCaf :: Int, take 3 (selfPoly :: [Integer]), take 2 (selfPoly :: [Int]), (selfCase :: (Int, Int)))
  print mEarly
  print (take 4 mEven, take 4 mOdd, mCase, mLet, mWhere, mLam)
  print (mComp, mLazy, mPat, mFun, take 3 mNat, fst mKnot)
  print (gParam 1, gCase (2, 3), gWhere 4, gLam 5, gFun 3)
  e <- mAct
  f <- gAct 5
  print (e, f, seed)
