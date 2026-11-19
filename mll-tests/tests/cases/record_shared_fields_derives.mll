-- Fields declared under one signature through the derives that read a
-- record's field list: ToJSON/FromJSON write and read the keys in
-- declaration order and round-trip, an `as "key"` rename inside a shared
-- signature renames that field alone, and a derived Generic representation
-- rebuilds the value. Record patterns take such values apart. (F12d, F12e)
import JSON
import Data.Generics

data P = P { px, py :: Int } deriving (Show, Eq, ToJSON, FromJSON, Generic)

data Shape
  = Circle { name :: String, radius :: Int }
  | Rect { name :: String, w, h :: !Int }
  deriving (Show, Eq, ToJSON, FromJSON, Generic)

data K = K { first as "1st", second, third as "3rd" :: Int, note :: String }
  deriving (Show, Eq, ToJSON, FromJSON)

mustParse :: String -> Json
mustParse s = case parseJSON s of
  Right j -> j
  Left e -> error e

roundTrip :: Generic a => a -> a
roundTrip x = to (from x)

thirdOf :: Either String K -> Int
thirdOf (Right K { third = t, first = 1 }) = t
thirdOf (Right K {}) = -1
thirdOf (Left _) = -2

main :: IO ()
main = do
  print (encodeToJSON (P 1 2))
  print (encodeToJSON (Rect "r" 3 4))
  print (encodeToJSON (K 1 2 3 "n"))
  print (fromJSON (mustParse (encodeToJSON (P 1 2))) == Right (P 1 2))
  print (fromJSON (mustParse (encodeToJSON (Rect "r" 3 4))) == Right (Rect "r" 3 4))
  print (fromJSON (mustParse "{\"py\":9,\"px\":8}") == Right P { px = 8, py = 9 })
  print (thirdOf (fromJSON (mustParse "{\"1st\":1,\"second\":2,\"3rd\":30,\"note\":\"\"}")))
  print (thirdOf (fromJSON (mustParse "{\"1st\":5,\"second\":2,\"3rd\":30,\"note\":\"\"}")))
  print (roundTrip (P 5 6), roundTrip (Rect "r" 7 8))
-- expect: "{\"px\":1,\"py\":2}"
-- expect: "{\"tag\":\"Rect\",\"name\":\"r\",\"w\":3,\"h\":4}"
-- expect: "{\"1st\":1,\"second\":2,\"3rd\":3,\"note\":\"n\"}"
-- expect: True
-- expect: True
-- expect: True
-- expect: 30
-- expect: -1
-- expect: (P {px = 5, py = 6},Rect {name = "r", w = 7, h = 8})
