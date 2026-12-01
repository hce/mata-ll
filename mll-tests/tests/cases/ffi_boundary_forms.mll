-- The FFI boundary honours every signature it accepts: a type has one form
-- at the boundary, the same at every depth, under every call form and on
-- both hosts, and the typechecker accepts a signature by the function the
-- code generator converts it with (review U10, U11, U12, Q25, Q37, Q64,
-- Q65, Q68, Q69). One line per cell; the label names the review item.
--   Q25  an import with a written quantifier is the import without it
--   Q64  a `path:method` host name is the same call under every form
--   Q37  a `:method` result is decoded by its declared type, pure or IO
--   Q65  a newtype is its field: over a list, a scalar, a Maybe (an
--        optional parameter), a function (a callback), another newtype,
--        and inside a record — out and back in
--   Q68  a recursive type crosses at every depth: a record through a
--        newtype over a list and through a Maybe, two records through each
--        other and a map; a host table that contains itself is an error
--   Q69  a host array with a hole is refused, naming the first hole's
--        index, unless the element type has a nil form
--   U12  a nil-formed list element keeps its place, trailing ones too; a
--        nil-formed map value or Maybe payload is refused, not dropped
--   U10  the threaded state crosses untouched whatever type it is used at;
--        a callback's other type variable crosses by the type of the use
-- The host is a chunk compiled with the standard `load`; its functions are
-- called as methods of the table it returns, and the `path:method` cells
-- reach an object it leaves in package.loaded. Not GHC-twinnable (FFI
-- declarations), so the case asserts its own output on both hosts. The
-- export side of the same rules and every rejection are pinned in
-- run_mll/ffi.rs and run_mll/compile_errors.rs.

newtype Host = Host LuaUserData
newtype Words = Words [String]
newtype Count = Count Int
newtype Opt = Opt (Maybe Int)
newtype Cb = Cb (Int -> Int)
newtype Wrap a = Wrap [a]
newtype Layers = Layers (Wrap (Maybe Int))
newtype Forest = Forest [Tree]

data Tree = Tree { tLabel as "label" :: String, tKids as "kids" :: Forest, tUp as "up" :: Maybe Tree }
    deriving (LuaDict)

data Node = Node { nName as "name" :: String, nEdges as "edges" :: HashMap String Edge }
    deriving (LuaDict)

data Edge = Edge { eWeight as "weight" :: Number, eTo as "to" :: Maybe Node }
    deriving (LuaDict)

data Doc = Doc { dWords as "words" :: Words, dCount as "count" :: Count, dOpt as "opt" :: Opt }
    deriving (LuaDict)

chunk :: String -> LuaPure "load" LuaUserData
boot :: LuaUserData -> LuaPure "pcall" (Bool, Host)
hasText :: String -> String -> Int -> Bool -> LuaPure "string.find" (Maybe Int)

sinQ :: forall s. Number -> LuaPure "math.sin" Number
repQ :: forall a b. String -> Int -> LuaPure "string.rep" String
foldQ :: forall acc. Host -> Int -> (Int -> acc -> acc) -> acc -> LuaPure ":fold" acc

greetPure :: String -> LuaPure "package.loaded.mll_ffi_boundary_forms.obj:greet" String
greetIO :: String -> LuaIO "package.loaded.mll_ffi_boundary_forms.obj:greet" String
greetTry :: String -> LuaTry "package.loaded.mll_ffi_boundary_forms.obj:greet" (Either String String)
greetCatch :: String -> LuaCatch "package.loaded.mll_ffi_boundary_forms.obj:greet" (Either String String)
greetIOCatch :: String -> LuaIOCatch "package.loaded.mll_ffi_boundary_forms.obj:greet" (Either String String)
failCatch :: String -> LuaCatch "package.loaded.mll_ffi_boundary_forms.obj:fail" (Either String String)
failIOCatch :: String -> LuaIOCatch "package.loaded.mll_ffi_boundary_forms.obj:fail" (Either String String)
uptoIter :: Int -> LuaIterator "package.loaded.mll_ffi_boundary_forms.obj:upto" [Int]
partsCatch :: String -> LuaCatch "package.loaded.mll_ffi_boundary_forms.obj:parts" (Either String (String, [Int]))

