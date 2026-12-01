-- Helper for list_item_forms: an export list with one item of every form
-- (Haskell 2010 section 5.2) — a type with listed constructors, with all,
-- alone; a record type with a constructor and one field, the other field
-- as a value; a class with one of its methods, a class with all; an
-- operator; a type operator with its constructor operator; values.
module ItemDefs (Shape(Circle, Square), Colour(..), Token, mkToken, tokenText, Point(MkPoint, px), py, Sized(size), Named(..), (+++), (:+:)((:+:)), twice, thrice) where

infixl 6 +++
infixr 5 :+:

data Shape = Circle Int | Square Int | Blob deriving (Show, Eq)

data Colour = Red | Green deriving (Show, Eq)

newtype Token = MkToken String

data Point = MkPoint { px :: Int, py :: Int } deriving (Show, Eq)

data a :+: b = a :+: b deriving Show

class Sized a where
    size :: a -> Int
    weight :: a -> Int

class Named a where
    name :: a -> String

instance Sized Shape where
    size (Circle r) = r
    size (Square s) = s
    size Blob = 0
    weight s = 2 * size s

instance Named Colour where
    name Red = "red"
    name Green = "green"

mkToken :: String -> Token
mkToken s = MkToken s

tokenText :: Token -> String
tokenText (MkToken s) = s

(+++) :: Int -> Int -> Int
x +++ y = 10 * x + y

twice :: Int -> Int
twice x = 2 * x

thrice :: Int -> Int
thrice x = 3 * x
