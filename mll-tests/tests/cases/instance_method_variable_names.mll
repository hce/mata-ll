-- An instance head's type variables and the type variables of a method's
-- own signature are independent names: `instance (Show a, Show b) => Comb
-- (a, b)` under `comb :: Show b => b -> t -> String` has two different
-- `b`s. Read through a dictionary (an existential's hidden instance), the
-- method shows each component with its own dictionary and the extra
-- argument with the method's.
-- Before, the dictionary form keyed the context's `Show b` by the method's
-- `b`: the second component was shown with the first component's
-- dictionary ("attempt to mod a 'string' with a 'number'").

class Comb t where
    comb :: Show b => b -> t -> String
    both :: (Show a, Show b) => a -> b -> t -> String
    both x y t = show x <> "/" <> show y <> "/" <> comb y t

instance (Show a, Show b) => Comb (a, b) where
    comb x (p, q) = show x <> " " <> show p <> " " <> show q

instance (Show a, Show b, Show c) => Comb (a, b, c) where
    comb x (p, q, r) = show x <> " " <> show p <> " " <> show q <> " " <> show r
    both x y (p, q, r) = show (x, y) <> show (r, q, p)

data Two a b = Two a b

instance (Show b, Show a) => Comb (Two a b) where
    comb x (Two p q) = show q <> " " <> show p <> " " <> show x

data AnyC = forall t. Comb t => AnyC t

each :: AnyC -> String
each (AnyC v) = comb True v <> " | " <> both LT [1.5] v

main :: IO ()
main = do
    putStrLn (comb True (1, "s"))
    putStrLn (each (AnyC (1, "s")))
    putStrLn (each (AnyC ("s", [1.5])))
    putStrLn (each (AnyC (Just 1, "t", [LT])))
    putStrLn (each (AnyC (Two "p" 2)))
    putStrLn (each (AnyC (Two (Just "p") (Left 2 :: Either Int String))))
