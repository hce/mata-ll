-- A `let` whose next line is not indented past the enclosing block has an
-- empty binding group (Haskell 2010 section 10.3 inserts `{}`): as a
-- statement it binds nothing, and `let in e` is `e`. The statement was
-- rejected ("Expected a binding after `let`").

main :: IO ()
main = do
  let
  print (let in 1)
  let
  print 2
