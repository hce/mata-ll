-- Bind hands its continuation the action's RESULT (review Q41): `m >>= f`
-- runs `m` and applies `f` to what it yields, for every spelling of `m`
-- and of `f`. The lines of `main` are the monad laws with effectful, lazy
-- and bottom operands:
--   * left identity, `pure a >>= f` = `f a`: `a` a suspended computation,
--     a constant, a value built through a dictionary, an undefined that is
--     never demanded, a bottom that is; `f` a host import, a user
--     function, a partial application, a composition, a section, a
--     lambda, a constructor, a function-typed variable, a function read
--     from an IORef;
--   * a `pure e` reached through `if`, `case`, `let`, `where`, several
--     clauses and a called function before it meets the bind;
--   * right identity, `m >>= pure` = `m`, and associativity;
--   * the same bind under `=<<`, `fmap`, `<*>`, `liftA2`, `join`, `>>`, a
--     Kleisli composition, `when`/`unless`/`forM_`/`mapM_`/`mapM`/`forM`
--     bodies, a monad-polymorphic function at IO, in ST, in Maybe and in
--     the list monad, and under `try`/`catch`.
import Control.Monad
import Data.IORef

data Box = Box String

data AnyRS = forall a. (Read a, Show a) => AnyRS (a -> a)

viaDict :: (Read a, Show a) => (a -> a) -> String -> String
viaDict f s = show (f (read s))

runRS :: AnyRS -> String -> String
runRS (AnyRS f) s = viaDict f s

greet :: String -> String
greet s = "hello " <> s

label :: Int -> String
label n = if n > 3 then "big" else "small"

emit :: String -> IO ()
emit s = putStrLn ("emit " <> s)

emitTwo :: String -> String -> IO ()
emitTwo a b = putStrLn (a <> "/" <> b)

unbox :: Box -> IO ()
unbox (Box s) = putStrLn ("box " <> s)

ignore :: a -> IO ()
ignore _ = putStrLn "ignored"

choose :: Int -> IO String
choose n = if n > 0 then pure (greet "pos") else pure (greet "neg")

chooseCase :: Maybe Int -> IO String
chooseCase m = case m of
  Just n -> pure (label n)
  Nothing -> return (greet "nothing")

viaLet :: Int -> IO String
viaLet n = let s = label n in pure (s <> "!")

viaWhere :: Int -> IO String
viaWhere n = pure r
  where r = label n <> "?"

multi :: Int -> IO String
multi 0 = pure (greet "zero")
multi n = return (label n)

tick :: IORef Int -> IO Int
tick r = do
  modifyIORef r (+ 1)
  readIORef r

polyBind :: Monad m => m String -> (String -> m ()) -> m ()
polyBind m f = m >>= f

polyPure :: Monad m => String -> (String -> m ()) -> m ()
polyPure s f = pure (greet s) >>= f

kcomp :: Monad m => (a -> m b) -> (b -> m c) -> a -> m c
kcomp f g x = f x >>= g

kleisli :: Int -> IO String
kleisli = kcomp (\n -> pure (n + 1)) (\n -> pure (label n))

stLaw :: Int -> Int
stLaw n = runST (pure (n + 1) >>= stStep)

stStep :: Int -> ST s Int
stStep n = do
  arr <- newSTArray 1 n
  modifySTArray arr 0 (\v -> v * 2)
  readSTArray arr 0

stAssoc :: Int -> Int
stAssoc n = runST ((pure n >>= stStep) >>= stStep)

