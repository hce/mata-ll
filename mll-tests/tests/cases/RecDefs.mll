-- Helper for record_patterns_import and record_patterns_qualified: record
-- types exported with all their constructors and fields, a type whose `v`
-- sits at a different position in each constructor, a newtype record, and a
-- constructor operator with fields.
module RecDefs (P(..), Shape(..), S(..), W(..), Cx(..), origin, describe) where

data P = P { px, py :: Int } deriving (Show, Eq)

data Shape
  = Circle { name :: String, radius :: Int }
  | Rect { name :: String, w, h :: !Int }
  | Dot
  deriving (Show, Eq)

data S = A { v :: Int } | B { tagB :: String, v :: Int } | C { tagC :: String, n :: Int, v :: Int } deriving (Show, Eq)

newtype W = W { unW :: Int } deriving (Show, Eq)

data Cx = (:+) { re, im :: Int } deriving (Show, Eq)

origin :: P
origin = P { px = 0, py = 0 }

describe :: Shape -> String
describe Circle { name = n, radius = r } = n <> " r=" <> show r
describe Rect { name = n, w = a, h = b } = n <> " " <> show a <> "x" <> show b
describe Dot {} = "dot"
