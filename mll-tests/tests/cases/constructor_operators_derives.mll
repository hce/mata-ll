-- Derived ToJSON/FromJSON and Generic over constructor operators: the
-- constructor's NAME is its symbolic spelling in every text a derive writes
-- (the JSON tag, as aeson writes a constructor name verbatim; conName), the
-- codecs round-trip, and from/to rebuild the value. (F12c)
import JSON
import Data.Generics

infixl 6 :+
data E = Lit Int | E :+ E | (:*) E E | Int `Tag` String
    deriving (Show, Eq, ToJSON, FromJSON, Generic)

data R = (:%) { re :: Int, im :: Int } deriving (Show, Eq, ToJSON, FromJSON, Generic)

class GConMeta f where
    gconName :: f -> String
    gconArity :: f -> Int

instance (GConMeta f, GConMeta g) => GConMeta ((:+:) f g) where
    gconName (L1 x) = gconName x
    gconName (R1 y) = gconName y
    gconArity (L1 x) = gconArity x
    gconArity (R1 y) = gconArity y

instance Constructor c => GConMeta (C1 c f) where
    gconName c1 = conName c1
    gconArity c1 = conArity c1

instance GConMeta f => GConMeta (D1 d f) where
    gconName (D1 x) = gconName x
    gconArity (D1 x) = gconArity x

conNameOf :: (Generic a, GConMeta (Rep a)) => a -> String
conNameOf x = gconName (from x)

mustParse :: String -> Json
mustParse s = case parseJSON s of
    Right j -> j
    Left e -> error e

rt :: E -> Bool
rt e = fromJSON (mustParse (encodeToJSON e)) == Right e

roundTrip :: Generic a => a -> a
roundTrip x = to (from x)

main :: IO ()
main = do
  print (encodeToJSON (Lit 1 :+ Lit 2))
  print (encodeToJSON (Lit 1 :* Lit 2))
  print (encodeToJSON (3 `Tag` "t"))
  print (encodeToJSON (1 :% 2))
  print (rt (Lit 1 :+ Lit 2 :+ Lit 3), rt (Lit 1 :* (4 `Tag` "x")))
  print (fromJSON (mustParse (encodeToJSON (1 :% 2))) == Right (1 :% 2))
  print (conNameOf (Lit 1 :+ Lit 2), conNameOf (Lit 1 :* Lit 2), conNameOf (1 `Tag` "s"), conNameOf (1 :% 2))
  print (roundTrip (Lit 1 :+ Lit 2), roundTrip (1 :% 2))
-- expect: "{\"tag\":\":+\",\"contents\":[{\"tag\":\"Lit\",\"contents\":1},{\"tag\":\"Lit\",\"contents\":2}]}"
-- expect: "{\"tag\":\":*\",\"contents\":[{\"tag\":\"Lit\",\"contents\":1},{\"tag\":\"Lit\",\"contents\":2}]}"
-- expect: "{\"tag\":\"Tag\",\"contents\":[3,\"t\"]}"
-- expect: "{\"re\":1,\"im\":2}"
-- expect: (True,True)
-- expect: True
-- expect: (":+",":*","Tag",":%")
-- expect: (Lit 1 :+ Lit 2,(:%) {re = 1, im = 2})
