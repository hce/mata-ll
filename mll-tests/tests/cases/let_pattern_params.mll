-- A14 (the remaining half — `let f x = e` has worked for a while): PATTERN
-- parameters in local bindings, desugared exactly like pattern lambdas
-- (fresh parameter + case, with GHC's partial-function fallback for a
-- refutable pattern). Covers let-in, do-let, and where bindings.
-- A local function's equations are under the coverage check like a
-- top-level function's (D10), so the refutable one below is complete.

topDist :: (Int, Int) -> Int
topDist p = go p
  where
    go (a, b) = a * a + b * b

main :: IO ()
main = do
    let dist (a, b) = a + b
    print (dist (3, 4))
    print (let f (x, (y, z)) = x * y * z in f (2, (3, 4)))
    print (topDist (3, 4))
    -- A refutable pattern parameter is accepted; its equations cover the
    -- type between them (one that left `Nothing` out is the compile error
    -- pinned in compile_errors.rs), and the run-time failure of a local
    -- function whose guards all fail is pinned in
    -- do_pattern_bind_failure.mll (excluded from the oracle: the message
    -- formats differ).
    let fromJust' (Just v) = v
        fromJust' Nothing = 0
    print (fromJust' (Just 41) + 1)
    print (fromJust' Nothing)

-- expect: 7
-- expect: 24
-- expect: 25
-- expect: 42
-- expect: 0