main :: IO ()
main = do
  putStrLn "-- left identity"
  pure (greet "a") >>= putStrLn
  return (greet "b") >>= putStrLn
  pure (label 5) >>= putStrLn
  pure (show (length [1, 2, 3 :: Int])) >>= putStrLn
  putStrLn =<< pure (greet "c")
  pure (greet "d") >>= emit
  pure (greet "e") >>= emitTwo "two"
  pure (greet "f") >>= (putStrLn . greet)
  pure (greet "g") >>= (\t -> putStrLn t)
  pure (Box (greet "h")) >>= unbox
  pure (greet "i") >>= (unbox . Box)
  (pure $ greet "j") >>= putStrLn
  pure (viaDict (\n -> n + (1 :: Int)) "41") >>= putStrLn
  pure (runRS (AnyRS (\n -> n + (1 :: Int))) "41") >>= putStrLn
  pure (runRS (AnyRS (\b -> not b)) "True") >>= emit
  pure (label 2) >>= (putStrLn . (<> "!"))
  pure (length [greet "n"]) >>= (print . (+ 1))
  pure (greet "just") >>= (print . Just)
  let k = emit
  pure (greet "k") >>= k
  pure (undefined :: String) >>= ignore
  pure (error "never" :: Int) >>= \_ -> putStrLn "lazy lambda"
  r0 <- try (pure (error "boom" :: String) >>= putStrLn)
  putStrLn (either (\_ -> "bottom raised when printed") (\_ -> "no raise") r0)
  putStrLn "-- pure through control flow"
  choose 1 >>= putStrLn
  choose 0 >>= emit
  chooseCase (Just 9) >>= putStrLn
  chooseCase Nothing >>= putStrLn
  viaLet 1 >>= putStrLn
  viaWhere 8 >>= putStrLn
  multi 0 >>= putStrLn
  multi 7 >>= emit
  (if length [(), ()] > 1 then pure (greet "if") else pure "no") >>= putStrLn
  (case lookup (1 :: Int) [(1, greet "case")] of
     Just s -> pure s
     Nothing -> pure "none") >>= putStrLn
  (let s = greet "let" in pure s) >>= putStrLn
  putStrLn "-- right identity"
  r <- newIORef (0 :: Int)
  a <- tick r >>= pure
  b <- tick r >>= return
  print (a, b)
  c <- pure (greet "ri") >>= pure
  putStrLn c
  u <- (pure undefined :: IO Int) >>= pure
  putStrLn "right identity keeps a bottom unforced"
  putStrLn "-- associativity"
  d <- (tick r >>= \x -> pure (x * 10)) >>= \y -> pure (y + 1)
  e <- tick r >>= (\x -> pure (x * 10) >>= \y -> pure (y + 1))
  print (d, e)
  (pure (greet "as") >>= \s -> pure (s <> "1")) >>= putStrLn
  pure (greet "as") >>= (\s -> pure (s <> "2") >>= putStrLn)
  (pure (greet "as") >>= pure) >>= emit
  putStrLn "-- siblings"
  (greet <$> pure "fmap") >>= putStrLn
  fmap greet (pure (greet "fmap2")) >>= putStrLn
  (pure greet <*> pure (greet "ap")) >>= putStrLn
  liftA2 (<>) (pure (greet "l")) (pure (greet "r")) >>= putStrLn
  join (pure (pure (greet "join"))) >>= putStrLn
  join (pure (putStrLn (greet "join2")))
  (pure (greet "then") >> pure (greet "then2")) >>= putStrLn
  kleisli 1 >>= putStrLn
  kleisli 9 >>= emit
  when (length [()] > 0) (pure (greet "when") >>= putStrLn)
  unless (length [()] > 1) (pure (greet "unless") >>= emit)
  forM_ [1, 5] (\n -> pure (label n) >>= putStrLn)
  mapM_ (\n -> pure (label n) >>= emit) [2, 6]
  xs <- mapM (\n -> pure (label n) >>= \s -> pure (s <> "!")) [3, 4]
  print xs
  ys <- forM [1, 2 :: Int] (\n -> pure (n * 2) >>= pure)
  print ys
  void (pure (greet "void")) >>= \_ -> putStrLn "void"
  polyBind (pure (greet "poly")) putStrLn
  polyPure "poly2" emit
  print (stLaw 4)
  print (stAssoc 3)
  print (pure (greet "maybe") >>= Just)
  print (pure 3 >>= \n -> [n, n + 1 :: Int])
  s <- try (pure (greet "try") >>= putStrLn)
  putStrLn (either (\_ -> "left") (\_ -> "right") s)
  catch (pure (greet "catch") >>= putStrLn) (\_ -> putStrLn "handler")
  ref <- newIORef putStrLn
  f <- readIORef ref
  pure (greet "ref") >>= f
  pure (greet "last") >>= putStrLn
