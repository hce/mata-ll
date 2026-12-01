//! Compile-and-run behavior tests: programs whose runtime output/behavior
//! is asserted in-process (laziness, shadowing, show rendering, layout, ...).

use super::*;

// Regression test: x <- return val must unwrap the thunk (was a known bug)
#[test]
fn bind_return_unwraps_value() {
    let source = r#"
main :: IO ()
main = do
    x <- return (10 :: Int)
    assert (x == 10) "bind return"
    putStrLn "ok"
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("bind_return").exec()
        .expect("x <- return val should bind x to the value");
}

// Runtime error tests: these should compile but fail at runtime
#[test]
fn undefined_errors_when_forced() {
    // `x` carries a concrete type annotation. Without one, `print x` leaves the
    // element type of `x = undefined` unconstrained, which is a genuine ambiguous
    // type (GHC rejects `let x = undefined; print x` for the same reason); the
    // ambiguity check now flags it at compile time. The purpose of this test —
    // that a forced `undefined` raises `Prelude.undefined` at runtime — is
    // unchanged by pinning the type.
    let source = r#"
main :: IO ()
main = do
    let x = undefined :: Int
    print x
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("undefined should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    match lua.load(&lua_code).set_name("undefined_forced").exec() {
        Err(e) => {
            let msg = format!("{}", e);
            assert!(msg.contains("Prelude.undefined"),
                "Expected 'Prelude.undefined' error, got: {}", msg);
        }
        Ok(()) => panic!("Expected runtime error when forcing undefined"),
    }
}

// Every .mll under experiments/ compiles. (The former skip list — files
// that "need a large stack" — predates the harness compiling on the
// compiler's calibrated stack; nothing is skipped now.)
#[test]
fn examples_compile() {
    let lib_path = Path::new("../lib");
    let examples_dir = Path::new("../experiments");

    let mut failures = Vec::new();
    for entry in std::fs::read_dir(examples_dir).expect("Cannot read experiments/") {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "mll") {
            continue;
        }
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));
        let source_dir = path.parent().unwrap_or(Path::new("."));
        match compile(&source, source_dir, &[lib_path]) {
            Ok(_) => {}
            Err(e) => failures.push(format!("{}: {}", stem, e)),
        }
    }
    if !failures.is_empty() {
        panic!("Examples failed to compile:\n{}", failures.join("\n"));
    }
}

// The curated showcases in examples/ must all compile. Some pull in the
// contrib library (atdg.mll uses Lz4/Hex), so the lib path carries both
// ../lib and ../contrib; the others ignore the extra path harmlessly.
#[test]
fn examples_curated_compile() {
    let lib = Path::new("../lib");
    let contrib = Path::new("../contrib");
    let examples_dir = Path::new("../examples");

    let mut failures = Vec::new();
    for entry in std::fs::read_dir(examples_dir).expect("Cannot read examples/") {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "mll") {
            continue;
        }
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));
        let source_dir = path.parent().unwrap_or(Path::new("."));
        if let Err(e) = compile(&source, source_dir, &[lib, contrib]) {
            failures.push(format!("{}: {}", stem, e));
        }
    }
    if !failures.is_empty() {
        panic!("Curated examples failed to compile:\n{}", failures.join("\n"));
    }
}

