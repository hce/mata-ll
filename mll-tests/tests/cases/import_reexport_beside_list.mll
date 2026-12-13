-- A name a module re-exports through its export list is in scope by an import of that module, whatever the import list of the module that declares it leaves out: the scope is the union of what the imports bring.
import Data.List
import Data.Foldable (toList)
import Control.Monad
import Data.Traversable (for)

main :: IO ()
main = do
    print (find even [1, 2, 3 :: Int], toList (Just (1 :: Int)), maximumBy compare [1, 3, 2 :: Int])
    forM_ [1, 2 :: Int] print
    r <- for [1, 2 :: Int] (\x -> pure (x + 1))
    print (r, mapAccumL (\s x -> (s + x, s)) 0 [1, 2, 3 :: Int])
    rs <- forM [3, 4 :: Int] (\x -> pure (x * 2))
    print rs
