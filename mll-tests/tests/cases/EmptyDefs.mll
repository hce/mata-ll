-- Helper for empty_types_import: types without constructors exported bare
-- (`Void`), with an empty member list (`Never()`) and with `(..)`, phantom
-- indices, a class without methods, a class whose instances have no body,
-- and the eliminators of the empty types.
module EmptyDefs (Void, Never(), Proxy(..), Open, Closed, Door, Mark, Tag(..), absurd, never, newDoor, openDoor, doorId, tagged) where

data Void

data Never

data Proxy a

data Open

data Closed

newtype Door s = Door Int

class Mark a

class Mark a => Tag a where
  tag :: a -> String
  tag _ = "untagged"

instance Mark Int
instance Mark Bool where
instance Mark (Proxy a)
instance Mark (Door s)
instance Tag Int
instance Tag (Proxy a) where
  tag _ = "proxy"
instance Tag (Door s)

absurd :: Void -> a
absurd v = case v of {}

never :: Never -> a
never n = case n of

newDoor :: Int -> Door Closed
newDoor = Door

openDoor :: Door Closed -> Door Open
openDoor (Door n) = Door (n + 1)

doorId :: Door s -> Int
doorId (Door n) = n

tagged :: Tag a => a -> String
tagged x = "<" <> tag x <> ">"
