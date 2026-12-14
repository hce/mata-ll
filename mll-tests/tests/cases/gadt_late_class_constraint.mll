-- Q164 (2026-10 fresh-eyes review): a class constraint raised inside a
-- GADT alternative is solved under the alternative's refinement, however
-- late its type is known. `k = \y -> case g of GI -> show y`: `y` has no
-- type yet while the alternative is checked, and `k x` makes it `a`
-- afterwards — the `Show a` stands inside the alternative, where `a` is
-- Int. In a lambda, a local function, a where-binding of the
-- alternative, with a type-family application in the constraint
-- (`lateFam`), and in the shared form of the function past the
-- specialization cap (`lateDeep`), where the method is dispatched at the
-- alternative's type and not at `a` (a user type shows as `T 5`).
data T = T Int deriving Show

data G a where
  GI :: G Int
  GB :: G Bool
  GU :: G T

type family F a where
  F Int = Bool
  F Bool = Bool
  F T = Bool

hf :: F a -> a -> F a
hf v _ = v

late :: G a -> a -> String
late g x = k x
  where k = \y -> (case g of { GI -> show y; GB -> show y; GU -> show y } :: String)

lateLet :: G a -> a -> String
lateLet g x =
  let k y = case g of
        GI -> show (y + 1)
        GB -> show [y]
        GU -> let s = show y in s <> s
  in k x

lateFam :: G a -> a -> String
lateFam g x = k x
  where k = \y -> (case g of { GI -> show (hf True y); GB -> show (hf False y); GU -> show (hf True y) } :: String)

lateWhere :: G a -> a -> String
lateWhere g x = k x
  where
    k y = case g of
      GI -> sh y
        where sh v = show [v]
      GB -> show (y, y)
      GU -> show (Just y)

lateDeep :: Int -> G a -> a -> b -> String
lateDeep 0 g x _ = k x
  where k = \y -> (case g of { GI -> show y; GB -> show y; GU -> show [y] } :: String)
lateDeep n g x b = lateDeep (n - 1) g x [b]

main :: IO ()
main = do
  putStrLn (late GI 3)
  putStrLn (late GB True)
  putStrLn (late GU (T 1))
  putStrLn (lateLet GI 3)
  putStrLn (lateLet GB True)
  putStrLn (lateLet GU (T 2))
  putStrLn (lateFam GI 3)
  putStrLn (lateFam GB True)
  putStrLn (lateFam GU (T 3))
  putStrLn (lateWhere GI 3)
  putStrLn (lateWhere GB True)
  putStrLn (lateWhere GU (T 4))
  putStrLn (lateDeep 20 GU (T 5) ())
  putStrLn (lateDeep 20 GI 6 ())
