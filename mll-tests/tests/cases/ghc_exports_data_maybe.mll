-- Data.Maybe exports what GHC's Data.Maybe exports (Q163): the type Maybe with its constructors, and maybe, next to the nine functions.
import Data.Maybe (Maybe(..), maybe, isJust, isNothing, fromJust, fromMaybe, listToMaybe, maybeToList, catMaybes, mapMaybe)
import qualified Data.Maybe as DM

half :: Int -> DM.Maybe Int
half n = if even n then DM.Just (div n 2) else DM.Nothing

main :: IO ()
main = do
    print (half 4, half 5, maybe 0 (\x -> x + 1) (half 8), DM.maybe 0 (\x -> x + 1) (half 9))
    print (isJust (half 4), isNothing (half 4), fromJust (half 6), fromMaybe 7 (half 3), fromMaybe 7 (half 2))
    print (listToMaybe [1, 2, 3 :: Int], listToMaybe ([] :: [Int]), maybeToList (half 4), maybeToList (half 5))
    print (catMaybes (map half [1, 2, 3, 4, 6]), mapMaybe half [1, 2, 3, 4, 6], take 3 (mapMaybe half [1 ..]))
    print (case half 10 of
        Just n -> n
        Nothing -> 0)
    r <- try (print (fromJust (half 5)))
    print (either (\_ -> "fromJust raised") (\_ -> "no error") r)