linesPure :: Host -> LuaPure ":lines" [String]
linesIO :: Host -> LuaIO ":lines" [String]
pairPure :: Host -> LuaPure ":pair" (String, [Int])
pairIO :: Host -> LuaIO ":pair" (String, [Int])
maybePure :: Host -> Int -> LuaPure ":maybe" (Maybe [Int])
maybeIO :: Host -> Int -> LuaIO ":maybe" (Maybe [Int])
treePure :: Host -> String -> LuaPure ":make" Tree
treeIO :: Host -> String -> LuaIO ":make" Tree

formWords :: Host -> Words -> LuaPure ":form" String
echoWords :: Host -> Words -> LuaPure ":echo" Words
makeWords :: Host -> String -> LuaPure ":make" Words
formCount :: Host -> Count -> LuaPure ":form" String
argsOpt :: Host -> Opt -> LuaPure ":args" String
callCb :: Host -> Cb -> Int -> LuaPure ":call" Int
formLayers :: Host -> Layers -> LuaPure ":form" String
echoLayers :: Host -> Layers -> LuaPure ":echo" Layers
formDoc :: Host -> Doc -> LuaPure ":form" String
echoDoc :: Host -> Doc -> LuaPure ":echo" Doc
echoWordLists :: Host -> [Words] -> LuaPure ":echo" [Words]

formTree :: Host -> Tree -> LuaPure ":form" String
echoTree :: Host -> Tree -> LuaPure ":echo" Tree
echoTrees :: Host -> HashMap String [Tree] -> LuaPure ":echo" (HashMap String [Tree])
cyclicTree :: Host -> LuaIO ":cyclic" Tree
sharedTree :: Host -> LuaIO ":shared" Tree
badTree :: Host -> String -> LuaIO ":make" Tree
formNode :: Host -> Node -> LuaPure ":form" String
echoNode :: Host -> Node -> LuaPure ":echo" Node

makeInts :: Host -> String -> LuaIO ":make" [Int]
makePairs :: Host -> String -> LuaIO ":make" [(String, [Int])]
makeHandles :: Host -> String -> LuaIO ":make" [LuaUserData]
makeHoles :: Host -> String -> LuaIO ":make" [Maybe Int]
stepsInts :: Host -> String -> LuaIterator ":steps" [[Int]]

formHoles :: Host -> [Maybe Int] -> LuaPure ":form" String
echoHoles :: Host -> [Maybe Int] -> LuaPure ":echo" [Maybe Int]
echoUnits :: Host -> [()] -> LuaPure ":echo" [()]
echoNested :: Host -> [Maybe (Maybe Int)] -> LuaPure ":echo" [Maybe (Maybe Int)]
echoMapMaybe :: Host -> HashMap String (Maybe Int) -> LuaPure ":echo" (HashMap String (Maybe Int))
makeMapMaybe :: Host -> String -> LuaPure ":make" (HashMap String (Maybe Int))
makeNested :: Host -> String -> LuaPure ":make" (Maybe (Maybe Int))

fold :: Host -> Int -> (Int -> acc -> acc) -> acc -> LuaPure ":fold" acc
foldIO :: Host -> Int -> (Int -> acc -> LuaIO s acc) -> acc -> LuaIO ":fold" acc
eachOf :: Host -> String -> (row -> acc -> acc) -> acc -> LuaPure ":eachOf" acc

