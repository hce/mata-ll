-- Operators named with a backslash across modules: imported by name with
-- the fixity their module declares, written qualified as one lexeme
-- (`S.\\`, `(S.\\)`, a qualified section), a class method among them, and
-- next to lambdas written tight against them. (F12o)
import SlashOps ((\\), (/\), (\/), Join(..))
import qualified SlashOps as S

main :: IO ()
main = do
  print ([1, 2, 3] \\ [2], [1, 2, 3] S.\\ [3], (S.\\) [1] [1], (S.\\ [1]) [1, 2], ([4, 5] S.\\) [5])
  print (True \/ False /\ False, True S.\/ False S./\ False, (True S.\/ False) S./\ False)
  print (9 S.<\> 2 S.<\> 1, map (\x -> x S.<\> 1) [1, 2], zipWith (S.<\>) [5, 6] [1, 2])
  print (1 \./ 2 \./ (3 :: Int), True \./ False, (S.\./) (4 :: Int) 5, foldr (\x acc -> x \./ acc) (0 :: Int) [1, 2])
