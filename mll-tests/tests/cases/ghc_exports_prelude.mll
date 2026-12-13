-- The Prelude exports what GHC's Prelude exports for everything mata-ll can express (Q140): words, unwords, lines, unlines, (^^), errorWithoutStackTrace, readIO and FilePath, at GHC's results.
path :: FilePath
path = "a/b"

main :: IO ()
main = do
    print (words "the quick  brown\tfox\njumps", words "", words "   ", words "x")
    print (words " lead", words "trail ", words "a\r\nb\fc\vd")
    print (unwords ["the", "quick", "fox"], unwords [], unwords ["one"], unwords ["", "a", ""])
    print (lines "a\nb\nc", lines "a\nb\n", lines "", lines "\n", lines "\n\n", lines "a\n\nb", lines "no end")
    print (lines "a\r\nb", lines " \n ")
    print (unlines ["a", "b"], unlines [], unlines ["", ""], unlines ["x"])
    print (unwords (words "  many   spaces here "), lines (unlines ["p", "", "q"]))
    print (map (\l -> unwords (reverse (words l))) (lines "a b c\nd e\n\nf"))
    print (2.0 ^^ 3, 2.0 ^^ (-3), 2.0 ^^ 0, (-2.0) ^^ (-1), 10.0 ^^ (-2) * 4.0 ^^ 2)
    print ((2.0 ^^ 2) ^^ 2, 0.5 ^^ (-2))
    print path
    a <- readIO "42" :: IO Int
    b <- readIO " 2.5 " :: IO Number
    c <- readIO "True" :: IO Bool
    print (a + 1, b * 2.0, not c)
    r <- try (readIO "4x" :: IO Int)
    print (either (\_ -> "readIO raised") show r)
    r2 <- try (errorWithoutStackTrace "plain" :: IO Int)
    print (either (\_ -> "errorWithoutStackTrace raised") show r2)
    let deferred = readIO "nope" :: IO Int
    print "built"
    r3 <- try deferred
    print (either (\_ -> "ran and raised") show r3)
