-- Q30 (2026-10 fresh-eyes review): a class constraint at a structured
-- GADT refinement. Matching `P :: E b -> E b -> E (b, b)` at `E a` proves
-- `a ~ (b, b)` for a rigid `b`, and what is known of `a` — the
-- signature's `Show a`, a dictionary a constructor captured for `a` — is
-- known of `(b, b)`: `show (ev x, ev y)` is solved by it, as under GHC,
-- in a clause, in a case alternative, through `$`, through a constrained
-- function (`shows2`, also at `[(b, b)]`), for `==` and `/=`, and for a
-- signature's constraint at a compound type (`showL`: `Show [a]` is
-- `Show [(b, b)]`). In a copy where `a` is `(T, T)` the constraint is the
-- instance at that type; in the dictionary form (`deep`, past the
-- specialization cap) and under an existential (`unbox`) it is the
-- dictionary held for `a`. The elements are a user type, so a
-- type-erased `show` would print `(1)` for `T 1`.
data T = T Int deriving (Show, Eq)

data E a where
  I :: Int -> E Int
  K :: T -> E T
  P :: E a -> E a -> E (a, a)
  L :: E a -> E [a]

data Box where
  Box :: Show a => E a -> Box

data BoxE where
  BoxE :: (Show a, Eq a) => E a -> BoxE

ev :: E a -> a
ev (I n) = n
ev (K t) = t
ev (P x y) = (ev x, ev y)
ev (L x) = [ev x]

showEv :: Show a => E a -> String
showEv (I n) = show n
showEv (K t) = show t
showEv (P x y) = show (ev x, ev y)
showEv (L x) = show [ev x] <> show (ev (L x))

showEvC :: Show a => E a -> String
showEvC e = case e of
  P x y -> show $ (ev x, ev y)
  _ -> show (ev e)

shows2 :: Show t => t -> String
shows2 v = "<" <> show v <> ">"

viaFn :: Show a => E a -> String
viaFn (P x y) = shows2 (ev x, ev y) <> shows2 [(ev y, ev x)]
viaFn e = shows2 (ev e)

sym :: Eq a => E a -> Bool
sym (P x y) = (ev x, ev y) == (ev y, ev x)
sym _ = True

symNe :: Eq a => E a -> Bool
symNe (P x y) = (ev x, ev y) /= (ev y, ev x)
symNe _ = False

unbox :: Box -> String
unbox (Box (P x y)) = show (ev x, ev y)
unbox (Box e) = show (ev e)

unboxE :: BoxE -> String
unboxE (BoxE (P x y)) = shows2 (ev x, ev y) <> show ((ev x, ev y) == (ev y, ev x))
unboxE (BoxE e) = show (ev e)

showL :: Show [a] => E a -> String
showL (P x y) = show [(ev x, ev y)]
showL e = show [ev e]

deep :: (Show a, Eq a) => Int -> E a -> String
deep 0 e = showEv (P e e) <> viaFn (P e e) <> show (sym (P e e)) <> showEvC (P e e)
deep n e = deep (n - 1) (L e)

main :: IO ()
main = do
  putStrLn (showEv (P (I 1) (I 2)))
  putStrLn (showEv (P (K (T 1)) (K (T 2))))
  putStrLn (showEvC (P (P (K (T 1)) (K (T 2))) (P (K (T 3)) (K (T 4)))))
  putStrLn (showEvC (K (T 5)))
  putStrLn (viaFn (P (K (T 1)) (K (T 2))))
  putStrLn (viaFn (I 3))
  print (sym (P (K (T 1)) (K (T 1))), sym (P (I 1) (I 2)), symNe (P (K (T 1)) (K (T 2))))
  putStrLn (unbox (Box (P (K (T 6)) (K (T 7)))))
  putStrLn (unbox (Box (K (T 8))))
  putStrLn (unboxE (BoxE (P (K (T 6)) (K (T 6)))))
  putStrLn (deep 2 (K (T 9)))
  putStrLn (deep 20 (K (T 10)))
  putStrLn (showL (P (K (T 11)) (K (T 12))))
  putStrLn (showL (I 13))