hostSource :: String
hostSource = mconcat
    [ "local function d(x) "
    , "if type(x) ~= 'table' then return tostring(x) end "
    , "if getmetatable(x) ~= nil then return '<tagged>' end "
    , "local ks = {} for k in pairs(x) do ks[#ks + 1] = k end "
    , "table.sort(ks, function(a, b) return tostring(a) < tostring(b) end) "
    , "local ps = {} for i = 1, #ks do ps[i] = tostring(ks[i]) .. '=' .. d(x[ks[i]]) end "
    , "return '{' .. table.concat(ps, ',') .. '}' end "
    , "local ld = loadstring or load "
    , "local H = {} "
    , "function H:form(v) return d(v) end "
    , "function H:args(...) return select('#', ...) .. ':' .. d((...)) end "
    , "function H:make(src) return ld('return ' .. src)() end "
    , "function H:echo(v) return v end "
    , "function H:call(f, n) return f(n) end "
    , "function H:lines() return {'a', 'b'} end "
    , "function H:pair() return 'p', {1, 2} end "
    , "function H:maybe(n) if n > 0 then return {n} end return nil end "
    , "function H:cyclic() local t = {label = 'c', kids = {}} t.kids[1] = {label = 'd', kids = {t}} return t end "
    , "function H:shared() local s = {label = 's', kids = {}} return {label = 'r', kids = {s, s}, up = s} end "
    , "function H:fold(n, f, acc) for i = 1, n do acc = f(i, acc) end return acc end "
    , "function H:eachOf(src, f, acc) local items = ld('return ' .. src)() "
    , "for i = 1, #items do acc = f(items[i], acc) end return acc end "
    , "function H:steps(src) local items, i = ld('return ' .. src)(), 0 "
    , "return function() i = i + 1 return items[i] end end "
    , "local obj = {name = 'obj'} "
    , "function obj:greet(s) return self.name .. ':' .. s end "
    , "function obj:fail(s) error('no ' .. s, 0) end "
    , "function obj:parts(s) return self.name .. s, {#s, #self.name} end "
    , "function obj:upto(n) local i = 0 return function() i = i + 1 if i <= n then return i * #self.name end end end "
    , "package.loaded.mll_ffi_boundary_forms = {obj = obj} "
    , "return H"
    ]

unWords :: Words -> [String]
unWords (Words ws) = ws

unCount :: Count -> Int
unCount (Count n) = n

unOpt :: Opt -> Maybe Int
unOpt (Opt m) = m

unLayers :: Layers -> [Maybe Int]
unLayers (Layers (Wrap xs)) = xs

showTree :: Tree -> String
showTree t = case tKids t of
    Forest ks -> tLabel t <> up (tUp t) <> "(" <> foldr (\k rest -> showTree k <> rest) "" ks <> ")"

up :: Maybe Tree -> String
up (Just u) = "^" <> tLabel u
up Nothing = ""

showNode :: Node -> String
showNode n = nName n <> show (map showEdge (hmToList (nEdges n)))

showEdge :: (String, Edge) -> String
showEdge (k, e) = k <> "/" <> show (eWeight e) <> "/" <> to (eTo e)

to :: Maybe Node -> String
to (Just n) = showNode n
to Nothing = "-"

showDoc :: Doc -> String
showDoc doc = show (unWords (dWords doc)) <> "/" <> show (unCount (dCount doc)) <> "/" <> show (unOpt (dOpt doc))

leaf :: String -> Tree
leaf s = Tree s (Forest []) Nothing

grove :: Int -> Tree
grove n = Tree "root" (Forest [leaf "a", Tree "b" (Forest [Tree ("c" <> show n) (Forest [leaf "d"]) (Just (leaf "u"))]) Nothing]) Nothing

net :: Int -> Node
net n = Node "a" (hmFromList [("e", Edge 1.5 (Just (Node ("b" <> show n) (hmFromList [("f", Edge 2.5 Nothing)]))))])

right :: Either String a -> a
right (Right x) = x
right (Left m) = error ("unexpected Left: " <> m)

mentions :: String -> String -> Either String a -> String
mentions needle found (Left m) = case hasText m needle 1 True of
    Just _ -> found
    Nothing -> m
