-- The alternatives of an explicit `case … of { … }` are the alternatives of
-- a layout block: each may carry guards, pattern guards and several guarded
-- bodies, an alternative may be empty (`;;`, a leading or trailing `;`),
-- and the braces may hold no alternative at all only at a type without
-- constructors. (F12n neighbour)
data Void

classify :: Int -> String
classify n = case n of { 0 -> "zero"; m | m < 0 -> "neg" | even m -> "even"; _ -> "odd" }

firstJust :: Maybe Int -> Maybe Int -> Int
firstJust a b = case (a, b) of { (x, _) | Just v <- x -> v; (_, y) | Just v <- y, v > 0 -> v | otherwise -> 0 }

spaced :: Bool -> Int
spaced b = case b of { ; True -> 1 ;; False -> 2 ; }

multi :: Maybe Int -> Int
multi m = case m of {
  Nothing -> 0;
  Just n
    | n > 10 -> 10
    | otherwise -> n
}

main :: IO ()
main = do
  print (map classify [0, -3, 4, 7])
  print (firstJust (Just 1) Nothing, firstJust Nothing (Just 2), firstJust Nothing (Just (-2)), firstJust Nothing Nothing)
  print (spaced True, spaced False, multi Nothing, multi (Just 50), multi (Just 5))
  print (case () of { () | True -> 1 }, length (map (\v -> case v of {}) ([] :: [Void])))
