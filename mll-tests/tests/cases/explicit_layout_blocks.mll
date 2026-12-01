-- Every block the layout rule opens — after `where`, `let`, `do` and `of`,
-- in a function, a case alternative, a class, an instance, a GADT and a
-- type family — may be written with `{`, `;` and `}` instead (Haskell 2010
-- section 10.3), and the two forms nest in either direction: an explicit
-- block inside a laid-out one and a laid-out one inside braces. Inside
-- braces a new line means nothing (a block may continue at any column,
-- column 1 included), items may be empty (`{ ; a;; b; }`), a `where {}` and
-- a `let {}` bind nothing, and `then`/`else` may follow a `;`. All of it
-- was a parse error on the `{` (Q88, Q67).

data V

class Shape a where { area :: a -> Int; name :: a -> String; name _ = "shape" }

data Sq = Sq Int

instance Shape Sq where { area (Sq n) = n * n; name _ = "sq" }

data Ci = Ci Int

instance Shape Ci where { area (Ci n) = 3 * n * n }

data E a where { IntE :: Int -> E Int; BoolE :: Bool -> E Bool }

type family Elem c where { Elem [a] = a; Elem (Maybe a) = a }

data R = R { px :: Int, py :: Int } deriving Show

ev :: E a -> a
ev e = case e of { IntE n -> n; BoolE b -> b }

first :: [a] -> Elem [a]
first xs = case xs of { (x : _) -> x; [] -> error "empty" }

noV :: V -> Int
noV v = case v of {}

emptyWhere :: Int -> Int
emptyWhere x = x + 1 where {}

semis :: Int -> Int
semis x = y + z where { ; y = x;; z = 2; }

alts :: Maybe Int -> Int
alts m = case m of { ; Nothing -> 0;; Just n -> n; }

guardLet :: Int -> Int
guardLet x | let { y = x + 1; z = y * 2 }, z > 4 = z
           | otherwise = 0

altGuard :: Int -> Int
altGuard x = case x of { n | let { m = n + 1 }, m > 2 -> m; _ -> 0 }

anyColumn :: Int -> Int
anyColumn x = y + z where {
y = x;
z = 2
}

onNextLine :: Int -> Int
onNextLine x = y
  where
{ y = x + 1 }

mixed :: Int -> Int
mixed x = case x of
  1 -> let { a = 10; b = 20 } in a + b
  2 -> r where { r = q + 1; q = 5 }
  _ -> g x
    where
      g y = case y of { 3 -> h; _ -> 0 }
        where h = 33

altWhere :: Int -> Int
altWhere x = case x of { 1 -> y where { y = 2 }; _ -> z } where { z = 3 }

groups :: Int -> Int
groups x = let { h :: Int -> Int; h y = y + k; infixl 6 +++; (+++) :: Int -> Int -> Int; a +++ b = a + b; k = 3 } in h x +++ 1

inParens :: Int -> Int
inParens x = (case x of { 1 -> 10; _ -> 20 }) + (let { a = 1 } in a)

update :: R -> Maybe R
update r = do { Just r { px = 5 } }

build :: Maybe R
build = do { x <- Just 1; Just R { px = x, py = 2 } }

field :: R -> Int
field r = case r of { R { px = a } -> a }

section :: Maybe Int
section = do { (+ 1) <$> Just 1 }

branches :: Bool -> IO ()
branches c = do { if c then print 1 else print 2; if c; then print 3; else print 4; if c then print 5; else print 6 }

steps :: Int -> IO ()
steps n = do { print n
             ; let m = n + 1
                   o = m + 1
             ; print (m + o)
             ; case m of
                 2 -> do
                   print 22
                   print 23
                 _ -> do { print 0; print 1 }
             ; print 9 }

trailing :: Int -> Int
trailing x = case x of { 1 -> 2; _ -> 3 };

main :: IO ()
main = do {
print (area (Sq 3));
putStrLn (name (Sq 3));
print (area (Ci 2));
putStrLn (name (Ci 2));
print (ev (IntE 4));
print (ev (BoolE True));
print (first [7, 8 :: Int]);
print (emptyWhere 1, let {} in 2);
print (semis 1, alts (Just 5), let { ; a = 1;; b = 2; } in a + b);
print (guardLet 1, guardLet 5, altGuard 1, altGuard 9);
print (anyColumn 1, onNextLine 1);
print (mixed 1, mixed 2, mixed 3);
print (altWhere 1, altWhere 2);
print (groups 1, inParens 1, trailing 1);
print (update (R 1 2));
print build;
print (field (R 7 8), section);
branches True;
branches False;
do { steps 1; steps 2 };
let { a = 1; b = 2 };
print (a + b);
let {};
let { c = 3; };
print c;
let d = 4; in print d;
print [y | let { y = 1 }];
print [ do { e <- [1, 2 :: Int]; [e, e] }, [case 1 :: Int of { 1 -> 5; _ -> 6 }]];
print (do { Just (1 :: Int) }, let { q = 2 :: Int } in q);
case anyColumn 2 of {
4 -> print 44;
_ -> print 0
};
do { print 1; } >> do { print 2 } >> do
  print 3
} where { }
