-- `\` is a symbol character like any other (Haskell 2010 §2.2), so an
-- operator lexeme is the maximal run of symbol characters and the lambda
-- backslash is the run that is exactly `\`: `\\`, `/\`, `\/`, `<\>`, `.\.`,
-- `\\\` and `-\` are operators — declared with a fixity, defined
-- infix and prefix, used in sections, backticks-free prefix form and as
-- arguments — while `\x`, `\(`, `\_`, `\[` and `\"s"` start lambdas because
-- the next character is no symbol. String escapes are another production
-- and stay as they are. (F12o)
infix 5 \\
infixr 3 /\
infixr 2 \/
infixl 6 <\>
infixl 7 .\.

(\\) :: [Int] -> [Int] -> [Int]
xs \\ ys = filter (\x -> not (elem x ys)) xs

(/\) :: Bool -> Bool -> Bool
a /\ b = a && b

(\/) :: Bool -> Bool -> Bool
(\/) a b = a || b

(<\>) :: Int -> Int -> Int
a <\> b = a - b

(.\.) :: Int -> Int -> Int
a .\. b = a * b

(\\\) :: Int -> Int -> Int
a \\\ b = a - 2 * b

(-\) :: Int -> Int -> Int
a -\ b = b - a

data Lattice = Lattice Bool Bool deriving (Show, Eq)

class Meet a where
  (/.\) :: a -> a -> a
  (\./) :: a -> a -> a
  a \./ b = b /.\ a

instance Meet Lattice where
  Lattice a b /.\ Lattice c d = Lattice (a /\ c) (b \/ d)

applyOp :: (Int -> Int -> Int) -> Int -> Int -> Int
applyOp op a b = a `op` b

firstOf :: [a] -> a
firstOf whole@(x : _) = const x whole
firstOf [] = error "empty"

main :: IO ()
main = do
  print ([1, 2, 3, 4] \\ [2, 4], True /\ False, (\\ [1]) [1, 5])
  print (True \/ False /\ False, (True \/ False) /\ False, (\/) False False)
  print (10 <\> 2 <\> 3, 2 .\. 3 <\> 1, 1 <\> 2 .\. 3, (<\> 1) 5, (2 .\.) 5)
  print (10 \\\ 2, 5 -\ 2, (\\\ 1) 3, (\x -> x) 1 -\ 1, applyOp (\\\) 9 2, applyOp (-\) 9 2)
  print (Lattice True False /.\ Lattice True True, Lattice True False \./ Lattice False False)
  print (map (\x->x*2) [1, 2], (\(a, b) -> a+b) (1, 2), (\_ -> 3) (), (\[x] -> x) [7], (\"s" -> 1) "s")
  print (foldr (\x acc->x:acc) [] [1, 2] \\ [1], zipWith (\\) [[1, 2], [3]] [[2], [3]])
  print ((\ ~(a, _) -> a) (1, 2), (\ !x -> x) 3, (\ (-1) -> 0) (-1), firstOf [4, 5])
  putStrLn ("\\" <> "a\tb" <> "x\
            \y" <> "\"\\\"")
  print ("\\\\" == "\\" <> "\\", "/\\" == "/" <> "\\", "\\x")
