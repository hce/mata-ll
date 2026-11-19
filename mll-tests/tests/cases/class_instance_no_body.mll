-- A class or instance declaration's `where` part is optional (Haskell 2010
-- §4.3.1, §4.3.2), and a `where` that opens an empty block is the same
-- declaration: a class without methods (used as a constraint and as a
-- superclass), an instance that takes every method from the class's
-- defaults, an instance with a context, on a list, a tuple and a
-- parameterised type, an empty `where` directly before another declaration,
-- a `where` on its own line, an instance that leaves out a method without a
-- default and never calls it, and a bodiless instance as the last
-- declaration of the file. (F12m)
class Mark a

class Mark a => Tag a where
  tag :: a -> String
  tag _ = "default"

class Named a where
  name :: a -> String

class Dflt a where
  dflt :: a -> Int
  dflt _ = 7
  twice :: a -> Int
  twice x = dflt x + dflt x

class Dflt a => Sub a

instance Mark Bool
instance Mark Int
instance Mark a => Mark [a]
instance (Mark a, Mark b) => Mark (a, b)
instance Mark a => Mark (Maybe a) where
instance Tag Bool
instance Tag Int where
  tag _ = "int"
instance Tag a => Tag [a]
instance Show a => Named (Maybe a) where
  name m = show m

data U = U deriving Show

instance Mark U where
data Pair a = Pair a a
instance Mark (Pair a)
instance Mark a => Tag (Pair a)
instance Tag U
  where
    tag u = show u
instance Dflt U where
instance Dflt Bool
instance Dflt Int where
  dflt n = n
instance Sub Int
instance Sub Bool where

marked :: Mark a => a -> Int
marked _ = 1

both :: Tag a => a -> (Int, String)
both x = (marked x, tag x)

subbed :: Sub a => a -> Int
subbed x = twice x + 1

main :: IO ()
main = do
  print (tag True, tag (1 :: Int), tag [True], marked [1 :: Int], marked (True, [U]), marked (Just U))
  print (both True, both U, both (Pair U U), name (Just (3 :: Int)))
  print (dflt U, twice U, dflt True, twice (5 :: Int), subbed (4 :: Int), subbed False)
instance Named U
