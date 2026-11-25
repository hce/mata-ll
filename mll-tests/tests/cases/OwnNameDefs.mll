-- Helper for own_name_locals: module-level values and functions whose
-- bodies bind a local of the definition's own name, and values that mention
-- themselves, read from inside the module and by its importer.
module OwnNameDefs (seed, mEarly, mPair, mEven, mOdd, mCase, mLet, mWhere, mLam, mComp, mLazy, mPat, mFun, mNat, mKnot, mAct, gParam, gCase, gWhere, gLam, gFun, gAct) where

seed :: ([Int], Int)
seed = (map (* 3) [1, 2, 3], length [4, 5])

mEarly :: [Int]
mEarly = take 3 mEven ++ take 3 mOdd ++ mCase ++ [mLet, mWhere, mLam, mLazy, mPat, mFun, gParam 1, gCase (2, 3), gWhere 4, gLam 5, gFun 3] ++ mComp ++ take 3 mNat ++ take 2 (snd mKnot)

mPair :: ([Int], [Int])
mPair = case (0 : map (+ 1) mOdd, map (+ 1) mEven) of (a, b) -> (a, b)

mEven :: [Int]
mEven = case mPair of (mEven, _) -> mEven

mOdd :: [Int]
mOdd = case mPair of (_, mOdd) -> mOdd

mCase :: [Int]
mCase = case seed of (mCase, _) -> mCase

mLet :: Int
mLet = let mLet = snd seed in mLet + 1

mWhere :: Int
mWhere = snd seed + w
  where
    w = mWhere * 2
      where mWhere = 5

mLam :: Int
mLam = (\mLam -> mLam * 3) (snd seed)

mComp :: [Int]
mComp = [mComp * 2 | mComp <- fst seed]

mLazy :: Int
mLazy = case seed of ~(_, mLazy) -> mLazy + 10

mPat :: Int
mPat = let (_, mPat) = seed in mPat + 20

mFun :: Int
mFun =
  let mFun 0 = 1
      mFun n = n * mFun (n - 1)
  in mFun (snd seed + 2)

mNat :: [Int]
mNat = map (+ 1) (0 : mNat)

mKnot :: (Int, [Int])
mKnot = (length (take 2 (snd mKnot)), snd seed : snd mKnot)

mAct :: IO Int
mAct = do
  mAct <- pure (snd seed)
  pure (mAct + 1)

gParam :: Int -> Int
gParam gParam = gParam + 1

gCase :: (Int, Int) -> Int
gCase p = case p of (gCase, q) -> gCase * q

gWhere :: Int -> Int
gWhere x = gWhere + 1
  where gWhere = x * 3

gLam :: Int -> Int
gLam = \gLam -> gLam - 1

gFun :: Int -> Int
gFun n = gFun n 1
  where
    gFun 0 acc = acc
    gFun k acc = gFun (k - 1) (acc * k)

gAct :: Int -> IO Int
gAct n = do
  gAct <- pure (n * 2)
  pure (gAct + 1)
