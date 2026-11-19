-- Types without constructors and classes without bodies across modules:
-- an imported empty type as a type argument and eliminated by the
-- importer's own `case v of {}` (unqualified and through an alias), an
-- imported phantom-indexed type, bodiless instances of an imported class
-- for local types and of a local class for imported types, and an imported
-- class without methods as a constraint. (F12m, F12n)
import EmptyDefs (Void, Never, Proxy(..), Open, Closed, Door, Mark, Tag(..), absurd, never, newDoor, openDoor, doorId, tagged)
import qualified EmptyDefs as E

data Local = Local deriving Show

data Other = Other

class Size a where
  size :: a -> Int
  size _ = 0

instance Mark Local
instance Tag Local where
  tag l = show l
instance Mark Other where
instance Tag Other
instance Size Void
instance Size (Proxy a)
instance Size (E.Door s) where
  size d = doorId d
instance Size Local where

collapse :: Either Void Int -> Int
collapse (Right n) = n
collapse (Left v) = absurd v

collapseLocal :: Either E.Never Int -> Int
collapseLocal e = case e of
  Right n -> n
  Left n -> case n of {}

collapseVoid :: Either E.Void Int -> Int
collapseVoid (Right n) = n
collapseVoid (Left v) = case v of

proxies :: [Proxy Int] -> Int
proxies ps = length (map size ps)

walk :: Door Closed -> Door Open
walk d = openDoor d

marks :: Mark a => [a] -> Int
marks xs = length xs

main :: IO ()
main = do
  print (collapse (Right 1), collapseLocal (Right 2), collapseVoid (Right 3), proxies [])
  print (doorId (walk (newDoor 4)), size (walk (newDoor 6)), size Local, length [never, E.never])
  print (tag (1 :: Int), tagged Local, tagged Other, E.tag (2 :: Int), tagged (newDoor 1))
  print (marks [True], marks [Local], marks [Other, Other], marks ([] :: [Proxy Int]))
