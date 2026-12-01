-- `import M qualified as X` is `import qualified M as X`: `qualified` may
-- stand after the module name (GHC's ImportQualifiedPost, part of its
-- default language), with an import list or a `hiding` list as before it.
-- The postpositive form was a parse error.

import Data.List qualified as L
import Data.Maybe qualified as M (fromMaybe)
import Data.Maybe qualified as N hiding (fromMaybe)
import qualified Data.List as P

main :: IO ()
main = do
  print (L.intersperse 0 [1, 2])
  print (M.fromMaybe 1 Nothing)
  print (N.isJust (Just 1))
  print (P.intersperse 9 [1, 2])
