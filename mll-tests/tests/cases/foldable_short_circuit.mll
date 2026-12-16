-- `any`, `all`, `or`, `and`, `elem`, `notElem` and `find` stop at the
-- deciding element: on an infinite list they terminate, and an element
-- after the deciding one is never forced (an `undefined` tail or element
-- is not reached). At a list they are one walk of the list (the list's
-- `foldMap` at the Bool monoids and at First is a direct loop, selected
-- by the monoid); through any other Foldable they are that instance's own
-- `foldMap`, as in base — Rev folds its list backwards and Two folds only
-- its first two elements, and every one of the seven follows them —
-- specialized and through an existential's dictionary. A list of 10^6
-- elements is walked in bounded stack.

import Data.Foldable (find)

newtype Rev a = Rev [a]

instance Foldable Rev where
    foldMap f (Rev xs) = foldMap f (reverse xs)

newtype Two a = Two [a]

instance Foldable Two where
    foldMap f (Two xs) = foldMap f (take 2 xs)

data AnyF = forall t. Foldable t => AnyF (t Int)

early :: AnyF -> String
early (AnyF t) = show (any (> 2) t, find (> 1) t, elem 3 t, or (fmap (> 2) (find (> 1) t)))

whole :: AnyF -> String
whole (AnyF t) = show (all (> 0) t, notElem 3 t, find (> 9) t, any (> 9) t)

big :: Int
big = 1000000

main :: IO ()
main = do
    print (any (> 3) [1 ..], all (< 3) [1 ..], or (map (> 3) [1 ..]), and (map (< 3) [1 ..]))
    print (elem 3 [1 ..], notElem 3 [1 ..], find (> 3) [1 ..], find even [1 ..])
    print (any (> 3) (1 : 2 : 5 : undefined), all (< 3) (1 : 5 : undefined), find (> 1) (1 : 2 : undefined))
    print (elem 2 (1 : 2 : undefined), notElem 2 (1 : 2 : undefined), or (False : True : undefined), and (True : False : undefined))
    print (any id [False, True, undefined], all id [True, False, undefined], find id [False, True, undefined])
    print (any (\_ -> True) ([] :: [Int]), all (\_ -> False) ([] :: [Int]), find (> 0) ([] :: [Int]), or [], and [])
    print (any (> 3) (Just 4), all (> 3) (Just 4), find (> 3) (Just 4), find (> 3) (Nothing :: Maybe Int), elem 4 (Just 4))
    let r = Rev [1, 2, 3, 4]
    print (find (> 1) r, any (> 3) r, all (> 0) r, elem 4 r, notElem 9 r, or (Rev [False, True]), and (Rev [True, False]))
    print (find (> 1) (Rev (undefined : [2, 3])), any (> 2) (Rev (undefined : [2, 3])), elem 3 (Rev (undefined : [2, 3])))
    let t = Two [1, 2, 3]
    print (any (== 3) t, all (< 3) t, find (== 3) t, elem 3 t, notElem 3 t, or (Two [False, False, True]), and (Two [True, True, False]))
    print (any (> 0) (Two (1 : undefined)), find (> 1) (Two (1 : 2 : undefined)), all (< 0) (Two (1 : undefined)))
    putStrLn (early (AnyF [1 ..]))
    putStrLn (early (AnyF (Rev [1, 2, 3])))
    putStrLn (early (AnyF (Two [1, 2, 3])))
    putStrLn (early (AnyF (Just 3)))
    putStrLn (whole (AnyF [1, 2, 3]))
    putStrLn (whole (AnyF (Rev [1, 2, 3])))
    putStrLn (whole (AnyF (Two [1, 2, 3])))
    putStrLn (whole (AnyF (Nothing :: Maybe Int)))
    print (any (> 999999) [1 .. big], all (> 0) [1 .. big], find (== big) [1 .. big])
    print (and (map (> 0) [1 .. big]), or (map (> 999999) [1 .. big]), elem big [1 .. big], notElem 0 [1 .. big])
