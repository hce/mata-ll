-- `C {}` for a constructor declared without field names is the
-- constructor applied to all its components, each left undefined: a value
-- of the constructor's type (it matches `C _`), whose components fail
-- when they are used and only then. As a pattern it matches any value
-- built with `C`. The expression was the constructor FUNCTION: `case Just
-- {} of Just _ -> 1` was a type error and `length [Just {}]` counted a
-- function (Q96).

data T = N | U Int | B Int Bool

data Op = Int :+ Int

isU :: T -> Bool
isU U {} = True
isU _ = False

tag :: T -> Int
tag t = case t of { N {} -> 0; U {} -> 1; B {} -> 2 }

firstOf :: T -> Int
firstOf (B a _) = a
firstOf _ = 0

left :: Op -> Int
left (a :+ _) = a

main :: IO ()
main = do
  print (isU (U {}))
  print (tag (N {}), tag (U {}), tag (B {}))
  print (case Just {} of { Just _ -> 1; Nothing -> 0 })
  print (length [Just {}, Nothing {}])
  print (case (:+) {} of { _ :+ _ -> 3 })
  r <- try (pure $! firstOf (B {}))
  putStrLn (either (const "missing field") show r)
  s <- try (pure $! (case Just {} of { Just n -> n + 1; Nothing -> 0 }))
  putStrLn (either (const "missing field") show s)
  u <- try (pure $! left ((:+) {}))
  putStrLn (either (const "missing field") show u)
  v <- try (pure $! tag (B {}))
  putStrLn (either (const "missing field") show v)
