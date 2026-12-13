-- The library functions of the GHC-named modules run on a list of 10^5 elements without exhausting the Lua stack, with GHC's results.
import Data.List
import Data.Foldable (foldr', foldlM, foldrM, traverse_, for_, sequenceA_)
import Data.Traversable (mapAccumM, for)
import Control.Monad
import Data.IORef
import qualified Data.Map as M
import qualified Data.Set as S

n :: Int
n = 100000

xs :: [Int]
xs = [1 .. n]

addM :: Monad m => Int -> Int -> m Int
addM acc x = let s = acc + x in s `seq` pure s

main :: IO ()
main = do
    print (fmap (\p -> (length (fst p), snd p)) (unsnoc xs))
    print (length (inits xs), length (last (inits xs)), length (tails xs), compareLength xs n)
    print (isSuffixOf [n - 1, n] xs, isPrefixOf xs xs, isInfixOf [n - 1, n] xs, isSubsequenceOf [1, n] xs, stripPrefix xs xs)
    print (length (findIndices even xs), elemIndex n xs, findIndex (\x -> x == n) xs, xs !? (n - 1))
    print (length (zipWith4 (\a b c d -> a + b + c + d) xs xs xs xs), length (zip5 xs xs xs xs xs))
    print (case unzip4 (zip4 xs xs xs xs) of (a, b, c, d) -> (last a, length b, sum c, last d))
    print (length (delete n xs), last (insert n xs), length (xs \\ [n]), length (group xs), length (group (map (\x -> div x 2) xs)))
    print (last (dropWhileEnd (\x -> x > n - 3) xs), length (intersperse 0 xs), length (intercalate [0] (map singleton xs)))
    print (genericLength xs :: Integer, length (genericTake (toInteger n) xs), length (genericDrop (5 :: Integer) xs), genericIndex xs (toInteger (n - 1)))
    print (foldl1' (+) xs, last (scanl' (+) 0 xs), last (take n (iterate' (\x -> x + 1) 0)), last (sortOn negate xs))
    print (maximumBy compare xs, minimumBy compare xs, find (\x -> x == n) xs, sum (map sum (transpose [xs, xs])))
    print (case mapAccumL (\s x -> (s + x, s)) 0 xs of (_, ys) -> sum ys)
    print (foldr' (+) 0 xs, length (fst (partition even xs)), length (unfoldr (\k -> if k > n then Nothing else Just (k, k + 1)) 1))
    a <- foldlM addM 0 xs
    b <- foldrM (\x acc -> addM acc x) 0 xs
    print (a, b, foldlM addM 0 xs :: Maybe Int, foldrM (\x acc -> addM acc x) 0 xs :: Either String Int)
    ref <- newIORef (0 :: Int)
    traverse_ (\x -> modifyIORef' ref (\s -> s + x)) xs
    for_ xs (\x -> modifyIORef' ref (\s -> s + x))
    sequenceA_ (map (\x -> modifyIORef' ref (\s -> s + x)) xs)
    readIORef ref >>= print
    r1 <- mapAccumM (\s x -> let s' = s + x in s' `seq` pure (s', x)) 0 xs
    print (fst r1, last (snd r1))
    r2 <- for xs (\x -> pure (x + 1))
    print (last r2)
    kept <- filterM (\x -> pure (even x)) xs
    print (length kept, fmap length (filterM (\x -> Just (even x)) xs))
    c <- foldM addM 0 xs
    foldM_ addM 0 xs
    print (c, foldM addM 0 xs :: Maybe Int)
    reps <- replicateM n (pure (1 :: Int))
    replicateM_ n (modifyIORef' ref (\s -> s + 1))
    readIORef ref >>= \v -> print (length reps, v)
    zs <- zipWithM (\x y -> pure (x + y)) xs xs
    zipWithM_ (\x y -> modifyIORef' ref (\s -> s + x - y)) xs xs
    us <- mapAndUnzipM (\x -> pure (x, x)) xs
    print (last zs, length (fst us), fmap length (zipWithM (\x y -> Just (x + y)) xs xs))
    print (M.size (M.fromListWith (+) (map (\x -> (mod x 1000, x)) xs)), M.size (M.unionWith (+) (M.fromList (zip xs xs)) (M.fromList (zip xs xs))))
    print (M.foldr' (+) 0 (M.fromList (zip xs xs)), M.foldlWithKey' (\acc k v -> acc + k + v) 0 (M.fromList (zip xs xs)), M.lookupLT n (M.fromList (zip xs xs)), fmap fst (M.lookupMax (M.map (\x -> x + 1) (M.fromList (zip xs xs)))))
    print (S.size (S.map (\x -> div x 2) (S.fromList xs)), S.lookupGE (n - 1) (S.fromList xs), S.size (fst (S.split 500 (S.fromList xs))), S.foldr' (+) 0 (S.fromList xs), S.size (S.filter even (S.fromList xs)))
