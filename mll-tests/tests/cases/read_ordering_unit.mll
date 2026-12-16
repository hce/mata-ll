-- `read` at Ordering and at the unit, by the lexer the other Read
-- instances use (GHC's grammar: surrounding white space, any depth of
-- parentheses; for the unit, white space between its two lexemes).
-- Anything else is "Prelude.read: no parse".
-- Before: "No instance for 'Read Ordering'" / "No instance for 'Read ()'".

parses :: String -> (Ordering -> String) -> IO ()
parses s f = catch (putStrLn (f (read s))) (\e -> putStrLn ("caught: " <> e))

unit :: String -> IO ()
unit s = catch (case read s of { () -> putStrLn "()" }) (\e -> putStrLn ("caught: " <> e))

main :: IO ()
main = do
    print (read "LT" :: Ordering, read "EQ" :: Ordering, read "GT" :: Ordering)
    print (read "  GT " :: Ordering, read "(LT)" :: Ordering, read " ( ( EQ ) ) " :: Ordering)
    print (map read ["LT", "GT", "EQ"] :: [Ordering], compare (read "LT") GT, read "GT" == GT)
    parses "lt" show
    parses "LTx" show
    parses "L T" show
    parses "" show
    parses "(LT" show
    parses "LT)" show
    parses "LT GT" show
    print (read "()" :: (), read " ( ) " :: (), read "(())" :: (), read "( ( ) )" :: ())
    unit ""
    unit "("
    unit ")"
    unit "(()"
    unit "())"
    unit "(x)"
    unit "() ()"