mentions _ _ (Right _) = "unexpected Right"

check :: String -> String -> String -> IO ()
check label actual expected = do
    putStrLn (label <> ": " <> actual)
    assert (actual == expected) (label <> ": expected " <> expected <> ", got " <> actual)

main :: IO ()
main = do
    let host = snd (boot (chunk hostSource))
    let one = length [host]
    let two = one + one

    check "Q25 forall s: called with its argument" (show (sinQ 0.0 < 1.0)) "True"
    check "Q25 forall a b: two arguments" (repQ "ab" two) "abab"
    check "Q25 forall acc: the quantified state" (show (foldQ host two (\i acc -> i : acc) [])) "[2,1]"

    check "Q64 path:method LuaPure" (greetPure "p") "obj:p"
    viaIO <- greetIO "i"
    check "Q64 path:method LuaIO" viaIO "obj:i"
    viaTry <- greetTry "t"
    check "Q64 path:method LuaTry" (right viaTry) "obj:t"
    check "Q64 path:method LuaCatch" (right (greetCatch "c")) "obj:c"
    viaIOCatch <- greetIOCatch "ic"
    check "Q64 path:method LuaIOCatch" (right viaIOCatch) "obj:ic"
    check "Q64 path:method LuaCatch, the method raises" (mentions "no x" "left" (failCatch "x")) "left"
    failedIO <- failIOCatch "y"
    check "Q64 path:method LuaIOCatch, the method raises" (mentions "no y" "left" failedIO) "left"
    check "Q64 path:method LuaIterator" (show (uptoIter two)) "[3,6]"
    check "Q64 path:method LuaCatch, a tuple result" (show (right (partsCatch "xy"))) "(\"objxy\",[2,3])"

    check "Q37 :method LuaPure [String]" (show (linesPure host)) "[\"a\",\"b\"]"
    linesViaIO <- linesIO host
    check "Q37 :method LuaIO [String]" (show linesViaIO) "[\"a\",\"b\"]"
    check "Q37 :method LuaPure (String, [Int])" (show (pairPure host)) "(\"p\",[1,2])"
    pairViaIO <- pairIO host
    check "Q37 :method LuaIO (String, [Int])" (show pairViaIO) "(\"p\",[1,2])"
    check "Q37 :method LuaPure Maybe [Int]" (show (maybePure host two) <> show (maybePure host 0)) "Just [2]Nothing"
    maybeViaIO <- maybeIO host two
    check "Q37 :method LuaIO Maybe [Int]" (show maybeViaIO) "Just [2]"
    check "Q37 :method LuaPure a record" (showTree (treePure host "{label='r',kids={{label='k',kids={}}}}")) "r(k())"
    treeViaIO <- treeIO host "{label='r',kids={{label='k',kids={}}}}"
    check "Q37 :method LuaIO a record" (showTree treeViaIO) "r(k())"

    check "Q65 newtype over a list, out" (formWords host (Words (map show [one, two]))) "{1=1,2=2}"
    check "Q65 newtype over a list, out, empty" (formWords host (Words (filter (\w -> w == "x") ["y"]))) "{}"
    check "Q65 newtype over a list, in" (show (unWords (makeWords host "{'w1','w2'}"))) "[\"w1\",\"w2\"]"
    check "Q65 newtype over a list, echo" (show (unWords (echoWords host (Words (map show [one, two]))))) "[\"1\",\"2\"]"
    check "Q65 newtype over a scalar" (formCount host (Count two)) "2"
    check "Q65 newtype over Maybe: an optional parameter, present" (argsOpt host (Opt (Just two))) "1:2"
    check "Q65 newtype over Maybe: an optional parameter, left out" (argsOpt host (Opt Nothing)) "0:nil"
    check "Q65 newtype over a function: a callback" (show (callCb host (Cb (\x -> x * two)) 21)) "42"
    check "Q65 newtype over a newtype, out" (formLayers host (Layers (Wrap [Just one, Nothing, Nothing]))) "{1=1,n=3}"
    check "Q65 newtype over a newtype, echo" (show (unLayers (echoLayers host (Layers (Wrap [Just one, Nothing, Nothing]))))) "[Just 1,Nothing,Nothing]"
    check "Q65 newtypes in record fields, out" (formDoc host (Doc (Words (map show [one])) (Count two) (Opt Nothing))) "{count=2,words={1=1}}"
    check "Q65 newtypes in record fields, echo" (showDoc (echoDoc host (Doc (Words (map show [one])) (Count two) (Opt (Just one))))) "[\"1\"]/2/Just 1"
    check "Q65 newtype as a list element, echo" (show (map unWords (echoWordLists host [Words (map show [one]), Words []]))) "[[\"1\"],[]]"

    check "Q68 recursive record, out" (formTree host (grove one)) "{kids={1={kids={},label=a},2={kids={1={kids={1={kids={},label=d}},label=c1,up={kids={},label=u}}},label=b}},label=root}"
    check "Q68 recursive record, echo" (showTree (echoTree host (grove one))) "root(a()b(c1^u(d())))"
    check "Q68 recursive record under a map and a list, echo" (show (map (\(k, ts) -> (k, map showTree ts)) (hmToList (echoTrees host (hmFromList [("g", [grove two, leaf "l"])]))))) "[(\"g\",[\"root(a()b(c2^u(d())))\",\"l()\"])]"
    check "Q68 recursive record, in, three levels" (showTree (treePure host "{label='a',kids={{label='b',kids={{label='c',kids={}}}}}}")) "a(b(c()))"
    cyclic <- try (cyclicTree host)
    check "Q68 a host table that contains itself" (mentions "the table contains itself" "refused" cyclic) "refused"
    shared <- sharedTree host
    check "Q68 a host table met twice is no cycle" (showTree shared) "r^s(s()s())"
    deepBad <- try (badTree host "{label='a',kids={{label='b',kids={{label=5,kids={}}}}}}")
    check "Q68 a wrong field at the third level" (mentions "declared String but the host returned the number 5 (field 'label' of record Tree" "refused" deepBad) "refused"
    check "Q68 two records through each other, out" (formNode host (net one)) "{edges={e={to={edges={f={weight=2.5}},name=b1},weight=1.5}},name=a}"
    check "Q68 two records through each other, echo" (showNode (echoNode host (net one))) "a[\"e/1.5/b1[\\\"f/2.5/-\\\"]\"]"

    whole <- makeInts host "{1, 2, 3}"
    check "Q69 a sequence" (show whole) "[1,2,3]"
    none <- makeInts host "{}"
    check "Q69 the empty array" (show none) "[]"
    holeInts <- try (makeInts host "{1, nil, 3}")
    check "Q69 [Int] with a hole" (mentions "the array has no value at index 2 but holds one after it" "refused" holeInts) "refused"
    holePairs <- try (makePairs host "{{'x',{}},nil,{'z',{}}}")
    check "Q69 [(String, [Int])] with a hole" (mentions "the array has no value at index 2 but holds one after it" "refused" holePairs) "refused"
    holeHandles <- try (makeHandles host "{{}, {}, nil, nil, {}}")
    check "Q69 [LuaUserData] with a hole" (mentions "the array has no value at index 3 but holds one after it" "refused" holeHandles) "refused"
    holeKeys <- try (makeInts host "{[1]=1,[2]=2,[4]=4}")
    check "Q69 [Int] with a key past a hole" (mentions "the array has no value at index 3 but holds one after it" "refused" holeKeys) "refused"
    holeFirst <- try (makeInts host "{nil, 2}")
    check "Q69 [Int] with a hole at 1" (mentions "the array has no value at index 1 but holds one after it" "refused" holeFirst) "refused"
    holeStep <- try (putStrLn (show (stepsInts host "{{1},{2,nil,4}}")))
    check "Q69 an iterator step's [Int] with a hole" (mentions "the array has no value at index 2 but holds one after it" "refused" holeStep) "refused"
    sparse <- makeHoles host "{1, nil, 3}"
    check "Q69 [Maybe Int]: a nil is an element" (show sparse) "[Just 1,Nothing,Just 3]"
    counted <- makeHoles host "{n=4,1,nil,3}"
    check "Q69 [Maybe Int]: the array says its length in n" (show counted) "[Just 1,Nothing,Just 3,Nothing]"
    countedEmpty <- makeHoles host "{n=2}"
    check "Q69 [Maybe Int]: n alone" (show countedEmpty) "[Nothing,Nothing]"

    check "U12 [Maybe Int] out: its length in n" (formHoles host [Nothing, Just one, Nothing]) "{2=1,n=3}"
    check "U12 [Maybe Int] echo, trailing Nothing" (show (echoHoles host [Just one, Nothing])) "[Just 1,Nothing]"
    check "U12 [Maybe Int] echo, only Nothing" (show (echoHoles host (map (\_ -> Nothing) [one, two]))) "[Nothing,Nothing]"
    check "U12 [()] echo" (show (length (echoUnits host (map (\_ -> ()) [one, two, 3])))) "3"
    check "U12 Maybe (Maybe Int) in: nil and a value" (show (makeNested host "nil") <> show (makeNested host "5")) "NothingJust (Just 5)"
    check "U12 [Maybe (Maybe Int)] echo, every Just full" (show (echoNested host [Just (Just one), Nothing])) "[Just (Just 1),Nothing]"
    justNothing <- try (putStrLn (show (echoNested host [Just (Just one), Just Nothing])))
    check "U12 Just Nothing as an element" (mentions "a value of type Maybe (Maybe Int) cannot cross to Lua" "refused" justNothing) "refused"
    check "U12 HashMap String (Maybe Int) in" (show (hmToList (makeMapMaybe host "{a=1}"))) "[(\"a\",Just 1)]"
    check "U12 HashMap String (Maybe Int) echo, every value present" (show (hmToList (echoMapMaybe host (hmFromList [("a", Just one)])))) "[(\"a\",Just 1)]"
    nilEntry <- try (putStrLn (show (hmSize (echoMapMaybe host (hmFromList [("a", Nothing), ("b", Just one)])))))
    check "U12 a map entry holding Nothing" (mentions "the entry at key the string \"a\" holds a value whose Lua form is nil" "refused" nilEntry) "refused"

    check "U10 state Just Nothing, no step" (show (fold host 0 (\_ acc -> acc) (Just (Nothing :: Maybe Int)))) "Just Nothing"
    check "U10 state Just Nothing, from the callback" (show (fold host two (\_ _ -> Just Nothing) (Just (Just one)))) "Just Nothing"
    check "U10 state a lazy tuple, never forced whole" (show (fst (fold host two (\i (a, b) -> (a + i, b)) (0, error "the state's second component was forced" :: Int)))) "3"
    check "U10 state a list" (show (fold host two (\i acc -> i : acc) [])) "[2,1]"
    check "U10 state a function" (show ((fold host two (\i f -> \x -> f x + i) (\x -> x * two)) 5)) "13"
    viaFoldIO <- foldIO host two (\i acc -> pure (acc <> show i)) "s"
    check "U10 state under LuaIO" viaFoldIO "s12"
    check "U10 a callback variable used at a record" (eachOf host "{{label='x',kids={{label='y',kids={}}}}}" (\t acc -> acc <> showTree t) "") "x(y())"
    check "U10 a callback variable used at Maybe Int" (eachOf host "{1, 2}" (\m acc -> acc <> show (m :: Maybe Int)) "") "Just 1Just 2"
    check "U10 a callback variable used at [String]" (eachOf host "{{'a'},{}}" (\ws acc -> acc <> show (ws :: [String])) "") "[\"a\"][]"
