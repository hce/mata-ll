-- A local declaration group is checked in dependency order (Haskell 2010
-- §4.5.1): a binding is generalized before the bindings that use it are
-- checked, wherever the two stand in the group — in a `let`, a `where`
-- and a do-block `let` alike (Q23). A mutually recursive pair is one
-- unit, generalized together; the variables of a pattern binding are
-- bindings like any other; a binding with a signature is polymorphic
-- for the others even inside its own cycle (§4.5.2). The order the
-- bindings are evaluated in is not the order they are typed in: the
-- group stays lazy and recursive, as written. Which groups are
-- generalized is GHC's rule with MonoLocalBinds (on with GADTs and
-- TypeFamilies): a group is generalized when what it mentions is
-- top-level, a closed local binding, or a local binding with a closed
-- type — `closedGroups` has the accepted forms; the rejected ones are
-- compile_errors::local_groups_follow_mono_local_binds.
data Shape = Circle Int | Square Int deriving Show

useBeforeDef :: Int -> ((Int, Bool), ([()], [String]))
useBeforeDef n =
  let { h = (g n, g True); g = \x -> x; p = (q (), q "s"); q y = [y] } in (h, p)

viaWhere :: Int -> ((Int, Bool), [String])
viaWhere n = (h, k "x")
  where
    h = (g n, g True)
    k y = [y, y]
    g = \x -> x

mutualPair :: Int -> (Int, Int, Int)
mutualPair n = t
  where
    t = (ev [1, 2, n], od [True], ev [Circle 1, Square 2])
    ev xs = case xs of { [] -> 0; (_ : r) -> od r }
    od xs = case xs of { [] -> 1; (_ : r) -> ev r }

patternBinding :: Int -> ((Int, Bool), Int, [Bool])
patternBinding n = (u, a + b, w True)
  where
    u = (i n, i True)
    (a, b) = (i n, i 2)
    (v, w) = (n, \y -> [y])
    i = \x -> x

signatureInCycle :: Int -> ((Int, Bool), Int)
signatureInCycle n = (h, g 0)
  where
    h = (k n, k True)
    k :: a -> a
    k x = fst (x, g 1)
    g :: Int -> Int
    g m = if m > 3 then m else fst (k (m + 1), h)

chain :: Int -> (Int, String, [Shape])
chain n = (c1 n, c1 "s", c3 (Circle n))
  where
    c3 x = c2 [x]
    c1 x = c2 x
    c2 x = c0 x
    c0 = \x -> x

lazyGroup :: Int -> (Int, [Int])
lazyGroup n = (fst both, take 4 ones)
  where
    both = (pick n, never)
    never = error "never demanded"
    ones = 1 : more
    more = 2 : ones
    pick = \x -> x

nested :: Int -> ([Int], [Bool], Int)
nested n = (outer n, outer True, depth)
  where
    depth = let { d = wrap (wrap n); wrap = \x -> inner x } in d
    outer x = let { r = both x; both y = [inner y, y] } in r
    inner = \x -> x

closedGroups :: Int -> [((Int, Int), (Int, Bool))]
closedGroups x = [(a 1, a True), (b 1, b True), (c 1, c True), (d 1, d True), (e 1, e True)]
  where
    n = 5 :: Int
    a y = (n, y)
    m :: Int
    m = x
    b y = (m, y)
    c y = (length [True, False], y)
    h :: Int -> Int
    h z = z + x
    d y = (h 1, y)
    e y = (k y, y)
    k _ = 2
    unrelated = x

inDo :: Int -> IO ()
inDo n = do
  let { shown = (dup n, dup True); dup x = (x, x) }
  print shown
  let twice = (pair1 n, pair1 "t")
      pair1 x = [x, x]
  print twice

main :: IO ()
main = do
  print (useBeforeDef 3)
  print (viaWhere 3)
  print (mutualPair 3)
  print (patternBinding 3)
  print (signatureInCycle 3)
  print (chain 3)
  print (lazyGroup 3)
  print (nested 3)
  print (closedGroups 3)
  inDo 3