// Regression: a nullary constructor used as an argument of another pattern
// (e.g. `Box R n`, or the nested `T R (T R a x b) y c` in a red-black tree's
// balance) must parse. Previously the pattern-atom predicate omitted
// UpperIdent, so such arguments were rejected at parse time.
#[test]
fn nullary_constructor_as_pattern_argument() {
    let source = r#"
data Color = R | B
data Box = Box Color Int

unwrap :: Box -> Int
unwrap (Box R n) = n
unwrap (Box B n) = 0 - n

main :: IO ()
main = do
  print (unwrap (Box R 5))
  print (unwrap (Box B 5))
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("nullary constructor as pattern arg should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("nullary_con_arg").exec()
        .expect("should run without error");
}

// Regression: a record field constructed from a non-cheap expression is stored
// as a thunk; projecting it in a strict (arithmetic) context must force it.
// Previously the accessor inlined to `v[idx]` without __force, so the thunk
// (a Lua table) reached arithmetic -> "arithmetic on a table value".
#[test]
fn record_field_projection_is_forced() {
    let source = r#"
data V = V { va :: Number, vb :: Number }

scaleV :: Number -> V -> V
scaleV s v = V (s * va v) (s * vb v)

dot :: V -> Number
dot v = va v * vb v

main :: IO ()
main = print (dot (scaleV 2.0 (V 5.0 7.0)))
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("record_field_force").exec()
        .expect("projecting a thunk-valued field in arithmetic should force it");
}

// Layout: a function whose first argument is on the next line (no same-line
// argument) is consumed as an application. Previously the cross-line
// continuation required at least one same-line arg, so this failed inside
// parenthesized multi-line constructor application.
#[test]
fn first_argument_on_next_line() {
    let source = r#"
data T = L Int | N T T

deep :: T
deep = N (N (L 1)
            (L 2))
         (L 3)

size :: T -> Int
size (L _) = 1
size (N a b) = size a + size b

main :: IO ()
main = assert (size deep == 3) "function with first arg on next line"
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("first arg on next line should parse")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("first_arg_next_line").exec()
        .expect("should run");
}

// Layout: a multi-line application-argument continuation indented past the
// enclosing block (but not necessarily past the function column) is now
// accepted, matching Haskell. Previously it required indentation past the
// function and was rejected as "Unexpected token at top level".
#[test]
fn shallow_multiline_continuation() {
    let source = r#"
import Data.List (foldl')

total :: Int
total = foldl' (\a b -> a + b) 0
  [1, 2, 3, 4, 5]

main :: IO ()
main = print total
"#;
    let lib_path = Path::new("../lib");
    let lua_code = compile(source, Path::new("."), &[lib_path])
        .expect("shallow multi-line continuation should parse");
    let lua = mlua::Lua::new();
    lua.load(&lua_code.lua_code).set_name("shallow_cont").exec()
        .expect("should run");
}

// Regression: a self-referential lazy value bound in a `where` clause, an
// expression `let`, or a do-block `let` must close over itself. Two bugs
// combined here:
//   1. Codegen emitted `local x = __thunk(... x ...)`, but a Lua local is not
//      in scope within its own initializer, so the inner `x` resolved to a nil
//      global. The classic `fib = [1,1] ++ zipWith (+) fib (drop 1 fib)`
//      collapsed to `[1,1]`, so `fib !! 11` read as 1 instead of 144. Fixed by
//      forward-declaring the name (`local x`) before assigning it.
//   2. The typechecker treated `let`/do-`let` as sequential (let*), rejecting
//      self- and forward-references ("Unbound variable: fib"). Fixed by
//      inferring let groups as mutually recursive (pre-register fresh vars,
//      then generalize) — like `where`/top-level, but keeping let-polymorphism.
#[test]
fn recursive_lazy_value_in_where_let_and_do() {
    let source = r#"
fibTop :: [Int]
fibTop = [1, 1] ++ zipWith (+) fibTop (drop 1 fibTop)

nthWhere :: Int -> Int
nthWhere k = fib !! k
  where
    fib = [1, 1] ++ zipWith (+) fib (drop 1 fib)

nthLet :: Int -> Int
nthLet k =
  let fib = [1, 1] ++ zipWith (+) fib (drop 1 fib)
  in fib !! k

-- mutually recursive let bindings
isEven :: Int -> Bool
isEven n =
  let ev = \m -> if m == 0 then True else od (m - 1)
      od = \m -> if m == 0 then False else ev (m - 1)
  in ev n

-- let-polymorphism must survive the recursive-let change
polyPair :: (Int, Bool)
polyPair = let idf = \x -> x in (idf 5, idf True)

main :: IO ()
main = do
  let fibDo = [1, 1] ++ zipWith (+) fibDo (drop 1 fibDo)
  assert (fibTop !! 11 == 144) "top-level recursive list (12th fib)"
  assert (nthWhere 11 == 144) "where-bound recursive list (12th fib)"
  assert (nthWhere 12 == 233) "where-bound recursive list (13th fib)"
  assert (nthLet 11 == 144) "let-bound recursive list (12th fib)"
  assert (nthLet 12 == 233) "let-bound recursive list (13th fib)"
  assert (fibDo !! 11 == 144) "do-block let recursive list (12th fib)"
  assert (isEven 10) "mutually recursive let"
  assert (polyPair == (5, True)) "let-polymorphism preserved"
"#;
    let lib_path = Path::new("../lib");
    let lua_code = compile(source, Path::new("."), &[lib_path])
        .expect("recursive lazy where/let values should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("recursive_lazy_value").exec()
        .expect("recursive lazy where/let/do bindings should evaluate correctly");
}

// Regression: non-strict argument passing must keep lazy code productive.
// A user's prime sieve (a self-referential list filtered via a comprehension)
// diverged because several strict shortcuts leaked into lazy positions:
//   - a one-level function call passed as an argument (concatMap's recursion,
//     list comprehensions desugar to concatMap) was evaluated eagerly;
//   - `x : rest` force-evaluated a variable tail, collapsing the spine;
//   - lambda parameters were emitted bare and broke when a higher-order call
//     passed a thunk;
//   - a recursive call inside a guard was missed by the strictness analysis,
//     marking the parameter concrete while the call site thunked it.
// Each is exercised below. (Calls to inlinable helpers like makeAdder stay
// eager, so this must not regress arithmetic-heavy code.)
#[test]
fn lazy_arguments_and_infinite_lists() {
    let source = r#"
-- infinite list comprehension (desugars to concatMap) must stream
evens :: [Int]
evens = [x | x <- [1..], x `mod` 2 == 0]

-- a recursive call passed as a function argument must stay lazy
consit :: a -> [a] -> [a]
consit x rest = x : rest

countFrom :: Int -> [Int]
countFrom n = consit n (countFrom (n + 1))

-- foldr building a list: cons whose tail is a variable
copyList :: [Int] -> [Int]
copyList = foldr (\x acc -> x : acc) []

-- guard recursion with a thunked argument (the param is used strictly)
digitalRoot :: Int -> Int
digitalRoot n
  | n < 10    = n
  | otherwise = digitalRoot (digitSum n)
  where
    digitSum 0 = 0
    digitSum m = m `mod` 10 + digitSum (m `div` 10)

-- higher-order: a lambda param may arrive as a thunk and must be forced
makeAdder :: Int -> Int -> Int
makeAdder n = \x -> x + n

applyTwice :: (a -> a) -> a -> a
applyTwice f x = f (f x)

main :: IO ()
main = do
  assert (take 5 evens == [2, 4, 6, 8, 10]) "infinite list comprehension streams"
  assert (take 4 (countFrom 1) == [1, 2, 3, 4]) "recursive call as argument stays lazy"
  assert (copyList [1, 2, 3] == [1, 2, 3]) "foldr cons over a variable tail"
  assert (digitalRoot 493 == 7) "guard recursion with a thunked argument"
  assert (applyTwice (makeAdder 3) 0 == 6) "higher-order lambda param is forced"
"#;
    let lib_path = Path::new("../lib");
    let lua_code = compile(source, Path::new("."), &[lib_path])
        .expect("lazy-argument program should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("lazy_arguments_and_infinite_lists").exec()
        .expect("lazy arguments and infinite lists should evaluate correctly");
}

// Prelude takeWhile / dropWhile, including the lazy case over an infinite list
// (takeWhile must stop without forcing the whole spine).
#[test]
fn prelude_take_while_drop_while() {
    let source = r#"
main :: IO ()
main = do
  assert (takeWhile (\x -> x < 4) [1, 2, 3, 4, 5] == [1, 2, 3]) "takeWhile finite"
  assert (takeWhile (\x -> x < 4) [1 ..] == [1, 2, 3]) "takeWhile infinite"
  assert (takeWhile (\x -> x < 10) [1, 2, 3] == [1, 2, 3]) "takeWhile exhausts"
  assert (takeWhile (\x -> x > 9) [1, 2, 3] == ([] :: [Int])) "takeWhile none"
  assert (dropWhile (\x -> x < 3) [1, 2, 3, 4, 5] == [3, 4, 5]) "dropWhile finite"
  assert (dropWhile (\x -> x > 9) [1, 2, 3] == [1, 2, 3]) "dropWhile none"
"#;
    let lib_path = Path::new("../lib");
    let lua_code = compile(source, Path::new("."), &[lib_path])
        .expect("takeWhile/dropWhile program should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("prelude_take_while_drop_while").exec()
        .expect("takeWhile/dropWhile should evaluate correctly");
}

// Regression: a locally-bound name (function parameter, case-pattern var, or
// let-bound var) must shadow a same-named top-level/prelude function. The
// monomorphizer's specialization paths and the codegen Let/Case arms used to
// ignore locals, so e.g. `f elem = elem + 1` resolved `elem` to the prelude
// function instead of the parameter ("arithmetic on a function value").
#[test]
fn local_binding_shadows_prelude_function() {
    let source = r#"
-- parameter named like a prelude function (multi-clause, not inlined)
fParam :: Int -> Int
fParam 0 = 0
fParam elem = elem + 1

-- case-pattern variable named like a prelude function
fCase :: Maybe Int -> Int
fCase m = case m of
  Just reverse -> reverse + 1
  Nothing -> 0

-- let-bound variable named like a prelude function
fLet :: Int
fLet = let length = 41 in length + 1

main :: IO ()
main = do
  assert (fParam 10 == 11) "param shadows prelude fn"
  assert (fCase (Just 20) == 21) "case var shadows prelude fn"
  assert (fLet == 42) "let var shadows prelude fn"
"#;
    let lib_path = Path::new("../lib");
    let lua_code = compile(source, Path::new("."), &[lib_path])
        .expect("shadowing program should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("local_binding_shadows_prelude_function").exec()
        .expect("local bindings should shadow prelude functions");
}

// The common Data.List helpers now live in the auto-imported Prelude, so they
// work with no `import Data.List`. (Data.List re-exports them, so explicit
// imports still work too — covered by lib_data_list and the examples.)
#[test]
fn prelude_list_helpers_without_import() {
    let source = r#"
main :: IO ()
main = do
  assert (null ([] :: [Int])) "null"
  assert (last [1, 2, 3] == 3) "last"
  assert (init [1, 2, 3] == [1, 2]) "init"
  assert (concat [[1, 2], [3]] == [1, 2, 3]) "concat"
  assert (replicate 3 7 == [7, 7, 7]) "replicate"
  assert (take 5 (iterate (\x -> x * 2) 1) == [1, 2, 4, 8, 16]) "iterate"
  assert (span (\x -> x < 3) [1, 2, 3, 4] == ([1, 2], [3, 4])) "span"
  assert (zip [1, 2, 3] [10, 20] == [(1, 10), (2, 20)]) "zip"
  assert (fst (unzip [(1, 10), (2, 20)]) == [1, 2]) "unzip fst"
  assert (and [True, True]) "and"
  assert (or [False, True]) "or"
  assert (any (\x -> x > 3) [1, 2, 4]) "any"
  assert (all (\x -> x > 0) [1, 2, 3]) "all"
  assert (sum [1, 2, 3, 4] == 10) "sum"
  assert (product [1, 2, 3, 4] == 24) "product"
  -- lazy over an infinite list (fst forces only the takeWhile half)
  assert (take 3 (fst (span (\x -> x < 100) [1 ..])) == [1, 2, 3]) "span lazy prefix"
"#;
    let lib_path = Path::new("../lib");
    let lua_code = compile(source, Path::new("."), &[lib_path])
        .expect("prelude list helpers should compile without import")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("prelude_list_helpers_without_import").exec()
        .expect("prelude list helpers should evaluate correctly");
}

// Regression: show must distinguish a tuple from a cons list by the cons
// metatable, not by shape. A 2-tuple whose second element is a list (e.g.
// `(1, [2, 3])`) was previously rendered as a cons cell, `[1, 2, 3]`.
#[test]
fn show_tuple_with_list_element() {
    let source = r#"
main :: IO ()
main = do
  assert (show (1, [2, 3]) == "(1,[2,3])") "tuple with list as second element"
  assert (show ([1, 2], [3, 4]) == "([1,2],[3,4])") "tuple of two lists"
  assert (show ([1, 2], 3) == "([1,2],3)") "tuple with list as first element"
  assert (show (1, 2) == "(1,2)") "plain tuple"
  -- An empty-list element must show as "[]", not the type-erased "Nothing"
  -- (the post-mono verifier flagged this latent tuple-show leak).
  assert (show ((1 :: Int), ([] :: [Int])) == "(1,[])") "tuple with empty list element"
  assert (show ((Just (1 :: Int)), (Nothing :: Maybe Int)) == "(Just 1,Nothing)") "tuple of Maybe elements"
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("show_tuple_with_list_element").exec()
        .expect("show should distinguish tuples from lists");
}

// Regression: a `case` matching a nested pattern under a constructor whose
// payload is a thunk (built from a non-cheap expression) must force the field
// before destructuring it. Previously the inner pattern indexed into the raw
// thunk table, reading its internals (the `false` flag, a nil) as field values.
#[test]
fn case_nested_pattern_forces_thunked_field() {
    let source = r#"
data Pair = Pair (Int, Int)

slow :: Int -> Int
slow 0 = 0
slow n = slow (n - 1) + 1

mkPair :: Int -> Pair
mkPair x = Pair (slow x, slow x + 1)

main :: IO ()
main = case mkPair 3 of
         Pair (a, b) -> assert (a + b == 7) "nested pattern forces thunked field"
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("nested_thunk_pat").exec()
        .expect("nested pattern under a thunked constructor payload should work");
}

// Regression: record field accessors are first-class. Previously they were
// only inlined at a direct `field r` application, so using one as a value
// (`map field xs`) or over-applying a function-typed field (`fnField r x`)
// referenced a non-existent global and failed.
#[test]
fn record_accessor_first_class() {
    let source = r#"
data R = R { rfn :: Int -> Int, rval :: Int }

applyAcc :: (R -> Int) -> R -> Int
applyAcc f r = f r

main :: IO ()
main = do
  let r = R (\y -> y + 1) 42
  -- accessor used as a higher-order value
  assert (applyAcc rval r == 42) "accessor passed as a value"
  -- accessor mapped over a list
  assert (sumList (map rval [R (\y -> y) 1, R (\y -> y) 2, R (\y -> y) 3]) == 6) "accessor mapped"
  -- over-applied function-typed field accessor: (rfn r) 10
  assert (rfn r 10 == 11) "over-applied function field accessor"

sumList :: [Int] -> Int
sumList [] = 0
sumList (x:xs) = x + sumList xs
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("first-class accessors should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("accessor_first_class").exec()
        .expect("first-class accessor uses should work");
}

// Compiler stress tests: larger, self-checking example programs that assert
// their own correctness at runtime (a failed roundtrip -> error -> test fail).
#[test]
fn example_huffman_roundtrip() {
    run_mll_file(Path::new("../experiments/huffman.mll"), &[Path::new("../lib")]);
}

#[test]
fn example_redblack_invariants() {
    run_mll_file(Path::new("../experiments/redblack.mll"), &[Path::new("../lib")]);
}

#[test]
fn example_scheme_eval() {
    run_mll_file(Path::new("../experiments/scheme.mll"), &[Path::new("../lib")]);
}

#[test]
fn example_raytracer_renders() {
    run_mll_file(Path::new("../experiments/raytracer.mll"), &[Path::new("../lib")]);
}

#[test]
fn example_typeinfer_checks() {
    run_mll_file(Path::new("../experiments/typeinfer.mll"), &[Path::new("../lib")]);
}

#[test]
fn example_listcomp() {
    run_mll_file(Path::new("../experiments/listcomp.mll"), &[Path::new("../lib")]);
}

#[test]
fn example_lambda_reduction() {
    run_mll_file(Path::new("../experiments/lambda.mll"), &[Path::new("../lib")]);
}

// Compile + run an `assert`-based program; a failed assert raises a Lua error,
// so exec() fails and the test fails (never passes vacuously).
fn assert_mll(stmts: &str) {
    let src = format!("main :: IO ()\nmain = do\n{stmts}\n");
    let lua = compile(&src, Path::new("."), &[])
        .unwrap_or_else(|e| panic!("compile failed:\n{e}"))
        .lua_code;
    let l = mlua::Lua::new();
    l.load(&lua).set_name("lambda_test").exec()
        .expect("program should run with all asserts holding");
}

// Regression battery for curried lambdas `\t -> \v -> …`. These compiled to
// nested 1-arg Lua functions but the call site applied every argument in one
// n-ary call, so surplus args were dropped and the inner function leaked out
// (`(\t -> \v -> t + v) 2 3` returned a function instead of 5). The fix flattens
// a lambda only in callee position, leaving argument-position lambdas curried.

#[test]
fn curried_lambda_full_application() {
    assert_mll("    assert ((\\t -> \\v -> t + v) 2 3 == 5) \"full app\"");
}

#[test]
fn curried_lambda_partial_then_apply() {
    assert_mll("    let g = (\\a -> \\b -> a + b) 10\n    assert (g 5 == 15) \"partial\"");
}

#[test]
fn curried_lambda_triple_full() {
    assert_mll("    assert ((\\a -> \\b -> \\c -> a + b + c) 1 2 3 == 6) \"triple full\"");
}

#[test]
fn curried_lambda_triple_partial() {
    assert_mll("    let g = (\\a -> \\b -> \\c -> a + b + c) 1\n    assert (g 2 3 == 6) \"triple partial\"");
}

#[test]
fn curried_lambda_parenthesized_inner() {
    assert_mll("    assert ((\\t -> (\\v -> t - v)) 10 3 == 7) \"paren inner\"");
}

#[test]
fn curried_lambda_four_levels() {
    assert_mll("    assert ((\\a -> \\b -> \\c -> \\d -> a + b + c + d) 1 2 3 4 == 10) \"four levels\"");
}

#[test]
fn curried_lambda_captures_outer_binding() {
    assert_mll("    let k = 100\n    assert ((\\a -> \\b -> a + b + k) 1 2 == 103) \"capture\"");
}

#[test]
fn curried_lambda_non_integer_result() {
    // const-like: returns the first argument, ignores the second
    assert_mll("    assert ((\\s -> \\n -> s) \"hi\" (5 :: Int) == \"hi\") \"const\"");
}

#[test]
fn curried_lambda_returns_list() {
    assert_mll("    assert ((\\x -> \\y -> [x, y]) (1 :: Int) 2 == [1, 2]) \"list result\"");
}

#[test]
fn curried_lambda_embedded_in_expression() {
    assert_mll("    assert (((\\a -> \\b -> a * b) 6 7) + 1 == 43) \"embedded\"");
}

#[test]
fn curried_lambda_takes_function_argument() {
    // Higher-order *and* curried: first parameter is itself a function.
    assert_mll("    assert ((\\f -> \\x -> f x + 1) (\\y -> y * 2) 10 == 21) \"fn arg\"");
}

#[test]
fn curried_lambda_in_higher_order_stays_curried() {
    // The complementary case a naive flatten would break: the erased runtime
    // `map` applies its function argument to ONE argument and expects a
    // function back. Lambdas are flattened to their full type arity, so the
    // compiler must wrap arguments to map/zipWith in a currying adapter
    // (__mll_curry1/2) whenever the result type variable is instantiated to a
    // function type.
    let src = r#"
applyAll :: [a -> b] -> a -> [b]
applyAll []     _ = []
applyAll (f:fs) x = f x : applyAll fs x

main :: IO ()
main = do
    let fns = map (\n -> \x -> x + n) [1, 5, 10]
    assert (applyAll fns 42 == [43, 47, 52]) "higher-order curried"
"#;
    let lua = compile(src, Path::new("."), &[]).expect("compile").lua_code;
    let l = mlua::Lua::new();
    l.load(&lua).set_name("ho_curried").exec().expect("higher-order curried lambda should work");
}

#[test]
fn str_to_ints_unpacks_char_codes() {
    // strToInts bridges mata-ll's opaque String to a list of character codes,
    // in order. A wrong result aborts the program via `error`, failing exec().
    let source = r#"
import LString (strToInts)

main :: IO ()
main = do
    if strToInts "AZ" == [65, 90]
        then pure () else error "AZ codes wrong"
    if strToInts "hello" == [104, 101, 108, 108, 111]
        then pure () else error "hello codes wrong"
"#;
    let lua_code = compile(source, Path::new("."), &[Path::new("../lib")])
        .expect("strToInts program should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("str_to_ints").exec()
        .expect("strToInts should produce the expected character codes");
}

#[test]
fn print_of_empty_list_shows_brackets_not_nothing() {
    // Regression: [] and Nothing share a runtime rep (Lua nil). `print` used the
    // type-erased generic show, which guessed "Nothing" for nil — so an empty
    // [Int] (even nested) printed as "Nothing". `print` must use the typed
    // list show (which knows nil means []), while real Nothing still shows.
    let source = r#"
main :: IO ()
main = do
    print ([] :: [Int])
    print ([[1, 2], []] :: [[Int]])
    print (Nothing :: Maybe Int)
"#;
    let lines = run_capturing_lines(source, "print_empty");
    assert_eq!(lines, vec!["[]", "[[1,2],[]]", "Nothing"]);
}

#[test]
fn derived_show_uses_constructor_names_and_parens() {
    // Regression: derived Show must render constructor names (not numeric tags
    // or tuples), recurse through polymorphic types (Tree a b / Box a), and
    // parenthesize constructor-application fields like GHC (showsPrec 11):
    // nullary/atomic fields stay bare, negatives get parens.
    let source = r#"
data Tree a b = Leaf a b | Branch (Tree a b) (Tree a b) deriving (Show)
data Box a = MkBox a deriving (Show)
data C = Red | Green deriving (Show)
data P a = P a a deriving (Show)
data B = MkB Int deriving (Show)

main :: IO ()
main = do
    print (Branch (Leaf (1 :: Int) (2 :: Int)) (Leaf 3 4))
    print (MkBox (MkBox (5 :: Int)))
    print (P Red Green)
    print (MkB (0 - 5))
"#;
    let lines = run_capturing_lines(source, "derived_show");
    assert_eq!(
        lines,
        vec![
            "Branch (Leaf 1 2) (Leaf 3 4)", // polymorphic recursion + parens
            "MkBox (MkBox 5)",              // nested poly constructor
            "P Red Green",                  // nullary fields: no parens
            "MkB (-5)",                     // negative: parens
        ]
    );
}

#[test]
fn show_maybe_renders_just() {
    // Regression: `show` renders the Maybe structure. `Just` is now an injective
    // tagged wrapper, so `Just Nothing` is distinct from `Nothing` at every
    // nesting level and renders "Just Nothing" (it no longer collapses to nil).
    let source = r#"
main :: IO ()
main = do
    print (Just (5 :: Int))
    print (Nothing :: Maybe Int)
    print (Just (Just (5 :: Int)))
    print (Just (0 - 5 :: Int))
    print [Just (1 :: Int), Nothing, Just 3]
    print (Just (Nothing :: Maybe Int))
"#;
    let lines = run_capturing_lines(source, "show_maybe");
    assert_eq!(
        lines,
        vec![
            "Just 5",
            "Nothing",
            "Just (Just 5)",
            "Just (-5)",
            "[Just 1,Nothing,Just 3]",
            "Just Nothing", // injective Just: distinct from Nothing
        ]
    );
}

// A fresh Lua state whose `print` appends each line to the returned table
// instead of writing to stdout; read the lines back with `captured_lines`.
fn capturing_lua() -> (mlua::Lua, mlua::Table) {
    let lua = mlua::Lua::new();
    let captured = lua.create_table().unwrap();
    lua.globals().set("__captured", captured.clone()).unwrap();
    let print_fn = lua
        .create_function(|lua, s: mlua::LuaString| -> mlua::Result<()> {
            let t: mlua::Table = lua.globals().get("__captured")?;
            let n = t.raw_len();
            t.raw_set(n + 1, s.to_str()?.to_string())?;
            Ok(())
        })
        .unwrap();
    lua.globals().set("print", print_fn).unwrap();
    (lua, captured)
}

fn captured_lines(captured: &mlua::Table) -> Vec<String> {
    captured.sequence_values::<String>().collect::<mlua::Result<_>>().unwrap()
}

// Helper: compile + run, capturing `print`/`putStrLn` output lines.
fn run_capturing_lines(source: &str, name: &str) -> Vec<String> {
    let lua_code = compile(source, Path::new("."), &[])
        .expect("should compile")
        .lua_code;
    let (lua, captured) = capturing_lua();
    lua.load(&lua_code).set_name(name).exec().expect("should run");
    captured_lines(&captured)
}

#[test]
fn nested_maybe_is_injective() {
    // `Just` is an injective tagged wrapper: `Just Nothing` is distinct from
    // `Nothing`, `Just (Just x)` from `Just x`, at every nesting level — with
    // correct show, ==, and pattern-matching (via the Data.Maybe functions).
    let source = r#"
import qualified Data.Maybe as M

main :: IO ()
main = do
    putStrLn (show (Nothing :: Maybe (Maybe Int)))
    putStrLn (show (Just Nothing :: Maybe (Maybe Int)))
    putStrLn (show (Just (Just 5) :: Maybe (Maybe Int)))
    putStrLn (show ((Just Nothing :: Maybe (Maybe Int)) == Nothing))
    putStrLn (show ((Just Nothing :: Maybe (Maybe Int)) == Just Nothing))
    putStrLn (show ((Just (Just 5) :: Maybe (Maybe Int)) == Just (Just 5)))
    putStrLn (show (M.isJust (Just Nothing :: Maybe (Maybe Int))))
    putStrLn (show (M.isNothing (Just Nothing :: Maybe (Maybe Int))))
    putStrLn (show (M.fromJust (Just (Just 7)) :: Maybe Int))
    putStrLn (show (M.fromMaybe (Just 9) (Just Nothing :: Maybe (Maybe Int))))
    putStrLn (show (M.maybe 0 (M.fromMaybe 1) (Just (Just 8) :: Maybe (Maybe Int))))
"#;
    let lines = run_capturing_lines(source, "nested_maybe");
    assert_eq!(
        lines,
        vec![
            "Nothing",         // Nothing :: Maybe (Maybe Int)
            "Just Nothing",    // distinct from Nothing
            "Just (Just 5)",
            "False",           // Just Nothing /= Nothing
            "True",            // Just Nothing == Just Nothing
            "True",            // Just (Just 5) == Just (Just 5)
            "True",            // isJust (Just Nothing)
            "False",           // isNothing (Just Nothing)
            "Just 7",          // fromJust (Just (Just 7))
            "Nothing",         // fromMaybe (Just 9) (Just Nothing) = the inner Nothing
            "8",               // maybe 0 (fromMaybe 1) (Just (Just 8))
        ]
    );
}

#[test]
fn just_of_empty_list_distinct_from_nothing() {
    // `[]` is also nil at runtime, so `Just []` used to collapse to Nothing too.
    // The wrapper keeps them distinct.
    let source = r#"
main :: IO ()
main = do
    putStrLn (show (Just [] :: Maybe [Int]))
    putStrLn (show (Nothing :: Maybe [Int]))
    putStrLn (show ((Just [] :: Maybe [Int]) == Nothing))
    putStrLn (show (Just [1, 2] :: Maybe [Int]))
"#;
    let lines = run_capturing_lines(source, "just_empty_list");
    assert_eq!(lines, vec!["Just []", "Nothing", "False", "Just [1,2]"]);
}

#[test]
fn lazy_index_elements_print_as_values() {
    // Finding 1, exact repro on the PRINT path: an element pulled from a
    // lazily-generated list via head/tail/(!!) must print as its value.
    // Before the fix, a raw thunk escaped and `print` rendered its Lua
    // representation ("(function: 0x.., False)" / garbage), and the
    // let-bound form crashed with "attempt to perform arithmetic on a table
    // value". Asserting on the captured output catches the leak even when
    // it does NOT crash.
    let source = r#"
inc :: Int -> Int
inc x = x + 1

main :: IO ()
main = do
    print (head (tail (iterate inc 0)))
    print ([1..] !! 5)
    let v = iterate inc 0 !! 2
    print (v * 10)
    print (take 3 (iterate inc 0))
"#;
    let lines = run_capturing_lines(source, "lazy_index_print");
    assert_eq!(
        lines,
        vec![
            "1",         // head (tail (iterate inc 0)) — leaked "(function: 0x.., False)"
            "6",         // [1..] !! 5 — index 5 of [1,2,3,...] is 6; printed garbage pre-fix
            "20",        // (iterate inc 0 !! 2) * 10 — crashed on arithmetic
            "[0,1,2]", // take must materialize values, not thunks
        ]
    );
}

// Regression: the entry-point trailer used to run main() only when the chunk's
// first vararg was nil. A standalone interpreter (`lua prog.lua x`) passes CLI
// args as varargs, so ANY argument made the program look like it had been
// `require`d and main was silently skipped. main must run whenever the file is
// executed as a program (first vararg matches arg[1], including the no-arg case
// where both are absent) and stay dormant only when a host require()s it (first
// vararg is the module name, which won't match arg[1]). On ambiguity we err
// toward running main: a genuine library module carries no main to begin with.
#[test]
fn main_runs_standalone_with_cli_args_not_when_required() {
    let source = r#"
import LIO (flushStdout)

main :: IO ()
main = do
    args <- getArgs
    putStrLn "MAIN"
    putStrLn (show args)
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("should compile")
        .lua_code;

    // Exec the chunk the way a standalone interpreter would: `arg` set as a
    // global (arg[0]=script, arg[1..]=CLI args) and the same args handed to the
    // chunk as varargs. `arg1` is arg[1]; `first_vararg` is the chunk's `...`.
    let run = |arg1: Option<&str>, first_vararg: &str| -> Vec<String> {
        let (lua, captured) = capturing_lua();
        let arg_tbl = lua.create_table().unwrap();
        arg_tbl.raw_set(0, "prog.lua").unwrap();
        if let Some(a) = arg1 {
            arg_tbl.raw_set(1, a).unwrap();
        }
        lua.globals().set("arg", arg_tbl).unwrap();
        lua.load(&lua_code)
            .set_name("entrypoint")
            .call::<()>(first_vararg.to_string())
            .expect("chunk runs");
        captured_lines(&captured)
    };

    // Standalone with a CLI argument: first vararg == arg[1] == "alpha" → run.
    assert_eq!(run(Some("alpha"), "alpha"), vec!["MAIN", "[\"alpha\"]"]);

    // Required for its exports: first vararg is the module name "prog" while the
    // host passed no args (arg[1] unset), so they differ → main stays dormant.
    assert!(
        run(None, "prog").is_empty(),
        "main must not run when the module is require()d"
    );
}

/// F10: the Integer metatable's __lt/__le must coerce a plain-number
/// operand exactly as the arithmetic metamethods do — Lua fires them on a
/// mixed table/number pair, and __int_cmp indexes both operands, so a
/// leaked machine number crashed the comparison while `v + 5` worked.
/// (__eq is exempt: Lua invokes it only when both operands are tables.)
/// The probe splices before the entry point so the runtime's file-locals
/// (fromInteger_Integer) are still in scope.
#[test]
fn integer_comparison_metamethods_coerce_numbers() {
    let source = r#"
main :: IO ()
main = print (50000000000000000000 :: Integer)
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("integer program compiles")
        .lua_code;
    let cut = lua_code.find("-- Entry point")
        .expect("entry point marker present");
    let mut probed = lua_code[..cut].to_string();
    probed.push_str(r#"
local v = fromInteger_Integer(7)
assert((v + 5) == fromInteger_Integer(12), "coerced add")
assert(v < 8, "lt with number rhs")
assert(not (v <= 5), "le with number rhs")
assert(5 < v, "lt with number lhs")
assert(v <= 7, "le equal with number rhs")
assert(v < fromInteger_Integer(9), "lt between Integers still works")
"#);
    let lua = mlua::Lua::new();
    lua.load(&probed).set_name("integer_cmp_coerce").exec()
        .expect("mixed-operand Integer comparisons must coerce, not crash");
}

/// G2: `head []` and `tail []` bottom with GHC's message
/// ("Prelude.head: empty list") instead of a raw Lua nil-index error —
/// the one partial-function failure that used to look like a compiler
/// bug ("attempt to index a nil value (local 'l')" + traceback).
#[test]
fn head_tail_empty_list_carry_ghc_message() {
    for (expr, needle) in [
        ("head ([] :: [Int])", "Prelude.head: empty list"),
        ("tail ([] :: [Int])", "Prelude.tail: empty list"),
    ] {
        let source = format!(
            "main :: IO ()\nmain = print ({expr})\n"
        );
        let lua_code = compile(&source, Path::new("."), &[])
            .expect("should compile")
            .lua_code;
        let lua = mlua::Lua::new();
        match lua.load(&lua_code).set_name("head_tail_empty").exec() {
            Err(e) => {
                let msg = format!("{}", e);
                assert!(msg.contains(needle),
                    "expected '{}', got: {}", needle, msg);
                assert!(!msg.contains("attempt to index"),
                    "raw Lua error leaked through: {}", msg);
            }
            Ok(()) => panic!("expected a runtime error from {expr}"),
        }
    }

    // Laziness control: the [] check forces the list CELL, never an
    // element — `head [1, undefined]` still returns 1.
    let source = "main :: IO ()\nmain = print (head [1 :: Int, undefined])\n";
    let lua_code = compile(source, Path::new("."), &[])
        .expect("should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("head_lazy_elems").exec()
        .expect("head [1, undefined] must not force the second element");
}

// The fall-through of a partial match, of a guard chain without a final
// alternative and of a refutable do-bind is the Prelude's `error`, also
// where a parameter or a where binding is itself named `error`: the
// failure raises the fall-through's message. (The local `error` used to
// capture the reference — a type error for these shapes, and a call of
// the local value where the types happened to fit.)
#[test]
fn partial_match_under_a_binder_named_error_raises_the_prelude_error() {
    let source = r#"
unwrap :: Int -> Maybe Int -> Int
unwrap error m = (\(Just x) -> x + error) m

pick :: Int -> Int -> Int
pick error n = go n
  where
    go i
        | i > error = i

bound :: Int -> IO Int
bound error = do
    Just x <- pure (if error > 0 then Nothing else Just error)
    pure x

limit :: Int
limit
    | error > 100 = 1
  where
    error = 2

top :: Int -> Int -> Int
top error n
    | n > error = n

message :: Either String a -> String
message r = case r of
    Left msg -> msg
    Right _ -> "no failure"

main :: IO ()
main = do
    a <- try (print (unwrap 1 Nothing))
    assert (message a == "Non-exhaustive patterns in lambda") "a pattern lambda"
    b <- try (print (pick 5 1))
    assert (message b == "Non-exhaustive patterns in function go") "a where guard chain"
    c <- try (bound 1)
    assert (message c == "user error (Pattern match failure in 'do' block at 13:5-10)") "a refutable bind"
    d <- try (print limit)
    assert (message d == "Non-exhaustive patterns in function limit") "a guarded value"
    e <- try (print (top 5 1))
    assert (message e == "Non-exhaustive patterns in function top") "a top-level guard chain"
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("binders named error next to partial matches should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("partial_match_under_error_binder").exec()
        .expect("each failure should raise the Prelude's error with the fall-through's message");
}

// A pattern binding is lazy (Haskell 2010 §4.4.3.2): nothing matches until
// a variable of the pattern is demanded, and the failed match is then the
// runtime error GHC raises for it, "Non-exhaustive patterns in <pattern>"
// (GHC prefixes the source span). The accept side — and the proof that an
// undemanded failing binding costs nothing — is pattern_bindings.mll; this
// pins the failure, for a `let`, a `where` and a top-level binding (F12h).
#[test]
fn pattern_binding_failure_is_raised_where_a_variable_is_demanded() {
    let cases = [
        (
            "main :: IO ()\nmain = do\n  let Just j = Nothing :: Maybe Int\n  putStrLn \"before\"\n  print j\n",
            "Non-exhaustive patterns in Just j",
        ),
        (
            "f :: [Int] -> Int\nf xs = if null xs then second else 0\n  where\n    _ : second : _ = xs\n\nmain :: IO ()\nmain = do\n  print (f [1])\n  putStrLn \"before\"\n  print (f [])\n",
            "Non-exhaustive patterns in _ : second : _",
        ),
        (
            "lo, hi :: Int\n(lo, [hi]) = (1, [])\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print lo\n",
            "Non-exhaustive patterns in (lo, [hi])",
        ),
    ];
    for (source, message) in cases {
        let lua_code = compile(source, Path::new("."), &[])
            .unwrap_or_else(|e| panic!("should compile:\n{source}\n{e}"))
            .lua_code;
        let lua = mlua::Lua::new();
        let printed = lua.create_table().unwrap();
        let sink = printed.clone();
        let print_fn = lua
            .create_function(move |_, line: String| sink.raw_set(sink.raw_len() + 1, line))
            .unwrap();
        lua.globals().set("print", print_fn).unwrap();
        match lua.load(&lua_code).set_name("pattern_binding_failure").exec() {
            Err(e) => {
                let msg = format!("{e}");
                assert!(msg.contains(message), "expected '{message}', got: {msg}");
            }
            Ok(()) => panic!("expected a runtime error from:\n{source}"),
        }
        // The statements before the demand ran: the binding itself did
        // not fail where it stands.
        let lines: Vec<String> = printed.sequence_values::<String>().collect::<mlua::Result<_>>().unwrap();
        assert_eq!(lines.last().map(String::as_str), Some("before"), "in:\n{source}");
    }
}

/// Compile and run each program; it must print "before" first, then raise
/// a runtime error containing the given message, and never print "after".
/// For the tests below, where WHEN something is evaluated is the
/// behaviour: the program's first statement is `putStrLn "before"`, and a
/// later one evaluates what must fail.
fn expect_raise_after_before(cases: &[(&str, &str)]) {
    for (source, message) in cases {
        let lua_code = compile(source, Path::new("."), &[])
            .unwrap_or_else(|e| panic!("should compile:\n{source}\n{e}"))
            .lua_code;
        let lua = mlua::Lua::new();
        let printed = lua.create_table().unwrap();
        let sink = printed.clone();
        let print_fn = lua
            .create_function(move |_, line: String| sink.raw_set(sink.raw_len() + 1, line))
            .unwrap();
        lua.globals().set("print", print_fn).unwrap();
        match lua.load(&lua_code).set_name("raise_after_before").exec() {
            Err(e) => {
                let msg = format!("{e}");
                assert!(msg.contains(message), "expected '{message}', got: {msg}\nin:\n{source}");
            }
            Ok(()) => panic!("expected a runtime error from:\n{source}"),
        }
        let lines: Vec<String> =
            printed.sequence_values::<String>().collect::<mlua::Result<_>>().unwrap();
        assert!(
            lines.first().map(String::as_str) == Some("before")
                && lines.iter().all(|l| l != "after"),
            "printed {lines:?} in:\n{source}"
        );
    }
}

// A bang pattern `!p` evaluates the value it matches to weak head normal
// form, whatever `p` is and whether or not anything uses it (GHC's
// BangPatterns, on in its default language GHC2021). Each program hands a
// bang an `error` that only the bang can reach; GHC raises it for
// every one of them. The accepting side is bang_patterns.mll.
#[test]
fn bang_pattern_evaluates_what_it_matches() {
    expect_raise_after_before(&[
        // a banged wildcard evaluates the argument the body never uses
        (
            "k :: Int -> Int -> Int\nk !_ y = y\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (k (error \"was evaluated\") 1)\n",
            "was evaluated",
        ),
        // the bang is evaluated in the FIRST equation, before the column that makes it fail — a guard on the body would evaluate nothing
        (
            "two :: Int -> Int -> Int\ntwo !x 0 = 1\ntwo x n = 2\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (two (error \"was evaluated\") 1)\n",
            "was evaluated",
        ),
        // `let !x = e in b` evaluates `e` before `b`
        (
            "main :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (let !x = (error \"was evaluated\" :: Int) in (5 :: Int))\n",
            "was evaluated",
        ),
        // a do block's `let !x = e` evaluates `e` before the statements after it
        (
            "main :: IO ()\nmain = do\n  putStrLn \"before\"\n  let !x = (error \"was evaluated\" :: Int)\n  putStrLn \"after\"\n",
            "was evaluated",
        ),
        // a lambda parameter
        (
            "main :: IO ()\nmain = do\n  putStrLn \"before\"\n  print ((\\ !a -> 1 :: Int) (error \"was evaluated\" :: Int))\n",
            "was evaluated",
        ),
        // a case alternative
        (
            "main :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (case (error \"was evaluated\" :: Int) of !_ -> 1 :: Int)\n",
            "was evaluated",
        ),
        // inside a tuple pattern
        (
            "inTuple :: (Int, Int) -> Int\ninTuple (!a, _) = 1\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (inTuple (error \"was evaluated\", 2))\n",
            "was evaluated",
        ),
        // on a cons cell's tail, which no other pattern there would evaluate
        (
            "inner :: [Int] -> Int\ninner (_ : !_) = 1\ninner [] = 0\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (inner (1 : error \"was evaluated\"))\n",
            "was evaluated",
        ),
        // `where !z = e` is evaluated before the first guard
        (
            "f :: Int -> Int\nf x\n  | x > 0 = 1\n  | otherwise = 2\n  where !z = (error \"was evaluated\" :: Int)\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (f 1)\n",
            "was evaluated",
        ),
        // `where !z = e` without guards
        (
            "f :: Int -> Int\nf x = 1\n  where !z = (error \"was evaluated\" :: Int)\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (f 1)\n",
            "was evaluated",
        ),
        // a strict pattern binding performs its match: the failure is raised at the `let`
        (
            "main :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (let !(Just y) = (Nothing :: Maybe Int) in (5 :: Int))\n",
            "Non-exhaustive patterns in Just y",
        ),
        // a do bind
        (
            "main :: IO ()\nmain = do\n  putStrLn \"before\"\n  !m <- return (error \"was evaluated\" :: Int)\n  putStrLn \"after\"\n",
            "was evaluated",
        ),
        // a where-local function, first equation
        (
            "h :: Int -> Int\nh v = go (error \"was evaluated\") v\n  where\n    go :: Int -> Int -> Int\n    go !s 0 = 1\n    go s n = go s (n - 1)\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (h 3)\n",
            "was evaluated",
        ),
        // a bang INSIDE a lazy pattern binding is evaluated when the binding is matched
        (
            "main :: IO ()\nmain = do\n  putStrLn \"before\"\n  let (!c, d) = (error \"was evaluated\" :: Int, 6 :: Int)\n  print d\n",
            "was evaluated",
        ),
        // an instance method
        (
            "class C a where\n  m :: a -> Int -> Int\ninstance C Bool where\n  m !_ n = n\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (m (error \"was evaluated\" :: Bool) 1)\n",
            "was evaluated",
        ),
        // a comprehension generator
        (
            "main :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (length [1 :: Int | !y <- [error \"was evaluated\" :: Int]])\n",
            "was evaluated",
        ),
        // on a newtype pattern the bang evaluates the wrapped value
        (
            "newtype N = N Int\nnt :: N -> Int\nnt !(N _) = 1\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (nt (N (error \"was evaluated\")))\n",
            "was evaluated",
        ),
        // a pattern guard
        (
            "g :: Int -> Int\ng n\n  | !y <- (error \"was evaluated\" :: Int) = 1\n  | otherwise = 2\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (g 1)\n",
            "was evaluated",
        ),
        // a bang right of a column that matched
        (
            "f :: Bool -> Int -> Int\nf True !x = 1\nf False _ = 2\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (f True (error \"was evaluated\"))\n",
            "was evaluated",
        ),
        // `let !_ = e`
        (
            "main :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (let !_ = (error \"was evaluated\" :: Int) in (5 :: Int))\n",
            "was evaluated",
        ),
        // a strict binding next to a lazy one in a let expression
        (
            "f :: Int -> Int\nf x = let !y = (error \"was evaluated\" :: Int)\n          z = 1\n      in z\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (f 1)\n",
            "was evaluated",
        ),
    ]);
}

// A strict field (Haskell 2010 §4.2.1) is evaluated when its constructor
// is applied — by every way of applying it — although the match that
// follows ignores the field. Each program builds a value whose strict
// field is an `error` and reads a DIFFERENT field; GHC raises it for
// every one of them. The accepting side, with the lazy fields and the
// partial applications that evaluate nothing, is strict_fields.mll.
#[test]
fn strict_field_is_evaluated_by_every_construction() {
    expect_raise_after_before(&[
        // saturated
        (
            "data P = P !Int !Int\nsndP :: P -> Int\nsndP (P _ b) = b\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (sndP (P (error \"was evaluated\") 2))\n",
            "was evaluated",
        ),
        // partial application, saturated later by `map`
        (
            "data P = P !Int !Int\nsndP :: P -> Int\nsndP (P _ b) = b\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (map sndP (map (P (error \"was evaluated\")) [1]))\n",
            "was evaluated",
        ),
        // first-class, applied by `zipWith`
        (
            "data P = P !Int !Int\nsndP :: P -> Int\nsndP (P _ b) = b\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (map sndP (zipWith P [error \"was evaluated\"] [1]))\n",
            "was evaluated",
        ),
        // record construction
        (
            "data R = R { rx :: !Int, ry :: Int }\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (ry (R { rx = error \"was evaluated\", ry = 2 }))\n",
            "was evaluated",
        ),
        // record update
        (
            "data R = R { rx :: !Int, ry :: Int }\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  let r = R { rx = 1, ry = 2 }\n  print (ry (r { rx = error \"was evaluated\" }))\n",
            "was evaluated",
        ),
        // the value a derived `fmap` rebuilds
        (
            "data F a = F !a Int deriving Functor\nsndF :: F a -> Int\nsndF (F _ b) = b\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (sndF (fmap (\\_ -> (error \"was evaluated\" :: Int)) (F (1 :: Int) 2)))\n",
            "was evaluated",
        ),
        // a GADT-syntax constructor
        (
            "{-# LANGUAGE GADTs #-}\ndata G where\n  MkG :: !Int -> Int -> G\ngsnd :: G -> Int\ngsnd (MkG _ b) = b\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (gsnd (MkG (error \"was evaluated\") 2))\n",
            "was evaluated",
        ),
        // an existential constructor
        (
            "data Shape = forall a. Show a => Shape !a Int\nshapeN :: Shape -> Int\nshapeN (Shape _ n) = n\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (shapeN (Shape (error \"was evaluated\" :: Int) 3))\n",
            "was evaluated",
        ),
        // a recursive type
        (
            "data Tree a = Leaf | Node !(Tree a) a !(Tree a)\nval :: Tree Int -> Int\nval (Node _ v _) = v\nval Leaf = 0\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (val (Node (error \"was evaluated\") 1 Leaf))\n",
            "was evaluated",
        ),
        // record update of a field strict in the constructor the record has (and lazy in the other)
        (
            "data M = MA { mv :: !Int, mw :: Int, pad :: Int } | MB { mv :: Int, mw :: Int, pad :: Int }\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  let m1 = MA { mv = 1, mw = 2, pad = 0 }\n  print (mw (m1 { mv = error \"was evaluated\" }))\n",
            "was evaluated",
        ),
        // applied through `$`
        (
            "data P = P !Int !Int\nsndP :: P -> Int\nsndP (P _ b) = b\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (sndP (P (error \"was evaluated\") $ 2))\n",
            "was evaluated",
        ),
        // passed as an argument and applied there
        (
            "data P = P !Int !Int\nsndP :: P -> Int\nsndP (P _ b) = b\nmk :: (Int -> Int -> P) -> Int -> P\nmk f n = f (error \"was evaluated\") n\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (sndP (mk P 2))\n",
            "was evaluated",
        ),
        // a polymorphic field
        (
            "data Q a = Q !a [a]\nlenQ :: Q a -> Int\nlenQ (Q _ xs) = length xs\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (lenQ (Q (error \"was evaluated\" :: String) []))\n",
            "was evaluated",
        ),
        // a strict field holding a value with strict fields: both levels are evaluated
        (
            "data P = P !Int !Int deriving Show\ndata W = W { wp :: !P, wn :: Int }\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (wn (W { wp = P 1 (error \"was evaluated\"), wn = 2 }))\n",
            "was evaluated",
        ),
    ]);
}

// A lazy pattern `~p` (Haskell 2010 §3.17.2) is matched when one of its
// variables is demanded, and a match that fails then raises GHC's error
// for an irrefutable pattern, "Non-exhaustive patterns in <p>" — the
// message a failed pattern binding has (above), `p` named without its
// tilde and outer parentheses. The accepting side is lazy_patterns.mll.
#[test]
fn lazy_pattern_failure_is_raised_where_a_variable_is_demanded() {
    expect_raise_after_before(&[
        // a function parameter: the undemanded call is fine, the demanded one fails
        (
            "g :: Maybe Int -> Int -> Int\ng ~(Just x) n = if n > 0 then x else 0\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (g Nothing 0)\n  print (g Nothing 1)\n",
            "Non-exhaustive patterns in Just x",
        ),
        // a case alternative
        (
            "main :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (case (Nothing :: Maybe Int) of ~(Just x) -> x + 1)\n",
            "Non-exhaustive patterns in Just x",
        ),
        // a lambda
        (
            "main :: IO ()\nmain = do\n  putStrLn \"before\"\n  print ((\\ ~(x : _) -> x + (1 :: Int)) [])\n",
            "Non-exhaustive patterns in x : _",
        ),
        // nested in a let pattern binding: the outer variable is fine
        (
            "main :: IO ()\nmain = do\n  putStrLn \"before\"\n  let (a, ~[b]) = (1 :: Int, [] :: [Int])\n  print a\n  print b\n",
            "Non-exhaustive patterns in [b]",
        ),
    ]);
}

// A strict operand of an infix constructor declaration (`!Int :! Int`) is
// a strict field: every way the constructor operator is applied — infix,
// in a section, prefix, first-class — evaluates it. The accepting side is
// constructor_operators.mll.
#[test]
fn strict_operand_of_an_infix_constructor_is_evaluated_by_every_construction() {
    let decl = "data S = !Int :! Int\nsndS :: S -> Int\nsndS (_ :! b) = b\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n";
    let cases: Vec<String> = [
        "  print (sndS (error \"was evaluated\" :! 2))\n",
        "  print (map sndS (map (error \"was evaluated\" :!) [1]))\n",
        "  print (sndS ((:!) (error \"was evaluated\") 2))\n",
        "  print (map sndS (zipWith (:!) [error \"was evaluated\"] [1]))\n",
        "  print (sndS ((:! 2) (error \"was evaluated\")))\n",
    ]
    .iter()
    .map(|stmt| format!("{decl}{stmt}"))
    .collect();
    let cases: Vec<(&str, &str)> = cases.iter().map(|c| (c.as_str(), "was evaluated")).collect();
    expect_raise_after_before(&cases);
}

// The lazy operand of the same constructor is not evaluated, and a failed
// lazy infix pattern names the pattern as it is written.
#[test]
fn lazy_operand_and_lazy_infix_pattern_of_a_constructor_operator() {
    expect_raise_after_before(&[
        (
            "data S = !Int :! Int\nfstS :: S -> Int\nfstS (a :! _) = a\ndata P = Int :& Int | PNil\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (fstS (1 :! error \"lazy operand\"))\n  print ((\\ ~(a :& _) -> a) PNil)\n",
            "Non-exhaustive patterns in a :& _",
        ),
    ]);
}

// A selector applied to a value whose constructor lacks the field fails as
// GHC's does ("No match in record selector v"), and so does an update of
// fields the value's constructor does not have ("Non-exhaustive patterns in
// record update"); neither reads another constructor's component. The
// accepting side is record_field_positions.mll. (Q2, Q86)
#[test]
fn selector_and_update_fail_on_a_constructor_without_the_field() {
    let decl = "data S = A { v :: Int } | B { w :: Int, v :: Int } | N deriving Show\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n";
    let cases: Vec<(String, &str)> = vec![
        (format!("{decl}  print (v N)\n"), "No match in record selector v"),
        (format!("{decl}  print (w (A 1))\n"), "No match in record selector w"),
        (format!("{decl}  print (map w [B 1 2, N])\n"), "No match in record selector w"),
        (format!("{decl}  print ((A 1) {{ w = 2 }})\n"), "Non-exhaustive patterns in record update"),
        (format!("{decl}  print ((N) {{ v = 2 }})\n"), "Non-exhaustive patterns in record update"),
        (format!("{decl}  print ((A 1) {{ w = 2, v = 3 }})\n"), "Non-exhaustive patterns in record update"),
    ];
    let cases: Vec<(&str, &str)> = cases.iter().map(|(s, m)| (s.as_str(), *m)).collect();
    expect_raise_after_before(&cases);
}

// Every field of a strict shared signature `w, h :: !Int` is strict:
// construction — positional, record, by update, on a type with one
// constructor and with several — evaluates each of them although the match
// that follows reads another field. The lazy fields of the same
// constructors are record_shared_field_types.mll's. (F12e)
#[test]
fn shared_strict_fields_are_each_evaluated() {
    let multi = "data Shape = Circle { name :: String, radius :: Int } | Rect { name :: String, w, h :: !Int }\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n";
    let single = "data R = R { tag :: String, w, h :: !Int }\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n";
    let cases: Vec<String> = vec![
        format!("{multi}  putStrLn (name (Rect \"r\" (error \"was evaluated\") 2))\n"),
        format!("{multi}  putStrLn (name (Rect \"r\" 1 (error \"was evaluated\")))\n"),
        format!("{multi}  putStrLn (name (Rect {{ name = \"r\", h = error \"was evaluated\", w = 1 }}))\n"),
        format!("{multi}  putStrLn (name ((Rect \"r\" 1 2) {{ w = error \"was evaluated\" }}))\n"),
        format!("{multi}  putStrLn (name ((Rect \"r\" 1 2) {{ h = error \"was evaluated\" }}))\n"),
        format!("{single}  putStrLn (tag (R \"r\" (error \"was evaluated\") 2))\n"),
        format!("{single}  putStrLn (tag (R \"r\" 1 (error \"was evaluated\")))\n"),
        format!("{single}  putStrLn (tag ((R \"r\" 1 2) {{ h = error \"was evaluated\" }}))\n"),
    ];
    let cases: Vec<(&str, &str)> = cases.iter().map(|c| (c.as_str(), "was evaluated")).collect();
    expect_raise_after_before(&cases);
}

// A record pattern evaluates what its positional pattern evaluates: the
// value to its constructor, and a field only where the field's pattern
// does. A failed lazy record pattern names the pattern as GHC prints it,
// and a bang on a record pattern's field forces that field. (F12d)
#[test]
fn record_patterns_evaluate_like_their_positional_patterns() {
    let decl = "data Shape = Circle { name :: String, radius :: Int } | Rect { name :: String, w :: Int, h :: Int } | Dot\n\n";
    let cases: Vec<(String, &str)> = vec![
        (
            format!("{decl}main :: IO ()\nmain = do\n  putStrLn \"before\"\n  let Circle {{ radius = r }} = Dot\n  print r\n"),
            "Non-exhaustive patterns in Circle {radius = r}",
        ),
        (
            format!("{decl}f :: Shape -> Int\nf ~Rect {{ w = a, h = 0 }} = a\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (f (Rect \"r\" 1 2))\n"),
            "Non-exhaustive patterns in Rect {w = a, h = 0}",
        ),
        (
            format!("{decl}f :: Shape -> Int\nf Rect {{ w = !a }} = 1\nf _ = 0\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (f (Rect \"r\" (error \"was evaluated\") 2))\n"),
            "was evaluated",
        ),
        (
            format!("{decl}f :: Shape -> Int\nf Rect {{}} = 1\nf _ = 0\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (f (error \"was evaluated\"))\n"),
            "was evaluated",
        ),
        (
            format!("{decl}f :: Shape -> Int\nf Rect {{ h = 0 }} = 1\nf _ = 0\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  print (f (Rect \"r\" (error \"not this one\") (error \"was evaluated\")))\n"),
            "was evaluated",
        ),
    ];
    let cases: Vec<(&str, &str)> = cases.iter().map(|(s, m)| (s.as_str(), *m)).collect();
    expect_raise_after_before(&cases);
}

// A case without alternatives evaluates its scrutinee (GHC's EmptyCase is
// strict: `case undefined :: Void of {}` raises the scrutinee's error, not
// a match failure), wherever it stands, and so do the derived methods that
// consume a value of a type without constructors (`showsPrec _ z = case z
// of {}`, `fmap _ z = case z of {}`). The accepting side — and the derived
// `==`/`compare`, which evaluate nothing — is empty_data_types.mll. (F12n)
#[test]
fn empty_case_evaluates_its_scrutinee() {
    let decl = "data Void\ndata V deriving (Show, Eq, Ord)\ndata P a deriving (Show, Functor)\n\nabsurd :: Void -> a\nabsurd v = case v of {}\n\nlayout :: Void -> Int\nlayout v = case v of\n\n";
    let main = "main :: IO ()\nmain = do\n  putStrLn \"before\"\n";
    let cases: Vec<String> = vec![
        format!("{decl}{main}  print (absurd (error \"was evaluated\") :: Int)\n"),
        format!("{decl}{main}  print (layout (error \"was evaluated\"))\n"),
        format!("{decl}{main}  print (case (error \"was evaluated\" :: Void) of {{}} :: Int)\n"),
        format!("{decl}{main}  print (sum (map (\\v -> case v of {{}}) [error \"was evaluated\" :: Void]) :: Int)\n"),
        format!("{decl}pick :: Either Void Int -> Int\npick e = case e of {{ Right n -> n; Left v -> case v of {{}} }}\n\n{main}  print (pick (Left (error \"was evaluated\")))\n"),
        format!("{decl}{main}  let n = case (error \"was evaluated\" :: Void) of {{}} :: Int\n  print (n + 1)\n"),
        format!("{decl}{main}  putStrLn (show (error \"was evaluated\" :: V))\n"),
        format!("{decl}{main}  putStrLn (show [Just (error \"was evaluated\" :: V)])\n"),
        format!("{decl}{main}  putStrLn (show (fmap (+ 1) (error \"was evaluated\" :: P Int)))\n"),
        format!("{decl}n :: P Int -> Int\nn p = case fmap (+ 1) p of {{}}\n\n{main}  print (n (error \"was evaluated\"))\n"),
    ];
    let cases: Vec<(&str, &str)> = cases.iter().map(|c| (c.as_str(), "was evaluated")).collect();
    expect_raise_after_before(&cases);
}

// When the `where` block of a case alternative is evaluated: a strict
// binding (`where !k = e`) when the alternative's pattern has matched,
// before the first guard and whichever guard would fire; a lazy binding
// when a guard or body demands it, in guard order; and a guard chain that
// fails under a `where` block falls through to the alternatives after it,
// past the last one to the match failure. GHC raises the same error in
// each. The accepting side is case_alt_where.mll. (F12l)
#[test]
fn case_alternative_where_block_is_evaluated_when_demanded() {
    let main = "main :: IO ()\nmain = do\n  putStrLn \"before\"\n";
    let cases: Vec<(String, &str)> = vec![
        (
            format!("f :: Int -> Int\nf x = case x of\n  n | n > 5 -> 1\n    | otherwise -> 2\n    where !k = error \"strict binding\"\n\n{main}  print (f 9)\n"),
            "strict binding",
        ),
        (
            format!("f :: Int -> Int\nf x = case x of\n  n | n > 5 -> 1\n    | k > 0 -> 2\n    | otherwise -> j\n    where k = error \"second guard\"\n          j = error \"third body\"\n  _ -> 0\n\n{main}  print (f 9)\n  print (f 1)\n"),
            "second guard",
        ),
        (
            format!("f :: Int -> Int\nf x = case x of\n  n | n > 5 -> 1\n    | n > 3 -> j\n    where k = error \"never demanded\"\n          j = error \"second body\"\n  _ -> 0\n\n{main}  print (f 9 + f 0)\n  print (f 4)\n"),
            "second body",
        ),
        (
            format!("f :: Maybe Int -> Int\nf m = case m of\n  Just n | n > k -> 1\n    where k = 5\n  Nothing -> 0\n\n{main}  print (f (Just 9) + f Nothing)\n  print (f (Just 1))\n"),
            "Non-exhaustive patterns",
        ),
    ];
    let cases: Vec<(&str, &str)> = cases.iter().map(|(s, m)| (s.as_str(), *m)).collect();
    expect_raise_after_before(&cases);
}

// A function none of whose equations accepts its arguments raises GHC's
// text for it, "Non-exhaustive patterns in function <name>", without the
// source span GHC puts in front (`m1.hs:13:1-15: Non-exhaustive patterns
// in function g`) — the convention of the case and lambda texts. The name
// is the function's as the program wrote it, whatever the definition is:
// a top-level function, an operator (bare, as GHC prints it), a guarded
// value, a local function of a `where` or a `let`, the method of an
// instance, equations whose pattern guards fall through. GHC's text is
// the same whether no pattern matched or every guard failed; a pattern
// binding whose guards all fail is "Non-exhaustive guards in pattern
// binding". Before, a top-level function raised Lua's own error with a
// position in the EMITTED file ("out.lua:876: Non-exhaustive patterns"),
// a local one "Non-exhaustive patterns in go", a guarded value
// "Non-exhaustive guards in 'v'", a local guard chain and a guarded
// pattern binding "non-exhaustive guards", and equations with pattern
// guards "Non-exhaustive patterns in pg". WHEN each fails, against GHC,
// is function_match_failure.mll. (Q124)
#[test]
fn function_without_a_matching_equation_raises_ghcs_error() {
    let source = r#"
class K a where
  k :: a -> Int -> Int

instance K Bool where
  k _ n | n > 5 = 1

g :: Int -> Int
g x | x > 5 = 1

(+++) :: Int -> Int -> Int
x +++ y | x > 5 = y

v :: Int
v | 1 > (2 :: Int) = 1

h :: Int -> Int
h n = go n + lg n
  where
    go 1 = 1
    lg m | m > 5 = 2

pg :: Maybe Int -> Int
pg m | Just x <- m, x > 3 = x

two :: Int -> Int
two 1 = 1
two n | n > 5 = 2

message :: Either String a -> String
message r = case r of
  Left msg -> msg
  Right _ -> "no failure"

main :: IO ()
main = do
  a <- try (print (g 2))
  assert (message a == "Non-exhaustive patterns in function g") "a top-level function's guards"
  b <- try (print (2 +++ 2))
  assert (message b == "Non-exhaustive patterns in function +++") "an operator"
  c <- try (print v)
  assert (message c == "Non-exhaustive patterns in function v") "a guarded value"
  d <- try (print (h 2))
  assert (message d == "Non-exhaustive patterns in function go") "a local function's patterns"
  e <- try (print (h 1))
  assert (message e == "Non-exhaustive patterns in function lg") "a local function's guards"
  f <- try (print (k False 1))
  assert (message f == "Non-exhaustive patterns in function k") "an instance's method"
  i <- try (print (pg Nothing))
  assert (message i == "Non-exhaustive patterns in function pg") "pattern guards"
  j <- try (print (two 3))
  assert (message j == "Non-exhaustive patterns in function two") "guards that fall through to nothing"
  l <- try (print (let lf 1 = 1 in lf (2 :: Int)))
  assert (message l == "Non-exhaustive patterns in function lf") "a let-bound function"
  m <- try (print (let (p, q) | 1 > (2 :: Int) = (1 :: Int, 2 :: Int) in p + q))
  assert (message m == "Non-exhaustive guards in pattern binding") "a guarded pattern binding"
  let suspended = g 1
  n <- try (pure suspended)
  assert (message n == "no failure") "a suspended application fails only when demanded"
  o <- catch (print (g 3) >> pure "printed") (\msg -> pure msg)
  assert (o == "Non-exhaustive patterns in function g") "catch receives the same text"
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("partial functions compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("function_match_failure_text").exec()
        .expect("each failure should be the function's own, caught with GHC's text");

    // Uncaught, it ends the program where the value is demanded.
    expect_raise_after_before(&[
        (
            "g :: Int -> Int\ng x | x > 5 = 1\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  let v = g 2\n  print (g 6 + 1)\n  print (v + 1)\n  putStrLn \"after\"\n",
            "Non-exhaustive patterns in function g",
        ),
    ]);
}

// A case that no alternative matches raises GHC's error for the construct,
// "Non-exhaustive patterns in case" (GHC puts the source span in front),
// as an ordinary error: `try` hands a handler exactly that text, with no
// position of the generated Lua in front. One text for every way the
// compiler emits a case — the body of a function, a copy inlined where the
// scrutinee is a constant, a suspended value, an action, guards that all
// fail, the fall-through of alternatives the parser lowers — and for a
// case inside a local function, whose own failure names the function. A
// lambda's failed pattern is "Non-exhaustive patterns in lambda". Before,
// a case over number or string literals in value position ended without a
// failing branch and evaluated to Lua's nil. The accepting side, and the
// agreement with GHC on WHEN each fails, is case_match_failure.mll. (Q105)
#[test]
fn case_without_a_matching_alternative_raises_ghcs_error() {
    let source = r#"
data T = A | B Int

inBody :: (Int, Bool) -> Int
inBody p = case p of
  (1, _) -> 1
  (2, True) -> 2

inlined :: Int -> Int
inlined x = case x of
  1 -> 10
  2 -> 20

overString :: String -> Int
overString s = case s of
  "a" -> 1

guarded :: T -> Int
guarded t = case t of
  A | False -> 0
  B n | n > 0 -> n

lowered :: Maybe Int -> Int
lowered m = case m of
  Just n | Just v <- Just n, v > 5 -> v
  Nothing -> 0

inLocal :: Int -> Int
inLocal n = go n
  where
    go m = case m of
      n | n > 5 -> 1

asAction :: Int -> IO ()
asAction x = case x of
  1 -> putStrLn "one"

message :: Either String a -> String
message r = case r of
  Left msg -> msg
  Right _ -> "no failure"

main :: IO ()
main = do
  a <- try (print (inBody (2, False)))
  assert (message a == "Non-exhaustive patterns in case") "a function's body"
  b <- try (print (inlined 6 + 1))
  assert (message b == "Non-exhaustive patterns in case") "a copy inlined over a constant"
  c <- try (print (overString "z"))
  assert (message c == "Non-exhaustive patterns in case") "string literals"
  d <- try (print (guarded A + guarded (B 0)))
  assert (message d == "Non-exhaustive patterns in case") "guards that all fail"
  e <- try (print (lowered (Just 1)))
  assert (message e == "Non-exhaustive patterns in case") "alternatives the parser lowers"
  f <- try (print (inLocal 1))
  assert (message f == "Non-exhaustive patterns in case") "a case inside a local function"
  g <- try (asAction 5)
  assert (message g == "Non-exhaustive patterns in case") "an action"
  let suspended = inlined 7
  h <- try (pure suspended)
  assert (message h == "no failure") "a suspended case fails only when demanded"
  i <- try (print suspended)
  assert (message i == "Non-exhaustive patterns in case") "the suspended case, demanded"
  j <- try (print ((\(B n) -> n) A))
  assert (message j == "Non-exhaustive patterns in lambda") "a lambda's pattern"
  k <- catch (print (inlined 9) >> pure "printed") (\msg -> pure msg)
  assert (k == "Non-exhaustive patterns in case") "catch receives the same text"
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("partial cases compile, with a warning for the literal ones")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("case_match_failure_text").exec()
        .expect("each failure should be the case's own, caught with GHC's text");

    // Uncaught, it ends the program where the value is demanded.
    expect_raise_after_before(&[
        (
            "g :: Int -> Int\ng x = case x of\n  1 -> 10\n  2 -> 20\n\nmain :: IO ()\nmain = do\n  putStrLn \"before\"\n  let v = g 6\n  print (g 1 + 1)\n  print (v + 1)\n  putStrLn \"after\"\n",
            "Non-exhaustive patterns in case",
        ),
    ]);
}

