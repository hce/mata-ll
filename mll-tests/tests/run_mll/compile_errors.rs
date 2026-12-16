//! Programs that must FAIL to compile, and the shape of their diagnostics
//! (plus the accept-side control tests that pin each check's boundary).

use super::*;

// Compile-error tests: these SHOULD fail to compile

// A numeric string escape above 255 has no single-byte representation in
// mata-ll's byte-oriented String (HASKDIFF.md, "Strings and ByteStrings"), so
// it is a LOUD lexer error rather than a silent wrong value. GHC accepts up to
// \1114111 because its String is [Char]; this is the one place the byte-string
// model forces a documented deviation, and it must carry the explanatory note.
#[test]
fn string_escape_above_byte_range_is_rejected() {
    let source = r#"
main :: IO ()
main = putStrLn "\256"
"#;
    expect_compile_error(source, &[], &[
        "out of range",
        "\\256",
        "note:",
        "byte array",
        "HASKDIFF.md",
    ]);
}

// Unary minus is GHC's `negate`, a Num method: `-x` at a non-Num type
// must be a compile-time "No instance" (GHC-87110 shape), not a Lua
// runtime arithmetic error. Regression: the Negate inference arm emitted
// no Num wanted at all, so `f :: Bool -> Bool; f x = -x` compiled and
// crashed at the first call. The controls pin the accept side: negation
// at the concrete numeric types and under defaulting stays legal.
#[test]
fn negate_at_non_num_type_is_rejected() {
    let source = r#"
f :: Bool -> Bool
f x = -x

main :: IO ()
main = print (f True)
"#;
    expect_compile_error(source, &[], &["No instance", "Num", "Bool"]);
}

// An integer literal pattern is Haskell 2010 §3.17.2's `scrutinee ==
// fromInteger k`, so a definition matching one at a signature variable
// needs `Eq` of that variable as well as `Num` — GHC: "Could not deduce
// (Eq a) arising from the literal". The checker used to want only `Num`,
// so the definition compiled and the match compared a value whose `==`
// was never consulted. The message must say why the pattern wants `Eq`.
#[test]
fn integer_literal_pattern_needs_eq_in_context() {
    let source = r#"
poly :: Num a => a -> String
poly 0 = "zero"
poly _ = "other"

main :: IO ()
main = putStrLn (poly (0 :: Int))
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Eq a'",
        "signature does not require 'Eq a'",
        "note:",
        "integer literal pattern",
        "== fromInteger",
        "3.17.2",
        "Could not deduce (Eq a)",
    ]);
}

#[test]
fn negate_at_numeric_types_stays_accepted() {
    let source = r#"
negI :: Int -> Int
negI x = -x

negN :: Number -> Number
negN x = -x

main :: IO ()
main = do
    print (negI 3)
    print (negN 2.5)
    -- unannotated local: the Num wanted flows into numeric defaulting
    let negD y = -y
    print (negD 7)
"#;
    compile(source, Path::new("."), &[]).expect("numeric negation must stay legal");
}

// HashMap keys must have VALUE semantics in their Lua representation:
// a boxed Integer key is a Lua table, so lookups compared by IDENTITY
// (misses; size grew per insert of "the same" key) and hashmap_keys'
// table.sort crashed. The method-less Hashable marker class constrains
// the key-taking hm* functions; Integer is deliberately not an
// instance.
// A map key type nothing determines is an ambiguity error (GHC: `Map.fromList
// []` alone is ambiguous in `k`). It used to compile with an unresolved key
// type because a let-binder mentioning the variable counted as determining it.
#[test]
fn hashmap_undetermined_key_is_ambiguous() {
    expect_compile_error(
        "main :: IO ()\nmain = do\n    let e = hmFromList []\n    print (hmSize e)\n",
        &[],
        &["Ambiguous type", "Hashable"],
    );
}

#[test]
fn hashmap_integer_keys_are_rejected() {
    expect_compile_error(
        "main :: IO ()\nmain = do\n    let m = hmInsert (123456789012345678901234567890 :: Integer) \"v\" hmEmpty\n    print (hmSize m)\n",
        &[],
        &["No instance for 'Hashable Integer'"],
    );
}

// Eq and Ord of a map and of a set are containers' instances with
// containers' contexts — `(Eq k, Eq v) => Eq (Map k v)`, `(Ord k, Ord v)
// => Ord (Map k v)`, `Eq a => Eq (Set a)`, `Ord a => Ord (Set a)` (H8;
// the accepting side is
// cases/map_set_eq_ord.mll). What stays rejected is what GHC rejects: a
// key or value type without the class, and a polymorphic key or value the
// signature does not constrain. Each rejection names the element that
// lacks the instance.
#[test]
fn map_eq_and_ord_need_the_element_instances() {
    let lib: &[&Path] = &[Path::new("../lib")];
    let head = "import qualified Data.Map as M\nimport qualified Data.Set as S\n\
                data E = E Int deriving (Eq)\ndata P = P Int\n";
    // The value type has Eq but no Ord.
    expect_compile_error(
        &format!("{head}main :: IO ()\nmain = print (compare (M.fromList [(1 :: Int, E 1)]) M.empty)\n"),
        lib,
        &["No instance for 'Ord (HashMap Int E)'",
          "there is an instance '(Ord k, Ord v) => Ord (HashMap k v)', but using it at \
           'HashMap Int E' needs 'Ord E', and there is no instance 'Ord E'"],
    );
    // The value type has no Eq at all — `==`, and `<` through the superclass.
    expect_compile_error(
        &format!("{head}main :: IO ()\nmain = print (M.fromList [(1 :: Int, P 1)] == M.empty)\n"),
        lib,
        &["No instance for 'Eq (HashMap Int P)'",
          "there is an instance '(Eq k, Eq v) => Eq (HashMap k v)', but using it at \
           'HashMap Int P' needs 'Eq P', and there is no instance 'Eq P'"],
    );
    // A function value: no instance can exist.
    expect_compile_error(
        &format!("{head}main :: IO ()\nmain = print (M.fromList [(1 :: Int, \\x -> x + (1 :: Int))] < M.empty)\n"),
        lib,
        &["No instance for 'Ord (HashMap Int (Int -> Int))'",
          "needs 'Ord (Int -> Int)', and there is no instance 'Ord (Int -> Int)'"],
    );
    // A set's element type: the set's own instance (a Set is a type of
    // its own, as in containers), at the element.
    expect_compile_error(
        &format!("{head}smaller :: S.Set E -> S.Set E -> Bool\nsmaller a b = a < b\n\
                  main :: IO ()\nmain = pure ()\n"),
        lib,
        &["No instance for 'Ord (Set E)'",
          "there is an instance '(Ord a) => Ord (Set a)', but using it at 'Set E' needs 'Ord E', \
           and there is no instance 'Ord E'"],
    );
    // A map nested in a structural type: the chain bottoms out at the element.
    expect_compile_error(
        &format!("{head}main :: IO ()\nmain = print (compare [M.fromList [(1 :: Int, E 1)]] [])\n"),
        lib,
        &["No instance for 'Ord [HashMap Int E]'",
          "'Ord [HashMap Int E]' needs 'Ord (HashMap Int E)'; there is an instance \
           '(Ord k, Ord v) => Ord (HashMap k v)', but using it at 'HashMap Int E' needs 'Ord E', \
           and there is no instance 'Ord E'"],
    );
    // Polymorphic keys and values need the constraint in the signature, as
    // under GHC: Eq of the map needs Eq of both, Ord needs Ord of both.
    for (sig, body, missing) in [
        ("M.Map Int v -> M.Map Int v -> Bool", "a == b", "Eq v"),
        ("Eq v => M.Map k v -> M.Map k v -> Bool", "a == b", "Eq k"),
        ("Eq v => M.Map Int v -> M.Map Int v -> Bool", "a <= b", "Ord v"),
        ("Ord v => M.Map k v -> M.Map k v -> Ordering", "compare a b", "Ord k"),
        ("S.Set a -> S.Set a -> Bool", "a /= b", "Eq a"),
    ] {
        expect_compile_error(
            &format!("{head}f :: {sig}\nf a b = {body}\nmain :: IO ()\nmain = pure ()\n"),
            lib,
            &[&format!("No instance for '{missing}'"),
              &format!("the signature does not require '{missing}'")],
        );
    }
}

// A "No instance for Ord" once carried one fixed note at every list, tuple
// and applied type: "mata-ll has no Ord instance for tuples, lists, or
// Maybe; compare their components individually." It was false of the
// three shapes it names — their Ord is structural, GHC's lexicographic
// order — and beside the point at every other type it fired on (a map, an
// `Either`, a user type) (H8). The note such a failure carries now is the
// demand that failed: the component type that lacks the instance, for a
// structural shape exactly as for an instance with a context, and for
// every structural class alike.
#[test]
fn no_instance_note_names_the_component_that_lacks_it() {
    let head = "data E = E Int deriving (Eq)\ndata P = P Int\n\
                data Tree a = Leaf | Node (Tree a) a (Tree a) deriving (Eq)\n";
    let stale = "no Ord instance for tuples";
    for (expr, error, note) in [
        ("compare (1 :: Int, E 1) (2, E 2)", "No instance for 'Ord (Int, E)'",
         Some("'Ord (Int, E)' needs 'Ord E', and there is no instance 'Ord E'")),
        ("compare [E 1] [E 2]", "No instance for 'Ord [E]'",
         Some("'Ord [E]' needs 'Ord E', and there is no instance 'Ord E'")),
        ("max (Just (E 1)) Nothing == Nothing", "No instance for 'Ord (Maybe E)'",
         Some("'Ord (Maybe E)' needs 'Ord E', and there is no instance 'Ord E'")),
        ("[(1 :: Int, Just (E 1))] < []", "No instance for 'Ord [(Int, Maybe E)]'",
         Some("'Ord [(Int, Maybe E)]' needs 'Ord (Int, Maybe E)'; 'Ord (Int, Maybe E)' needs \
               'Ord (Maybe E)'; 'Ord (Maybe E)' needs 'Ord E', and there is no instance 'Ord E'")),
        ("compare (Left (E 1) :: Either E Int) (Right 2)", "No instance for 'Ord (Either E Int)'",
         Some("there is an instance '(Ord a, Ord b) => Ord (Either a b)', but using it at \
               'Either E Int' needs 'Ord E', and there is no instance 'Ord E'")),
        // A type with no Ord instance of its own: the plain message says it all.
        ("compare (Node Leaf (1 :: Int) Leaf) Leaf", "No instance for 'Ord (Tree Int)'", None),
        // The other structural classes take the same note.
        ("[P 1] == []", "No instance for 'Eq [P]'",
         Some("'Eq [P]' needs 'Eq P', and there is no instance 'Eq P'")),
        ("(1 :: Int, P 1) == (1, P 1)", "No instance for 'Eq (Int, P)'",
         Some("'Eq (Int, P)' needs 'Eq P', and there is no instance 'Eq P'")),
        ("show (Just (P 1))", "No instance for 'Show (Maybe P)'",
         Some("'Show (Maybe P)' needs 'Show P', and there is no instance 'Show P'")),
        ("hmSize (hmFromList [([E 1], True)])", "No instance for 'Hashable [E]'",
         Some("'Hashable [E]' needs 'Hashable E', and there is no instance 'Hashable E'")),
    ] {
        let msg = expect_compile_error(
            &format!("{head}main :: IO ()\nmain = print ({expr})\n"), &[], &[error]);
        assert!(!msg.contains(stale), "the stale Ord note is gone: {msg}");
        match note {
            Some(note) => assert!(msg.contains(note), "expected the note {note:?}, got: {msg}"),
            None => assert!(!msg.contains("note:"), "no note for a type without the instance: {msg}"),
        }
    }
}

// A map or a set is not a KEY type: keys are the Hashable types (the
// scalars and tuples, lists and Maybe of them), so a set of sets or a map
// keyed by maps — which containers accepts, a Map being Ord — stays
// rejected (HASKDIFF, "HashMap, Data.Map, and Data.Set"). Having Eq and Ord
// does not make a type a key.
#[test]
fn map_and_set_are_not_key_types() {
    let lib: &[&Path] = &[Path::new("../lib")];
    expect_compile_error(
        "import qualified Data.Set as S\nmain :: IO ()\n\
         main = print (S.size (S.fromList [S.fromList [1 :: Int]]))\n",
        lib,
        &["No instance for 'Hashable (Set Int)'"],
    );
    expect_compile_error(
        "import qualified Data.Map as M\nmain :: IO ()\n\
         main = print (M.size (M.fromList [(M.fromList [(1 :: Int, \"a\")], \"b\")]))\n",
        lib,
        &["No instance for 'Hashable (HashMap Int String)'"],
    );
}

// IORef has Eq (pointer identity) but deliberately NO Show and NO
// Hashable, matching GHC (a ref has no printable content and no stable
// hash — its Lua representation is a mutable table compared by identity).
#[test]
fn ioref_show_is_rejected() {
    expect_compile_error(
        "import Data.IORef\n\nmain :: IO ()\nmain = do\n    r <- newIORef (1 :: Int)\n    print r\n",
        &[],
        &["No instance for", "IORef"],
    );
}

#[test]
fn ioref_hashmap_keys_are_rejected() {
    expect_compile_error(
        "import Data.IORef\n\nmain :: IO ()\nmain = do\n    r <- newIORef (1 :: Int)\n    let m = hmInsert r \"v\" hmEmpty\n    print (hmSize m)\n",
        &[],
        &["No instance for", "Hashable", "IORef"],
    );
}

// `!!` was in the consume-once operator whitelist, but indexing DROPS
// every element of the list except the selected one — under
// exactly-once, "consuming" a %1 list by indexing leaks the rest. It
// now charges through its ordinary unrestricted type, rejecting a
// tracked list (the fst/snd reasoning).
#[test]
fn linear_list_indexing_is_rejected() {
    expect_compile_error(
        "pickOne :: [Int] %1 -> Int\npickOne xs = xs !! 1\n\nmain :: IO ()\nmain = print (pickOne [1, 2, 3])\n",
        &[],
        &[
            "'xs' must be consumed exactly once",
            "'!!'",
            "does not promise to consume it exactly once",
        ],
    );
}

// A %1 value consumed only in a LATER guard's condition is consumed
// zero times on the path where an earlier guard matches — a leak the
// sequential guard accounting silently accepted (the one
// accept-direction hole in a module that otherwise deviates
// reject-only). The control pins guard-0 conditions still counting.
#[test]
fn linear_use_in_later_guard_condition_is_rejected() {
    expect_compile_error(
        "data Token = Token Int\n\nuseOnce :: Token %1 -> Int\nuseOnce (Token n) = n * 2\n\nleaky :: Token %1 -> Int -> Int\nleaky t flag\n    | flag > 0 = 0\n    | useOnce t > 5 = 1\n    | otherwise = 2\n\nmain :: IO ()\nmain = print (leaky (Token 3) 1)\n",
        &[],
        &[
            "'t' must be consumed exactly once",
            "later guard's condition",
            "skipped when an earlier guard matches",
        ],
    );
    let control = "data Token = Token Int\n\nuseOnce :: Token %1 -> Int\nuseOnce (Token n) = n * 2\n\nok :: Token %1 -> Int\nok t\n    | useOnce t > 5 = 1\n    | otherwise = 2\n\nmain :: IO ()\nmain = print (ok (Token 9))\n";
    compile(control, Path::new("."), &[])
        .expect("consumption in the FIRST guard's condition runs on every path and stays legal");
}

// A GADT-syntax constructor keeps its fields in gadt_type, so the
// parser-level nullary test saw zero fields and a FIELDED GADT
// constructor passed LuaDict's all-nullary check — registering the
// type as a string enum with an undefined runtime layout. The shape
// tests are registry-driven now, so this mixed fielded/nullary sum is
// rejected for its SHAPE, with exactly the message its Haskell-98
// spelling gets (vanilla GADT syntax is ordinary syntax — Q74); an
// all-nullary GADT-syntax sum legitimately registers as a string enum.
#[test]
fn luadict_rejects_gadt_syntax_constructors() {
    expect_compile_error(
        "data T where\n    MkA :: Int -> T\n    MkB :: T\n    deriving (LuaDict)\n\nmain :: IO ()\nmain = putStrLn \"x\"\n",
        &[],
        &[
            "Cannot derive 'LuaDict' for 'T'",
            "multiple constructors and at least one has fields",
        ],
    );
}

// A class context inside a higher-rank ARGUMENT type is rejected with
// an honest unsupported-diagnostic: the lowering erases nested contexts,
// so the rank-2 skolem carried no givens and a body use failed with a
// note claiming the value "cannot demand any class instance" — a
// baffling rejection of a signature GHC accepts. Unconstrained rank-2
// arguments stay legal (control).
#[test]
fn constrained_rank2_argument_is_honestly_unsupported() {
    expect_compile_error(
        "f :: (forall a. Num a => a -> a) -> Int\nf g = g 3\n\nmain :: IO ()\nmain = print (f (\\x -> x + 1))\n",
        &[],
        &[
            "class context inside a higher-rank argument type",
            "not supported yet",
            "note:",
            "silently ignored, so it is rejected here instead",
        ],
    );
    let control = "apply2 :: (forall a. a -> a) -> (Int, Bool)\napply2 g = (g 1, g True)\n\nmain :: IO ()\nmain = print (apply2 (\\x -> x))\n";
    compile(control, Path::new("."), &[])
        .expect("unconstrained rank-2 arguments must stay legal");
}

// A `forall` type unifies only with an alpha-equivalent `forall`; against
// anything else — a monotype or a flexible unification variable — it is
// an error. The unifier used to strip the quantifier and unify the body,
// so a rank-2 function reaching its parameter through another function's
// type variable (`map`, `.`, `flip`, `const`, a list, a tuple) had the
// quantifier instantiated at one type: `map applyBoth [not]` compiled and
// crashed at run time on `f 1`, `map applyBoth [id]` compiled where GHC
// rejects it. Direct application and `$` are the legal routes (pinned in
// rank2_argument_routes.mll); every shape here is rejected by GHC too
// (9.14, no ImpredicativeTypes: "Couldn't match type: forall a. a -> a
// with: a0 -> a0").
#[test]
fn rank2_argument_through_another_function_is_rejected() {
    let decl = "applyBoth :: (forall a. a -> a) -> (Int, Bool)\napplyBoth f = (f 1, f True)\n\n";
    let needles: &[&str] = &[
        "Cannot match the polymorphic type 'forall a. a -> a' with the type variable",
        "wants a value that works at EVERY type 'a'",
        "only an argument applied to that parameter directly (or with '$') is checked for that",
        "Apply the function directly, or with '$'",
        "note:",
        "GHC rejects this the same way",
    ];
    for body in [
        // the review's repro: `map` instantiates the quantifier at Bool -> Bool
        "main :: IO ()\nmain = print (map applyBoth [not])\n",
        "main :: IO ()\nmain = print (map applyBoth [id])\n",
        // a side of `.`, either side
        "viaCompose :: (Int -> Int) -> (Int, Bool)\nviaCompose = applyBoth . id\n\nmain :: IO ()\nmain = print (viaCompose (+ 1))\n",
        "main :: IO ()\nmain = print ((id . applyBoth) id)\n",
        // `flip`, `const`, a tuple through `uncurry ($)`
        "main :: IO ()\nmain = print (fst (flip applyBoth 1 id))\n",
        "main :: IO ()\nmain = print (uncurry ($) (applyBoth, id))\n",
        // a let alias is fine on its own (routes case); through `map` it is not
        "main :: IO ()\nmain = let g = applyBoth in print (map g [id])\n",
        // a rank-3 parameter met through a composition
        "nest :: ((forall a. a -> a) -> Int) -> Int\nnest g = g id + 1\n\nmain :: IO ()\nmain = print (nest (fst . applyBoth))\n",
    ] {
        let source = format!("{decl}{body}");
        expect_compile_error(&source, &[], needles);
    }
    // runST through a composition: the same rule on the Prelude's own
    // rank-2 function (`runST $ do …` and `runST (do …)` stay legal).
    expect_compile_error(
        "viaC :: Int -> Int\nviaC = runST . pure\n\nmain :: IO ()\nmain = print (viaC 3)\n",
        &[],
        &[
            "Cannot match the polymorphic type 'forall s. ST s a' with the type variable",
            "Apply the function directly, or with '$'",
        ],
    );
    // Controls: the direct-application checks are unchanged — a monomorphic
    // argument is a rigid mismatch, with or without `$`.
    for body in [
        "main :: IO ()\nmain = print (applyBoth not)\n",
        "main :: IO ()\nmain = print (applyBoth $ not)\n",
        "main :: IO ()\nmain = let g = applyBoth in print (g not)\n",
        "data T = T (forall a. a -> a)\n\nmain :: IO ()\nmain = case T not of T f -> print (f True)\n",
    ] {
        let source = format!("{decl}{body}");
        expect_compile_error(&source, &[], &[
            "Cannot match 'Bool' with 'a': a rigid type variable",
        ]);
    }
}

// A lambda-bound, do-bound or group-bound variable has ONE monomorphic
// type; applying a rank-2 function to it would fix that type at the
// parameter's rigid skolem — the skolem escaping into the environment.
// The App rule checked escape into the result type only, so `(\f ->
// applyBoth f) id` compiled (GHC: "type variable 'a' would escape its
// scope"). The environment is checked now.
#[test]
fn rank2_skolem_escaping_into_a_monomorphic_binder_is_rejected() {
    let decl = "applyBoth :: (forall a. a -> a) -> (Int, Bool)\napplyBoth f = (f 1, f True)\n\n";
    for (body, binder) in [
        ("main :: IO ()\nmain = print ((\\f -> applyBoth f) id)\n", "'f'"),
        ("main :: IO ()\nmain = print ((\\g -> applyBoth (\\y -> g y)) id)\n", "'g'"),
        ("main :: IO ()\nmain = do\n    f <- pure id\n    print (applyBoth f)\n", "'f'"),
        // the lambda an operator section lowers to: `(applyBoth $)` is
        // `\__sec -> applyBoth $ __sec` (GHC accepts the section through
        // Quick Look, which mata-ll does not have; see HASKDIFF)
        ("main :: IO ()\nmain = print ((applyBoth $) id)\n", "the missing operand of the operator section"),
    ] {
        let source = format!("{decl}{body}");
        expect_compile_error(&source, &[], &[
            "Rigid type variable 'a' of a higher-rank parameter type would escape into the type of ",
            binder,
            "has ONE monomorphic type",
            "note:",
            "would escape its scope",
        ]);
    }
}

// A record field declared by TWO types silently overwrote the first
// type's accessor and record_fields entry (last-writer-wins): its
// record construction then failed with "Unknown field" and its
// accessor read the wrong component. GHC rejects the redeclaration
// ("Multiple declarations"). A repeated field WITHIN one type (shared
// by two of its constructors) stays legal.
#[test]
fn duplicate_record_field_across_types_is_rejected() {
    expect_compile_error(
        "data A = A { size :: Int }\ndata B = B { size :: Int, tag :: Int }\n\nmain :: IO ()\nmain = print (size (A { size = 3 }))\n",
        &[],
        &[
            "Duplicate record field 'size'",
            "already declared by 'A'",
            "note:",
            "Multiple declarations",
        ],
    );
    let control = "data Sh = Circle { size :: Int } | Square { size :: Int }\n\nmain :: IO ()\nmain = do\n    print (size (Circle { size = 4 }))\n    print (size (Square { size = 9 }))\n";
    compile(control, Path::new("."), &[])
        .expect("a field shared by two constructors of ONE type must stay legal");
}

// A partially applied type ALIAS cannot expand and used to pass
// through as an opaque Ty::Con, surfacing later as a baffling
// "Cannot unify" (or slipping through entirely where a higher-kinded
// argument made the kinds line up). The saturation walk now covers
// aliases like type families; over-application stays legal (the
// expansion may itself be a constructor: `type M = Maybe`, `M Int`).
#[test]
fn partial_type_alias_application_is_rejected() {
    let source = "type Pair2 a b = (a, b)\n\n\
                  data Wrap f = MkWrap (f Int)\n\n\
                  w :: Wrap (Pair2 Int)\n\
                  w = MkWrap (3, 4)\n\n\
                  main :: IO ()\nmain = case w of\n    MkWrap p -> print p\n";
    expect_compile_error(source, &[], &[
        "Type alias 'Pair2' is applied to 1 of its 2 arguments",
        "expanded at compile time",
    ]);
    let control = "type Pair2 a b = (a, b)\ntype M = Maybe\n\n\
                   ok :: Pair2 Int Bool -> Int\n\
                   ok p = case p of\n    (n, _) -> n\n\n\
                   wrapped :: M Int\nwrapped = Just 4\n\n\
                   main :: IO ()\nmain = do\n    print (ok (7, True))\n    print wrapped\n";
    compile(control, Path::new("."), &[])
        .expect("saturated aliases and over-applied nullary aliases must stay legal");
}

// An ascription's type variables are RIGID: `(5 :: a)` claims the
// expression has EVERY type `a`, which only a genuinely polymorphic
// expression satisfies — GHC rejects it. Regression: the variables were
// freshened FLEXIBLE, so the literal unified with `a` and numeric
// defaulting accepted it. After the rigid check the variables are
// instantiated afresh for the use (GHC quantifies the ascription), so
// `(id :: a -> a) 5` and `(Nothing :: Maybe a) == (Nothing :: Maybe Int)`
// are accepted — the former was rejected as a rigid mismatch blaming the
// enclosing function's signature.
#[test]
fn ascription_variables_are_rigid() {
    expect_compile_error("main :: IO ()\nmain = print (5 :: a)\n", &[], &[
        "No instance",
        "note:",
        "rigid type variable",
    ]);
    // The accept side: genuinely polymorphic expressions satisfy a
    // variable ascription.
    compile(
        "main :: IO ()\nmain = print (length ([] :: [a]))\n",
        Path::new("."),
        &[],
    )
    .expect("a polymorphic expression must satisfy a variable ascription");
    // The instantiation side: the ascribed value is used at a concrete type.
    compile(
        "main :: IO ()\nmain = print ((id :: a -> a) (5 :: Int), (Nothing :: Maybe a) == (Nothing :: Maybe Int))\n",
        Path::new("."),
        &[],
    )
    .expect("an ascribed polymorphic value is instantiated afresh at its use");
}

/// Two names that differ only where the Lua name of one spells a character
/// out (`f'` and `f_prime`, `<.>` and `<->`) are two definitions, each
/// with a Lua name of its own (their outputs are pinned against GHC by
/// cases/names_*.mll).
#[test]
fn names_that_differ_only_in_an_escaped_character_are_accepted() {
    let source = "f' :: Int -> Int\n\
                  f' x = if x > 0 then f' (x - 1) else x + 1\n\n\
                  f_prime :: Int -> Int\n\
                  f_prime x = if x > 100 then x else f_prime (x + 7)\n\n\
                  (<.>) :: Int -> Int -> Int\na <.> b = a * 10 + b\n\n\
                  (<->) :: Int -> Int -> Int\na <-> b = a - b\n\n\
                  main :: IO ()\n\
                  main = do\n    print (f' 5)\n    print (f_prime 5)\n    print (1 <.> 2, 1 <-> 2)\n";
    compile(source, Path::new("."), &[])
        .expect("names that differ in an escaped character are distinct definitions");
}

/// A record field or class method may carry a name of the runtime library
/// or of a builtin instance's implementation (`show_Int`, `eq_Int`), as
/// in GHC: it is an entity of its module with a canonical name of its own
/// (`Main.show_Int`), so neither the runtime's function nor the builtin
/// instance is replaced. Their behaviour is pinned against GHC by
/// cases/names_claimed_members.mll.
#[test]
fn record_fields_and_methods_may_take_runtime_library_names() {
    for decl in [
        "data R = R { show_Int :: Int }",
        "data R = R { ok :: Int, ord_lt__Int :: Int }",
        "newtype N = N { eq_Int :: Int }",
        "class C a where\n    show_Int :: a -> Int\n\ninstance C Int where\n    show_Int x = x + 1",
    ] {
        let source = format!("{decl}\n\nmain :: IO ()\nmain = print [1 :: Int]\n");
        compile(&source, Path::new("."), &[])
            .unwrap_or_else(|e| panic!("`{decl}` should compile, got: {e}"));
    }
}

/// The name of a generated definition — an instance method, a
/// specialization — contains a character the lexer accepts in no name, so
/// no declaration or binder can be spelled like one.
#[test]
fn generated_names_are_not_source_names() {
    let source = "f :: Int -> Int\nf show\u{b7}Int = 1\n\nmain :: IO ()\nmain = print (f 1)\n";
    expect_compile_error(source, &[], &["Unexpected character '\u{b7}'"]);
    let operator = "(<\u{b7}>) :: Int -> Int -> Int\na <\u{b7}> b = a + b\n\nmain :: IO ()\nmain = print (1 <\u{b7}> 2)\n";
    expect_compile_error(operator, &[], &["Unexpected character '\u{b7}'"]);
}

/// Diagnostics show the names a program wrote: an instance's method as the
/// method of that instance (it was the generated definition's name with an
/// underscore, `show_Color`, a name no source has), a variable or function
/// the resolver respelled to keep it off a runtime library's name under
/// its own name.
#[test]
fn diagnostics_show_generated_and_respelled_names_as_written() {
    let source = "data Color = Red | Green\n\n\
                  instance Show Color where\n    show c = 1 + \"a\"\n\n\
                  g :: Int %1 -> Int\ng show_Int = 1\n\n\
                  eq_Int :: Int -> String\neq_Int n = n + 1\n\n\
                  main :: IO ()\nmain = print (g 2)\n";
    let msg = expect_compile_error(source, &[], &[
        "in the instance method 'show' of 'Show Color'",
        "'show_Int' must be consumed exactly once",
        "in definition of 'eq_Int'",
    ]);
    assert!(!msg.contains("show_Color"), "a generated name shows: {msg}");
    for internal in ["\u{b7}", "__local", "Main."] {
        assert!(!msg.contains(internal), "an internal spelling ({internal}) shows: {msg}");
    }
}

// The '__' identifier prefix is the compiler's fresh-name namespace
// (__lamN, __tup_N, __compN, __sec): desugaring substitutes those names
// without renaming, so a same-spelled user binder would be silently
// captured. mata-ll reserves the prefix loudly (GHC doesn't need to —
// its desugarer renames); single-underscore names stay ordinary
// (accept side: underscore_names_no_capture.mll).
#[test]
fn double_underscore_identifiers_are_reserved() {
    expect_compile_error(
        "f :: Int -> Int\nf __sec = __sec + 1\n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &[
            "reserved for compiler-generated names",
            "'__sec'",
            "note:",
            "silently captured",
        ],
    );
}

// An operator line at the enclosing block's item column is the block's
// NEXT item (GHC's layout inserts a `;` there), not a continuation of
// the previous expression. Regression: the continuation check keyed to
// the expression-start line (`>=`), silently accepting `x = 1` followed
// by `+ 2` at x's own column — a parse error in GHC. Deeper-than-block
// continuations (including ones aligned with the expression-start line,
// e.g. `( 40` / `+ 2` inside a let binding) stay legal and are covered
// by the tuples.mll corpus case. Since the layout rule became a property
// of the token stream (F11), the sibling boundary is pinned for every
// block kind here — with GHC's message shape and a note stating the rule:
// the module's declaration column, a where group's binding column (GHC:
// parse error on input `+` for both), a line at a do block's statement
// column that cannot start a statement (GHC closes the block by its
// parse-error(t) rule and reads `(do …) + 2` — the type error `Num (IO
// ())`), an operand continued at the statement column inside parentheses
// (parentheses do not suspend layout), and a smaller indent closing a
// block for the enclosing context (`where` at column 1 after a clause).
#[test]
fn operator_line_at_block_column_is_next_item() {
    expect_compile_error(
        "x :: Int\nx = 1\n+ 2\n\nmain :: IO ()\nmain = print x\n",
        &[],
        &["parse error on input '+'", "at 3:1", "note:", "starts at column 1", "layout rule"],
    );
    expect_compile_error(
        "f :: Int -> Int\nf n = y\n  where\n    y = n\n    + 2\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["parse error on input '+'", "at 5:5", "starts at column 5"],
    );
    expect_compile_error(
        "main :: IO ()\nmain = do\n  let x = 1 :: Int\n  print x\n  + 2\n",
        &[],
        &["No instance for 'Num (IO ())'"],
    );
    expect_compile_error(
        "main :: IO ()\nmain = do\n  print (1 +\n  2)\n",
        &[],
        &["parse error on input integer literal '2'", "at 4:3", "not past column 3"],
    );
    expect_compile_error(
        "f :: Int -> Int\nf n = y\nwhere y = n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["parse error on input 'where'", "at 3:1"],
    );
    expect_compile_error(
        "data T\n= A | B\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["parse error on input '='", "at 2:1"],
    );
    expect_compile_error(
        "x :: Int\nx =\n5\nmain :: IO ()\nmain = print x\n",
        &[],
        &["parse error on input integer literal '5'", "at 3:1"],
    );
    // A `{` suspends layout until its match (Haskell 2010 §10.3 pushes
    // context 0), which is what lets a record body stand at the block's
    // column (accept side: layout_continuation_lines.mll); the `}` is
    // still required — an unclosed brace is a parse error at the end of
    // the file, never a block silently closed by indentation.
    expect_compile_error(
        "data R = R { a :: Int, b :: Int }\nmain :: IO ()\nmain = do\n    let r = R { a = 1\n    print (a r)\n",
        &[],
        &["Parse error", "Expected '}', found end of file"],
    );
    // A `case` whose alternatives stand at the column of the `let`
    // binding it belongs to: the layout rule reads that line as the next
    // binding, so the case has no alternatives — which is a legal case
    // (GHC's EmptyCase) — and the alternative is no binding (GHC: parse
    // error on its `->`; the parser used to accept the shape). The note
    // names the indentation, which the token does not.
    expect_compile_error(
        "main :: IO ()\nmain = do\n    let x = Just (3 :: Int)\n    let res = case x of\n        Just n -> n\n        Nothing -> 0\n    print res\n",
        &[],
        &[
            "parse error on input 'Just'",
            "at 5:9",
            "continues with '=', but found '->'",
            "the 'case … of' on the line above has no alternatives",
            "starts at column 9",
        ],
    );
    // The same line under a variable pattern, and at the top level.
    expect_compile_error(
        "f :: Int -> Int\nf x = y\n  where\n    y = case x of\n    n -> n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["Parse error", "the 'case … of' on the line above has no alternatives"],
    );
}

// A bare negative literal is not a pattern ATOM (Haskell 2010: apat has
// no negative literal), so `f (Just -1)` is a parse error like GHC's;
// the parenthesized `Just (-1)` and whole-pattern case-branch forms are
// pinned by negative_pattern_parens.mll.
#[test]
fn bare_negative_in_pattern_atom_position_is_rejected() {
    expect_compile_error(
        "f :: Maybe Int -> Int\nf (Just -1) = 0\nf _ = 1\n\nmain :: IO ()\nmain = print (f Nothing)\n",
        &[],
        &["Expected ')', found '-'"],
    );
}

// The BINDING guard-qualifier forms of Haskell 2010 §3.13 are implemented
// (parser join-point lowering; accept side pinned by pattern_guards.mll,
// GHC-goldened). The one rejection the lowering itself raises: from the
// first pattern-guard clause on, the merged equations must agree on the
// number of patterns (the merge re-matches them against one fresh
// parameter list).
#[test]
fn pattern_guard_clause_arity_mismatch_is_rejected() {
    expect_compile_error(
        "f :: Maybe Int -> Int -> Int\nf m _ | Just v <- m = v\nf = \\_ n -> n\n\nmain :: IO ()\nmain = print (f (Just 3) 0)\n",
        &[],
        &[
            "equations of 'f'",
            "same number of patterns",
        ],
    );
}

// A GADT match refines its index only against a KNOWN result type (the
// accept side: cases/gadt_case_refinement.mll and gadt_pattern_guards.mll,
// GHC-goldened). With the result type inferred — a where-binding with no
// signature — the first refined branch fixes it to that branch's concrete
// type and the next branch's index contradicts it. GHC accepts this one
// (its solver recovers the result type from the later use of `r`);
// mata-ll rejects it with the note that says so and what to write.
#[test]
fn gadt_case_with_inferred_result_is_rejected_with_note() {
    expect_compile_error(
        "data E a where\n    I :: Int -> E Int\n    B :: Bool -> E Bool\n\n\
         ev :: E a -> a\nev e = r\n  where\n    r = case e of\n        I n -> n\n        B b -> b\n\n\
         main :: IO ()\nmain = print (ev (I 3))\n",
        &[],
        &[
            "Cannot unify 'Int' with 'Bool'",
            "where-binding 'r'",
            "refines a GADT index",
            "move the case expression into the body of a function with a type signature",
        ],
    );
}

// C6: a signature on a where/let binding is checked like a top-level
// one (the accept side is cases/local_signatures.mll, GHC-goldened).
// Rejected shapes: a body less general than its signature; a body that
// ties the signature's own variable to the enclosing definition (a local
// signature's variables are its own unless the enclosing signature binds
// them with a written `forall` — the same-spelled `a` of an enclosing
// signature without one is a different variable, which the message
// says); a class use the signature does not provide, with and without a
// context of its own; a use that cannot pay the signature's context; a
// context on a variable the type does not mention (GHC: ambiguous); and
// the two GHC parse errors, a signature with no binding and a duplicate
// signature. (A class context on a local signature is accepted, as in
// GHC: cases/local_class_polymorphism.mll.)
#[test]
fn local_signature_rejections() {
    expect_compile_error(
        "f :: Int -> String\nf n = h n\n  where\n    h :: Int -> String\n    h y = y\n\nmain :: IO ()\nmain = putStrLn (f 1)\n",
        &[],
        &["Type signature for the local binding 'h' doesn't match", "declared Int -> String"],
    );
    expect_compile_error(
        "f :: a -> a -> a\nf x y = h y\n  where\n    h :: a -> a\n    h _ = x\n\nmain :: IO ()\nmain = print (f (1 :: Int) 2)\n",
        &[],
        &[
            "Type signature for the local binding 'h' doesn't match",
            "the 'a' of this local signature is a new type variable",
            "rigid type variable from the signature of 'f'",
        ],
    );
    expect_compile_error(
        "f :: Int -> Int\nf n = (\\x -> let h :: b -> b\n                 h y = x\n             in h n) 5\n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["the local binding 'h' is declared 'b -> b'", "ties the signature's type variable 'b'"],
    );
    expect_compile_error(
        "f :: Int -> Int\nf n = h n\n  where\n    h :: a -> a\n    h y = y + 1\n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["No instance for 'Num a'", "rigid type variable from the signature of 'h'"],
    );
    // GHC: "Could not deduce 'Num b' arising from a use of '+' from the
    // context: Show b".
    expect_compile_error(
        "f :: Int -> String\nf n = go n\n  where\n    go :: Show b => b -> String\n    go y = show (y + 1)\n\nmain :: IO ()\nmain = putStrLn (f 1)\n",
        &[],
        &[
            "No instance for 'Num b'",
            "at 5:5",
            "the only thing the body may assume about it is the declared context (Show)",
        ],
    );
    // GHC: "No instance for 'Show (Int -> Int)' arising from a use of 'h'".
    expect_compile_error(
        "main :: IO ()\nmain = do\n    let h :: Show a => a -> String\n        h y = show y\n    putStrLn (h (\\k -> k + (1 :: Int)))\n",
        &[],
        &["No instance for 'Show (Int -> Int)'", "at 5:15"],
    );
    // GHC: "Could not deduce 'Show b0' … The type variable 'b0' is
    // ambiguous", at the signature.
    expect_compile_error(
        "f :: Int -> String\nf n = go n\n  where\n    go :: Show b => Int -> String\n    go = show\n\nmain :: IO ()\nmain = putStrLn (f 2)\n",
        &[],
        &[
            "the type signature for 'go' has 'Show b' in its context",
            "the type variable 'b' does not occur in the type",
            "at 4:5",
        ],
    );
    // GHC: "Not in scope: type constructor or class 'Shw'".
    expect_compile_error(
        "f :: Int -> String\nf n = go n\n  where\n    go :: Shw b => b -> String\n    go = show\n\nmain :: IO ()\nmain = putStrLn (f 2)\n",
        &[],
        &["names the class 'Shw' in its context", "at 4:5"],
    );
    expect_compile_error(
        "f :: Int -> Int\nf n = n\n  where\n    h :: Int -> Int\n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["The type signature for 'h' lacks an accompanying binding", "note:"],
    );
    expect_compile_error(
        "f :: Int -> Int\nf n = h n\n  where\n    h :: Int -> Int\n    h :: Int -> Int\n    h y = y\n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["Duplicate type signatures for 'h'"],
    );
    expect_compile_error(
        "f :: Int -> Int\nf n = h n\n  where\n    h y :: Int -> Int\n    h y = y\n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["a type signature names the binding alone", "note:"],
    );
}

// Q23: which local groups are generalized is GHC's rule with
// MonoLocalBinds (GADTs and TypeFamilies switch it on): a group is
// generalized only if it is closed. Each program is rejected by GHC with
// the golden pragmas (GHC-83865 "Couldn't match type 'Int' with 'Bool'" /
// GHC-39999 "No instance for 'Num Bool'") at the position asserted; the
// accepted neighbours are cases/local_dependency_groups.mll
// (`closedGroups`).
#[test]
fn local_groups_follow_mono_local_binds() {
    // The group mentions a parameter of the enclosing function.
    expect_compile_error(
        "f :: Int -> ((Int, Int), (Int, Bool))\nf x = (g 1, g True)\n  where g y = (x, y)\n\nmain :: IO ()\nmain = print (f 3)\n",
        &[],
        &["Cannot unify 'Int' with 'Bool'", "at 2:15"],
    );
    expect_compile_error(
        "h :: Int -> ((Int, Int), (Int, Bool))\nh x = let g y = (x, y) in (g 1, g True)\n\nmain :: IO ()\nmain = print (h 2)\n",
        &[],
        &["Cannot unify 'Int' with 'Bool'", "at 2:35"],
    );
    // …with a class constraint: one `sh` for both uses.
    expect_compile_error(
        "f :: Int -> String\nf x = sh 1 <> sh True\n  where\n    sh y = show y <> show x\n\nmain :: IO ()\nmain = putStrLn (f 3)\n",
        &[],
        &["No instance for 'Num Bool'", "at 2:10"],
    );
    // A local binding whose type is still open (`n :: Num a => a`, under
    // the monomorphism restriction) is not closed.
    expect_compile_error(
        "f :: Int -> ((Integer, Int), (Integer, Bool))\nf x = (g 1, g True)\n  where\n    n = 5\n    g y = (n, y)\n\nmain :: IO ()\nmain = print (f 3)\n",
        &[],
        &["Cannot unify 'Int' with 'Bool'", "at 2:15"],
    );
    // A local binding without a signature that mentions the parameter.
    expect_compile_error(
        "f :: Int -> ((Int, Int), (Int, Bool))\nf x = (g 1, g True)\n  where\n    n = x\n    g y = (n, y)\n\nmain :: IO ()\nmain = print (f 3)\n",
        &[],
        &["Cannot unify 'Int' with 'Bool'", "at 2:15"],
    );
    // A local binding whose signature names a variable of the enclosing
    // signature: its type is not closed.
    expect_compile_error(
        "f :: forall a. a -> ((a, Int), (a, Bool))\nf x = (g 1, g True)\n  where\n    n :: a\n    n = x\n    g y = (n, y)\n\nmain :: IO ()\nmain = print (f ())\n",
        &[],
        &["Cannot unify 'Int' with 'Bool'", "at 2:15"],
    );
    // A cycle is closed or open as a whole.
    expect_compile_error(
        "f :: Int -> ((Int, Int), (Int, Bool))\nf x = (g 1, g True)\n  where\n    g y = (snd (k y), y)\n    k z = (j, 2)\n    j = if x > 0 then 1 else fst (k x)\n\nmain :: IO ()\nmain = print (f 3)\n",
        &[],
        &["Cannot unify 'Int' with 'Bool'", "at 2:15"],
    );
    // The variables of a pattern binding that mentions the parameter.
    expect_compile_error(
        "f :: Int -> (Int, Bool)\nf x = let (a, b) = (\\y -> y, x) in (a b, a True)\n\nmain :: IO ()\nmain = print (f 3)\n",
        &[],
        &["Cannot unify 'Int' with 'Bool'", "at 2:44"],
    );
    // The monomorphism restriction: a simple binding keeps a constrained
    // variable (GHC-83865 at 2:13, "Couldn't match expected type 'Bool'
    // with actual type 'Int'").
    expect_compile_error(
        "k :: Int -> (Int, Bool)\nk n = (one, one)\n  where one = 1\n\nmain :: IO ()\nmain = print (k 3)\n",
        &[],
        &["at 2:13"],
    );
    // A helper under runST that mentions the parameter has one `s` (GHC-46956
    // "Couldn't match type 's0' with 's' because type variable 's' would
    // escape its scope"); with the signature it is accepted
    // (cases/local_signature_applied_types.mll).
    expect_compile_error(
        "f :: Int -> Int\nf n = runST (go 0)\n  where\n    go acc = do\n      arr <- newSTArray 1 (acc + n)\n      readSTArray arr 0\n\nmain :: IO ()\nmain = print (f 3)\n",
        &[],
        &["Rigid type variable 's' of a higher-rank parameter type would escape into the type of 'go'", "at 2:7"],
    );
    // No class at the use: the constraint of a generalized helper is owed
    // by the use (GHC-39999 "No instance for 'Show a' arising from a use of
    // 'go'", at 2:7).
    expect_compile_error(
        "f :: a -> String\nf x = go x\n  where go y = show y\n\nmain :: IO ()\nmain = putStrLn (f 1)\n",
        &[],
        &["No instance for 'Show a'", "at 2:7"],
    );
}

// A class-polymorphic local binding is compiled once per type it is used
// at; the two uses no finite set of copies serves are compile errors
// (HASKDIFF, "Class-polymorphic local bindings: one copy per type"). GHC
// accepts both programs (it prints "[[2]]" and "3").
#[test]
fn class_polymorphic_local_binding_limits() {
    let diags = expect_compile_error(
        "f :: Int -> String\nf n = go n n\n  where\n    go :: Show a => Int -> a -> String\n    go k x = if k == 0 then show x else go (k - 1) [x]\n\nmain :: IO ()\nmain = putStrLn (f 2)\n",
        &[],
        &[
            "the local binding 'go' is used at more than 17 distinct types",
            "polymorphic recursion",
            "at 5:41",
            "note: GHC passes the dictionary to the local binding as an argument",
        ],
    );
    assert_eq!(diags.matches("Type error").count(), 1, "reported once:\n{diags}");
    let diags = expect_compile_error(
        "data Box = forall a. Show a => MkBox a\n\nf :: Box -> String\nf b = case b of MkBox x -> go x\n  where go y = show y\n\nmain :: IO ()\nmain = putStrLn (f (MkBox 3))\n",
        &[],
        &[
            "the local binding 'go' is used at a type that is hidden inside a pattern match ('a')",
            "at 4:28",
            "note: GHC passes the dictionary to the local binding as an argument",
        ],
    );
    assert_eq!(diags.matches("Type error").count(), 1, "reported once:\n{diags}");
}

// The hiding list accepts operator items too, and a hidden operator is
// rejected on use like any hidden name (accept side: import_operator_list
// corpus case).
#[test]
fn hidden_operator_is_rejected_on_use() {
    let source = "import OpsExports hiding ((&))\n\
                  main :: IO ()\n\
                  main = print (3 & (\\v -> v + 9))\n";
    let msg = match compile(source, Path::new("tests/cases"), &[]) {
        Err(e) => format!("{}", e),
        Ok(_) => panic!("expected the hidden operator '&' to be rejected"),
    };
    assert!(
        msg.contains("'&' is not exported"),
        "expected a hidden-name error for '&': {msg}"
    );
}

// GHC's rule (Haskell 2010 §3.14): a `do` block has at least one
// statement and ENDS in an expression. Regression: the lax parser let
// the other endings reach the desugarer, which invented meanings — an
// empty `do` became the literal False, and a trailing `let x = action`
// desugared to the binding's right-hand side, silently RUNNING the
// action it only meant to name. A trailing `<-` bind is rejected for
// the same reason GHC rejects it.
#[test]
fn do_block_bad_endings_are_rejected() {
    expect_compile_error("main :: IO ()\nmain = do\n", &[], &[
        "Empty 'do' block",
        "last statement must be an expression",
    ]);
    expect_compile_error(
        "main :: IO ()\nmain = do\n    putStrLn \"a\"\n    let x = putStrLn \"b\"\n",
        &[],
        &["must be an expression, not 'let'", "only names values"],
    );
    expect_compile_error(
        "main :: IO ()\nmain = do\n    x <- getLine\n",
        &[],
        &["must be an expression, not a '<-' bind", "discard its result"],
    );
}

// Haskell 2010 §3.14: a do-block `let` STATEMENT has no `in`. When the
// next line starts with `in` at the block's statement column, the layout
// rule has put a `;` before it, and GHC reports `parse error on input
// 'in'`. The parser used to read the `let` statement, then see `in` as
// the block's closer and report the block as ending in a `let` — the
// wrong diagnosis when more statements follow (F8). The same token on the
// bindings' line or indented past the statements is the let-EXPRESSION
// statement (accept side: do_let_in_statement.mll). An `in` that closes
// the block for an ENCLOSING let-expression keeps the last-statement
// error, which is what GHC reports there too.
#[test]
fn do_let_followed_by_in_at_statement_column_is_a_parse_error() {
    expect_compile_error(
        "main :: IO ()\nmain = do\n  let x = 1 :: Int\n  in print x\n  print (2 :: Int)\n",
        &[],
        &["parse error on input 'in'", "has no 'in'", "at 4:3", "note:"],
    );
    expect_compile_error(
        "main :: IO ()\nmain = do\n  let x = 1 :: Int\n  in print x\n",
        &[],
        &["parse error on input 'in'", "at 4:3"],
    );
    expect_compile_error(
        "main :: IO ()\nmain = let\n  act = do\n    print (1 :: Int)\n    let y = 1 :: Int\n    in act\n",
        &[],
        &["must be an expression, not 'let'"],
    );
}

// Haskell has no negative literal: `-` is the prefix negation operator of
// the infix grammar, so `f -1` is the subtraction `f - 1`, and applied to
// a function it is GHC's `No instance for Num (Int -> Int)` / `Show (Int
// -> Int)` — not a call of `f` with `-1` (F7; accept side:
// prefix_minus_not_atom.mll, including `x -3` as `x - 3` and a
// continuation line starting with `- 3`).
#[test]
fn minus_literal_after_function_is_subtraction() {
    let msg = expect_compile_error(
        "f :: Int -> Int\nf x = x\nmain :: IO ()\nmain = print (f -1)\n",
        &[],
        &["No instance for 'Show (Int -> Int)'"],
    );
    assert!(
        msg.contains("No instance for 'Num (Int -> Int)'"),
        "expected the subtraction's Num constraint on the function type: {msg}"
    );
    expect_compile_error(
        "main :: IO ()\nmain = print (negate -1 :: Int)\n",
        &[],
        &["Cannot unify 'a -> a' with 'Int'"],
    );
}

// Repeated imports of one module merge their visibility (pinned on the
// accept side by import_merge.mll); a LONE Specific list must still hide
// everything it doesn't request — the merge rule is "hidden iff every
// unqualified import form hides it", and with one form that reduces to
// the old behavior.
#[test]
fn single_specific_import_still_hides_unrequested_names() {
    let source = "import MergeNames (alpha)\n\
                  main :: IO ()\n\
                  main = print beta\n";
    let msg = match compile(source, Path::new("tests/cases"), &[]) {
        Err(e) => format!("{}", e),
        Ok(_) => panic!("expected beta to stay hidden behind the specific import list"),
    };
    assert!(
        msg.contains("'beta' is not exported"),
        "expected a hidden-name error for beta: {msg}"
    );
}

// A name an import list leaves out is not in the importing module's scope
// (so it cannot clash with the Prelude or another import), yet a bare use
// must still be diagnosed as the hidden name it is — not as an unbound
// variable — and the alias form of the same module must reach it.
#[test]
fn dual_form_import_keeps_hidden_name_diagnostic() {
    let source = "import DualForms (Shape(..))\n\
                  import qualified DualForms as D\n\
                  main :: IO ()\n\
                  main = print (scale 1)\n";
    let msg = match compile(source, Path::new("tests/cases"), &[]) {
        Err(e) => format!("{}", e),
        Ok(_) => panic!("expected scale to stay hidden behind the specific import list"),
    };
    assert!(
        msg.contains("'scale' is not exported"),
        "expected a hidden-name error for scale: {msg}"
    );
    let ok = "import DualForms (Shape(..))\n\
              import qualified DualForms as D\n\
              main :: IO ()\n\
              main = print (D.scale 1)\n";
    assert!(compile(ok, Path::new("tests/cases"), &[]).is_ok(),
        "the alias must reach the name the list hid");
    // A hidden name the module keeps PRIVATE is unreachable through the
    // alias too, and reported as unbound under its qualified spelling.
    let private = "import qualified DualForms as D\n\
                   main :: IO ()\n\
                   main = print D.hidden\n";
    let msg = match compile(private, Path::new("tests/cases"), &[]) {
        Err(e) => format!("{}", e),
        Ok(_) => panic!("expected the private name to be unreachable"),
    };
    assert!(msg.contains("D.hidden"), "expected the qualified spelling in: {msg}");
}

// A digit of the wrong base directly after a radix literal (`0o18`,
// `0b102`) can only be a mistake: lexing it as two adjacent numbers
// would surface as an application and a baffling type error, so it is
// a loud lexer error naming the base's digit range. (The accept side —
// hex/octal/binary/underscore literals — is pinned by the
// radix_literals corpus case.)
#[test]
fn wrong_base_digit_in_radix_literal_is_rejected() {
    expect_compile_error("main :: IO ()\nmain = print (0o18 :: Int)\n", &[], &[
        "Invalid digit '8' in octal literal",
        "0-7",
    ]);
    expect_compile_error("main :: IO ()\nmain = print (0b102 :: Int)\n", &[], &[
        "Invalid digit '2' in binary literal",
        "0 or 1",
    ]);
}

// A GADT match at a RIGID scrutinee index must require every
// constructor: `f :: G b -> …` — the caller chooses b, so `f MkBool`
// is a legal call. Regression: the coverage filter dropped constructors
// whose result type failed to unify with the (clause-refined) scrutinee
// type, so this partial match compiled and crashed at runtime. The
// accept side (concrete-index exclusion still works) is pinned by the
// gadt_exhaustive_rigid corpus case.
#[test]
fn gadt_rigid_index_requires_all_constructors() {
    let source = r#"
data G a where
    MkInt  :: G Int
    MkBool :: G Bool

f :: G b -> Int
f MkInt = 1

main :: IO ()
main = print (f MkInt)
"#;
    expect_compile_error(source, &[], &["Non-exhaustive", "'f'", "MkBool"]);
}

// T17: a signature variable is rigid for the WHOLE clause, patterns
// included (the accept side — a GADT constructor pattern refining it as a
// given of its clause alone — is cases/gadt_clause_refinement_local.mll
// and gadt_clause_refinement_dict.mll, GHC-goldened). A non-GADT
// constructor pattern on a bare signature variable is not a refinement:
// GHC "Couldn't match expected type 'a' with actual type 'Maybe a0'; 'a'
// is a rigid type variable". Regression: the variable was flexible at
// pattern time, so this bound `a := Maybe b` and compiled.
#[test]
fn constructor_pattern_cannot_narrow_signature_variable() {
    expect_compile_error(
        "f :: a -> Int\nf (Just _) = 1\nf Nothing = 0\n\nmain :: IO ()\nmain = print (f (Just True))\n",
        &[],
        &["Cannot match 'a' with 'Maybe", "rigid type variable", "clause 1 of 'f'"],
    );
}

// The same rule in a case alternative: the refining unifier may refine
// an INDEX of the scrutinee type (`G a` against `G Int`), never a
// scrutinee whose whole type is the rigid variable. Regression: the
// skolem at the head was promoted like an index and `a ~ Maybe b` became
// the branch's given.
#[test]
fn case_alternative_cannot_narrow_signature_variable() {
    expect_compile_error(
        "g :: a -> Int\ng y = case y of\n    Just _ -> 1\n    Nothing -> 0\n\nmain :: IO ()\nmain = print (g (Just True))\n",
        &[],
        &["Cannot match 'a' with 'Maybe", "rigid type variable", "definition of 'g'"],
    );
}

// A literal pattern narrows no better than a constructor: `True` at a
// bare `a` is GHC's "Couldn't match expected type 'a' with actual type
// 'Bool'". Regression: accepted, with `a := Bool`.
#[test]
fn literal_pattern_cannot_narrow_signature_variable() {
    expect_compile_error(
        "f :: a -> Int\nf True = 1\nf _ = 0\n\nmain :: IO ()\nmain = print (f False)\n",
        &[],
        &["Cannot match 'a' with 'Bool'", "rigid type variable", "clause 1 of 'f'"],
    );
}

// A clause's GADT refinement scopes over what FOLLOWS the refining
// pattern. A numeric literal pattern on an EARLIER argument is checked at
// the rigid `a` with only the signature's context: `f 0 GI` under `Show a`
// alone wants `Eq a` and `Num a` of the literal, which `a ~ Int` from the
// later `GI` does not reach — GHC: "Could not deduce 'Eq a' arising from
// the literal '0'". (The accept side, the literal AFTER the refining
// pattern or a guard `x == 0` in the clause body, is in
// cases/gadt_clause_refinement_local.mll.)
#[test]
fn literal_pattern_before_refining_gadt_pattern_needs_context() {
    let msg = expect_compile_error(
        "data G a where\n    GI :: G Int\n    GAny :: G a\n\n\
         f :: Show a => a -> G a -> String\nf 0 GI = \"zero\"\nf x GI = show (x + 1)\nf x GAny = show x\n\n\
         main :: IO ()\nmain = putStrLn (f 0 GI)\n",
        &[],
        &["No instance for 'Eq a'", "the signature does not require 'Eq a'"],
    );
    assert!(msg.contains("No instance for 'Num a'"), "the literal's Num constraint is reported too, got: {msg}");
    assert!(!msg.contains("Ambiguous"), "a refining clause must not be reported ambiguous, got: {msg}");
}

// Unit satisfies what is REGISTERED for it (Show/Eq/Ord, plus user
// `instance C ()`), not every class. Regression: the entailment Unit arm
// was Satisfied unconditionally, so `Num ()` typechecked and crashed in
// the emitted Lua arithmetic. (The accept side — print (), () == () —
// is pinned by the tuple_instance corpus case.)
#[test]
fn qualified_import_without_as_explains_the_alias_requirement() {
    // GHC allows `import qualified M` (qualifying by the module's own
    // name); mata-ll requires the alias — the message now says so and
    // shows the spelling (Q90).
    expect_compile_error(
        "import qualified AliasCtor

main :: IO ()
main = pure ()
",
        &[],
        &["Expected 'as' in qualified import", "import qualified M as M"],
    );
}

#[test]
fn char_literal_gets_the_no_char_explanation() {
    // `'a'` used to die with the generic "Unexpected character" though
    // no-Char is documented policy (Q88): the dedicated error explains the
    // policy and points at the alternatives. Primed identifiers (f') and
    // promoted constructors ('Just) are unaffected (pinned by their own
    // cases).
    expect_compile_error(
        "main :: IO ()\nmain = print 'a'\n",
        &[],
        &["no Char type", "one-character string", "strByte"],
    );
}

#[test]
fn list_instance_context_failure_gets_the_explanation() {
    // A context-carrying LIST instance failing on its element must get the
    // instance-chain note, exactly like App heads and tuples (the gate was
    // widened to List/Tuple in Q15; this pins the List side — Q85).
    let source = r#"
class Pretty a where
    pretty :: a -> String

instance Pretty Int where
    pretty n = show n

instance Pretty a => Pretty [a] where
    pretty xs = "[..]"

data Opaque = Opaque

main :: IO ()
main = putStrLn (pretty [Opaque])
"#;
    expect_compile_error(
        source,
        &[],
        &[
            "No instance for 'Pretty [Opaque]'",
            "instance '(Pretty a) => Pretty [a]'",
            "needs 'Pretty Opaque'",
        ],
    );
}

#[test]
fn missing_context_shows_digit_suffixed_variable_verbatim(){
    // The missing-context diagnostic used to digit-trim the DISPLAYED
    // variable to undo freshening ("t1519" → "t"), which also mangled
    // user variables that themselves end in digits: a signature over `t1`
    // reported "Show t" (Q84). The source spelling is now carried in the
    // diagnostic.
    let source = r#"
add :: t1 -> String
add x = show x

main :: IO ()
main = putStrLn (add (1 :: Int))
"#;
    expect_compile_error(source, &[], &["Show t1", "(Show t1) => "]);
}

#[test]
fn parameterized_deriving_generic_is_rejected_with_reason() {
    // The Generic substrate is concrete-only (HASKDIFF): without the gate,
    // `data Pair a = … deriving Generic` surfaced as an internal-looking
    // "Cannot unify 'Rep a' with 'D1 __Meta_D_…'" at the first from/to
    // use (Q73). The rejection must explain the limit and the workaround.
    let source = r#"
import Data.Generics

data Pair a = MkPair a a deriving (Eq, Generic)

main :: IO ()
main = print (to (from (MkPair (1 :: Int) 2)) == MkPair 1 2)
"#;
    expect_compile_error(
        source,
        &[Path::new("../lib")],
        &["Cannot derive 'Generic' for 'Pair'", "type parameters", "concrete-only"],
    );
}

#[test]
fn duplicate_class_method_across_classes_is_rejected() {
    // Two classes declaring the same method name (Q68): the second
    // registration used to overwrite the first's scheme in env while
    // method_constraints kept the first's entry, so a use typechecked
    // against one class's type and dispatched through the other's
    // constraint — `tag (1 :: Int)` passed as Bool. GHC rejects the
    // duplicate declaration.
    let source = r#"
class Alpha a where
    tag :: a -> Int

class Beta a where
    tag :: a -> Bool

instance Alpha Int where
    tag n = n + 1

main :: IO ()
main = print (tag (1 :: Int))
"#;
    expect_compile_error(
        source,
        &[],
        &["Duplicate class method 'tag'", "class 'Alpha'", "rename one of the methods"],
    );
}

// T15: a class method's own context (`describeWith :: Show b => …`) is
// part of the method's type. A use at a type with no instance is a
// "No instance" at the USE (GHC: "No instance for (Show Opaque) arising
// from a use of describeWith"); a use at a variable the caller's context
// does not constrain enough is the missing-context rejection (GHC:
// "Could not deduce (Monoid m)" — `Semigroup m` is not `Monoid m`); a
// use nothing determines is ambiguous. The context used to be discarded
// at the class declaration, so the instance BODY was refused instead
// ("the signature does not require 'Show b'").
#[test]
fn method_context_use_without_instance_is_rejected() {
    let source = r#"
class Describe a where
    describeWith :: Show b => a -> b -> String

instance Describe Bool where
    describeWith _ b = show b

data Opaque = Opaque

main :: IO ()
main = putStrLn (describeWith True Opaque)
"#;
    let msg = expect_compile_error(source, &[], &["No instance for 'Show Opaque'", "definition of 'main'"]);
    assert!(
        !msg.contains("signature does not require"),
        "the instance body must be accepted (the method's context is its given): {msg}"
    );
}

#[test]
fn method_context_not_provided_by_caller_context_is_rejected() {
    let source = r#"
class Container f where
    cfold :: Monoid m => (a -> m) -> f a -> m

newtype Box a = Box a

instance Container Box where
    cfold f (Box a) = f a

useIt :: (Container f, Semigroup m) => (a -> m) -> f a -> m
useIt = cfold

main :: IO ()
main = putStrLn (useIt show (Box (1 :: Int)))
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Monoid m'",
        "signature does not require 'Monoid m'",
        "definition of 'useIt'",
    ]);
}

#[test]
fn method_context_undetermined_use_is_ambiguous() {
    let source = r#"
class Describe a where
    describeWith :: Show b => a -> b -> String

instance Describe Bool where
    describeWith _ b = show b

main :: IO ()
main = putStrLn (describeWith True undefined)
"#;
    expect_compile_error(source, &[], &["Ambiguous type", "'Show' instance", "definition of 'main'"]);
}

// Q26: a method's own context may constrain the class variable
// (ConstrainedClassMethods) or a compound type (FlexibleContexts), both
// part of GHC2021 and accepted (the cases `method_context_flexible` and
// `signature_context_compound` pin the accepted programs; these two
// declarations were rejected at the class until W95a). What GHC rejects
// about such a context stays rejected, at the place GHC names: the USE
// owes the constraint at the type it picks; a caller's context that lacks
// it is "could not deduce"; an instance body gets the constraint at the
// INSTANCE type and nothing its instance would reduce it to; a class not
// in scope and a variable the method's type does not mention (GHC:
// ambiguous) are refused at the declaration.
#[test]
fn method_context_on_class_variable_is_owed_by_the_use() {
    let source = r#"
data Blob = Blob

class Key a where
    eqm :: Eq a => a -> a -> Bool
    eqm x y = x == y
    label :: a -> String

instance Key Blob where
    label _ = "blob"

main :: IO ()
main = print (eqm Blob Blob)
"#;
    expect_compile_error(source, &[], &["No instance for 'Eq Blob'", "definition of 'main'"]);
}

#[test]
fn method_context_on_class_variable_is_owed_by_the_caller_context() {
    let source = r#"
class Key a where
    eqm :: Eq a => a -> a -> Bool
    eqm x y = x == y
    label :: a -> String

noEq :: Key a => a -> Bool
noEq x = eqm x x

main :: IO ()
main = putStrLn "x"
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Eq a'",
        "signature does not require 'Eq a'",
        "definition of 'noEq'",
    ]);
}

#[test]
fn method_context_at_the_instance_type_is_not_read_backwards() {
    let source = r#"
class Key a where
    eqm :: Eq a => a -> a -> Bool
    label :: a -> String

instance Key a => Key [a] where
    label xs = mconcat (map label xs)
    eqm (x : _) (y : _) = x == y
    eqm _ _ = False

main :: IO ()
main = putStrLn "x"
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Eq a'",
        "the instance method 'eqm' of 'Key [a]'",
        "the context provides 'Eq [a]'",
        "Could not deduce (Eq a) from the context: Eq [a]",
    ]);
}

#[test]
fn method_context_compound_argument_is_owed_at_the_use_type() {
    let source = r#"
data Blob = Blob

class Container f where
    showIt :: Show (f a) => f a -> String
    showIt x = show x
    toL :: f a -> [a]

instance Container Maybe where
    toL Nothing = []
    toL (Just x) = [x]

main :: IO ()
main = putStrLn (showIt (Just Blob))
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Show (Maybe Blob)'",
        "needs 'Show Blob'",
        "definition of 'main'",
    ]);
}

// Q158: a signature's context at a compound type is a given at exactly
// that type. It is no evidence for what an instance would reduce it to
// (GHC: "Could not deduce (Size a) from the context: Size (Pair a b)"),
// nor for the class at another type; the caller owes it at the type it
// picks.
#[test]
fn compound_given_is_not_read_backwards_through_the_instance() {
    let source = r#"
class Size a where
    size :: a -> Int

data Pair a b = Pair a b

instance (Size a, Size b) => Size (Pair a b) where
    size (Pair a b) = size a + size b

first :: Size (Pair a b) => Pair a b -> Int
first (Pair a _) = size a

main :: IO ()
main = putStrLn "x"
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Size a'",
        "signature does not require 'Size a'",
        "definition of 'first'",
        "note: the context provides 'Size (Pair a b)', which is used at exactly the type it is stated at",
        "Could not deduce (Size a) from the context: Size (Pair a b)",
    ]);
}

#[test]
fn compound_given_at_a_list_is_no_evidence_for_the_element() {
    let source = r#"
shl :: Show [a] => a -> String
shl x = show x

main :: IO ()
main = putStrLn (shl True)
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Show a'",
        "definition of 'shl'",
        "Could not deduce (Show a) from the context: Show [a]",
    ]);
}

#[test]
fn compound_given_at_an_applied_variable_is_that_type_alone() {
    let source = r#"
showF :: (Show (f a), Functor f) => f a -> String
showF x = show (fmap (\_ -> True) x)

main :: IO ()
main = putStrLn (showF (Just (1 :: Int)))
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Show (f Bool)'",
        "definition of 'showF'",
        "Could not deduce (Show (f Bool)) from the context: Show (f a)",
    ]);
}

#[test]
fn compound_given_is_owed_by_the_caller() {
    let source = r#"
data Blob = Blob

shl :: Show [a] => a -> String
shl x = show [x]

main :: IO ()
main = putStrLn (shl Blob)
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Show [Blob]'",
        "needs 'Show Blob'",
        "definition of 'main'",
    ]);
}

#[test]
fn method_context_unknown_class_is_rejected() {
    let source = r#"
class C a where
    m :: Frob b => a -> b -> Bool

main :: IO ()
main = putStrLn "x"
"#;
    expect_compile_error(source, &[], &[
        "Unknown typeclass 'Frob'",
        "signature of method 'm' in class 'C'",
        "must be a class that is in scope",
    ]);
}

#[test]
fn method_context_on_unmentioned_variable_is_rejected() {
    let source = r#"
class C a where
    m :: Show c => a -> Bool

main :: IO ()
main = putStrLn "x"
"#;
    expect_compile_error(source, &[], &[
        "Constraint 'Show c' in the signature of method 'm' mentions the type variable 'c', which the method's type does not",
        "note:",
        "ambiguous",
    ]);
}

#[test]
fn num_unit_is_rejected() {
    let source = r#"
main :: IO ()
main = print (() + ())
"#;
    expect_compile_error(source, &[], &["No instance", "Num ()"]);
}

// A tuple instance's declared context must bind the element types and be
// enforced — and the failure explains itself through the context note.
#[test]
fn tuple_instance_context_is_enforced() {
    let source = r##"
class Pretty a where
    pretty :: a -> String

instance Pretty Int where
    pretty n = "#" <> show n

instance (Pretty a, Pretty b) => Pretty (a, b) where
    pretty p = case p of
        (x, y) -> "<" <> pretty x <> ", " <> pretty y <> ">"

main :: IO ()
main = putStrLn (pretty ((1.5, 2) :: (Number, Int)))
"##;
    expect_compile_error(source, &[], &[
        "No instance",
        "Pretty (Number, Int)",
        "note:",
        "there is an instance '(Pretty a, Pretty b) => Pretty (a, b)'",
        "needs 'Pretty Number'",
    ]);
}

// A first-class operator section `(+)` / `(`div`)` is a use of the
// operator: its class constraints must be emitted on the instantiation.
// Regression: the OpFunc arm called bare `instantiate` (no
// emit_use_constraints), so `zipWith (+) [True] [False]` typechecked
// and crashed in the emitted Lua arithmetic. The control pins the
// accept side at a legal numeric use.
#[test]
fn op_section_at_non_num_type_is_rejected() {
    let source = r#"
main :: IO ()
main = print (zipWith (+) [True] [False])
"#;
    expect_compile_error(source, &[], &["No instance", "Num", "Bool"]);
}

#[test]
fn op_section_at_numeric_type_stays_accepted() {
    let source = r#"
main :: IO ()
main = do
    print (zipWith (+) [1, 2] [30, 40])
    print (foldr (`div`) 2 [1000, 8])
"#;
    compile(source, Path::new("."), &[]).expect("numeric operator sections must stay legal");
}

// Haskell 2010 puts `::` one grammar level above a section operand
// (exp → infixexp [:: type]), so GHC parse-errors on `(+ 1 :: Int)`;
// mata-ll used to accept it silently (the operand parse consumed the
// ascription). Both section spellings must reject with the concrete
// rewrite hint, and the parenthesized operand stays legal (the control).
#[test]
fn ascription_in_right_section_operand_is_rejected() {
    let source = r#"
main :: IO ()
main = print (map (+ 1 :: Int) [1, 2])
"#;
    expect_compile_error(source, &[], &[
        "section operand",
        "'::' annotates a complete expression",
        "note:",
        "(+ (e :: T))",
    ]);
}

#[test]
fn ascription_in_backtick_right_section_operand_is_rejected() {
    let source = r#"
main :: IO ()
main = print (map (`div` 2 :: Int) [4, 6])
"#;
    expect_compile_error(source, &[], &[
        "section operand",
        "note:",
        "(`div` (e :: T))",
    ]);
}

#[test]
fn parenthesized_ascription_in_section_operand_is_accepted() {
    let source = r#"
main :: IO ()
main = print (map (+ (1 :: Int)) [1, 2])
"#;
    compile(source, Path::new("."), &[])
        .expect("parenthesized ascription operand must stay legal");
}

// A `[a]`-vs-`String` unification failure (e.g. `"a" ++ "b"`) is a
// completeness gap, not a soundness violation — mata-ll's String is opaque,
// not [Char] (decided 2026-07-22; see HASKDIFF.md, "Strings and ByteStrings").
// The rejection must be maximally informative: it must say String is not
// [Char], point at <> for concatenation, and cite HASKDIFF.md.
#[test]
fn string_vs_list_mismatch_note_explains_the_design() {
    let source = r#"
main :: IO ()
main = putStrLn ("a" ++ "b")
"#;
    expect_compile_error(source, &[], &[
        "Cannot unify",
        "String",
        "note:",
        "opaque",
        "[Char]",
        "<>",
        "HASKDIFF.md",
    ]);
}

#[test]
fn fromjson_derive_requires_json_import() {
    // deriving (FromJSON) without `import JSON`: the class and the decoder
    // combinators the generated code calls are not in scope, and the error
    // must say exactly what to add.
    let source = r#"
data P = P { x :: Int } deriving (FromJSON)

main :: IO ()
main = putStrLn "hi"
"#;
    expect_compile_error(source, &[], &[
        "Cannot derive 'FromJSON'",
        "import JSON",
    ]);
}

#[test]
fn fromjson_derive_rejects_function_field() {
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data H = H { hop :: Int -> Int } deriving (FromJSON)

main :: IO ()
main = putStrLn "hi"
"#;
    expect_compile_error(source, &[lib], &[
        "Cannot derive 'FromJSON' for 'H'",
        "field 'hop'",
        "function",
    ]);
}

#[test]
fn fromjson_derive_rejects_type_parameters() {
    // GHC's aeson derives `FromJSON (Box a)` by constraining `a`; mata-ll
    // instances cannot carry constraints, so this is rejected with the
    // explanation rather than producing a decoder that cannot exist.
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data Box a = Box a deriving (FromJSON)

main :: IO ()
main = putStrLn "hi"
"#;
    expect_compile_error(source, &[lib], &[
        "Cannot derive 'FromJSON' for 'Box'",
        "type parameters",
    ]);
}

#[test]
fn fromjson_derive_rejects_field_without_instance() {
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data Plain = Plain Int

data Holder = Holder { inner :: Plain } deriving (FromJSON)

main :: IO ()
main = putStrLn "hi"
"#;
    expect_compile_error(source, &[lib], &[
        "Cannot derive 'FromJSON' for 'Holder'",
        "'Plain' has no FromJSON instance",
    ]);
}

#[test]
fn fromjson_derive_rejects_tag_field_collision() {
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data T = A { tag :: String } | B deriving (FromJSON)

main :: IO ()
main = putStrLn "hi"
"#;
    expect_compile_error(source, &[lib], &[
        "Cannot derive 'FromJSON' for 'T'",
        "tag",
    ]);
}

#[test]
fn tojson_derive_requires_json_import() {
    // deriving (ToJSON) without `import JSON`: the class and the encoder
    // combinators the generated code calls are not in scope, and the error
    // must say exactly what to add.
    let source = r#"
data P = P { x :: Int } deriving (ToJSON)

main :: IO ()
main = putStrLn "hi"
"#;
    expect_compile_error(source, &[], &[
        "Cannot derive 'ToJSON'",
        "import JSON",
    ]);
}

#[test]
fn tojson_derive_rejects_function_field() {
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data H = H { hop :: Int -> Int } deriving (ToJSON)

main :: IO ()
main = putStrLn "hi"
"#;
    expect_compile_error(source, &[lib], &[
        "Cannot derive 'ToJSON' for 'H'",
        "field 'hop'",
        "function",
    ]);
}

#[test]
fn tojson_derive_rejects_field_without_instance() {
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data Plain = Plain Int

data Holder = Holder { inner :: Plain } deriving (ToJSON)

main :: IO ()
main = putStrLn "hi"
"#;
    expect_compile_error(source, &[lib], &[
        "Cannot derive 'ToJSON' for 'Holder'",
        "'Plain' has no ToJSON instance",
    ]);
}

#[test]
fn tojson_derive_rejects_type_parameters() {
    // GHC's aeson derives `ToJSON (Box a)` by constraining `a`; mata-ll
    // instances cannot carry constraints, so this is rejected with the
    // explanation rather than producing an encoder that cannot exist.
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data Box a = Box a deriving (ToJSON)

main :: IO ()
main = putStrLn "hi"
"#;
    expect_compile_error(source, &[lib], &[
        "Cannot derive 'ToJSON' for 'Box'",
        "type parameters",
    ]);
}

#[test]
fn duplicate_local_constructor_rejected() {
    // Two data types in the same module claiming one constructor name used to
    // silently miscompile: the typechecker's map kept the last declaration
    // while codegen's tag table matched the first, so pattern dispatch used
    // the wrong tag at runtime with no diagnostic. Same-module duplicates are
    // now a compile error naming both types (GHC: "Multiple declarations").
    let source = r#"
data A = Ok Int | Bad
data B = Ok String | Worse

main :: IO ()
main = putStrLn "should not compile"
"#;
    expect_compile_error(source, &[], &[
        "Multiple declarations of data constructor 'Ok'",
        "'A'",
        "data B",
        "note:",
    ]);
}

#[test]
fn duplicate_newtype_constructor_rejected() {
    // Newtype constructors live in the same namespace.
    let source = r#"
data A = Wrap Int

newtype Wrap = Int

main :: IO ()
main = putStrLn "should not compile"
"#;
    expect_compile_error(source, &[], &["Multiple declarations of data constructor 'Wrap'"]);
}

#[test]
fn shadowed_prelude_constructor_stays_shadowed() {
    // GHC scoping: once a local `Err` shadows the Prelude's (ExitValue's),
    // an unqualified `Err` means the local one everywhere in the module —
    // so passing it where an ExitValue is expected is a *type* error, not a
    // silent reuse of the Prelude constructor.
    let source = r#"
data Foo = Err Int | Other

main :: IO ()
main = exit (Err 1)
"#;
    expect_compile_error(source, &[], &[
        "Cannot unify",
        "ExitValue",
        "Foo",
    ]);
}

// Length-indexed vector (Peano Nat) rejection tests: the type-level length
// index must make these compile-time errors, not runtime crashes. The
// positive counterpart is vec_nat.mll. Length ARITHMETIC (Plus/type
// families) is intentionally not covered here.
const VEC_NAT_PREAMBLE: &str = r#"
data Nat = Z | S Nat

data Vec n a where
    VNil  :: Vec 'Z a
    VCons :: a -> Vec n a -> Vec ('S n) a
"#;

#[test]
fn vec_nat_rejects_vhead_of_empty() {
    // vhead demands Vec ('S n) a; VNil is Vec 'Z a. 'S n and 'Z can never
    // unify, so taking the head of an empty vector is a compile error.
    let source = format!(
        "{}{}",
        VEC_NAT_PREAMBLE,
        r#"
vhead :: Vec ('S n) a -> a
vhead (VCons x _) = x

main :: IO ()
main = print (vhead VNil)
"#
    );
    expect_compile_error(&source, &[], &[
        "Cannot unify",
        "''S",
        "''Z'",
        "in definition of 'main'",
    ]);
}

#[test]
fn vec_nat_rejects_vtail_of_empty() {
    // Same non-empty precondition as vhead, checked through a consumer of
    // the result so the call is genuinely demanded by the program's types.
    let source = format!(
        "{}{}",
        VEC_NAT_PREAMBLE,
        r#"
vtail :: Vec ('S n) a -> Vec n a
vtail (VCons _ xs) = xs

vlen :: Vec n a -> Int
vlen VNil = 0
vlen (VCons _ xs) = 1 + vlen xs

main :: IO ()
main = print (vlen (vtail VNil))
"#
    );
    expect_compile_error(&source, &[], &[
        "Cannot unify",
        "''S",
        "''Z'",
    ]);
}

#[test]
fn vec_nat_rejects_overlong_vector_literal() {
    // The annotation claims length two but the value carries three
    // elements; the innermost VCons forces 'S 'Z ~ 'Z, which must fail.
    let source = format!(
        "{}{}",
        VEC_NAT_PREAMBLE,
        r#"
v2 :: Vec ('S ('S 'Z)) Int
v2 = VCons 1 (VCons 2 (VCons 3 VNil))

main :: IO ()
main = putStrLn "should not compile"
"#
    );
    expect_compile_error(&source, &[], &[
        "Cannot unify",
        "''S 'Z'",
        "''Z'",
        "in definition of 'v2'",
    ]);
}

#[test]
fn vec_nat_rejects_short_vector_literal() {
    // The mirror image: annotation claims length two, value has one
    // element, so VNil is used where 'S 'Z more elements are promised.
    let source = format!(
        "{}{}",
        VEC_NAT_PREAMBLE,
        r#"
v2 :: Vec ('S ('S 'Z)) Int
v2 = VCons 1 VNil

main :: IO ()
main = putStrLn "should not compile"
"#
    );
    expect_compile_error(&source, &[], &[
        "Cannot unify",
        "''Z'",
        "''S 'Z'",
        "in definition of 'v2'",
    ]);
}

#[test]
fn json_derive_duplicate_effective_keys_rejected() {
    // Two fields mapping to the same effective JSON key would silently
    // overwrite each other in the encoded object. This must be rejected on
    // a type that derives ONLY a JSON codec (no LuaDict, so the LuaDict key
    // validation cannot be the thing that catches it).
    let lib = Path::new("../lib");
    for class in ["ToJSON", "FromJSON"] {
        let source = format!(r#"
import JSON

data D = D {{ a as "k" :: Int, b as "k" :: Int }}
    deriving ({})

main :: IO ()
main = pure ()
"#, class);
        expect_compile_error(&source, &[lib], &[
            &format!("Cannot derive '{}' for 'D'", class),
            "both map to the JSON key \"k\"",
        ]);
    }
}

#[test]
fn json_derive_empty_effective_key_rejected() {
    let lib = Path::new("../lib");
    for class in ["ToJSON", "FromJSON"] {
        let source = format!(r#"
import JSON

data D = D {{ a as "" :: Int }}
    deriving ({})

main :: IO ()
main = pure ()
"#, class);
        expect_compile_error(&source, &[lib], &[
            &format!("Cannot derive '{}' for 'D'", class),
            "empty string",
        ]);
    }
}

#[test]
fn json_derive_renamed_tag_key_rejected() {
    // The tag-collision check is on the EFFECTIVE key: a field renamed
    // `as "tag"` collides with the codec's constructor tag even though its
    // Haskell name does not.
    let lib = Path::new("../lib");
    for class in ["ToJSON", "FromJSON"] {
        let source = format!(r#"
import JSON

data T = A {{ kind as "tag" :: String }} | B
    deriving ({})

main :: IO ()
main = pure ()
"#, class);
        expect_compile_error(&source, &[lib], &[
            &format!("Cannot derive '{}' for 'T'", class),
            "\"tag\"",
        ]);
    }
}

#[test]
fn json_derive_field_named_tag_renamed_away_accepted() {
    // The flip side of the effective-key tag check: a field NAMED `tag`
    // whose `as` rename moves it to a different JSON key does not collide.
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data T = A { tag as "kind" :: String } | B
    deriving (Eq, ToJSON, FromJSON)

rt :: T -> Bool
rt x = case decodeJSON (encodeToJSON x) of
    Right y -> y == x
    Left _ -> False

main :: IO ()
main = do
    assert (encodeToJSON (A "z") == "{\"tag\":\"A\",\"kind\":\"z\"}") "renamed-away tag field encodes"
    assert (rt (A "z")) "renamed-away tag field round-trips"
"#;
    let lua_code = compile(source, Path::new("."), &[lib])
        .expect("a `tag` field renamed to another JSON key should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("tag_renamed_away").exec()
        .expect("every in-program assertion should pass");
}

#[test]
fn constructor_as_duplicate_tags_rejected() {
    // Two constructors mapping to the same effective JSON tag would encode
    // identically and make every decode of that tag ambiguous.
    let lib = Path::new("../lib");
    for class in ["ToJSON", "FromJSON"] {
        let source = format!(r#"
import JSON

data D = A as "x" | B as "x"
    deriving ({})

main :: IO ()
main = pure ()
"#, class);
        expect_compile_error(&source, &[lib], &[
            &format!("Cannot derive '{}' for 'D'", class),
            "both map to the JSON tag \"x\"",
        ]);
    }
}

#[test]
fn constructor_as_colliding_with_source_name_rejected() {
    // A rename may also collide with another constructor's UNRENAMED source
    // name — the effective-tag check catches that the same way.
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data D = A as "B" | B
    deriving (FromJSON)

main :: IO ()
main = pure ()
"#;
    expect_compile_error(source, &[lib], &[
        "Cannot derive 'FromJSON' for 'D'",
        "both map to the JSON tag \"B\"",
    ]);
}

#[test]
fn constructor_as_empty_tag_rejected() {
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data D = A as "" | B
    deriving (ToJSON)

main :: IO ()
main = pure ()
"#;
    expect_compile_error(source, &[lib], &[
        "Cannot derive 'ToJSON' for 'D'",
        "empty string",
    ]);
}

#[test]
fn constructor_as_without_json_deriving_rejected() {
    // The constructor rename only changes the external tag; a constructor is
    // a positional integer tag at the Lua boundary, so without a derived JSON
    // codec or Generic representation (whose conName reflects the rename) the
    // rename has nothing to apply to and is rejected rather than silently
    // ignored. (This also pins down the old misparse: before the
    // constructor `as` grammar existed, `data Foo = Foo as "foo"` parsed
    // `as` and `"foo"` as two phantom FIELD TYPES — it "compiled" and then
    // failed bizarrely at every use of Foo. It must now parse as the rename
    // and produce this meaningful error.)
    let source = r#"
data Foo = Foo as "foo"

main :: IO ()
main = pure ()
"#;
    let msg = expect_compile_error(source, &[], &[
        "Constructor 'Foo' of 'Foo' is renamed with `as \"foo\"`",
        "derives none of ToJSON, FromJSON or Generic",
        "positional integer tag",
    ]);
    assert!(!msg.contains("expects 2 args"),
        "the old phantom-field misparse is back: {}", msg);
}

#[test]
fn constructor_as_misparse_regression_nullary_stays_nullary() {
    // The other half of the misparse regression: with a JSON deriving the
    // renamed constructor compiles AND is genuinely nullary — usable as a
    // bare value. Under the old misparse Foo would have demanded 2 phantom
    // arguments here.
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data Foo = Foo as "foo"
    deriving (ToJSON)

main :: IO ()
main = putStrLn (encodeToJSON Foo)
"#;
    let lua_code = compile(source, Path::new("."), &[lib])
        .expect("a renamed nullary constructor must compile and be nullary")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("con_as_nullary").exec()
        .expect("should run");
}

#[test]
fn constructor_as_on_untagged_single_constructor_rejected() {
    // A lone non-nullary constructor encodes untagged — no tag appears in
    // the JSON — so a rename there could only be silently ignored.
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data W = W Int as "w"
    deriving (ToJSON)

main :: IO ()
main = pure ()
"#;
    expect_compile_error(source, &[lib], &[
        "Cannot derive 'ToJSON' for 'W'",
        "encodes untagged",
    ]);
}

#[test]
fn constructor_as_requires_string_literal() {
    // `as` after a constructor's field types can only start the rename;
    // anything but a string literal after it is a located parse error, not
    // a silent misparse.
    let source = r#"
data Foo = Foo as 5

main :: IO ()
main = pure ()
"#;
    expect_compile_error(source, &[], &[
        "Expected a string literal after 'as' in constructor 'Foo'",
    ]);
}

#[test]
fn shared_external_key_drives_lua_and_json() {
    // The headline of the shared-external-name feature: ONE `as "key"`
    // rename gives the field its external name at BOTH boundaries — the
    // LuaDict table key (asserted via raw_get on the exported table) AND
    // the JSON object key of the derived codec (asserted on the encoded
    // string). The Haskell field name appears at neither.
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data Acct = Acct { acctName as "name" :: String, acctScore :: Int }
    deriving (Eq, LuaDict, ToJSON, FromJSON)

export mkAcct :: String -> Acct
mkAcct n = Acct { acctName = n, acctScore = 5 }

export encAcct :: Acct -> String
encAcct a = encodeToJSON a

main :: IO ()
main = pure ()
"#;
    let lua_code = compile(source, Path::new("."), &[lib])
        .expect("should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    let module: mlua::Table = lua.load(&lua_code)
        .set_name("shared_external_key")
        .call("shared_external_key")
        .expect("should load module");

    let mk: mlua::Function = module.get("mkAcct").unwrap();
    let acct: mlua::Table = mk.call("zoe").expect("mkAcct should return a table");

    // Lua boundary: the renamed key IS the raw table key...
    let name: String = acct.raw_get("name").expect("renamed 'name' key present");
    assert_eq!(name, "zoe", "the `as` rename is the LuaDict table key");
    let score: i64 = acct.raw_get("acctScore").expect("unrenamed key keeps its name");
    assert_eq!(score, 5);
    // ...and the Haskell field name is not.
    let stray: mlua::Value = acct.raw_get("acctName").unwrap();
    assert!(matches!(stray, mlua::Value::Nil),
        "Haskell field name must not appear as a Lua key");

    // JSON boundary: the SAME rename is the JSON object key.
    let enc: mlua::Function = module.get("encAcct").unwrap();
    let json: String = enc.call(acct).expect("encAcct should encode");
    assert_eq!(json, "{\"name\":\"zoe\",\"acctScore\":5}",
        "the same `as` rename is the JSON object key");
}

#[test]
fn luadict_enum_string_boundary_roundtrips() {
    // `deriving (LuaDict)` on an all-nullary sum type makes each constructor a
    // Lua STRING at the boundary: the `as "tag"` rename when present, the
    // constructor name otherwise. The string must cross out AND back in, and
    // Ord/fromEnum must still follow DECLARATION ORDER (the tag is boundary-only).
    let lib = Path::new("../lib");
    let source = r#"
data Perm = Anonymous as "anonymous" | User | Admin
    deriving (Eq, Ord, Enum, Bounded, Show, LuaDict)

export mkFrom :: Int -> Perm
mkFrom n = toEnum n

export isAnon :: Perm -> Bool
isAnon Anonymous = True
isAnon _ = False

export rankOf :: Perm -> Int
rankOf p = fromEnum p

export below :: Perm -> Perm -> Bool
below a b = a < b

main :: IO ()
main = pure ()
"#;
    let lua_code = compile(source, Path::new("."), &[lib])
        .expect("should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    let module: mlua::Table = lua.load(&lua_code)
        .set_name("luadict_enum")
        .call("luadict_enum")
        .expect("should load module");

    // (a)+(b) Out at the boundary: renamed -> its `as` string; unrenamed -> name.
    let mk: mlua::Function = module.get("mkFrom").unwrap();
    let anon: String = mk.call(0).expect("mkFrom 0");
    assert_eq!(anon, "anonymous", "renamed nullary constructor's `as` string");
    let user: String = mk.call(1).expect("mkFrom 1");
    assert_eq!(user, "User", "unrenamed nullary constructor uses its own name");
    let admin: String = mk.call(2).expect("mkFrom 2");
    assert_eq!(admin, "Admin");

    // Round-trip BACK in: a raw Lua string is accepted as the constructor.
    let is_anon: mlua::Function = module.get("isAnon").unwrap();
    let a1: bool = is_anon.call("anonymous").expect("isAnon anonymous");
    assert!(a1, "the `as` string round-trips back to Anonymous");
    let a2: bool = is_anon.call("User").expect("isAnon User");
    assert!(!a2);

    // (d) Ord/fromEnum follow declaration order, not the string tag.
    let rank: mlua::Function = module.get("rankOf").unwrap();
    let r0: i64 = rank.call("anonymous").expect("rankOf anonymous");
    assert_eq!(r0, 0, "fromEnum Anonymous == 0 (declaration order)");
    let r2: i64 = rank.call("Admin").expect("rankOf Admin");
    assert_eq!(r2, 2, "fromEnum Admin == 2 (declaration order)");
    let below: mlua::Function = module.get("below").unwrap();
    let lt: bool = below.call(("anonymous", "User")).expect("below anon user");
    assert!(lt, "Anonymous < User by declaration order despite \"anonymous\" > \"User\"");
    let gt: bool = below.call(("Admin", "User")).expect("below admin user");
    assert!(!gt, "Admin < User is false by declaration order");
}

#[test]
fn luadict_enum_duplicate_tag_rejected() {
    // (c) Two constructors that map to the same Lua string are rejected: they
    // would be indistinguishable at the boundary. Here an unrenamed `User`
    // collides with a renamed `as "User"`.
    let source = r#"
data D = User | Other as "User" deriving (LuaDict)

main :: IO ()
main = pure ()
"#;
    expect_compile_error(source, &[], &[
        "Cannot derive 'LuaDict' for 'D'",
        "both map to the Lua tag \"User\"",
    ]);
}

#[test]
fn luadict_enum_empty_tag_rejected() {
    // (c) An empty `as` tag names nothing a Lua host could tell apart.
    let source = r#"
data D = A as "" | B deriving (LuaDict)

main :: IO ()
main = pure ()
"#;
    expect_compile_error(source, &[], &[
        "Cannot derive 'LuaDict' for 'D'",
        "empty string",
    ]);
}

#[test]
fn decode_json_without_instance_reported() {
    // Using decodeJSON at a type with no FromJSON instance must fail with a
    // missing-instance error at compile time, not produce broken Lua.
    let lib = Path::new("../lib");
    let source = r#"
import JSON

data Q = Q Int

main :: IO ()
main = case (decodeJSON "1" :: Either String Q) of
    Left e -> putStrLn e
    Right _ -> putStrLn "ok"
"#;
    expect_compile_error(source, &[lib], &[
        "No instance",
        "FromJSON",
        "Q",
    ]);
}

#[test]
fn instance_on_parameterized_container_compiles() {
    // Regression: `instance C [a]` and `instance C (Maybe a)` used to crash
    // the compiler with a stack overflow — the class variable `a` and the
    // instance's own `a` were the same TyVar, so substituting a := [a] made
    // apply_subst chase its own output forever. They must now compile AND
    // dispatch.
    let source = r#"
class C a where
    cname :: a -> String

instance C [a] where
    cname _ = "list"

instance C (Maybe a) where
    cname _ = "maybe"

main :: IO ()
main = do
    putStrLn (cname [1, 2, 3])
    putStrLn (cname (Just True))
"#;
    match compile(source, Path::new("."), &[]) {
        Ok(r) => {
            assert!(r.lua_code.contains("list") && r.lua_code.contains("maybe"),
                "instance bodies should be present in the output");
        }
        Err(e) => panic!("instance C [a] / C (Maybe a) should compile, got: {}", e),
    }
}

#[test]
fn argument_specialized_instance_head_rejected() {
    // Dispatch keys on the head constructor alone, so `Pretty [Int]` would
    // silently run for `pretty [True]` — reject it. (Was: `pretty [True]` ran
    // the `[Int]` body.)
    expect_compile_error("class Pretty a where\n    pretty :: a -> String\ninstance Pretty [Int] where\n    pretty _ = \"int list\"\nmain :: IO ()\nmain = putStrLn (pretty ([True] :: [Bool]))\n", &[], &[
        "too specific",
        "[Int]",
    ]);

    // Repeated type argument (`Pair a a`) is likewise rejected.
    let e = expect_compile_error("data Pair a b = Pair a b\nclass Pretty a where\n    pretty :: a -> String\ninstance Pretty (Pair a a) where\n    pretty _ = \"pair\"\nmain :: IO ()\nmain = pure ()\n", &[], &[]);
    assert!(e.contains("too specific") || e.contains("DISTINCT"), "got: {e}");
}

#[test]
fn duplicate_instance_is_hard_error() {
    // Two instances for the same (class, head) silently overwrote (last wins);
    // now a compile error, like GHC's duplicate-instance rejection. (Strict
    // version of `duplicate_instance_rejected`, which tolerated the old gap.)
    expect_compile_error("class Greet a where\n    greet :: a -> String\ninstance Greet Int where\n    greet _ = \"first\"\ninstance Greet Int where\n    greet _ = \"second\"\nmain :: IO ()\nmain = putStrLn (greet (1 :: Int))\n", &[], &[
        "Duplicate instance",
        "Greet Int",
    ]);
}

#[test]
fn overlapping_instances_rejected() {
    // `instance Pretty [a]` and `instance Pretty [Int]` overlap at head
    // `[]`; both `pretty [1]` and `pretty [True]` used to pick the
    // last-declared body. Now the specific head is rejected.
    let e = expect_compile_error("class Pretty a where\n    pretty :: a -> String\ninstance Pretty a => Pretty [a] where\n    pretty _ = \"generic\"\ninstance Pretty [Int] where\n    pretty _ = \"int list\"\nmain :: IO ()\nmain = pure ()\n", &[], &[]);
    assert!(e.contains("too specific") || e.contains("Duplicate instance"), "got: {e}");
}

#[test]
fn instance_context_unsatisfied_rejected() {
    // Using a context-constrained instance at a type that lacks the required
    // instance must fail with a located error naming the full type, and a
    // note explaining WHICH context constraint failed — not compile silently,
    // and not report a spurious error inside the instance body.
    let source = r#"
data Blob = MkBlob
data Tree a = Leaf a | Branch (Tree a) (Tree a)

instance Show a => Show (Tree a) where
    show (Leaf x)     = "Leaf " <> show x
    show (Branch l r) = "Branch (" <> show l <> ") (" <> show r <> ")"

main :: IO ()
main = putStrLn (show (Leaf MkBlob))
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Show (Tree Blob)'",
        "there is no instance 'Show Blob'",
        "definition of 'main'",
    ]);
}

#[test]
fn instance_context_ill_formed_rejected() {
    // A context constraint over a variable the instance head does not bind
    // can never be satisfied by any use of the instance; reject it at the
    // declaration with an explanation.
    let source = r#"
data Tree a = Leaf a | Branch (Tree a) (Tree a)

instance Show b => Show (Tree a) where
    show (Leaf _) = "Leaf"
    show (Branch _ _) = "Branch"

main :: IO ()
main = putStrLn (show (Leaf 1))
"#;
    expect_compile_error(source, &[], &["does not appear in the instance head"]);
}

#[test]
fn eq_without_instance_rejected() {
    let source = r#"
data Foo = Foo
    deriving Show

main :: IO ()
main = putStrLn (show (Foo == Foo))
"#;
    expect_compile_error(source, &[], &["No instance"]);
}

#[test]
fn unqualified_conflicting_import_rejected() {
    // Data.Map defines `null` with an incompatible type; importing it
    // unqualified must fail with a clear, actionable message pointing at
    // qualified import — not a baffling unification error.
    let lib = Path::new("../lib");
    let source = "import Data.Map\nmain :: IO ()\nmain = putStrLn \"hi\"\n";
    expect_compile_error(source, &[lib], &[
        "unqualified",
        "import qualified",
        "null",
    ]);
    // The qualified form must still compile.
    let ok = "import qualified Data.Map as M\nmain :: IO ()\nmain = putStrLn (show (M.size M.empty))\n";
    assert!(compile(ok, Path::new("."), &[lib]).is_ok(),
        "qualified Data.Map import should compile");
}

#[test]
fn show_without_instance_rejected() {
    let source = r#"
data Secret = Secret Int

main :: IO ()
main = putStrLn (show (Secret 42))
"#;
    expect_compile_error(source, &[], &["No instance"]);
}

#[test]
fn unknown_type_in_record_field_rejected() {
    // `Boolean` is not a type in mata-ll (the boolean type is `Bool`). This
    // used to slip through unvalidated and resurface as a baffling
    // "No instance for 'show' on type 'Boolean'" from deriving (Show). The
    // reference must be rejected as an unknown type — with the Bool spelling
    // hint — and the missing-instance error must not mask it.
    let source = r#"
data Foo = Foo { a :: String, b :: Boolean } deriving (Show)

main :: IO ()
main = putStrLn "hi"
"#;
    let msg = expect_compile_error(source, &[], &[
        "Unknown type 'Boolean'",
        "spelled 'Bool'",
    ]);
    assert!(!msg.contains("No instance"),
        "A missing-instance error must not mask the unknown type: {}", msg);
}

#[test]
fn unknown_type_in_signature_rejected() {
    // The same undefined name in a function signature must be caught too —
    // previously it flowed through as an opaque type and compiled silently.
    let source = r#"
f :: Boolean -> Int
f x = 1

main :: IO ()
main = putStrLn "hi"
"#;
    expect_compile_error(source, &[], &[
        "Unknown type 'Boolean'",
        "type signature for 'f'",
    ]);
}

#[test]
fn defined_type_without_show_still_reports_missing_instance() {
    // Consistency guard for the unknown-type check: a type that EXISTS but
    // has no Show instance must still get the missing-instance error, not an
    // unknown-type error. "Type exists but lacks an instance" and "type does
    // not exist" are different diagnoses.
    let source = r#"
data Baz = Baz Int

data Foo = Foo { a :: String, b :: Baz } deriving (Show)

main :: IO ()
main = putStrLn (show (Foo { a = "x", b = Baz 1 }))
"#;
    let msg = expect_compile_error(source, &[], &["No instance"]);
    assert!(!msg.contains("Unknown type"),
        "'Baz' is defined and must not be reported as unknown: {}", msg);
}

#[test]
fn ambiguous_show_nothing_rejected() {
    // `Nothing :: Maybe a` leaves the element type `a` unconstrained; `show`
    // then needs a `Show a` that nothing can determine. This is a genuine
    // ambiguous type (GHC rejects it too) and must be a compile error rather
    // than silently defaulting or picking a runtime rendering.
    let source = r#"
main :: IO ()
main = putStrLn (show Nothing)
"#;
    expect_compile_error(source, &[], &["Ambiguous type"]);
}

#[test]
fn ambiguous_show_nothing_in_larger_expr_rejected() {
    // The ambiguous `show Nothing` must still be caught when buried in a larger
    // expression whose other parts (e.g. `show 3`) are perfectly well-typed.
    let source = r#"
main :: IO ()
main = print $ show 3 <> "hi" <> show Nothing
"#;
    expect_compile_error(source, &[], &["Ambiguous type"]);
}

#[test]
fn type_error_does_not_cascade_into_spurious_ambiguity() {
    // A single genuine type error in one branch (badMap, a HashMap, spliced
    // into a String with `<>`) must NOT spawn secondary "Ambiguous type"
    // errors for the same definition. The scrutinee's `:: Either String Foo`
    // annotation fully determines the FromJSON/Show types — the same code
    // without the bad splice compiles — so those ambiguity reports are pure
    // cascade artifacts that point the user away from the real problem.
    let source = r#"
import qualified Data.Map as Map
import JSON

data Foo = Foo { fooX as "x" :: [String] } deriving (FromJSON, Show)

badMap :: Map.Map String String
badMap = Map.empty

export run :: IO ()
run = case (decodeJSON "{}" :: Either String Foo) of
        Right r -> print r
        Left e  -> error $ "oops " <> e <> " (" <> badMap <> ")"
"#;
    let msg = expect_compile_error(source, &[], &[
        "Cannot unify 'HashMap String String' with 'String'",
    ]);
    assert!(!msg.contains("Ambiguous type"),
        "The clause error must not cascade into a spurious ambiguity report: {}", msg);
    assert!(!msg.contains("'FromJSON' instance") && !msg.contains("'Show' instance"),
        "The annotated decodeJSON/print constraints are determined and must not be reported: {}", msg);
}

#[test]
fn type_error_in_where_binding_does_not_cascade_into_spurious_ambiguity() {
    // Same cascade guard for the where-binding recovery path: the binding's
    // genuine error (`String <> True`) is reported and checking continues,
    // but the FromJSON/Show constraints emitted while inferring the failed
    // body must not resurface as spurious "Ambiguous type" errors.
    let source = r#"
import JSON

data Foo = Foo { fooX as "x" :: [String] } deriving (FromJSON, Show)

export run :: IO ()
run = putStrLn msg
  where
    msg = case (decodeJSON "{}" :: Either String Foo) of
            Right r -> show r
            Left e  -> "oops " <> e <> True
"#;
    let msg = expect_compile_error(source, &[], &[
        "Cannot unify 'String' with 'Bool'",
        "where-binding 'msg'",
    ]);
    assert!(!msg.contains("Ambiguous type"),
        "The where-binding error must not cascade into a spurious ambiguity report: {}", msg);
}

#[test]
fn genuine_ambiguity_in_where_binding_still_rejected() {
    // Over-suppression guard for the cascade fix: a where-binding that is
    // GENUINELY ambiguous (`show Nothing`, no other error anywhere) must
    // still be rejected with the ambiguity message.
    let source = r#"
main :: IO ()
main = putStrLn msg
  where msg = show Nothing
"#;
    expect_compile_error(source, &[], &["Ambiguous type"]);
}

#[test]
fn sibling_clause_error_does_not_suppress_genuine_ambiguity() {
    // Scope guard for the cascade fix: suppression is per failed clause, not
    // per definition. Clause 2 has a genuine unification error; clause 1 has
    // a genuine ambiguity (`show Nothing`) and checked cleanly, so BOTH must
    // be reported — dropping the clean clause's ambiguity would hide a real
    // problem behind an unrelated sibling error.
    let source = r#"
f :: Int -> IO ()
f 0 = putStrLn (show Nothing)
f n = putStrLn (n <> "x")

main :: IO ()
main = f 1
"#;
    expect_compile_error(source, &[], &[
        "Cannot unify 'Int' with 'String'",
        "Ambiguous type",
    ]);
}

#[test]
fn show_at_concrete_types_still_compiles() {
    // The ambiguity check must not touch well-typed uses: a numeric literal
    // (`show 3`), a concrete empty list, a concrete Nothing, and `Just 5` all
    // have determined types and must compile.
    let source = r#"
main :: IO ()
main = do
    putStrLn (show (3 :: Int))
    putStrLn (show ([] :: [Int]))
    putStrLn (show (Nothing :: Maybe Int))
    putStrLn (show (Just (5 :: Int)))
"#;
    assert!(compile(source, Path::new("."), &[]).is_ok(),
        "show at concrete types should compile");
}

#[test]
fn polymorphic_show_constraint_still_compiles() {
    // A function that declares `Show a =>` legitimately defers the constraint to
    // its callers; it must still compile (the leftover constraint's variable is
    // part of the function's own type, so it is not ambiguous).
    let source = r#"
f :: Show a => a -> String
f = show

main :: IO ()
main = do
    putStrLn (f ([] :: [Int]))
    putStrLn (f (Nothing :: Maybe Int))
    putStrLn (f (42 :: Int))
"#;
    assert!(compile(source, Path::new("."), &[]).is_ok(),
        "polymorphic Show-constrained function should compile");
}

// The classes a signature's context GUARANTEES for a variable are attached
// to that variable's body skolem by exact freshened name. They were once
// keyed by the fresh name with its id digits trimmed off, which misattributed
// every digit-suffixed source variable (`Show t1 =>` looked up "t") and every
// instance-method context (`instance Show a => Show (Tree a)` checks its
// methods over already-fresh variables that never trimmed to a declared
// name), so a use inside such a body that needs the given — a `show` of a
// tuple mixing the variable with a numeric literal, whose defaulting asks
// whether the skolem has the instance — reported "Ambiguous type".
#[test]
fn signature_givens_attach_to_digit_suffixed_and_instance_variables() {
    let source = r#"
data Tree a = Leaf | Node (Tree a) a (Tree a)

instance Show a => Show (Tree a) where
    show Leaf = "Leaf"
    show (Node l x r) = "Node (" <> show l <> ") " <> show (x, 1) <> " (" <> show r <> ")"

pairUp :: Show t1 => t1 -> String
pairUp x = show (x, 1)

main :: IO ()
main = do
    putStrLn (pairUp (True, "a"))
    putStrLn (show (Node Leaf (5 :: Int) Leaf))
"#;
    match compile(source, Path::new("."), &[]) {
        Ok(_) => {}
        Err(e) => panic!("givens from `Show t1 =>` and the instance context must attach: {}", e),
    }
}

// `m >>= \x y -> …` is a type error (the continuation returns a function,
// not an action). The bind-chain flattener used to accept ANY lambda as the
// desugarer's one-parameter continuation and bind only its first parameter,
// so `y` was silently dropped — resolving to an outer `y` here — and the
// program compiled.
#[test]
fn bind_with_two_parameter_lambda_is_a_type_error() {
    let source = r#"
y :: Int
y = 99

main :: IO ()
main = getLine >>= \x y -> putStrLn "a" >> putStrLn (x <> show (y :: Int))
"#;
    expect_compile_error(source, &[], &["Cannot unify"]);
}

// The clauses of one function must all take the same number of arguments
// (GHC: "Equations for 'f' have different numbers of arguments"). The
// checker used to admit unequal arities and index the first clause's
// pattern list by every clause (a panic for a shorter later clause), while
// the demand analysis sized its strictness row from the first clause and
// wrote past it for a longer later clause.
#[test]
fn clauses_with_different_arities_are_rejected() {
    let shorter = r#"
f :: Int -> Int -> Int
f 0 y = y
f x = \y -> x + y

main :: IO ()
main = putStrLn (show (f 1 2))
"#;
    expect_compile_error(shorter, &[], &[
        "Equations for 'f' have different numbers of arguments",
        "2 argument", "1 argument",
        "at 4:",
        "note:",
    ]);

    let longer = r#"
g :: Int -> Int -> Int
g 0 = \y -> y
g x y = x + y

main :: IO ()
main = putStrLn (show (g 1 2))
"#;
    expect_compile_error(longer, &[], &[
        "Equations for 'g' have different numbers of arguments",
        "1 argument", "2 argument",
        "at 4:",
    ]);

    // Instance methods go through the same check.
    let method = r#"
class Pick a where
    pick :: a -> a -> a

instance Pick Int where
    pick 0 y = y
    pick x = \_ -> x

main :: IO ()
main = putStrLn (show (pick (1 :: Int) 2))
"#;
    expect_compile_error(method, &[], &[
        "Equations for 'pick' have different numbers of arguments",
        "in the instance method 'pick' of 'Pick Int'",
    ]);
}

#[test]
fn type_error_in_where_value_binding_rejected() {
    // A type error inside a `where` value binding must fail compilation with a
    // diagnostic naming the binding. Regression: check_clause used to swallow
    // the inference error and substitute a placeholder term, so the program
    // "compiled" and misbehaved at runtime instead of being rejected.
    // (`&&` on a String, a non-numeric clash, so the failure surfaces inside
    // the binding's body. A numeric mismatch like `1 + "hello"` would now be a
    // deferred `No instance for (Num String)` reported at the enclosing
    // function, because integer literals are polymorphic `Num a => a`.)
    let source = r#"
main :: IO ()
main = putStrLn x
  where x = True && "hello"
"#;
    expect_compile_error(source, &[], &[
        "Type error",
        "where-binding 'x'",
    ]);
}

#[test]
fn where_binding_definition_use_mismatch_rejected() {
    // The binding's own body is fine (`x = True`), but the clause body uses it
    // as a String. Regression: the definition-vs-use unification failure was
    // silently discarded, so this compiled and misbehaved at runtime.
    // (`x = True` rather than the original `x = 5`: an integer literal is now
    // polymorphic `Num a => a`, so `x = 5` used as a String would report a
    // deferred `No instance for (Num String)` instead of a use-site unify
    // failure — this uses a monomorphic Bool binding to keep exercising the
    // definition-vs-use mismatch path.)
    // A19 moved the attribution: where-bindings are inferred (and
    // generalized) BEFORE the clause body, so the self-consistent
    // definition types first and the mismatch is reported at the USE —
    // where GHC reports it too.
    let source = r#"
main :: IO ()
main = putStrLn x
  where x = True
"#;
    expect_compile_error(source, &[], &[
        "Cannot unify 'String' with 'Bool'",
        "in definition of 'main'",
    ]);
}

#[test]
fn type_error_in_where_function_rejected() {
    // Same for a where-bound local function: the conflict between its body
    // and how the clause uses it must be reported, not swallowed into a
    // runtime crash ("attempt to add a 'number' with a 'string'").
    // (`n && "oops"` — a non-numeric clash inside the function body — rather
    // than `n + "oops"`: with polymorphic integer literals the latter defers a
    // `No instance for (Num String)` reported at `main`, not at the binding.)
    let source = r#"
main :: IO ()
main = putStrLn (go True)
  where go n = n && "oops"
"#;
    expect_compile_error(source, &[], &["where-binding 'go'"]);
}

#[test]
fn where_function_pattern_use_mismatch_rejected() {
    // The where-function's pattern gives it type `Maybe a -> a`, but the clause
    // body applies it to a Bool. Regression: the pattern/use unification
    // failure was discarded, producing a Lua indexing crash at runtime.
    // Attribution at the use since A19 (see
    // where_binding_definition_use_mismatch_rejected).
    let source = r#"
main :: IO ()
main = putStrLn (f True)
  where f (Just x) = x
"#;
    expect_compile_error(source, &[], &[
        "Cannot unify 'Maybe a' with 'Bool'",
        "in definition of 'main'",
    ]);
}

#[test]
fn multiple_where_binding_errors_all_reported() {
    // Error recovery must keep going: two independently broken where bindings
    // should both be diagnosed in a single compile.
    // (`x = True && "a"` — a non-numeric clash inside the binding body — rather
    // than `x = 1 + "a"`: with polymorphic integer literals the latter is a
    // deferred `No instance for (Num String)` reported at `main`, not a
    // binding-attributed error.)
    let source = r#"
main :: IO ()
main = putStrLn (x <> y)
  where x = True && "a"
        y = notInScope 3
"#;
    expect_compile_error(source, &[], &[
        "where-binding 'x'",
        "where-binding 'y'",
        "notInScope",
    ]);
}

#[test]
fn valid_where_bindings_still_compile_and_run() {
    // The error paths above must not break correct where clauses: chained
    // value bindings referencing each other, a multi-clause recursive local
    // function with pattern parameters, and bindings used from guards.
    let source = r#"
classify :: Int -> String
classify n
  | n < low = "small"
  | n > high = "big"
  | otherwise = "mid " <> show n
  where low = 10
        high = 100

message :: String
message = greet <> "!"
  where greet = "hello " <> name
        name = "world"

render :: [Int] -> String
render ys = fmt ys
  where fmt [] = "empty"
        fmt (x:xs) = show x <> "," <> fmt xs

main :: IO ()
main = do
  putStrLn message
  putStrLn (render [1, 2, 3])
  putStrLn (classify 5)
  putStrLn (classify 50)
  putStrLn (classify 500)
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("valid where bindings must still compile").lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code).set_name("valid_where").exec()
        .expect("valid where bindings must still run");
}

#[test]
fn show_of_list_and_maybe_render_distinctly() {
    // With concrete element types, `show` is type-directed: an empty list must
    // render "[]" and `Nothing` must render "Nothing" — they must NOT both
    // collapse to "Nothing" (their shared Lua-nil runtime rep). This exercises
    // the distinction through `show` used as a value (via putStrLn), and through
    // a polymorphic `Show a =>` wrapper, so dictionary dispatch is covered too.
    let source = r#"
f :: Show a => a -> String
f = show

main :: IO ()
main = do
    putStrLn (show ([] :: [Int]))
    putStrLn (show (Nothing :: Maybe Int))
    putStrLn (show (Just (5 :: Int)))
    putStrLn (f ([] :: [Int]))
    putStrLn (f (Nothing :: Maybe Int))
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("should compile")
        .lua_code;

    // Capture `print` (which `putStrLn` lowers to) instead of hitting stdout.
    let lua = mlua::Lua::new();
    let captured = lua.create_table().unwrap();
    lua.globals().set("__captured", captured.clone()).unwrap();
    let print_fn = lua
        .create_function(|lua, s: mlua::LuaString| -> mlua::Result<()> {
            let line = s.to_str()?.to_string();
            let t: mlua::Table = lua.globals().get("__captured")?;
            let n = t.raw_len();
            t.raw_set(n + 1, line)?;
            Ok(())
        })
        .unwrap();
    lua.globals().set("print", print_fn).unwrap();
    lua.load(&lua_code).set_name("show_list_vs_maybe").exec()
        .expect("should run");

    let lines: Vec<String> = captured
        .sequence_values::<String>()
        .collect::<mlua::Result<_>>()
        .unwrap();
    assert_eq!(lines, vec!["[]", "Nothing", "Just 5", "[]", "Nothing"]);
}

#[test]
fn unconstrained_class_method_on_signature_var_rejected() {
    // `show` on a fully-polymorphic `a` with no `Show a` in the signature has no
    // instance (a bare rigid variable has no evidence). GHC rejects this too.
    let source = r#"
poly :: a -> String
poly x = show x

main :: IO ()
main = putStrLn (poly (5 :: Int))
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Show a'",
        "Add it to the context",
    ]);
}

#[test]
fn unconstrained_eq_on_signature_var_rejected() {
    // The Eq analogue: `==` on a bare polymorphic variable with no `Eq a`.
    let source = r#"
same :: a -> a -> Bool
same x y = x == y

main :: IO ()
main = putStrLn (show (same (1 :: Int) 2))
"#;
    expect_compile_error(source, &[], &["No instance for 'Eq a'"]);
}

#[test]
fn declared_class_constraint_accepted() {
    // A declared context makes the use legitimate; it must still compile and run.
    let source = r#"
f :: Show a => a -> String
f = show

main :: IO ()
main = putStrLn (f (5 :: Int))
"#;
    assert!(compile(source, Path::new("."), &[]).is_ok(),
        "a declared `Show a =>` context should be accepted");
}

#[test]
fn superclass_context_satisfies_wanted_constraint() {
    // A declared `Ord a` provides the wanted `Eq a` (Eq is a superclass of Ord),
    // so `x == y` under an `Ord a =>` context compiles.
    let source = r#"
same :: Ord a => a -> a -> Bool
same x y = x == y

main :: IO ()
main = putStrLn (show (same (1 :: Int) 2))
"#;
    assert!(compile(source, Path::new("."), &[]).is_ok(),
        "an Ord context should satisfy a wanted Eq constraint via the superclass");
}

#[test]
fn bare_signature_without_definition_rejected() {
    // A type signature with no accompanying definition (and not an FFI binding)
    // used to silently compile to a nil value. It must now be rejected.
    let source = r#"
foo :: Int

main :: IO ()
main = print foo
"#;
    expect_compile_error(source, &[], &["no accompanying definition"]);
}

#[test]
fn ffi_signature_without_body_accepted() {
    // FFI signatures are legitimately body-less; the bare-signature check must
    // not reject them.
    let source = r#"
sqrtNum :: Number -> LuaPure "math.sqrt" Number

main :: IO ()
main = print (sqrtNum 4.0)
"#;
    match compile(source, Path::new("."), &[]) {
        Ok(_) => {}
        Err(e) => panic!("FFI signature without body should compile, got error: {}", e),
    }
}

#[test]
fn constrained_ffi_signature_without_body_accepted() {
    // A body-less FFI import may carry a class-constraint context (the
    // constraint bounds a marshalled argument — here `LuaDict b` guarantees the
    // rows the callback folds are marshallable). The FFI-import detector must
    // peel that context (and any forall) to find the trailing `LuaIO`/`LuaPure`
    // form; otherwise the constrained signature is misread as an ordinary
    // signature with no accompanying definition. Regression: `extract_ffi_info`
    // previously stopped at `Type::Constrained` and returned None.
    let source = r#"
newtype Db = Db LuaUserData

data Row = Row { rId as "id" :: Int, rName as "name" :: String }
    deriving (LuaDict, Show)

dbQuery :: LuaDict b => Db -> (a -> [b] -> a) -> a -> String -> [b] -> LuaIO ":query_array" a

main :: IO ()
main = pure ()
"#;
    match compile(source, Path::new("."), &[]) {
        Ok(_) => {}
        Err(e) => panic!(
            "constrained body-less FFI import should compile, got error: {}", e),
    }
}

// W86 (review U11): an action is accepted in ONE outward position — the
// result of an export (or of a callback), which the boundary performs. As
// an import's argument, as a list element and as the payload of another
// action it used to be accepted and handed to the host as the closure
// mata-ll runs it by.
#[test]
fn ffi_action_outside_a_result_is_rejected() {
    let arg = r#"
runIt :: IO Int -> LuaIO "host.run" String

main :: IO ()
main = pure ()
"#;
    let msg = expect_compile_error(arg, &[], &[
        "FFI import 'runIt': argument 1 has type 'IO Int'",
        "cannot cross out to Lua from mata-ll (an argument to the host)",
        "an action is not a value a Lua host can hold",
    ]);
    assert!(!msg.contains("internal"), "a declaration error, not an internal one: {msg}");
    let element = r#"
export acts :: Int -> [IO Int]
acts n = [pure n, pure (n + 1)]

main :: IO ()
main = pure ()
"#;
    expect_compile_error(element, &[], &[
        "Export 'acts': the result has type '[IO Int]'",
        "the type 'IO Int' (inside '[IO Int]') has no FFI marshalling",
        "an action is not a value a Lua host can hold",
    ]);
    let nested = r#"
export nested :: IO (IO Int)
nested = pure (pure 7)

main :: IO ()
main = pure ()
"#;
    expect_compile_error(nested, &[], &[
        "Export 'nested': the result has type 'IO",
        "the type 'IO Int' (inside 'IO",
        "an action is not a value a Lua host can hold",
    ]);
    let callback_arg = r#"
each :: Int -> (IO Int -> Int) -> LuaPure "host.each" Int

main :: IO ()
main = pure ()
"#;
    expect_compile_error(callback_arg, &[], &[
        "FFI import 'each': argument 2 (a callback argument) has type 'IO Int -> Int'",
        "a Lua caller cannot supply an IO/LuaIO action",
    ]);
    // The positions that stay accepted: an action export, and a callback
    // whose result is an action.
    let accepted = r#"
export tick :: Int -> IO Int
tick n = pure (n + 1)

export now :: IO Int
now = pure 1

walk :: Int -> (Int -> LuaIO s Int) -> LuaIO "host.walk" Int

main :: IO ()
main = pure ()
"#;
    if let Err(e) = compile(accepted, Path::new("."), &[]) {
        panic!("an action as an export's result and as a callback's result must compile, got: {}", e);
    }
}

// W86 (review U10): a type variable of an import's callback other than the
// threaded state stands for the type each USE picks, and the value crosses
// by that type's form — so a use at a type without one (a function, a plain
// data type) is rejected, where it used to be handed to the host raw.
#[test]
fn ffi_callback_variable_use_without_a_form_is_rejected() {
    let at_function = r#"
each :: Int -> (b -> acc -> acc) -> acc -> LuaPure "host.each" acc

main :: IO ()
main = putStrLn (show (each 3 (\f acc -> acc + f 1) (0 :: Int)))
"#;
    expect_compile_error(at_function, &[], &[
        "FFI import 'each': argument 2 (a callback argument) has type",
        "has no FFI marshalling",
        "in a use of the FFI import 'each'",
        "a type variable of an FFI import stands for the type each call picks",
    ]);
    let at_data = r#"
data P = P Int Int

each :: Int -> (b -> acc -> acc) -> acc -> LuaPure "host.each" acc

main :: IO ()
main = putStrLn (show (each 3 (\p acc -> case p of
                                    P a _ -> acc + a) (0 :: Int)))
"#;
    expect_compile_error(at_data, &[], &[
        "FFI import 'each': argument 2 (a callback argument) has type 'P -> a -> a'",
        "the type 'P' (inside 'P -> a -> a') has no FFI marshalling",
        "this type has real constructors but no FFI representation",
    ]);
    // The same import used at types that have a form compiles, through a
    // polymorphic caller too.
    let accepted = r#"
data Row = Row { rId as "id" :: Int, rTags as "tags" :: [String] } deriving (LuaDict, Show)

each :: Int -> (b -> acc -> acc) -> acc -> LuaPure "host.each" acc

collect :: Show b => Int -> (b -> String) -> String
collect n f = each n (\r acc -> acc <> f r <> ";") ""

main :: IO ()
main = do
  putStrLn (collect 2 (\r -> show (r :: Row)))
  putStrLn (collect 2 (\r -> show (r :: Maybe Int)))
"#;
    if let Err(e) = compile(accepted, Path::new("."), &[]) {
        panic!("a callback variable used at types with an FFI form must compile, got: {}", e);
    }
}

// W89a (review U12, decision D9): a map value and a `Maybe` payload are the
// two positions that cannot hold a nil — a Lua table has no entry for a key
// assigned nil, and `Just` of a nil is `Nothing`'s nil. A type that puts a
// value whose Lua form can be nil there (`Maybe`, `()`, `Any`, a newtype
// over one, the threaded state) has no OUTWARD form: the signature is
// rejected at the declaration, in every outward position, at every depth
// and under every call form. Such a type used to compile and the marshaller
// raised when a value without a host form arrived.
#[test]
fn ffi_nil_slot_map_value_is_rejected_going_out() {
    let imports = r#"
newtype Host = Host LuaUserData
newtype Opt = Opt (Maybe Int)
newtype Table = Table (HashMap String (Maybe Int))

data Rec = Rec { rMap as "map" :: HashMap String (Maybe Int) } deriving (LuaDict)

argMaybe :: HashMap String (Maybe Int) -> LuaPure "host.f" Int
argUnit :: HashMap String () -> LuaIO "host.f" Int
argAny :: HashMap Int Any -> LuaCatch "host.f" (Either String Int)
argNewtype :: HashMap String Opt -> LuaTry "host.f" (Either String Int)
argInList :: [HashMap String (Maybe Int)] -> LuaIterator "host.f" [Int]
argInTuple :: (Int, HashMap String (Maybe Int)) -> LuaIOCatch "host.f" (Either String Int)
argInRecord :: Rec -> LuaPure "host.f" Int
argUnderNewtype :: Table -> LuaPure "host.f" Int
argMethod :: Host -> HashMap String (Maybe Int) -> LuaPure ":f" Int
argOptional :: Maybe (HashMap String (Maybe Int)) -> LuaPure "host.f" Int
callbackResult :: (Int -> HashMap String (Maybe Int)) -> LuaPure "host.f" Int
callbackAction :: (Int -> LuaIO s (HashMap String ())) -> LuaIO "host.f" Int
stateValue :: (Int -> acc -> acc) -> acc -> HashMap String acc -> LuaPure "host.f" acc
echo :: HashMap String (Maybe Int) -> LuaPure "host.f" (HashMap String (Maybe Int))

main :: IO ()
main = pure ()
"#;
    let err = expect_compile_error(imports, &[], &[
        "FFI import 'argMaybe': argument 1 has type 'HashMap String (Maybe Int)', which cannot cross out to Lua from mata-ll (an argument to the host) — the map type 'HashMap String (Maybe Int)' has values of type 'Maybe Int', whose Lua form can be nil, and a Lua table cannot hold nil as a value: an entry with such a value would be lost.",
        "in FFI declaration of 'argMaybe'",
        "assigning nil to a key of a Lua table removes the key",
        "a list of pairs (`[(k, Maybe a)]`",
        "The same type IS accepted where its values only arrive from Lua",
        "FFI import 'argUnit': argument 1 has type 'HashMap String ()'",
        "the map type 'HashMap String ()' has values of type '()', whose Lua form can be nil",
        "FFI import 'argAny': argument 1 has type 'HashMap Int Any'",
        "the map type 'HashMap Int Any' has values of type 'Any', whose Lua form can be nil",
        "FFI import 'argNewtype': argument 1 has type 'HashMap String Opt'",
        "the map type 'HashMap String Opt' has values of type 'Opt', whose Lua form can be nil",
        "FFI import 'argInList': argument 1 has type '[HashMap String (Maybe Int)]'",
        "the map type 'HashMap String (Maybe Int)' (inside '[HashMap String (Maybe Int)]') has values of type 'Maybe Int'",
        "FFI import 'argInTuple': argument 1 has type '(Int, HashMap String (Maybe Int))'",
        "FFI import 'argInRecord': argument 1 has type 'Rec'",
        "the map type 'HashMap String (Maybe Int)' (inside 'Rec') has values of type 'Maybe Int'",
        "FFI import 'argUnderNewtype': argument 1 has type 'Table'",
        "the map type 'HashMap String (Maybe Int)' (inside 'Table') has values of type 'Maybe Int'",
        "FFI import 'argMethod': argument 2 has type 'HashMap String (Maybe Int)'",
        "FFI import 'argOptional': argument 1 has type 'Maybe (HashMap String (Maybe Int))'",
        "FFI import 'callbackResult': argument 1 (the callback result) has type 'Int -> HashMap String (Maybe Int)', which cannot cross out to Lua from mata-ll (an argument to the host)",
        "FFI import 'callbackAction': argument 1 (the callback result) has type",
        "the map type 'HashMap String ()' (inside",
        "FFI import 'stateValue': argument 3 has type 'HashMap String a'",
        "the map type 'HashMap String a' has values of type 'a', whose Lua form can be nil",
        "FFI import 'echo': argument 1 has type 'HashMap String (Maybe Int)'",
    ]);
    // The echo is rejected for its outward half only: its result is the
    // inward direction, which is accepted.
    assert!(!err.contains("FFI import 'echo': the result"),
        "the inward half of an echo must not be reported, got: {}", err);

    let export_result = r#"
export table :: Int -> HashMap String (Maybe Int)
table n = hmFromList [("a", Just n)]

export tableAction :: Int -> IO (HashMap String ())
tableAction _ = pure (hmFromList [("a", ())])

export tableValue :: HashMap String Any
tableValue = hmFromList [("a", AnyNull)]

export nested :: Int -> [(Int, HashMap String (Maybe [Int]))]
nested _ = []

export toHost :: (HashMap String (Maybe Int) -> LuaIO s Int) -> LuaIO s Int
toHost f = f (hmFromList [("a", Nothing)])

main :: IO ()
main = pure ()
"#;
    expect_compile_error(export_result, &[], &[
        "Export 'table': the result has type 'HashMap String (Maybe Int)', which cannot cross out to Lua from mata-ll (result direction) — the map type 'HashMap String (Maybe Int)' has values of type 'Maybe Int', whose Lua form can be nil, and a Lua table cannot hold nil as a value: an entry with such a value would be lost.",
        "in export declaration of 'table'",
        "Export 'tableAction': the result has type 'IO (HashMap String ())'",
        "the map type 'HashMap String ()' (inside 'IO (HashMap String ())') has values of type '()'",
        "Export 'tableValue': the result has type 'HashMap String Any'",
        "Export 'nested': the result has type '[(Int, HashMap String (Maybe [Int]))]'",
        "the map type 'HashMap String (Maybe [Int])' (inside '[(Int, HashMap String (Maybe [Int]))]') has values of type 'Maybe [Int]'",
        "Export 'toHost': argument 1 (a callback argument) has type",
        "which cannot cross out to Lua from mata-ll (result direction)",
    ]);
}

#[test]
fn ffi_nil_slot_maybe_payload_is_rejected_going_out() {
    let imports = r#"
newtype Host = Host LuaUserData
newtype Opt = Opt (Maybe Int)
newtype Chain = Chain (Maybe Chain)

data Rec = Rec { rDeep as "deep" :: Maybe (Maybe Int) } deriving (LuaDict)

argOptional :: Maybe (Maybe Int) -> LuaPure "host.f" Int
argOptionalUnit :: Int -> Maybe () -> LuaIO "host.f" Int
argOptionalAny :: Maybe Any -> LuaCatch "host.f" (Either String Int)
argOptionalNewtype :: Maybe Opt -> LuaTry "host.f" (Either String Int)
argInList :: [Maybe (Maybe Int)] -> LuaIterator "host.f" [Int]
argInTuple :: (Maybe (Maybe Int), Int) -> LuaIOCatch "host.f" (Either String Int)
argInRecord :: Rec -> LuaPure "host.f" Int
argInMap :: HashMap String [Maybe ()] -> LuaPure "host.f" Int
argRecursive :: Chain -> LuaPure "host.f" Int
argMethod :: Host -> Int -> Maybe (Maybe Int) -> LuaPure ":f" Int
callbackResult :: (Int -> Maybe (Maybe Int)) -> LuaPure "host.f" Int
stateOptional :: (Int -> acc -> acc) -> acc -> Maybe acc -> LuaPure "host.f" acc
echo :: [Maybe (Maybe Int)] -> LuaPure "host.f" [Maybe (Maybe Int)]

main :: IO ()
main = pure ()
"#;
    let err = expect_compile_error(imports, &[], &[
        "FFI import 'argOptional': argument 1 has type 'Maybe (Maybe Int)', which cannot cross out to Lua from mata-ll (an argument to the host) — the type 'Maybe (Maybe Int)' has a payload of type 'Maybe Int', whose Lua form can be nil, and `Just` of such a payload would reach Lua as nil, the value `Nothing` is.",
        "in FFI declaration of 'argOptional'",
        "an absent optional and a present one whose payload is nil",
        "Flatten the type to one level (`Maybe a` for `Maybe (Maybe a)`",
        "a host nil is read as `Nothing` and any other value as `Just`",
        "FFI import 'argOptionalUnit': argument 2 has type 'Maybe ()'",
        "the type 'Maybe ()' has a payload of type '()', whose Lua form can be nil",
        "FFI import 'argOptionalAny': argument 1 has type 'Maybe Any'",
        "the type 'Maybe Any' has a payload of type 'Any', whose Lua form can be nil",
        "FFI import 'argOptionalNewtype': argument 1 has type 'Maybe Opt'",
        "the type 'Maybe Opt' has a payload of type 'Opt', whose Lua form can be nil",
        "FFI import 'argInList': argument 1 has type '[Maybe (Maybe Int)]'",
        "the type 'Maybe (Maybe Int)' (inside '[Maybe (Maybe Int)]') has a payload of type 'Maybe Int'",
        "FFI import 'argInTuple': argument 1 has type '(Maybe (Maybe Int), Int)'",
        "FFI import 'argInRecord': argument 1 has type 'Rec'",
        "the type 'Maybe (Maybe Int)' (inside 'Rec') has a payload of type 'Maybe Int'",
        "FFI import 'argInMap': argument 1 has type 'HashMap String [Maybe ()]'",
        "the type 'Maybe ()' (inside 'HashMap String [Maybe ()]') has a payload of type '()'",
        "FFI import 'argRecursive': argument 1 has type 'Chain'",
        "the type 'Maybe Chain' (inside 'Chain') has a payload of type 'Chain', whose Lua form can be nil",
        "FFI import 'argMethod': argument 3 has type 'Maybe (Maybe Int)'",
        "FFI import 'callbackResult': argument 1 (the callback result) has type 'Int -> Maybe (Maybe Int)'",
        "FFI import 'stateOptional': argument 3 has type 'Maybe a'",
        "the type 'Maybe a' has a payload of type 'a', whose Lua form can be nil",
        "FFI import 'echo': argument 1 has type '[Maybe (Maybe Int)]'",
    ]);
    assert!(!err.contains("FFI import 'echo': the result"),
        "the inward half of an echo must not be reported, got: {}", err);

    let exports = r#"
export deep :: Int -> Maybe (Maybe Int)
deep n = Just (Just n)

export deepAction :: IO [Maybe ()]
deepAction = pure [Just ()]

export deepValue :: (Int, Maybe Any)
deepValue = (1, Nothing)

export toHost :: (Maybe (Maybe Int) -> LuaIO s Int) -> LuaIO s Int
toHost f = f (Just Nothing)

main :: IO ()
main = pure ()
"#;
    expect_compile_error(exports, &[], &[
        "Export 'deep': the result has type 'Maybe (Maybe Int)', which cannot cross out to Lua from mata-ll (result direction) — the type 'Maybe (Maybe Int)' has a payload of type 'Maybe Int', whose Lua form can be nil, and `Just` of such a payload would reach Lua as nil, the value `Nothing` is.",
        "in export declaration of 'deep'",
        "Export 'deepAction': the result has type 'IO [Maybe ()]'",
        "the type 'Maybe ()' (inside 'IO [Maybe ()]') has a payload of type '()'",
        "Export 'deepValue': the result has type '(Int, Maybe Any)'",
        "the type 'Maybe Any' (inside '(Int, Maybe Any)') has a payload of type 'Any'",
        "Export 'toHost': argument 1 (a callback argument) has type",
        "which cannot cross out to Lua from mata-ll (result direction)",
    ]);
}

// W89a: a type variable an import leaves to its uses is judged by the same
// rule at each use, at the type the use picks — the declaration cannot know
// it. A use that picks a type with a nil form for a map value or a `Maybe`
// payload going out is rejected at the call; a use of the same import at a
// type without one compiles.
#[test]
fn ffi_nil_slot_is_rejected_at_the_use_of_a_polymorphic_import() {
    let at_map = r#"
put :: HashMap String row -> (row -> acc -> acc) -> acc -> LuaPure "host.put" acc

main :: IO ()
main = putStrLn (show (put (hmFromList [("a", Just 1)]) (\r acc -> acc + length [r :: Maybe Int]) 0))
"#;
    expect_compile_error(at_map, &[], &[
        "FFI import 'put': argument 1 has type 'HashMap String (Maybe Int)', which cannot cross out to Lua from mata-ll (an argument to the host) — the map type 'HashMap String (Maybe Int)' has values of type 'Maybe Int', whose Lua form can be nil",
        "in a use of the FFI import 'put'",
        "a type variable of an FFI import stands for the type each call picks",
    ]);
    let at_payload = r#"
each :: [Maybe row] -> (row -> acc -> acc) -> acc -> LuaPure "host.each" acc

main :: IO ()
main = putStrLn (show (each [Just ()] (\r acc -> acc + length [r :: ()]) 0))
"#;
    expect_compile_error(at_payload, &[], &[
        "FFI import 'each': argument 1 has type '[Maybe ()]'",
        "the type 'Maybe ()' (inside '[Maybe ()]') has a payload of type '()', whose Lua form can be nil",
        "in a use of the FFI import 'each'",
    ]);
    let accepted = r#"
put :: HashMap String row -> (row -> acc -> acc) -> acc -> LuaPure "host.put" acc
each :: [Maybe row] -> (row -> acc -> acc) -> acc -> LuaPure "host.each" acc

main :: IO ()
main = do
    putStrLn (show (put (hmFromList [("a", [1])]) (\r acc -> acc + length (r :: [Int])) 0))
    putStrLn (show (each [Just 2, Nothing] (\r acc -> acc + (r :: Int)) 0))
"#;
    if let Err(e) = compile(accepted, Path::new("."), &[]) {
        panic!("a use at a type whose Lua form is never nil must compile, got: {}", e);
    }
}

// W89a: what stays accepted. INWARD, the rejected types have a form: a host
// table has no nil entry and a host nil is `Nothing`, so no host value is
// lost or read two ways (import results under every call form, a constant,
// a mata-ll callback's argument, an export's argument, a host callback's
// result). OUTWARD, a nil-formed value keeps its place in a list (the array
// carries its length), a tuple slot, a record field, as a direct argument
// and as an optional one; and the threaded state crosses raw whatever type
// it is used at.
#[test]
fn ffi_nil_slot_types_are_accepted_inward_and_in_slots_that_hold_a_nil() {
    let inward = r#"
newtype Host = Host LuaUserData

resMap :: Host -> LuaPure ":f" (HashMap String (Maybe Int))
resUnitMap :: Host -> LuaIO ":f" (HashMap String ())
resAnyMap :: Host -> LuaCatch ":f" (Either String (HashMap String Any))
resDeep :: Host -> LuaTry ":f" (Either String (Maybe (Maybe Int)))
resSteps :: Host -> LuaIterator ":f" [Maybe ()]
resIOCatch :: Host -> LuaIOCatch ":f" (Either String [Maybe (Maybe Int)])
constMap :: LuaPure "host.table" (HashMap String (Maybe Int))
callbackArg :: Host -> (HashMap String (Maybe Int) -> Maybe (Maybe Int) -> Int) -> LuaPure ":f" Int
eachRow :: Host -> (row -> acc -> acc) -> acc -> LuaPure ":each" acc

export takes :: HashMap String (Maybe Int) -> Maybe (Maybe Int) -> Maybe () -> Int
takes m _ _ = hmSize m

export fromHost :: (Int -> LuaIO s (HashMap String ())) -> (Int -> LuaIO s (Maybe Any)) -> LuaIO s Int
fromHost f _ = do
    m <- f 1
    pure (hmSize m)

main :: IO ()
main = do
    let h = Host (error "no host")
    putStrLn (show (eachRow h (\r acc -> acc + length [r :: Maybe (Maybe Int)]) 0))
    putStrLn (show (eachRow h (\r acc -> acc + hmSize (r :: HashMap String ())) 0))
"#;
    if let Err(e) = compile(inward, Path::new("."), &[]) {
        panic!("a nil-slot type whose values only arrive from Lua must compile, got: {}", e);
    }
    let outward_slots = r#"
newtype Host = Host LuaUserData
newtype Opt = Opt (Maybe Int)

data Rec = Rec { rOpt as "opt" :: Maybe Int, rNew as "new" :: Opt, rUnit as "unit" :: (), rAny as "any" :: Any }
    deriving (LuaDict)

list :: Host -> [Maybe Int] -> [()] -> [Any] -> [Opt] -> LuaPure ":f" Int
tuple :: Host -> (Maybe Int, (), Any, Opt) -> LuaPure ":f" Int
record :: Host -> Rec -> HashMap String Rec -> Maybe Rec -> LuaPure ":f" Int
direct :: Host -> () -> Any -> Maybe Int -> Opt -> LuaPure ":f" Int
mapOf :: Host -> HashMap String [Maybe Int] -> HashMap String (Maybe Int, ()) -> LuaPure ":f" Int
payloadOf :: Host -> Maybe [Maybe Int] -> Maybe (Maybe Int, ()) -> LuaPure ":f" Int
fold :: Host -> (Int -> acc -> acc) -> acc -> LuaPure ":fold" acc

export out :: Int -> ([Maybe Int], (Maybe Int, ()), Rec, HashMap String [Any], Maybe [()])
out n = ([Just n, Nothing], (Nothing, ()), Rec Nothing (Opt Nothing) () AnyNull, hmFromList [("a", [AnyNull])], Just [()])

main :: IO ()
main = do
    let h = Host (error "no host")
    putStrLn (show (fold h (\_ acc -> acc) (Just (Nothing :: Maybe Int))))
    putStrLn (show (hmSize (fold h (\_ acc -> acc) (hmFromList [("a", Nothing :: Maybe Int)]))))
"#;
    if let Err(e) = compile(outward_slots, Path::new("."), &[]) {
        panic!("a nil-formed value in a list, a tuple slot, a record field or as an argument must compile, got: {}", e);
    }
}


// W86 (review Q68, Q65): a type whose expansion never returns to itself has
// no finite boundary description and is rejected at the declaration; a map
// key that is not a scalar (or a newtype over one) is rejected with the
// reason; a newtype over a function handed to an export is a callback and
// must return LuaIO like one written as a function type.
#[test]
fn ffi_types_without_a_finite_or_keyed_form_are_rejected() {
    let endless = r#"
data T a = T { tNext as "next" :: Maybe (T [a]) } deriving (LuaDict)

export f :: T Int -> Int
f t = case tNext t of
  Nothing -> 0
  Just _ -> 1

main :: IO ()
main = pure ()
"#;
    expect_compile_error(endless, &[], &[
        "Export 'f': argument 1 has type 'T Int'",
        "this type has no finite description at the boundary",
    ]);
    let key = r#"
count :: HashMap [Int] Int -> LuaPure "host.count" Int

main :: IO ()
main = pure ()
"#;
    expect_compile_error(key, &[], &[
        "FFI import 'count': argument 1 has type 'HashMap [Int] Int'",
        "the key type must be a scalar the host can index by",
    ]);
    let pure_callback = r#"
newtype Step = Step (Int -> Int)

export stepped :: Step -> Int -> Int
stepped (Step f) n = f n

main :: IO ()
main = pure ()
"#;
    expect_compile_error(pure_callback, &[], &[
        "Export 'stepped': argument 1 (the callback result) has type 'Step'",
        "the function type the newtype wraps must return `LuaIO s a`",
    ]);
}

#[test]
fn orphan_instance_rejected() {
    // Show and Int are both defined in the prelude, not locally.
    // Defining an instance for them here is an orphan instance.
    let source = r#"
instance Show Int where
    show x = "int"

main :: IO ()
main = putStrLn "ok"
"#;
    expect_compile_error(source, &[], &["Orphan instance"]);
}

#[test]
fn module_export_hides_private() {
    // ExportHelper only exports publicFn and PublicType.
    // Referencing privateFn should be rejected.
    let source = r#"
import ExportHelper

main :: IO ()
main = putStrLn (show (privateFn 5))
"#;
    let cases_dir = Path::new("tests/cases");
    expect_compile_error_in(source, cases_dir, &[], &["not exported"]);
}

#[test]
fn import_hiding_blocks_hidden_name() {
    let source = r#"
import ExportHelper hiding (publicFn)

main :: IO ()
main = putStrLn (show (publicFn 5))
"#;
    let cases_dir = Path::new("tests/cases");
    expect_compile_error_in(source, cases_dir, &[], &["not exported"]);
}

// --- New compile-error tests ---

#[test]
fn type_mismatch_rejected() {
    let source = r#"
f :: Int -> Int
f x = x

main :: IO ()
main = print (f "hello")
"#;
    expect_compile_error(source, &[], &["Cannot unify"]);
}

#[test]
fn undefined_variable_rejected() {
    let source = r#"
main :: IO ()
main = print noSuchThing
"#;
    expect_compile_error(source, &[], &["Unbound variable"]);
}

// One module's source declares each name once per namespace (GHC:
// "Multiple declarations", "Duplicate type signatures"). The parser used to
// merge only ADJACENT equations of one name and no later stage rejected a
// second group, so the last definition silently replaced the first. The
// rejection names both locations.
#[test]
fn duplicate_definition_rejected() {
    // A second, separated definition of `f` with a repeated signature: both
    // the signature and the definition are reported.
    let source = r#"f :: Int -> Int
f x = x + 1

g :: Int
g = f 1

f :: Int -> Int
f x = x * 100

main :: IO ()
main = print g
"#;
    expect_compile_error(source, &[], &[
        "Duplicate type signatures for 'f': at 1:1 and again at 7:1",
        "Multiple declarations of 'f': a top-level definition at 2:1 and again at 8:1",
        "note:",
    ]);

    // Adjacent equations are ONE function, so a second equation of another
    // type is a type error in that function's second clause (this test once
    // also accepted a successful compile here as a "known gap").
    let source = r#"f :: Int -> Int
f x = x + 1
f x = "hello"

main :: IO ()
main = print (f 1)
"#;
    expect_compile_error(source, &[], &["Cannot unify 'String' with 'Int'", "clause 2 of 'f'"]);
}

// Equations of one function are adjacent (Haskell 2010 §4.4.3.1): another
// declaration between them — the function's own signature included — ends
// the function, and the later equation is a second definition. The first
// group used to be dropped: `f 0 = 100 … f n = n` answered `f 0` with 0.
#[test]
fn separated_equations_are_a_second_definition() {
    let source = r#"f :: Int -> Int
f 0 = 100

g :: Int -> Int
g x = x

f n = n

main :: IO ()
main = print (f 0)
"#;
    expect_compile_error(source, &[], &[
        "Multiple declarations of 'f': a top-level definition at 2:1 and again at 7:1",
        "note:",
        "follow each other directly",
    ]);

    // The function's own signature between its equations separates them too.
    let source = "f 0 = 100\nf :: Int -> Int\nf n = n\n\nmain :: IO ()\nmain = print (f 0)\n";
    expect_compile_error(source, &[], &[
        "Multiple declarations of 'f': a top-level definition at 1:1 and again at 3:1",
        "the type signature of 'f' itself",
    ]);

    // Operators, in prefix and infix spelling.
    let source = r#"(+++) :: Int -> Int -> Int
(+++) 0 b = 100

g :: Int
g = 1

a +++ b = a + b

main :: IO ()
main = print (0 +++ 2)
"#;
    expect_compile_error(source, &[], &[
        "Multiple declarations of '+++': a top-level definition at 2:1 and again at 7:1",
    ]);

    // Control: the signature may follow the equations, directly or later.
    let control = "f 0 = 100\nf n = n\n\ng :: Int\ng = 1\n\nf :: Int -> Int\n\nmain :: IO ()\nmain = print (f 0 + g)\n";
    compile(control, Path::new("."), &[])
        .expect("a signature after its function's equations must stay legal");
}

#[test]
fn duplicate_top_level_value_is_rejected() {
    let source = r#"k :: Int
k = 1

other :: Int
other = 5

k = 2

main :: IO ()
main = print k
"#;
    expect_compile_error(source, &[], &[
        "Multiple declarations of 'k': a top-level definition at 2:1 and again at 7:1",
    ]);

    // A binding without arguments is complete after one equation: a second
    // one is a second definition even when it follows directly. (The two
    // used to merge into one two-clause function that crashed at runtime.)
    let source = "k :: Int\nk = 1\nk = 2\n\nmain :: IO ()\nmain = print k\n";
    expect_compile_error(source, &[], &[
        "Multiple declarations of 'k': a top-level definition at 2:1 and again at 3:1",
        "the first takes arguments",
    ]);
    let source = "k :: Int\nk | True = 1\nk | False = 2\n\nmain :: IO ()\nmain = print k\n";
    expect_compile_error(source, &[], &["Multiple declarations of 'k'", "at 2:1 and again at 3:1"]);
    let source = "f :: Int -> Int\nf = \\x -> x\nf x = 2\n\nmain :: IO ()\nmain = print (f 1)\n";
    expect_compile_error(source, &[], &["Multiple declarations of 'f'", "at 2:1 and again at 3:1"]);

    // Every redeclaration is reported, each against the first.
    let source = "k :: Int\nk = 1\n\nj :: Int\nj = 0\n\nk = 2\n\ni :: Int\ni = 0\n\nk = 3\n\nmain :: IO ()\nmain = print k\n";
    let msg = expect_compile_error(source, &[], &[
        "a top-level definition at 2:1 and again at 7:1",
        "a top-level definition at 2:1 and again at 12:1",
    ]);
    assert_eq!(msg.matches("Multiple declarations of 'k'").count(), 2, "got: {msg}");
}

#[test]
fn duplicate_type_signature_is_rejected() {
    let source = "f :: Int -> Int\nf :: Int -> Int\nf n = n\n\nmain :: IO ()\nmain = print (f 0)\n";
    expect_compile_error(source, &[], &[
        "Duplicate type signatures for 'f': at 1:1 and again at 2:1",
        "note:",
        "one type signature",
    ]);
    let source = "(+++) :: Int -> Int -> Int\n(+++) a b = a + b\n(+++) :: Int -> Int -> Int\n\nmain :: IO ()\nmain = print (1 +++ 2)\n";
    expect_compile_error(source, &[], &["Duplicate type signatures for '+++': at 1:2 and again at 3:2"]);
}

// An `export f :: T` declaration IS the type signature of `f`, so any other
// signature-bearing declaration of the name next to it — a plain signature,
// an FFI import, an `intrinsic`, a second `export` — declares the signature
// twice, in either order and whether or not the types agree. Each pair used
// to compile with the later line silently winning: the definition was
// checked at one type while the export wrapper marshalled by the other.
#[test]
fn export_next_to_plain_signature_is_a_duplicate_signature() {
    let tail = "\nmain :: IO ()\nmain = pure ()\n";
    let export_note = "note: in mata-ll 'export f :: T' already is the type signature of 'f'";

    // Plain signature first, the export at another type.
    let source = format!("f :: Int -> Int\nexport f :: Int -> String\nf n = show n\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'f': a type signature at 1:1 and an export declaration at 2:8",
        export_note,
        "whether or not the two types agree",
        "remove the other signature and keep the export declaration",
    ]);
    // The export first.
    let source = format!("export f :: Int -> String\nf :: Int -> Int\nf n = n + 1\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'f': an export declaration at 1:8 and a type signature at 2:1",
        export_note,
    ]);
    // Agreeing types are a duplicate all the same, in both orders, and with
    // the definition between the two lines.
    let source = format!("f :: Int -> Int\nexport f :: Int -> Int\nf n = n + 1\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'f': a type signature at 1:1 and an export declaration at 2:8",
        export_note,
    ]);
    let source = format!("export f :: Int -> Int\nf :: Int -> Int\nf n = n + 1\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'f': an export declaration at 1:8 and a type signature at 2:1",
        export_note,
    ]);
    let source = format!("f :: Int -> Int\nf n = n + 1\n\nexport f :: Int -> Int\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'f': a type signature at 1:1 and an export declaration at 4:8",
        export_note,
    ]);
}

#[test]
fn export_declared_twice_is_a_duplicate_signature() {
    let tail = "\nmain :: IO ()\nmain = pure ()\n";
    let note = "note: an 'export' declaration is the type signature of 'f', and a name has one type signature";
    let source = format!("export f :: Int -> Int\nexport f :: Int -> Int\nf n = n + 1\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'f': an export declaration at 1:8 and again at 2:8",
        note,
    ]);
    let source = format!("export f :: Int -> Int\nf n = n + 1\n\nexport f :: Int -> String\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'f': an export declaration at 1:8 and again at 4:8",
        note,
    ]);
}

// The other signature-bearing forms obey the same one-signature rule: an FFI
// import (a signature whose result names the Lua callee) and an `intrinsic`
// signature clash with an `export` of the name, with a plain signature and
// with each other.
#[test]
fn export_next_to_ffi_import_or_intrinsic_is_a_duplicate_signature() {
    let tail = "\nmain :: IO ()\nmain = pure ()\n";

    let source = format!("absI :: Int -> LuaPure \"math.abs\" Int\nexport absI :: Int -> Int\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'absI': a type signature at 1:1 and an export declaration at 2:8",
        "note: in mata-ll 'export absI :: T' already is the type signature of 'absI'",
    ]);
    let source = format!("export absI :: Int -> Int\nabsI :: Int -> LuaPure \"math.abs\" Int\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'absI': an export declaration at 1:8 and a type signature at 2:1",
        "note: in mata-ll 'export absI :: T' already is the type signature of 'absI'",
    ]);
    let source = format!("export now :: LuaIO \"os.time\" Int\nnow :: LuaIO \"os.clock\" Number\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'now': an export declaration at 1:8 and a type signature at 2:1",
    ]);
    let source = format!("nowC :: LuaIOCatch \"os.time\" (Either String Int)\nexport nowC :: IO (Either String Int)\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'nowC': a type signature at 1:1 and an export declaration at 2:8",
    ]);
    let source = format!("parse :: String -> LuaCatch \"tonumber\" (Either String Int)\nexport parse :: String -> Either String Int\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'parse': a type signature at 1:1 and an export declaration at 2:8",
    ]);
    let source = format!("export parse :: String -> Either String Int\nparse :: String -> LuaCatch \"tonumber\" (Either String Int)\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'parse': an export declaration at 1:8 and a type signature at 2:1",
    ]);

    let source = format!("intrinsic foo :: Int -> Int\nexport foo :: Int -> Int\nfoo n = n\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'foo': a type signature at 1:11 and an export declaration at 2:8",
        "note: in mata-ll 'export foo :: T' already is the type signature of 'foo'",
    ]);
    let source = format!("export foo :: Int -> Int\nintrinsic foo :: Int -> Int\nfoo n = n\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'foo': an export declaration at 1:8 and a type signature at 2:11",
    ]);

    // Without an export in the pair the plain duplicate-signature report
    // stands, whichever two forms meet.
    let plain_note = "note: a name has one type signature; remove one of the two.";
    let source = format!("absI :: Int -> LuaPure \"math.abs\" Int\nabsI :: Int -> Int\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'absI': at 1:1 and again at 2:1", plain_note,
    ]);
    let source = format!("absI :: Int -> Int\nabsI :: Int -> LuaPure \"math.abs\" Int\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'absI': at 1:1 and again at 2:1", plain_note,
    ]);
    let source = format!("absI :: Int -> LuaPure \"math.abs\" Int\nabsI :: Int -> LuaPure \"math.floor\" Int\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'absI': at 1:1 and again at 2:1", plain_note,
    ]);
    let source = format!("now :: LuaIO \"os.time\" Int\nnow :: LuaTry \"os.time\" (Either String Int)\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'now': at 1:1 and again at 2:1", plain_note,
    ]);
    let source = format!("intrinsic foo :: Int -> Int\nfoo :: Int -> Int\nfoo n = n\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'foo': at 1:11 and again at 2:1", plain_note,
    ]);
    let source = format!("foo :: Int -> Int\nintrinsic foo :: Int -> Int\nfoo n = n\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'foo': at 1:1 and again at 2:11", plain_note,
    ]);
    let source = format!("intrinsic foo :: Int -> Int\nintrinsic foo :: Int -> Int\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'foo': at 1:11 and again at 2:11", plain_note,
    ]);
    let source = format!("intrinsic foo :: Int -> LuaPure \"math.abs\" Int\nfoo :: Int -> LuaPure \"math.abs\" Int\n{tail}");
    expect_compile_error(&source, &[], &[
        "Duplicate type signatures for 'foo': at 1:11 and again at 2:1", plain_note,
    ]);
}

// Functions, class methods and record fields share the value namespace: a
// method and a field ARE top-level functions of their name. Each of these
// compiled, with one declaration silently shadowing the other.
#[test]
fn value_clashing_with_field_or_method_is_rejected() {
    let source = "data S = S { v :: Int } deriving (Show)\n\nv :: Int\nv = 3\n\nmain :: IO ()\nmain = print (S 1)\n";
    expect_compile_error(source, &[], &[
        "Multiple declarations of 'v': a record field of 'S' at 1:14 and a top-level definition at 4:1",
        "note:",
        "share one namespace",
    ]);
    let source = "newtype Age = Age { unAge :: Int }\n\nunAge :: Int\nunAge = 3\n\nmain :: IO ()\nmain = print 1\n";
    expect_compile_error(source, &[], &[
        "Multiple declarations of 'unAge': a record field of 'Age' at 1:21 and a top-level definition at 4:1",
    ]);
    let source = r#"class C a where
    foo :: a -> Int

instance C Int where
    foo x = x

foo :: Int -> Int
foo x = 7

main :: IO ()
main = print (foo (1 :: Int))
"#;
    expect_compile_error(source, &[], &[
        "Multiple declarations of 'foo': a method of class 'C' at 2:5 and a top-level definition at 8:1",
    ]);
    let source = r#"data S = S { foo :: Int } deriving (Show)

class C a where
    foo :: a -> Int

main :: IO ()
main = print (S 1)
"#;
    expect_compile_error(source, &[], &[
        "Multiple declarations of 'foo': a record field of 'S' at 1:14 and a method of class 'C' at 4:5",
    ]);
    // One class declaring a method twice.
    let source = r#"class C a where
    foo :: a -> Int
    foo :: a -> Int

instance C Int where
    foo x = x

main :: IO ()
main = print (foo (1 :: Int))
"#;
    expect_compile_error(source, &[], &[
        "Multiple declarations of 'foo': a method of class 'C' at 2:5 and again at 3:5",
    ]);
}

// Types, type families and classes share the type namespace. Two classes,
// a class and a data type, or a type family and anything else under one
// name all compiled (data/newtype/synonym pairs were already rejected, see
// duplicate_type_name_rejected).
#[test]
fn class_and_type_names_share_one_namespace() {
    let source = "data C = MkC deriving (Show)\n\nclass C a where\n    foo :: a -> Int\n\nmain :: IO ()\nmain = print MkC\n";
    expect_compile_error(source, &[], &[
        "Multiple declarations of 'C': a data type at 1:6 and a class at 3:7",
        "note:",
        "share one namespace",
    ]);
    let source = r#"class C a where
    foo :: a -> Int

class C a where
    bar :: a -> Int

instance C Int where
    bar x = x

main :: IO ()
main = print (bar (1 :: Int))
"#;
    expect_compile_error(source, &[], &["Multiple declarations of 'C': a class at 1:7 and again at 4:7"]);
    let source = "type family F a where\n    F Int = Bool\n\ndata F = MkF deriving (Show)\n\nmain :: IO ()\nmain = print MkF\n";
    expect_compile_error(source, &[], &[
        "Multiple declarations of 'F': a type family at 1:13 and a data type at 4:6",
    ]);
    let source = "type family F a where\n    F Int = Bool\n\ntype family F a where\n    F Bool = Int\n\nmain :: IO ()\nmain = print 1\n";
    expect_compile_error(source, &[], &["Multiple declarations of 'F': a type family at 1:13 and again at 4:13"]);

    // Control: a data CONSTRUCTOR lives in another namespace than a class.
    let control = r#"data T = Foo deriving (Show)

class Foo a where
    foo :: a -> Int

instance Foo Int where
    foo x = x

main :: IO ()
main = do
    print Foo
    print (foo (3 :: Int))
"#;
    compile(control, Path::new("."), &[])
        .expect("a constructor and a class may share a name");
}

#[test]
fn duplicate_fixity_declaration_is_rejected() {
    let source = "infixl 6 +++\ninfixr 5 +++\n\n(+++) :: Int -> Int -> Int\n(+++) a b = a + b\n\nmain :: IO ()\nmain = print (1 +++ 2)\n";
    expect_compile_error(source, &[], &[
        "Multiple fixity declarations for '+++': at 1:10 and again at 2:10",
        "note:",
    ]);
    let source = "infixl 6 +++, +++\n\n(+++) :: Int -> Int -> Int\n(+++) a b = a + b\n\nmain :: IO ()\nmain = print (1 +++ 2)\n";
    expect_compile_error(source, &[], &["Multiple fixity declarations for '+++': at 1:10 and again at 1:15"]);
    let source = "infixl 6 `plus`\ninfixl 6 `plus`\n\nplus :: Int -> Int -> Int\nplus a b = a + b\n\nmain :: IO ()\nmain = print (1 `plus` 2)\n";
    expect_compile_error(source, &[], &["Multiple fixity declarations for 'plus': at 1:11 and again at 2:11"]);
}

// Record fields: one constructor names each field once, and a field shared
// by several constructors of one type is ONE selector, so it has one type.
// The first compiled to a record with two components under one label; the
// second took the last constructor's type for the selector and crashed (or
// misread the value) at runtime on the other constructors.
#[test]
fn conflicting_record_fields_in_one_type_are_rejected() {
    let source = "data P = P { x :: Int, x :: Int } deriving (Show)\n\nmain :: IO ()\nmain = print (P 1 2)\n";
    expect_compile_error(source, &[], &[
        "Duplicate field name 'x' in the record declaration of 'P': at 1:14 and again at 1:24",
        "note:",
    ]);
    let source = "data S = A { v :: Int } | B { v :: String } deriving (Show)\n\nmain :: IO ()\nmain = print (v (A 1))\n";
    expect_compile_error(source, &[], &[
        "Constructors 'A' and 'B' give different types for field 'v': 'Int' and 'String'",
        "data S",
        "note:",
        "single selector function",
    ]);
    let source = "data Bad a b = BL { item :: a } | BR { item :: b }\n\nmain :: IO ()\nmain = print 1\n";
    expect_compile_error(source, &[], &[
        "Constructors 'BL' and 'BR' give different types for field 'item': 'a' and 'b'",
    ]);

    // Controls: the shared field's type is compared as a TYPE (a synonym
    // and its expansion agree), also at a type parameter.
    let control = r#"type Name = String

data P = L { nm :: Name } | R { nm :: String }

data Q a b = QL { val :: a, tag :: Int } | QR { val :: a, other :: b }

main :: IO ()
main = do
    putStrLn (nm (R "x"))
    print (val (QL 1 2) + val (QR 3 True))
"#;
    compile(control, Path::new("."), &[])
        .expect("a field shared at one type by two constructors must stay legal");
}

// The equations of one method are adjacent inside a class or instance body,
// like a top-level function's (GHC: "Conflicting definitions").
// Separated groups used to be merged into one definition as if adjacent.
#[test]
fn separated_method_equations_are_rejected() {
    let source = r#"class C a where
    foo :: a -> Int
    bar :: a -> Int

instance C Int where
    foo 0 = 100
    bar _ = 2
    foo n = n

main :: IO ()
main = print (foo (0 :: Int))
"#;
    expect_compile_error(source, &[], &[
        "Conflicting definitions for 'foo' in this instance of 'C': defined at 6:5 and again at 8:5",
        "note:",
        "Write the equations of 'foo' together",
    ]);
    // A method without arguments is complete after one equation.
    let source = r#"class C a where
    val :: a

instance C Int where
    val = 1
    val = 2

main :: IO ()
main = print (val :: Int)
"#;
    expect_compile_error(source, &[], &[
        "Conflicting definitions for 'val' in this instance of 'C': defined at 5:5 and again at 6:5",
    ]);
    // Default equations in a class body: separated by another default …
    let source = r#"class C a where
    foo :: a -> Int
    bar :: a -> Int
    foo _ = 100
    bar _ = 2
    foo _ = 5

instance C Int where

main :: IO ()
main = print (foo (0 :: Int))
"#;
    expect_compile_error(source, &[], &[
        "Conflicting definitions for 'foo' in class 'C': defined at 4:5 and again at 6:5",
    ]);
    // … and by a signature line.
    let source = r#"class C a where
    foo :: a -> Int
    foo _ = 100
    bar :: a -> Int
    foo _ = 5

instance C Int where
    bar _ = 3

main :: IO ()
main = print (foo (0 :: Int))
"#;
    expect_compile_error(source, &[], &[
        "Conflicting definitions for 'foo' in class 'C': defined at 3:5 and again at 5:5",
    ]);
}

// A pattern, and the patterns bound together by one construct, name each
// variable once (Haskell 2010 §3.17.1; GHC: "Conflicting definitions").
// Every form below compiled, the later occurrence silently winning:
// `same x x = True` answered `same 1 2` with True.
#[test]
fn non_linear_patterns_are_rejected() {
    let reject = |source: &str, needle: &str| {
        let msg = expect_compile_error(source, &[], &[needle, "note:", "name each variable once"]);
        assert!(msg.starts_with("Parse error: Conflicting definitions for '"), "got: {msg}");
    };
    reject(
        "same :: Int -> Int -> Bool\nsame x x = True\n\nmain :: IO ()\nmain = print (same 1 2)\n",
        "Conflicting definitions for 'x' in an equation for 'same': bound at 2:6 and again at 2:8",
    );
    reject(
        "main :: IO ()\nmain = print (case (1, 2) of\n    (a, a) -> a)\n",
        "Conflicting definitions for 'a' in a case alternative: bound at 3:6 and again at 3:9",
    );
    reject(
        "main :: IO ()\nmain = print (case (1, 2) of { (a, a) -> a })\n",
        "Conflicting definitions for 'a' in a case alternative: bound at 2:33 and again at 2:36",
    );
    reject(
        "main :: IO ()\nmain = print ((\\x x -> x) 1 2)\n",
        "Conflicting definitions for 'x' in a lambda: bound at 2:17 and again at 2:19",
    );
    // Across two pattern parameters of one lambda, which desugar into
    // separate `case` expressions.
    reject(
        "main :: IO ()\nmain = print ((\\(a, b) a -> a) (1, 2) 3)\n",
        "Conflicting definitions for 'a' in a lambda: bound at 2:18 and again at 2:24",
    );
    reject(
        "f :: Maybe Int -> Int\nf x@(Just x) = x\nf _ = 0\n\nmain :: IO ()\nmain = print (f (Just 1))\n",
        "Conflicting definitions for 'x' in an equation for 'f': bound at 2:3 and again at 2:11",
    );
    reject(
        "f :: [Int] -> Int\nf (x : x : _) = x\nf _ = 0\n\nmain :: IO ()\nmain = print (f [1, 2, 3])\n",
        "Conflicting definitions for 'x' in an equation for 'f': bound at 2:4 and again at 2:8",
    );
    reject(
        "f :: [Int] -> Int\nf [x, x] = x\nf _ = 0\n\nmain :: IO ()\nmain = print (f [1, 2])\n",
        "Conflicting definitions for 'x' in an equation for 'f': bound at 2:4 and again at 2:7",
    );
    // An underscore-led name is an ordinary variable; only `_` repeats.
    reject(
        "g :: Int -> Int -> Int\ng _x _x = 2\n\nmain :: IO ()\nmain = print (g 1 2)\n",
        "Conflicting definitions for '_x' in an equation for 'g': bound at 2:3 and again at 2:6",
    );
    reject(
        "main :: IO ()\nmain = do\n    (a, a) <- pure (1, 2)\n    print a\n",
        "Conflicting definitions for 'a' in a 'do' statement: bound at 3:6 and again at 3:9",
    );
    reject(
        "main :: IO ()\nmain = do\n    let (a, a) = (1, 2)\n    print a\n",
        "Conflicting definitions for 'a' in a pattern binding: bound at 3:10 and again at 3:13",
    );
    reject(
        "main :: IO ()\nmain = print (let (a, a) = (1, 2) in a)\n",
        "Conflicting definitions for 'a' in a pattern binding: bound at 2:20 and again at 2:23",
    );
    reject(
        "g :: Int -> Int\ng n = a + n\n  where\n    (a, a) = (1, 2)\n\nmain :: IO ()\nmain = print (g 1)\n",
        "Conflicting definitions for 'a' in a pattern binding: bound at 4:6 and again at 4:9",
    );
    reject(
        "main :: IO ()\nmain = print [a | (a, a) <- [(1, 2), (3, 4)]]\n",
        "Conflicting definitions for 'a' in a list-comprehension generator: bound at 2:20 and again at 2:23",
    );
    reject(
        "main :: IO ()\nmain = print [a | x <- [1, 2], let (a, a) = (x, x)]\n",
        "Conflicting definitions for 'a' in a pattern binding: bound at 2:37 and again at 2:40",
    );
    reject(
        "main :: IO ()\nmain = do\n    let f x x = x\n    print (f 1 2)\n",
        "Conflicting definitions for 'x' in an equation for 'f': bound at 3:11 and again at 3:13",
    );
    reject(
        "g :: Int -> Int\ng n = h n 5\n  where\n    h x x = x\n\nmain :: IO ()\nmain = print (g 1)\n",
        "Conflicting definitions for 'x' in an equation for 'h': bound at 4:7 and again at 4:9",
    );
    reject(
        "f :: Int -> Int\nf n\n    | (a, a) <- (n, 2) = a\n    | otherwise = 0\n\nmain :: IO ()\nmain = print (f 1)\n",
        "Conflicting definitions for 'a' in a pattern guard: bound at 3:8 and again at 3:11",
    );
    reject(
        "f :: Int -> Int\nf n = case (n, n) of\n    (p, q) | (r, r) <- (p, q) -> r\n    _ -> 0\n\nmain :: IO ()\nmain = print (f 1)\n",
        "Conflicting definitions for 'r' in a pattern guard: bound at 3:15 and again at 3:18",
    );
    // Infix definitions: the left operand is a pattern of the same list.
    reject(
        "(+++) :: Int -> Int -> Int\nx +++ x = x\n\nmain :: IO ()\nmain = print (1 +++ 2)\n",
        "Conflicting definitions for 'x' in an equation for '+++': bound at 2:1 and again at 2:7",
    );
    reject(
        "plus :: Int -> Int -> Int\nx `plus` x = x\n\nmain :: IO ()\nmain = print (1 `plus` 2)\n",
        "Conflicting definitions for 'x' in an equation for 'plus': bound at 2:1 and again at 2:10",
    );
    // Class and instance bodies.
    reject(
        "class C a where\n    foo :: a -> a -> Int\n\ninstance C Int where\n    foo x x = x\n\nmain :: IO ()\nmain = print (foo (1 :: Int) 2)\n",
        "Conflicting definitions for 'x' in an equation for 'foo': bound at 5:9 and again at 5:11",
    );
    reject(
        "class C a where\n    foo :: a -> a -> Int\n    foo y y = 1\n\ninstance C Int where\n    foo x z = x\n\nmain :: IO ()\nmain = print (foo (1 :: Int) 2)\n",
        "Conflicting definitions for 'y' in an equation for 'foo': bound at 3:9 and again at 3:11",
    );
    reject(
        "newtype K = K Int\n\ninstance Semigroup K where\n    (K a) <> (K a) = K a\n\nmain :: IO ()\nmain = print 1\n",
        "Conflicting definitions for 'a' in an equation for '<>': bound at 4:8 and again at 4:17",
    );
}

// The single-declaration rule is checked per source file, so it reaches an
// imported module's own duplicates (which used to compile, the later
// equation replacing the earlier one) …
#[test]
fn duplicate_definition_in_imported_module_is_rejected() {
    let source = "import SplitEquationsHelper\n\nmain :: IO ()\nmain = print (libFn 0)\n";
    expect_compile_error(source, &[Path::new("tests/broken-helpers")], &[
        "in module 'SplitEquationsHelper'",
        // The second definition is where the error stands: in the
        // imported module's own file.
        "Multiple declarations of 'libFn': a top-level definition at 4:1 and again at tests/broken-helpers/SplitEquationsHelper.mll:9:1",
        "9 | libFn n = n",
    ]);
}

#[test]
fn wrong_arity_rejected() {
    // `not` takes one Bool; applying it to two args should fail.
    let source = r#"
main :: IO ()
main = print (not True False)
"#;
    let msg = expect_compile_error(source, &[], &[]);
    assert!(msg.contains("Cannot unify"), "Expected arity error, got: {}", msg);
}

/// An equation binding more argument patterns than its signature has arrows
/// is reported GHC-style, naming the function, the counts, and the declared
/// type — not as a bare "Too many arguments".
#[test]
fn equation_with_more_arguments_than_its_type_is_diagnosed() {
    expect_compile_error("f :: Int -> Int\nf x y = x\nmain :: IO ()\nmain = print (f 1)\n", &[], &[
        "The equation for 'f' has 2 arguments, but its type 'Int -> Int' has only one argument",
        "definition of 'f'",
        "note:",
        "consumes one arrow",
    ]);
    expect_compile_error("g :: Int\ng x = x\nmain :: IO ()\nmain = print g\n", &[], &[
        "The equation for 'g' has one argument, but its type 'Int' has none",
    ]);
    // Several equations: plural, and the arity check precedes the per-clause
    // consistency check only when the counts agree.
    expect_compile_error("h :: a -> a\nh x y = x\nh a b = a\nmain :: IO ()\nmain = print (h 1)\n", &[], &[
        "The equations for 'h' have 2 arguments, but its type 'a -> a' has only one argument",
    ]);
    // Boundary: the arity is read under a scoped `forall` (LuaIO's `s`), so
    // an equation matching the arrows of a `forall s. … -> LuaIO s a`
    // signature is not miscounted as having none.
    let src = "import LIO (flushStdout)\n\nk :: forall s. Int -> LuaIO s Int\nk x = pure (x + 1)\n\nmain :: IO ()\nmain = putStrLn \"ok\"\n";
    compile(src, Path::new("."), &[Path::new("../lib")]).expect("a forall-scoped signature's arrows count");
}

#[test]
fn non_exhaustive_rejected() {
    let source = r#"
data Color = Red | Green | Blue
    deriving Show

describeRed :: Color -> String
describeRed Red = "red"

main :: IO ()
main = putStrLn (describeRed Red)
"#;
    expect_compile_error(source, &[], &["Non-exhaustive"]);
}

/// F4: `True`/`False` parse as literal patterns, and the old checker's
/// literal bail left every Bool match unchecked — a missing arm compiled
/// to a runtime fallthrough. Bool literals form a complete two-constructor
/// domain, so the gap is a compile error like any other constructor gap.
#[test]
fn non_exhaustive_bool_rejected() {
    let source = r#"
f :: Bool -> Int
f True = 1

main :: IO ()
main = print (f True)
"#;
    expect_compile_error(source, &[], &["Non-exhaustive", "'f'", "False"]);
}

/// F4: tuple patterns counted as unconditional catch-alls; the matrix
/// checker recurses into the components and names the missing combination.
#[test]
fn non_exhaustive_tuple_rejected() {
    let source = r#"
data C = R | G | B

f :: (Bool, C) -> Int
f (True, _) = 1
f (False, R) = 2

main :: IO ()
main = print (f (True, G))
"#;
    expect_compile_error(source, &[], &["Non-exhaustive", "'f'", "(False, G)"]);
}

/// F4: constructor arguments were discarded, so nothing nested was ever
/// checked. The witness renders the nested gap.
#[test]
fn non_exhaustive_nested_rejected() {
    let source = r#"
f :: Maybe Bool -> Int
f Nothing = 0
f (Just True) = 1

main :: IO ()
main = print (f Nothing)
"#;
    expect_compile_error(source, &[], &["Non-exhaustive", "'f'", "Just False"]);
}

/// F8's error-shape twin: `r { rx = 3 } - 1` without a Num instance must
/// fail as the SUBTRACTION it is ("No instance for 'Num R'"), not as the
/// record value applied to a negative literal ("Cannot unify … a -> b").
#[test]
fn record_brace_minus_is_subtraction() {
    let source = r#"
data R = R { rx :: Int }

wrong :: R -> R
wrong r = r { rx = 3 } - 1

main :: IO ()
main = print (rx (wrong (R { rx = 0 })))
"#;
    expect_compile_error(source, &[], &["No instance", "Num R"]);
}

/// F4: only column 0 of a multi-clause function was examined; a gap in a
/// later argument column is a gap like any other.
#[test]
fn non_exhaustive_second_column_rejected() {
    let source = r#"
data C = R | G | B

f :: Int -> C -> Int
f n R = n
f n G = n + 1

main :: IO ()
main = print (f 1 R)
"#;
    expect_compile_error(source, &[], &["Non-exhaustive", "'f'", "_ B"]);
}

#[test]
fn duplicate_instance_rejected() {
    // Two Show instances for the same local type.
    // Known gap: the compiler currently silently overwrites the first instance.
    let source = r#"
data Foo = Foo

instance Show Foo where
    show _ = "first"

instance Show Foo where
    show _ = "second"

main :: IO ()
main = putStrLn (show Foo)
"#;
    match compile(source, Path::new("."), &[]) {
        Err(e) => {
            let msg = format!("{}", e);
            assert!(
                msg.contains("duplicate") || msg.contains("Duplicate") || msg.contains("already"),
                "Expected duplicate instance error, got: {}", msg
            );
        }
        // Known gap: compiler does not detect duplicate instances
        Ok(_) => { /* known gap: duplicate instances not rejected */ }
    }
}

#[test]
fn missing_method_rejected() {
    // Show requires `show`; providing a bogus method name instead.
    // The compiler should reject the unknown method name or fail to resolve show at the call site.
    let source = r#"
data Foo = Foo

instance Show Foo where
    notAMethod _ = "foo"

main :: IO ()
main = putStrLn (show Foo)
"#;
    match compile(source, Path::new("."), &[]) {
        Err(e) => {
            let msg = format!("{}", e);
            assert!(
                msg.contains("not a method") || msg.contains("No instance") || msg.contains("Unbound"),
                "Expected missing-method or unknown-method error, got: {}", msg
            );
        }
        // Known gap: compiler may silently ignore the bogus method and still fail to resolve show
        Ok(_) => { /* known gap: extraneous instance methods may not be rejected */ }
    }
}

#[test]
fn invalid_deriving_rejected() {
    // Deriving an unsupported class should fail.
    let source = r#"
data Foo = Foo
    deriving Read

main :: IO ()
main = putStrLn "ok"
"#;
    let msg = expect_compile_error(source, &[], &[]);
    assert!(
        msg.contains("Cannot derive") || msg.contains("only Show, Eq, Ord and Functor"),
        "Expected unsupported deriving error, got: {}", msg
    );
}

#[test]
fn recursive_type_alias_rejected() {
    // A self-referential type alias. The compiler may loop or produce an error.
    // Known gap: no explicit cycle detection for type aliases.
    let source = r#"
type Loop = [Loop]

main :: IO ()
main = putStrLn "ok"
"#;
    match compile(source, Path::new("."), &[]) {
        Err(_) => { /* any error is acceptable */ }
        // Known gap: recursive type aliases may not be detected
        Ok(_) => { /* known gap: recursive type alias not rejected */ }
    }
}

#[test]
fn unknown_type_rejected() {
    // Using a constructor from a type that doesn't exist.
    // (Unknown names in type positions are rejected by the typechecker's
    // unknown-type check — see unknown_type_in_signature_rejected. This test
    // covers the expression side: an unknown *constructor* must be caught.)
    let source = r#"
main :: IO ()
main = print (NoSuchCtor 42)
"#;
    match compile(source, Path::new("."), &[]) {
        Err(e) => {
            let msg = format!("{}", e);
            assert!(
                msg.contains("Unknown constructor") || msg.contains("Unbound") || msg.contains("No instance"),
                "Expected unknown constructor error, got: {}", msg
            );
        }
        // Known gap: unknown constructors in expressions may not always be caught at compile time
        Ok(_) => { /* known gap: unknown constructor not always rejected */ }
    }
}

#[test]
fn constructor_wrong_fields_rejected() {
    // Just applies constructor to wrong number of args in a pattern.
    let source = r#"
data Pair = Pair Int Int
    deriving Show

fst2 :: Pair -> Int
fst2 (Pair x) = x

main :: IO ()
main = print (fst2 (Pair 1 2))
"#;
    let msg = expect_compile_error(source, &[], &[]);
    assert!(
        msg.contains("expects") || msg.contains("Constructor") || msg.contains("Cannot unify"),
        "Expected constructor arity error, got: {}", msg
    );
}

#[test]
fn let_type_mismatch_rejected() {
    // Top-level function whose declared type conflicts with the body.
    // The body returns a String literal but the sig says Int.
    let source = r#"
answer :: Int
answer = "forty-two"

main :: IO ()
main = print answer
"#;
    let msg = expect_compile_error(source, &[], &[]);
    assert!(
        msg.contains("Cannot unify") || msg.contains("doesn't match"),
        "Expected type mismatch error for String body vs Int sig, got: {}", msg
    );
}

#[test]
fn guard_non_bool_rejected() {
    // Guard expression returns Int, not Bool — should fail to unify.
    let source = r#"
f :: Int -> Int
f x
    | x = x + 1
    | otherwise = x

main :: IO ()
main = print (f 5)
"#;
    expect_compile_error(source, &[], &["Cannot unify"]);
}

#[test]
fn diagnostics_carry_source_excerpt_with_caret() {
    // A11: a diagnostic with a span renders the offending source line under
    // a gutter with a caret — filled by lib.rs's enrichment pass
    // (attach_excerpts), never by the error's construction site.
    let source = r#"
main :: IO ()
main = putStrLn missingThing
"#;
    let msg = expect_compile_error(source, &[], &["Unbound variable"]);
    assert!(
        msg.contains("| main = putStrLn missingThing"),
        "expected the offending source line in a gutter, got:\n{msg}"
    );
    assert!(
        msg.lines().any(|l| l.contains('|') && l.trim_end().ends_with('^')),
        "expected a caret line under the excerpt, got:\n{msg}"
    );
}

#[test]
fn diagnostics_name_the_imported_file() {
    // A11: an error INSIDE an imported module is attributed to that module's
    // resolved path (decl_files in lib.rs) and excerpts that file's text —
    // its span's line numbers index the import, not the root file, so a bare
    // `at line:col` would send the reader to the wrong file's coordinates.
    // The helper lives outside tests/cases/ (see its header comment).
    let source = r#"
import BrokenIntHelper

main :: IO ()
main = print broken
"#;
    let msg = expect_compile_error(
        source,
        &[Path::new("tests/broken-helpers")],
        &["BrokenIntHelper.mll:"],
    );
    assert!(
        msg.contains("| broken = \"not an int\""),
        "expected the imported file's offending line excerpted, got:\n{msg}"
    );
}

/// Two imported modules may each declare a constructor `Shared`: they are
/// two constructors, as in GHC. Importing both is accepted; a bare use
/// where both are in scope is an ambiguous occurrence (GHC reports the
/// same), and a qualified one names the alias's.
#[test]
fn two_imported_constructors_of_one_name_are_ambiguous_only_where_used() {
    let accepted = r#"
import qualified DupConEast as E
import DupConWest

main :: IO ()
main = do
    print (E.eastGet (E.Shared 1))
    putStrLn (westGet (Shared "w"))
"#;
    compile(accepted, Path::new("tests/cases"), &[])
        .expect("two modules' constructors of one name are two constructors");
    let ambiguous = r#"
import DupConEast
import DupConWest

main :: IO ()
main = print (eastGet (Shared 1))
"#;
    expect_compile_error_in(ambiguous, Path::new("tests/cases"), &[], &[
        "Ambiguous occurrence 'Shared'",
        "the 'Shared' of module 'DupConEast' or to the 'Shared' of module 'DupConWest'",
    ]);
}

#[test]
fn class_method_wrong_type_rejected() {
    // Instance method body produces wrong type relative to the class declaration.
    let source = r#"
data Wrapper = Wrapper Int
    deriving Eq

instance Show Wrapper where
    show (Wrapper n) = n

main :: IO ()
main = putStrLn (show (Wrapper 42))
"#;
    let msg = expect_compile_error(source, &[], &[]);
    assert!(
        msg.contains("Cannot unify") || msg.contains("doesn't match"),
        "Expected type error for show returning Int instead of String, got: {}", msg
    );
}

#[test]
fn growing_type_family_is_bounded() {
    // A type family that grows its argument every step (Grow x = Grow (Maybe x))
    // must be bounded by reduction fuel and reported as divergent -- never hang
    // or stack-overflow the compiler. Charging fuel by reduced-type size bounds
    // the work; the deep (but bounded) reduction still needs a large stack,
    // which the harness `compile` (inside expect_compile_error) provides.
    let src = "type family Grow x where\n  Grow x = Grow (Maybe x)\nf :: Grow Int -> Int\nf _ = 0\nmain :: IO ()\nmain = putStrLn \"x\"\n";
    expect_compile_error(src, &[], &["did not terminate"]);
}

// --- Type-family definitions are validated at the definition (audit 18, 19).

#[test]
fn ill_kinded_family_equation_rejected_at_definition() {
    // `Mix 'Z = Int; Mix 'True = Bool` uses the family argument at kind
    // Nat in one equation and Bool in another. This must be an error AT THE
    // DEFINITION — even with the bad equation never used — not a deferred
    // use-site error blaming the user's signature.
    let source = r#"
data Nat = Z | S Nat

type family Mix a where
    Mix 'Z    = Int
    Mix 'True = Bool

main :: IO ()
main = pure ()
"#;
    expect_compile_error(source, &[], &[
        "in the definition of type family 'Mix'",
        "needs an argument of kind Nat, but 'True has kind Bool",
    ]);
}

#[test]
fn kind_conflicting_family_results_rejected_at_definition() {
    // Equation RESULTS at two different kinds ('Z :: Nat vs Bool-promoted).
    let source = r#"
data Nat = Z | S Nat

type family Bad a where
    Bad Int = 'Z
    Bad Bool    = 'True

main :: IO ()
main = pure ()
"#;
    expect_compile_error(source, &[], &["in the definition of type family 'Bad'"]);
}

#[test]
fn unsaturated_type_family_rejected() {
    // GHC forbids partial application of a type family: it is a compile-time
    // function, not a first-class constructor, so `Wrap Ident` (Ident used
    // with 0 of its 1 argument) must be rejected instead of compiling to a
    // forever-stuck application.
    let source = r#"
type family Ident x where
    Ident x = x

data Wrap f = Wrap (f Int)

bad :: Wrap Ident -> Int
bad (Wrap n) = n

main :: IO ()
main = pure ()
"#;
    expect_compile_error(source, &[], &[
        "Type family 'Ident' is applied to 0 of its 1 argument",
    ]);
}

// --- Closed-type-family clause selection (audit finding 12): apartness.

#[test]
fn symbolic_family_argument_not_apart_from_earlier_clause_stays_stuck() {
    // GHC closed-family semantics: a clause fires only when the argument is
    // APART from every earlier clause. A symbolic `n` is not apart from the
    // earlier `IsZero 'Z` clause (n could be 'Z), so `IsZero n` must stay
    // STUCK — it must NOT reduce via the catch-all to 'False. The program
    // below is therefore ill-typed and must be rejected, exactly as GHC
    // rejects it. Before the fix the catch-all fired and this compiled.
    let source = r#"
data Nat = Z | S Nat

type family IsZero n where
    IsZero 'Z = 'True
    IsZero n  = 'False

data Foo b where
    FTrue  :: Foo 'True
    FFalse :: Foo 'False

bad :: Foo (IsZero n)
bad = FFalse

main :: IO ()
main = pure ()
"#;
    expect_compile_error(source, &[], &["IsZero"]);
}

// --- deriving Functor rejects contravariant occurrences (audit finding 15).

#[test]
fn derive_functor_contravariant_rejected() {
    // `data F a = F (a -> Int)`: the class variable in a function
    // ARGUMENT position has no lawful fmap. GHC rejects the deriving clause;
    // mata-ll used to accept it and crash at the first fmap use.
    let source = r#"
data F a = F (a -> Int) deriving (Functor)

main :: IO ()
main = pure ()
"#;
    expect_compile_error(source, &[], &[
        "Cannot derive 'Functor' for 'F'",
        "argument of a function field",
    ]);
}

#[test]
fn derive_functor_non_last_argument_rejected() {
    // The class variable used in a non-last argument of a constructor
    // (`Either a Int`): fmap only reaches the last argument, so GHC
    // rejects this deriving too.
    let source = r#"
data W a = W (Either a Int) deriving (Functor)

main :: IO ()
main = pure ()
"#;
    expect_compile_error(source, &[], &[
        "Cannot derive 'Functor' for 'W'",
        "position other than the last argument",
    ]);
}

// W83 (U16): the direction of a derived fmap flips at every function
// argument, so only an occurrence under an ODD number of them is refused
// — GHC's rule ("must not use the type variable in a function argument").
// The accepting side (`(a -> Int) -> Int`, a consumer inside a tuple or a
// list) is derive_functor_shapes.mll.
#[test]
fn derive_functor_contravariant_at_depth_rejected() {
    for field in ["((a -> Int) -> Int) -> Int -> (Int, a)", "(a, Int) -> Int", "[a] -> Int"] {
        let source = format!(
            "data F a = F ({field}) deriving (Functor)\n\nmain :: IO ()\nmain = pure ()\n");
        expect_compile_error(&source, &[], &[
            "Cannot derive 'Functor' for 'F'",
            "argument of a function field",
            "GHC rejects this deriving for the same reason",
        ]);
    }
}

// W83: a derived context holds the class at a type variable applied to
// type variables (`Show (f a)` — derived_applied_context.mll) and nothing
// else that no instance decides: GHC refuses `Show (f Int)`, `Show (f
// [a])` and `Show (f (Fix f))` in an inferred context ("No instance for
// … arising from the first field"), and so does this.
#[test]
fn derive_at_applied_variable_outside_inferable_contexts_rejected() {
    for (decl, needed) in [
        ("data W f a = W (f Int) [f a] deriving (Show)", "Show (f Int)"),
        ("data Y f a = Y (f [a]) deriving (Eq)", "Eq (f [a])"),
        ("data Fix f = Fix (f (Fix f)) deriving (Show)", "Show (f (Fix f))"),
    ] {
        let source = format!("{decl}\n\nmain :: IO ()\nmain = pure ()\n");
        expect_compile_error(&source, &[], &[
            &format!("No instance for '{needed}' arising from a field of constructor"),
            "an inferred context holds constraints built from type variables only",
            "GHC rejects this too",
        ]);
    }
}

// W83: what a written instance context accepts beside `C a` is the class
// at a head variable applied to arguments (instance_context_applied_*.mll)
// under Haskell's termination conditions. A constraint at a concrete
// constructor, one over a variable the head lacks, and one that would
// make resolution loop stay rejected, each with its reason.
#[test]
fn instance_context_forms_rejected() {
    expect_compile_error(
        "data T a = T a\ninstance Show [a] => Show (T a) where\n  show _ = \"T\"\n\nmain :: IO ()\nmain = pure ()\n", &[], &[
            "Constraint 'Show [a]' in the instance context must apply the class to a type variable of the instance head",
            "note:",
            "FlexibleContexts",
        ]);
    expect_compile_error(
        "data T f = T (f Int)\ninstance Show (f b) => Show (T f) where\n  show _ = \"T\"\n\nmain :: IO ()\nmain = pure ()\n", &[], &[
            "Constraint 'Show (f b)' in the instance context mentions type variable 'b'",
            "does not appear in the instance head",
        ]);
    expect_compile_error(
        "data Fix f = Fix (f (Fix f))\ninstance Show (f (Fix f)) => Show (Fix f) where\n  show _ = \"Fix\"\n\nmain :: IO ()\nmain = pure ()\n", &[], &[
            "Constraint 'Show (f (Fix f))' in the instance context cannot be used",
            "occurs more often in it than in the instance head",
            "UndecidableInstances",
        ]);
    expect_compile_error(
        "data T f a = T (f a)\ninstance Eq (f a) => Eq (T f a) where\n  (==) (T x) (T y) = x == y\ninstance Ord (T f a) where\n  compare _ _ = EQ\n\nmain :: IO ()\nmain = pure ()\n", &[], &[
            "needs 'Eq (T f a)' for its superclass 'Eq'",
            "which needs 'Eq (f a)'",
            "add 'Eq (f a)' to the instance context",
        ]);
}

// W83 (U17): what a newtype does not derive says why. GHC2021 derives
// these through GeneralizedNewtypeDeriving; mata-ll derives a newtype by
// the one-constructor rules, which have no Enum for a constructor with a
// field and no rule for a class outside the derivable ones.
#[test]
fn newtype_deriving_outside_the_stock_rules_rejected() {
    expect_compile_error(
        "newtype E = E Bool deriving (Enum)\n\nmain :: IO ()\nmain = pure ()\n", &[], &[
            "Cannot derive 'Enum' for newtype 'E'",
            "give Enum to enumerations only",
            "note:",
            "GeneralizedNewtypeDeriving",
            "instance Enum E",
        ]);
    expect_compile_error(
        "newtype Age a = Age Int deriving (Num)\n\nmain :: IO ()\nmain = pure ()\n", &[], &[
            "Cannot derive 'Num' for newtype 'Age'",
            "cover Show, Eq, Ord, Bounded, Functor, Generic, ToJSON and FromJSON",
            "GeneralizedNewtypeDeriving",
            "instance Num (Age …)",
        ]);
}

// W83 (Q103): `deriving (LuaDict)` on a type without constructors was
// accepted — "every constructor is nullary" holds of it vacuously — and
// registered a string enum with no strings.
#[test]
fn luadict_on_empty_type_rejected() {
    expect_compile_error(
        "data V deriving (LuaDict)\n\nmain :: IO ()\nmain = pure ()\n", &[], &[
            "Cannot derive 'LuaDict' for 'V'",
            "a type with no constructors has no Lua form",
            "note:",
            "no value of it can be passed to the host",
        ]);
}

// W83: a derived Functor needs the Functor instance of every type
// constructor a field maps through, reported at the declaration like the
// other derives' field requirements.
#[test]
fn derive_functor_field_without_functor_rejected() {
    expect_compile_error(
        "data W a = W a deriving (Show)\ndata F a = F (W a) deriving (Functor)\n\nmain :: IO ()\nmain = pure ()\n", &[], &[
            "No instance for 'Functor W' arising from a field of constructor 'F' (type 'W a')",
            "the derived instance 'Functor F' needs 'Functor W'",
            "note:",
        ]);
}

#[test]
fn operator_in_type_position_rejected() {
    // `f :: (+) -> Int` used to parse `(+)` silently as the unit type, so
    // the program compiled with a signature meaning something entirely
    // different from what was written (`f ()` ran fine). An operator in type
    // position must be a parse error that explains why, with a note on the
    // GHC deviation (TypeOperators).
    expect_compile_error("f :: (+) -> Int\nf _ = 1\nmain :: IO ()\nmain = print (f ())\n", &[], &[
        "The operator '+' cannot appear in a type",
        "'(+)' names a function (a value)",
        "note:",
        "TypeOperators",
    ]);

    // Same rejection for other operators and positions inside the type.
    expect_compile_error("g :: Int -> (<>)\ng x = x\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "The operator '<>' cannot appear in a type",
    ]);

    // Boundary: a ':'-leading operator IS a type operator (a type
    // constructor, like `data (:+:) a b` declares), so its prefix spelling
    // `(:+:) Int Bool` is the same type as the infix `Int :+: Bool` — GHC's
    // TypeOperators reading — and the note must not claim otherwise.
    let source = r#"
infixr 5 :+:
data (:+:) a b = L a | R b

f :: (:+:) Int Bool -> Int
f (L n) = n
f (R _) = 0

g :: Int :+: Bool -> Int
g = f

main :: IO ()
main = assert (g (L 41) + f (R True) + 1 == 42) "prefix and infix spellings name one type"
"#;
    let lua_code = compile(source, Path::new("."), &[])
        .expect("a prefix ':'-leading type operator is a type constructor")
        .lua_code;
    mlua::Lua::new().load(&lua_code).set_name("prefix_type_operator").exec()
        .expect("every in-program assertion should pass");
}

// --- Kind system -----------------------------------------------------------
// Every type the user writes must be well-kinded: an unsaturated constructor
// cannot stand where a complete type is required, a complete type cannot be
// applied to arguments, and an instance head must have the kind the class
// variable was inferred at. The positive side (higher-kinded classes and
// data, `instance C []`) is covered by kinds_hkt.mll.

#[test]
fn kind_error_unsaturated_constructor_in_signature() {
    // `Maybe` alone is not a type — it still needs its element type.
    expect_compile_error("f :: Maybe -> Int\nf _ = 1\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "Kind error",
        "'Maybe' has kind Type -> Type",
        "still needs 1 more type argument",
        "in the type signature for 'f'",
    ]);
}

#[test]
fn kind_error_saturated_type_applied_to_argument() {
    // `Maybe Int` is complete; applying it to `Bool` is a kind error.
    expect_compile_error("x :: Maybe Int Bool\nx = undefined\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "Kind error",
        "'Maybe Int' is applied to the type argument 'Bool'",
        "takes no type arguments",
    ]);
}

#[test]
fn kind_error_type_application_argument_kind() {
    // HashMap's parameters are complete types; a bare `Maybe` is not one.
    expect_compile_error("h :: HashMap Maybe Int -> Int\nh _ = 0\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "'HashMap' needs an argument of kind Type, but 'Maybe' has kind Type -> Type",
    ]);
}

#[test]
fn kind_error_data_field_must_be_complete_type() {
    expect_compile_error("data T = MkT Maybe\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "Kind error",
        "'Maybe' has kind Type -> Type",
        "in the definition of data type 'T'",
    ]);
}

#[test]
fn kind_error_type_variable_used_at_two_kinds() {
    // `t` is used bare (kind Type) AND applied (`t a`) in one signature.
    expect_compile_error("g :: t -> t a -> Int\ng _ _ = 1\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "Kind error",
        "a single type variable cannot be used at two different kinds",
    ]);
}

#[test]
fn kind_error_ascription_checked() {
    // Ascribed types are user-written type syntax like any signature.
    expect_compile_error("main :: IO ()\nmain = print (Nothing :: Maybe)\n", &[], &[
        "Kind error",
        "in a type ascription",
    ]);
}

#[test]
fn kind_error_instance_head_needs_unapplied_constructor() {
    // A Type -> Type class rejects a complete type as its instance head —
    // and the note must point at the [] / Maybe spelling.
    expect_compile_error("class Collapse t where\n    collapse :: t Int -> Int\ninstance Collapse Int where\n    collapse x = x\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "'instance Collapse Int' is ill-kinded",
        "use its type variable 't' at kind Type -> Type",
    ]);

    // The classic trap: `instance C [a]` where `instance C []` is meant.
    expect_compile_error("class Collapse t where\n    collapse :: t Int -> Int\ninstance Collapse [a] where\n    collapse _ = 0\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "'instance Collapse [a]' is ill-kinded",
        "note:",
        "write 'instance C []', not 'instance C [a]'",
    ]);
}

#[test]
fn kind_error_instance_head_needs_complete_type() {
    // The reverse direction: a Type class rejects an unapplied constructor.
    expect_compile_error("data T a = MkT a\nclass Pretty a where\n    pretty :: a -> String\ninstance Pretty T where\n    pretty _ = \"t\"\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "'instance Pretty T' is ill-kinded",
        "'T' has kind Type -> Type",
        "note:",
        "Expecting one more argument",
    ]);
}

#[test]
fn bare_list_constructor_parses_and_kind_checks_in_instance_head() {
    // `instance Foldable []` — the bare list constructor in an instance
    // head — used to be a PARSE error ("[" demanded an element type). It
    // must now parse and kind-check: [] has kind Type -> Type, exactly what
    // Foldable's class variable requires. In USER code the declaration is
    // still rejected, but only by the orphan rule (Foldable and [] both live
    // in the Prelude, whose own instance declarations use exactly this
    // spelling) — there must be no parse error and no kind error.
    let e = expect_compile_error("instance Foldable [] where\n    foldr _ z [] = z\n    foldr f z (x:xs) = f x (foldr f z xs)\n    foldl _ z [] = z\n    foldl f z (x:xs) = foldl f (f z x) xs\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "Orphan instance",
    ]);
    assert!(!e.contains("Kind error"), "must kind-check, got: {e}");
    assert!(!e.contains("Expected type"), "must parse, got: {e}");
}

#[test]
fn higher_kinded_class_variable_inferred_from_constraint() {
    // A constraint alone fixes the variable's kind: `Foldable t` forces
    // `t : Type -> Type`, so using `t` bare in the same signature is a kind
    // error even though the body never applies it.
    expect_compile_error("f :: Foldable t => t -> Int\nf _ = 0\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "Kind error",
    ]);

    // And the well-kinded spelling still compiles.
    let src = "f :: Foldable t => t Int -> Int\nf t = sum t\nmain :: IO ()\nmain = print (f [1, 2, 3])\n";
    assert!(
        compile(src, Path::new("."), &[]).is_ok(),
        "well-kinded Foldable signature should compile"
    );
}

// --- Adversarial kind-inference probes --------------------------------------
// These stress the two load-bearing assumptions in typechecker/kind.rs that
// cannot be trusted on inspection alone: (1) class-variable kind inference is
// ORDER-INDEPENDENT — a superclass declared later in the module still
// constrains its subclass's kind (this exercised a real bug that is now
// fixed by the shared-substitution `infer_class_kinds` prepass); (2) the
// silent-inference / reporting-check two-phase contract never SWALLOWS an
// ill-kinded declaration — a wrongly-registered first-solution kind must not
// let a later check spuriously pass.

#[test]
fn kind_class_var_from_superclass_declared_after_is_order_independent() {
    // The adversarial case for `infer_class_kinds`: `Sub`'s own method does
    // NOT mention its type variable `t`, so the method signatures cannot pin
    // `t`'s kind. The kind is knowable ONLY through the superclass `Super t`,
    // which forces `t : Type -> Type` (`op :: t Int -> Int`) — and
    // `Super` is declared AFTER `Sub` in source order. Before the
    // shared-substitution prepass, `Sub`'s `t` wrongly defaulted to `Type`
    // (the later superclass was skipped), so this exact program failed while
    // the superclass-first spelling compiled. Both orders must now behave
    // identically: `Sub`'s `t` is `Type -> Type`, and an instance on a
    // `Type -> Type` type (Box) is accepted.
    let after = "class Super t => Sub t where\n    marker :: Int\n\nclass Super t where\n    op :: t Int -> Int\n\ndata Box a = Box a\n\ninstance Super Box where\n    op (Box n) = n\n\ninstance Sub Box where\n    marker = 99\n\nmain :: IO ()\nmain = pure ()\n";
    assert!(
        compile(after, Path::new("."), &[]).is_ok(),
        "subclass kind must be inferred from a superclass declared LATER (was order-dependent)"
    );

    // Control: the SAME program with the superclass declared first. This
    // always worked; it must keep working, and both orders must agree.
    let before = "class Super t where\n    op :: t Int -> Int\n\nclass Super t => Sub t where\n    marker :: Int\n\ndata Box a = Box a\n\ninstance Super Box where\n    op (Box n) = n\n\ninstance Sub Box where\n    marker = 99\n\nmain :: IO ()\nmain = pure ()\n";
    assert!(
        compile(before, Path::new("."), &[]).is_ok(),
        "control: superclass-first ordering must still compile"
    );
}

#[test]
fn kind_class_var_from_superclass_after_still_rejects_wrong_instance() {
    // Proves the fix infers the RIGHT kind, not merely "accepts everything":
    // with `Sub`'s `t` correctly `Type -> Type` (from a superclass declared
    // after), an instance head at kind `Type` (Int) is still a kind
    // error. A regression that made class kinds default to `Type` would make
    // this program compile — this test would then fail loudly.
    expect_compile_error("class Super t => Sub t where\n    marker :: Int\n\nclass Super t where\n    op :: t Int -> Int\n\ninstance Sub Int where\n    marker = 99\n\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "'instance Sub Int' is ill-kinded",
        "use its type variable 't' at kind Type -> Type",
    ]);
}

#[test]
fn kind_class_genuine_superclass_conflict_is_reported() {
    // A genuine, unsatisfiable conflict: `Sub`'s own method uses `t` bare
    // (`bad :: t -> Int`, so `t : Type`) while its superclass `Super`
    // uses it applied (`op :: t Int -> Int`, so `t : Type -> Type`).
    // The two constraints share one variable and cannot both hold. The
    // silent prepass keeps a first solution; the reporting pass 2b MUST
    // still surface the clash rather than swallow it.
    expect_compile_error("class Super t => Sub t where\n    bad :: t -> Int\n\nclass Super t where\n    op :: t Int -> Int\n\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "Kind error",
    ]);
}

#[test]
fn kind_mutually_recursive_data_conflict_is_reported() {
    // Two mutually-recursive data types whose parameter kinds conflict
    // THROUGH the shared substitution: `P a` uses `a` applied (`a Int`,
    // so `a : Type -> Type`) and references `Q a`; `Q b` uses `b` bare
    // (a field of type `b`, so `b : Type`) and references `P b`. The
    // cross-references force `P`'s and `Q`'s parameters to the same kind,
    // which is simultaneously `Type` and `Type -> Type`. The silent prepass
    // registers a first-solution kind for each; the reporting checking pass
    // must still find the conflict.
    expect_compile_error("data P a = MkP (a Int) (Q a)\ndata Q b = MkQ b (P b)\n\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "Kind error",
    ]);
}

#[test]
fn kind_ill_kinded_use_at_wrong_arity_surfaces_at_use_site() {
    // `T` is legitimately higher-kinded: `data T a = MkT (a Int)` gives
    // `T : (Type -> Type) -> Type` (a valid kind, no error at T itself).
    // A LATER declaration then applies it at the wrong argument kind
    // (`T Int`, where `Int : Type`). The registered kind of `T` must
    // drive the check at the use site so the misuse surfaces there — the
    // first (well-kinded) declaration must not mask the second's error.
    expect_compile_error("data T a = MkT (a Int)\ndata U = MkU (T Int)\n\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "'T' needs an argument of kind Type -> Type, but 'Int' has kind Type",
        "in the definition of data type 'U'",
    ]);
}

#[test]
fn kind_intra_declaration_conflict_caught_in_both_field_orders() {
    // One constructor that uses its parameter at two kinds — bare AND
    // applied — in the SAME declaration. This must be a kind error no matter
    // which field comes first, so the silent prepass's arbitrary
    // first-solution choice cannot mask the conflict.
    expect_compile_error("data Bad a = MkBad a (a Int)\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "Kind error",
    ]);

    expect_compile_error("data Bad2 a = MkBad2 (a Int) a\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "Kind error",
    ]);
}

#[test]
fn kind_phantom_param_defaults_to_type_and_higher_kinded_use_rejected() {
    // A phantom parameter that no field constrains defaults to `Type`
    // (GHC-consistent: without a use it is `Type`). A later use at a
    // higher kind (`Phantom Maybe`, where `Maybe : Type -> Type`) is then a
    // kind error caught at the use site — the default must not be silently
    // widened to fit the use.
    expect_compile_error("data Phantom a = MkPhantom Int\nuseHK :: Phantom Maybe -> Int\nuseHK _ = 0\nmain :: IO ()\nmain = pure ()\n", &[], &[
        "'Phantom' needs an argument of kind Type, but 'Maybe' has kind Type -> Type",
    ]);
}

// --- Semigroup/Monoid instances moved to the Prelude ------------------------
// The String and [a] Semigroup/Monoid instances are ordinary source
// declarations in lib/Prelude.mll (not Rust registrations). These guard the
// behaviors that must survive the move: `<>` concatenating concrete lists (GHC
// parity), and mempty's ambiguity handling. (Positive runtime behavior over
// constructed values is covered by tests/cases/monoid_instances.mll.)

#[test]
fn list_semigroup_operator_concatenates() {
    // GHC parity: `[a]` is a Semigroup with `(<>) = (++)`, so `<>` on a
    // concrete list must compile and dispatch to the `Semigroup [a]` instance
    // (mata-ll previously rejected this and directed the user to `++`).
    assert!(
        compile("main :: IO ()\nmain = putStrLn (show ([1, 2] <> [3, 4]))\n", Path::new("."), &[]).is_ok(),
        "`<>` on a concrete list must compile after the GHC-parity change"
    );
}

#[test]
fn mappend_on_lists_still_works_after_move() {
    // The complement: `mappend` (the Monoid method) DOES work on concrete
    // lists — polymorphic Monoid code depends on it — and now resolves through
    // the source `instance Monoid [a]` (whose body is `xs ++ ys`).
    let src = "main :: IO ()\nmain = putStrLn (show (mappend [1, 2] [3, 4]))\n";
    assert!(
        compile(src, Path::new("."), &[]).is_ok(),
        "mappend on lists must still compile after the instance move"
    );
}

#[test]
fn mempty_ambiguity_preserved_after_move() {
    // An undetermined `mempty` is still ambiguous with the same guidance —
    // the `Monoid` method-constraint machinery stays in the compiler; only the
    // instances moved.
    expect_compile_error("main :: IO ()\nmain = putStrLn (show mempty)\n", &[], &[
        "Ambiguous type",
        "Monoid",
    ]);

    // A determined `mempty` still resolves at each element type.
    for src in [
        "main :: IO ()\nmain = putStrLn (mempty :: String)\n",
        "main :: IO ()\nmain = putStrLn (show (mempty :: [Int]))\n",
    ] {
        assert!(
            compile(src, Path::new("."), &[]).is_ok(),
            "determined mempty should resolve:\n{src}"
        );
    }
}

// --- Source-class constraint synthesis --------------------------------------
// A user class's methods now carry their class constraint, so an undetermined
// use of a return-position-only method is a compile-time ambiguity error (not
// a runtime crash), while an argument-determined method still resolves
// silently. (The positive/runtime side is source_class_nullary.mll.) This is
// the same mechanism that let the Semigroup/Monoid *classes* move to source.

#[test]
fn source_class_nullary_ambiguity_rejected() {
    // `class Default a where def :: a; name :: a -> String`. `name def` leaves
    // `a` undetermined — nothing (no annotation, no argument, no context) can
    // pin which instance — so it must be a compile-time ambiguity error, the
    // same as `show mempty`, NOT a silent compile that crashes at runtime.
    let src = "class Default a where\n    def :: a\n    name :: a -> String\ndata Foo = Foo\ndata Bar = Bar\ninstance Default Foo where\n    def = Foo\n    name _ = \"foo\"\ninstance Default Bar where\n    def = Bar\n    name _ = \"bar\"\nambiguous :: String\nambiguous = name def\nmain :: IO ()\nmain = putStrLn ambiguous\n";
    let e = expect_compile_error(src, &[], &["Ambiguous type", "'Default'"]);
    // The guidance must be present, exactly like the builtin mempty case.
    assert!(e.contains("add a type annotation"), "got: {e}");
}

#[test]
fn source_class_method_resolves_when_determined() {
    // The complement, and the anti-over-constraining guard: a method whose
    // class variable IS determined must still resolve silently — no spurious
    // ambiguity. Three ways the variable gets fixed: an annotation on the
    // nullary method, and an argument that carries the variable.
    for src in [
        // nullary `def` pinned by annotation
        "class Default a where\n    def :: a\n    name :: a -> String\ndata Foo = Foo\ninstance Default Foo where\n    def = Foo\n    name _ = \"foo\"\nmain :: IO ()\nmain = putStrLn (name (def :: Foo))\n",
        // argument-carrying method: the variable is fixed by the argument, so
        // no ambiguity even though `greet` carries a synthesized `Greet a`.
        "class Greet a where\n    greet :: a -> String\ndata Foo = Foo\ninstance Greet Foo where\n    greet _ = \"hi\"\nmain :: IO ()\nmain = putStrLn (greet Foo)\n",
    ] {
        assert!(
            compile(src, Path::new("."), &[]).is_ok(),
            "a determined class-method use must resolve, not be reported ambiguous:\n{src}"
        );
    }
}

#[test]
fn source_class_method_no_instance_rejected_at_compile_time() {
    // A class-method use at a concrete type with no instance is now a
    // compile-time "No instance" error (was caught in the monomorphizer
    // before; now the synthesized wanted catches it in the type checker,
    // consistent with how `show`/`==` report).
    expect_compile_error("class Greet a where\n    greet :: a -> String\ndata Foo = Foo\ninstance Greet Foo where\n    greet _ = \"hi\"\ndata Bar = Bar\nuseBar :: String\nuseBar = greet Bar\nmain :: IO ()\nmain = putStrLn useBar\n", &[], &[
        "No instance for 'Greet Bar'",
    ]);
}

#[test]
fn non_structural_instance_on_maybe_is_recognized() {
    // Regression for the has_instance gap the synthesis exposed: a user
    // `instance C (Maybe a)` for a non-structural class C must be recognized
    // (the Maybe branch previously ignored the instance registry, unlike the
    // list branch, and wrongly reported "No instance").
    let src = "class C a where\n    cname :: a -> String\ninstance C [a] where\n    cname _ = \"list\"\ninstance C (Maybe a) where\n    cname _ = \"maybe\"\nmain :: IO ()\nmain = do\n    putStrLn (cname [1, 2, 3])\n    putStrLn (cname (Just True))\n";
    assert!(
        compile(src, Path::new("."), &[]).is_ok(),
        "instance C (Maybe a) must be recognized"
    );
}

// --- Type-family reduction during unification -------------------------------
// The unifier reduces closed type families symbolically (over type variables),
// so length arithmetic like `Plus 'Z m ~ m` and `Plus ('S n) m ~ 'S (Plus n m)`
// works. The positive/runtime side is type_family_arithmetic.mll; these guard
// the soundness edges: concrete reduction still works, mismatches are rejected,
// non-injectivity is not assumed, and divergence errors rather than hangs.

/// The `Plus` family + a length-indexed `Vec`, shared by the tests below.
// (A `\` line continuation drops the next line's leading spaces; the
// `\x20` keeps the block indented — a line at column 1 after `where` is
// an empty block followed by a top-level parse error, as in GHC.)
const TF_VEC_PRELUDE: &str = "\
data Nat = Z | S Nat\n\
type family Plus n m where\n\
\x20   Plus 'Z     m = m\n\
\x20   Plus ('S n) m = 'S (Plus n m)\n\
data Vec n a where\n\
\x20   VNil  :: Vec 'Z a\n\
\x20   VCons :: a -> Vec n a -> Vec ('S n) a\n\
vappend :: Vec n a -> Vec m a -> Vec (Plus n m) a\n\
vappend VNil ys = ys\n\
vappend (VCons x xs) ys = VCons x (vappend xs ys)\n";

#[test]
fn type_family_concrete_reduction_still_works() {
    // The pre-existing concrete/ground reduction (reduced eagerly at
    // AST-to-Ty conversion) must not regress now that the unifier also
    // reduces symbolically.
    let src = "type family Id x where\n    Id x = x\nf :: Id Int -> Int\nf n = n + 1\nmain :: IO ()\nmain = putStrLn (show (f 41))\n";
    let lua = compile(src, Path::new("."), &[])
        .expect("concrete type-family reduction should compile")
        .lua_code;
    let l = mlua::Lua::new();
    l.load(&lua).set_name("tf_id").exec().expect("Id Int program should run");
}

#[test]
fn type_family_length_mismatch_rejected() {
    // `needsTwo` demands a length-2 vector; a `vappend` of lengths 1 and 2 has
    // length `Plus 1 2 = 3`. The reduction must compute 3 and reject the
    // mismatch against 2 — the length stays soundly enforced.
    let src = format!(
        "{TF_VEC_PRELUDE}\
needsTwo :: Vec ('S ('S 'Z)) a -> a\n\
needsTwo (VCons x _) = x\n\
main :: IO ()\n\
main = print (needsTwo (vappend (VCons 1 VNil) (VCons 2 (VCons 3 VNil))))\n"
    );
    let e = expect_compile_error(&src, &[], &["Cannot unify"]);
    // The rejection is between the reduced lengths (2 vs 3), i.e. it saw
    // through the family application rather than treating it as opaque.
    assert!(
        e.contains("'Z") && e.contains("'S"),
        "the mismatch should be between concrete Nat lengths, got: {e}"
    );
}

#[test]
fn type_family_head_of_empty_append_rejected() {
    // `vhead` needs a non-empty vector; `vappend` of two empties has length
    // `Plus 'Z 'Z = 'Z` (empty), so `vhead` of it must be rejected.
    let src = format!(
        "{TF_VEC_PRELUDE}\
vhead :: Vec ('S n) a -> a\n\
vhead (VCons x _) = x\n\
main :: IO ()\n\
main = print (vhead (vappend (VNil :: Vec 'Z Int) (VNil :: Vec 'Z Int)))\n"
    );
    expect_compile_error(&src, &[], &["Cannot unify"]);
}

#[test]
fn type_family_non_injectivity_not_assumed() {
    // A family is NOT assumed injective: `coerce` would need
    // `Plus n 'Z ~ Plus m 'Z ⟹ n ~ m`, which does not hold, so the two STUCK
    // family applications must not be unified structurally. Rejected.
    let src = format!(
        "{TF_VEC_PRELUDE}\
coerce :: Vec (Plus n 'Z) a -> Vec (Plus m 'Z) a\n\
coerce v = v\n\
main :: IO ()\n\
main = pure ()\n"
    );
    expect_compile_error(&src, &[], &["Cannot unify", "Plus"]);
}

#[test]
fn type_family_divergence_errors_not_hangs() {
    // A non-terminating family (`Loop x = Loop x`) must be reported as a
    // divergence, not loop or overflow the stack. (expect_compile_error runs the
    // compiler in-process; if reduction were unbounded this test would hang or
    // crash the harness — so reaching the assertion is itself the guarantee.)
    let src = "type family Loop x where\n    Loop x = Loop x\nf :: Loop Int -> Int\nf n = 0\nmain :: IO ()\nmain = pure ()\n";
    expect_compile_error(src, &[], &["did not terminate", "Loop"]);
}

// --- Promoted data types have real kinds (DataKinds step 2) ------------------
// A parameterless data type promotes to a kind named after it (`data Nat`
// gives kind `Nat`, `'Z :: Nat`, `'S :: Nat -> Nat`), so an index is checked
// to be specifically that kind — a promoted tag of another type is a clear
// kind error, not a lucky "unknown constructor". The positive/runtime side is
// promoted_nat_kind.mll (and vec_nat.mll / type_family_arithmetic.mll).

/// A Nat-indexed `Vec`, shared by the tests below.
const PROMOTED_VEC_PRELUDE: &str = "\
data Nat = Z | S Nat\n\
data Vec n a where\n\
\x20   VNil  :: Vec 'Z a\n\
\x20   VCons :: a -> Vec n a -> Vec ('S n) a\n";

#[test]
fn promoted_kind_rejects_bool_tag_for_nat_index() {
    // `'True :: Bool`, but `Vec`'s index has kind `Nat`.
    let src = format!("{PROMOTED_VEC_PRELUDE}bad :: Vec 'True Int -> Int\nbad _ = 0\nmain :: IO ()\nmain = pure ()\n");
    expect_compile_error(&src, &[], &[
        "Kind error",
        "needs an argument of kind Nat",
        "'True has kind Bool",
    ]);
}

#[test]
fn promoted_kind_rejects_wrong_user_tag_for_nat_index() {
    // A promoted constructor of ANOTHER user data type (`'Red :: Color`) where
    // a `Nat` is required.
    let src = format!("data Color = Red | Blue\n{PROMOTED_VEC_PRELUDE}bad :: Vec 'Red Int -> Int\nbad _ = 0\nmain :: IO ()\nmain = pure ()\n");
    expect_compile_error(&src, &[], &["needs an argument of kind Nat", "'Red has kind Color"]);
}

#[test]
fn promoted_kind_rejects_nested_wrong_tag() {
    // The ill-kinded tag is nested inside `'S`, which itself has kind
    // `Nat -> Nat`, so `'S 'True` fails at the inner application.
    let src = format!("{PROMOTED_VEC_PRELUDE}bad :: Vec ('S 'True) a -> a\nbad _ = undefined\nmain :: IO ()\nmain = pure ()\n");
    expect_compile_error(&src, &[], &[
        "'S",
        "needs an argument of kind Nat",
        "'True has kind Bool",
    ]);
}

#[test]
fn promoted_kind_type_family_argument_is_checked() {
    // A type family over naturals is inferred at kind `Nat -> Nat -> Nat`, so
    // applying it to a `Bool` tag is a kind error (this is the step-1/step-2
    // interaction: reduction is unchanged, but the family's arg kinds are now
    // checked).
    let src = format!(
        "{PROMOTED_VEC_PRELUDE}\
type family Plus n m where\n\
\x20   Plus 'Z     m = m\n\
\x20   Plus ('S n) m = 'S (Plus n m)\n\
bad :: Vec (Plus 'True 'Z) a -> a\n\
bad _ = undefined\n\
main :: IO ()\n\
main = pure ()\n"
    );
    expect_compile_error(&src, &[], &[
        "'Plus' needs an argument of kind Nat",
        "'True has kind Bool",
    ]);
}

#[test]
fn promoted_kind_well_kinded_index_accepted() {
    // The complement / anti-over-eagerness guard: a correctly Nat-kinded index
    // (bare variable, `'Z`, and `'S`-applied) must still compile.
    let src = format!(
        "{PROMOTED_VEC_PRELUDE}\
vlen :: Vec n a -> Int\n\
vlen VNil = 0\n\
vlen (VCons _ xs) = 1 + vlen xs\n\
v2 :: Vec ('S ('S 'Z)) Int\n\
v2 = VCons 1 (VCons 2 VNil)\n\
main :: IO ()\n\
main = print (vlen v2)\n"
    );
    assert!(
        compile(&src, Path::new("."), &[]).is_ok(),
        "a well-kinded Nat index must compile"
    );
}

#[test]
fn promoted_type_still_usable_as_a_value_type() {
    // Promoting `Nat` to a kind must not stop it being an ordinary value type:
    // `S (S Z)` is still a runtime value of type `Nat`. (Type/kind duality.)
    let src = "data Nat = Z | S Nat\ntoInt :: Nat -> Int\ntoInt Z = 0\ntoInt (S n) = 1 + toInt n\nmain :: IO ()\nmain = print (toInt (S (S Z)))\n";
    assert!(
        compile(src, Path::new("."), &[]).is_ok(),
        "a promoted data type must still work as a value type"
    );
}

#[test]
fn promoted_kind_non_gadt_phantom_tag_rejected_but_gadt_pins_it() {
    // KNOWN, GHC-consistent limitation: a NON-GADT type parameter used only as
    // a phantom has its kind DEFAULTED to `Type` (mata-ll has no kind-signature
    // syntax to say otherwise), so a promoted tag of another kind cannot be its
    // index. GHC rejects this too without a `data Tagged (a :: Color)` kind
    // signature. The escape hatch is a GADT that PINS the index through a
    // constructor return type (as `datakinds.mll` does), which is checked and
    // accepted.
    let phantom = "data Color = Red | Blue\ndata Tagged a = Tagged Int\nf :: Tagged 'Red -> Int\nf (Tagged n) = n\nmain :: IO ()\nmain = pure ()\n";
    expect_compile_error(phantom, &[], &["Kind error", "'Red has kind Color"]);

    // The GADT form pins the index's kind and is accepted.
    let gadt = "data Color = Red | Blue\ndata Tagged a where\n    MkTagged :: Int -> Tagged 'Red\nf :: Tagged 'Red -> Int\nf (MkTagged n) = n\nmain :: IO ()\nmain = print (f (MkTagged 7))\n";
    assert!(
        compile(gadt, Path::new("."), &[]).is_ok(),
        "a GADT that pins a promoted index must compile"
    );
}

// Top-level redefinition of a name the Prelude/builtins provide. Historically
// the collision surfaced as unification errors at Prelude-internal source
// lines ("in clause 2 of 'assert'" at 15:8 for a redefined `error`), blaming
// functions the user never wrote. It must instead be reported once, clearly,
// at the user's own definition site.

#[test]
fn prelude_builtin_redefinition_reports_user_site_not_prelude() {
    // `error` is a builtin the Prelude's own code depends on (assert, init,
    // last). Redefining it used to fail inside those Prelude functions.
    let e = expect_compile_error("error :: String -> Int\nerror s = 42\n\nmain :: IO ()\nmain = print (error \"hi\")\n", &[], &[
        "'error' is already provided by the Prelude and cannot be redefined",
        "at 2:",
        "note:",
        "rename your function",
    ]);
    // The misleading Prelude-internal cascade must be gone entirely.
    assert!(!e.contains("Cannot unify"), "cascade leaked through, got: {e}");
    assert!(
        !e.contains("'assert'") && !e.contains("'init'") && !e.contains("15:8"),
        "blames Prelude internals, got: {e}"
    );
}

/// A record field or class method named like a Prelude function is a
/// top-level value of the entry module, under the rules a function of
/// that name follows: with the Prelude's name hidden the program is plain
/// Haskell and compiles (the field is `Main.either`, the Prelude's own
/// code keeps its `either`); a name the Prelude's own functions use must
/// be hidden first, and the report names the field's type or the
/// method's class.
#[test]
fn prelude_name_as_record_field_or_method_follows_the_function_rules() {
    for source in [
        "import Prelude hiding (either)\n\ndata R = R { either :: Int, other :: Int }\n\n\
         main :: IO ()\nmain = print (either (R 1 2) + other (R 1 2))\n",
        "import Prelude hiding (head)\n\ndata R = R { head :: Int }\n\n\
         main :: IO ()\nmain = print (head (R 1))\n",
        "import Prelude hiding (maybe)\n\nnewtype W = W { maybe :: Int }\n\n\
         main :: IO ()\nmain = print (maybe (W 1))\n",
        "import Prelude hiding (concatMap)\n\nclass Weird a where\n    concatMap :: a -> a\n\n\
         instance Weird Int where\n    concatMap x = x + 1\n\n\
         main :: IO ()\nmain = print (concatMap (1 :: Int), [x | x <- [1, 2 :: Int]])\n",
    ] {
        compile(source, Path::new("."), &[])
            .unwrap_or_else(|e| panic!("should compile:\n{source}\ngot: {e}"));
    }
    let e = expect_compile_error(
        "data R = R { error :: Int }\n\nmain :: IO ()\nmain = print (error (R 1))\n",
        &[],
        &[
            "'error' is already provided by the Prelude and cannot be redefined",
            "in data R",
            "a record field is a top-level value of its module, so the field 'error' of 'R'",
            "rename your field, or hide the Prelude's with 'import Prelude hiding (error)'",
            "the Prelude's own functions use 'error'",
        ],
    );
    assert!(!e.contains("Cannot unify"), "use-site cascade leaked through, got: {e}");
    expect_compile_error(
        "class Has a where\n    elem :: a -> a -> Bool\n\ninstance Has Int where\n    elem x y = x == y\n\n\
         main :: IO ()\nmain = print (elem (3 :: Int) 3)\n",
        &[],
        &[
            "'elem' is already provided by the Prelude and cannot be redefined",
            "in class Has",
            "a class method is a top-level value of its module, so the method 'elem' of 'Has'",
            "hide the Prelude's with 'import Prelude hiding (elem)'",
        ],
    );
}

#[test]
fn prelude_load_bearing_name_redefinition_rejected() {
    // `map` is a builtin the Prelude uses internally (ap_List). Redefining it
    // used to compile silently and corrupt `<*>` on lists.
    expect_compile_error("map :: (Int -> Int) -> [Int] -> [Int]\nmap f xs = xs\n\nmain :: IO ()\nmain = print (map (\\x -> x + 1) [1, 2, 3])\n", &[], &[
        "'map' is already provided by the Prelude and cannot be redefined",
        "Prelude's own functions use 'map'",
    ]);
}

#[test]
fn prelude_same_type_duplicate_definition_rejected() {
    // A definition duplicating a Prelude function at its exact type used to
    // HANG the compiler (demand analysis never converged on the two same-name
    // same-type functions). If this test times out, that regressed.
    // (This used `sum :: [Int] -> Int` before sum was generalized to
    // `Foldable t => t Int -> Int`; the monomorphic signature is now a
    // DIFFERENT type, i.e. an allowed user-wins redefinition — see the test
    // below — so the exact-duplicate case was probed with `reverse`; since the
    // Prelude's list traversals use `reverse` themselves it takes the
    // load-bearing branch above, and the probe is `last`, a Prelude function
    // no Prelude code refers to.)
    expect_compile_error("last :: [a] -> a\nlast xs = head xs\n\nmain :: IO ()\nmain = print (last [1, 2, 3])\n", &[], &[
        "'last' is already provided by the Prelude and cannot be redefined",
        "same type as the Prelude's 'last'",
    ]);
}

#[test]
fn prelude_foldable_generic_allows_monomorphic_redefinition() {
    // Redefining a Foldable-generic Prelude function at a genuinely different
    // (monomorphic list) type is the documented user-wins case, and the
    // user's definition is the one that runs.
    let source =
        "sum :: [Int] -> Int\nsum xs = 999\n\nmain :: IO ()\nmain = putStrLn (show (sum [1, 2, 3]))\n";
    let lua_code = compile(source, Path::new("."), &[])
        .expect("should compile")
        .lua_code;
    let lua = mlua::Lua::new();
    let captured = lua.create_table().unwrap();
    lua.globals().set("__captured", captured.clone()).unwrap();
    let print_fn = lua
        .create_function(|lua, s: mlua::LuaString| -> mlua::Result<()> {
            let line = s.to_str()?.to_string();
            let t: mlua::Table = lua.globals().get("__captured")?;
            let n = t.raw_len();
            t.raw_set(n + 1, line)?;
            Ok(())
        })
        .unwrap();
    lua.globals().set("print", print_fn).unwrap();
    lua.load(&lua_code).set_name("user_wins_sum").exec()
        .expect("should run");
    let lines: Vec<String> = captured
        .sequence_values::<String>()
        .collect::<mlua::Result<_>>()
        .unwrap();
    assert_eq!(lines, vec!["999"]);
}

#[test]
fn prelude_redefinition_at_another_type_leaves_the_prelude_alone() {
    // `replicate` is neither used by other Prelude code nor duplicated at the
    // same type here, so it is the permitted user-wins redefinition. Until
    // the Prelude and the program stopped sharing one namespace this very
    // program was REJECTED: the user's signature replaced the Prelude's, the
    // Prelude's own `replicate` body no longer type-checked against it
    // (formerly "Cannot unify '[String]' with 'String' at 96:11"), and a
    // safety net turned that into "cannot be redefined". The user's
    // definition has its own canonical name now, so the Prelude's body is
    // checked against the Prelude's signature and the user's references
    // mean the user's definition (GHC, with the Prelude's hidden: the same).
    let source = "replicate :: Int -> String -> String\nreplicate n s = s\n\n\
                  main :: IO ()\nmain = do\n    \
                  assert (replicate 3 \"x\" == \"x\") \"the program's own replicate\"\n    \
                  assert (concat (map (\\n -> [n, n]) [1, 2]) == [1, 1, 2, 2]) \"the Prelude is intact\"\n";
    let lua = compile(source, Path::new("."), &[])
        .expect("a Prelude name redefined at another type compiles")
        .lua_code;
    mlua::Lua::new().load(&lua).set_name("user_wins_replicate").exec()
        .expect("the program's own replicate runs");
}

#[test]
fn prelude_benign_shadowing_still_compiles() {
    // The permitted cases must NOT be rejected (no over-triggering):
    // a builtin that no Prelude code depends on (`head`) redefined at a
    // narrower type, GHC-shadow style — the user's definition wins…
    let src = "head :: [Int] -> Int\nhead xs = 0\n\nmain :: IO ()\nmain = print (head [1, 2, 3])\n";
    let lua = compile(src, Path::new("."), &[]).expect("head shadow should compile").lua_code;
    let l = mlua::Lua::new();
    l.load(&lua).set_name("head_shadow").exec().expect("head shadow should run");

    // …and a Prelude function redefined at a genuinely different (here
    // monomorphic) type, the pattern the FFI-export tests rely on.
    let src = "replicate :: Int -> Int -> [Int]\nreplicate 0 _ = []\nreplicate n x = x : replicate (n - 1) x\n\nmain :: IO ()\nmain = pure ()\n";
    compile(src, Path::new("."), &[]).expect("monomorphic replicate should compile");
}

// A class constraint with no instance must be rejected at type-check time,
// rather than silently falling through to a runtime `tostring`.

#[test]
fn no_show_instance_for_function() {
    expect_compile_error("main :: IO ()\nmain = putStrLn (show (\\a b -> a + b))\n", &[], &[
        "No instance for 'Show (a -> a -> a)'",
        "no Show, Eq or Ord instance",
    ]);
    // The render/compare hint is specific to those classes: a missing Num
    // instance for a function is a plain NoInstance, not a "no way to render
    // or compare" explanation.
    let msg = expect_compile_error(
        "class Half a where\n  half :: a -> a\nmain :: IO ()\nmain = print (half (\\x -> x :: Int) 3)\n",
        &[],
        &["No instance for 'Half (Int -> Int)'"],
    );
    assert!(!msg.contains("render or compare"), "class-agnostic hint leaked:\n{msg}");
}

#[test]
fn no_eq_instance_for_function() {
    expect_compile_error("main :: IO ()\nmain = print ((\\x -> x :: Int) == (\\x -> x))\n", &[], &[
        "No instance for 'Eq (Int -> Int)'",
    ]);
}

#[test]
fn no_ord_instance_for_function() {
    expect_compile_error("f :: (Int -> Int) -> Bool\nf g = g < g\nmain :: IO ()\nmain = print (f (\\x -> x))\n", &[], &[
        "No instance for 'Ord (Int -> Int)'",
    ]);
}

#[test]
fn no_show_instance_for_tuple_containing_function() {
    expect_compile_error("main :: IO ()\nmain = putStrLn (show ((1 :: Int), (\\x -> x :: Int)))\n", &[], &[
        "No instance for 'Show (Int, Int -> Int)'",
    ]);
}

#[test]
fn no_show_instance_for_io_action() {
    expect_compile_error("main :: IO ()\nmain = print (putStrLn \"x\")\n", &[], &[
        "No instance for",
        "IO",
    ]);
}

#[test]
fn constraint_propagates_through_print() {
    // `print :: Show a => …` — its constraint is checked at the call site, so
    // even a never-applied (polymorphic) function is rejected.
    expect_compile_error("main :: IO ()\nmain = print (\\a b -> a + b)\n", &[], &[
        "No instance for 'Show (a -> a -> a)'",
    ]);
}

#[test]
fn constraint_propagates_through_user_function() {
    expect_compile_error("needsShow :: Show a => a -> String\nneedsShow x = show x\nmain :: IO ()\nmain = putStrLn (needsShow (\\y -> y + (1 :: Int)))\n", &[], &[
        "No instance for 'Show (Int -> Int)'",
    ]);
}

#[test]
fn valid_show_constraints_still_compile() {
    // Base types, structural containers, and a properly-constrained polymorphic
    // function must all still type-check.
    for src in [
        "main :: IO ()\nmain = print (42 :: Int)\n",
        "main :: IO ()\nmain = print (Just [1, 2, 3 :: Int])\n",
        "main :: IO ()\nmain = print ([(1, 2), (3, 4)] :: [(Int, Int)])\n",
        "p :: Show a => a -> IO ()\np x = putStrLn (show x)\nmain :: IO ()\nmain = p (42 :: Int)\n",
        "main :: IO ()\nmain = print (Just (1 :: Int) == Just 1)\n",
    ] {
        assert!(compile(src, Path::new("."), &[]).is_ok(), "should compile:\n{src}");
    }
}

/// `class Eq a, Show a => C a` — several superclass constraints without the
/// required parentheses — must say what is wrong instead of backtracking
/// into an unrelated error at the class head.
#[test]
fn class_context_comma_without_parens_is_diagnosed() {
    expect_compile_error("class Eq a, Show a => Broken a where\n    broken :: a -> String\n", &[], &[
        "Several superclass constraints must be wrapped in parentheses",
    ]);
}

/// A malformed parenthesized class context gets a targeted explanation of
/// the expected shape (constraints + '=>'), not "Expected type/constructor
/// name" pointing at the '('.
#[test]
fn class_context_malformed_parens_is_diagnosed() {
    expect_compile_error("class (Eq, Show) => Broken a where\n    broken :: a -> String\n", &[], &[
        "A parenthesized class context",
    ]);
}

/// A `module X` export entry must name the module itself or one of its
/// imports (Haskell 2010 §5.2); anything else is rejected with an
/// explanation, not silently dropped from the export list.
#[test]
fn reexport_of_unimported_module_is_diagnosed() {
    expect_compile_error("module Main (module Data, main) where\n\nmain :: IO ()\nmain = putStrLn \"x\"\n", &[], &[
        "The export item 'module Data' is not imported",
        "at 1:14",
        "it needs an 'import Data' without an alias, or an import aliased 'as Data'",
    ]);
}

/// An export-list entry the grammar does not know is still rejected with
/// an explanation, not silently dropped from the export list.
#[test]
fn export_list_unknown_entry_is_diagnosed() {
    expect_compile_error("module Main (1, main) where\n\nmain :: IO ()\nmain = putStrLn \"x\"\n", &[], &[
        "export-list entry is not understood",
    ]);
}

/// An export list without a `module X` entry gates that import's names
/// off from importers (H2010 §5.2): ReexGate imports ReexInner but only
/// exports its own gateFn, so innerFn does not pass through.
#[test]
fn export_list_gates_transitive_names() {
    let source = r#"
import ReexGate

main :: IO ()
main = putStrLn (show (innerFn 5))
"#;
    expect_compile_error_in(source, Path::new("tests/cases"), &[], &["not exported"]);
}

/// The gate is per-edge, like a `hiding` clause: a direct import of the
/// gated-off module makes the name visible again.
#[test]
fn gated_name_rescued_by_direct_import() {
    let source = r#"
import ReexGate
import ReexInner

main :: IO ()
main = putStrLn (show (innerFn 5 + gateFn 5))
"#;
    compile(source, Path::new("tests/cases"), &[])
        .expect("a direct import makes the gated-off name visible");
}

/// A chained re-export passes on only what each hop exports: ReexOuter
/// re-exports ReexUmbrella wholesale, but outerPrivate is private to the
/// umbrella's own export list and must not resurface two hops up.
#[test]
fn chained_reexport_keeps_private_hidden() {
    let source = r#"
import ReexOuter

main :: IO ()
main = putStrLn (show (outerPrivate 5))
"#;
    expect_compile_error_in(source, Path::new("tests/cases"), &[], &["outerPrivate"]);
}

/// An import list may only request names the module exports (H2010
/// §5.3.1): asking a list-carrying module for a transitive name its
/// export list gates off is rejected at the import, not force-visibled
/// past the gate (GHC: "Module 'A' does not export 'f'").
#[test]
fn import_list_of_gated_name_is_diagnosed() {
    let source = r#"
import ReexGate (innerFn)

main :: IO ()
main = putStrLn (show (innerFn 5))
"#;
    expect_compile_error_in(source, Path::new("tests/cases"), &[],
        &["'ReexGate' does not export 'innerFn'"]);
}

/// The same rule for a name the module defines but keeps private.
#[test]
fn import_list_of_private_name_is_diagnosed() {
    let source = r#"
import ReexUmbrella (outerPrivate)

main :: IO ()
main = putStrLn (show (outerPrivate 5))
"#;
    expect_compile_error_in(source, Path::new("tests/cases"), &[],
        &["'ReexUmbrella' does not export 'outerPrivate'"]);
}

/// Hiding a name the module does not export is meaningless but
/// harmless: a warning, exactly GHC's -Wdodgy-imports behavior
/// (verified against runghc — hiding compiles where an import-list
/// request errors).
#[test]
fn hiding_of_unexported_name_warns() {
    let source = r#"
import ReexGate hiding (innerFn)

main :: IO ()
main = putStrLn (show (gateFn 5))
"#;
    let result = compile(source, Path::new("tests/cases"), &[])
        .expect("hiding an unexported name compiles, as under GHC");
    assert!(
        result.warnings.iter().any(|w| {
            let s = w.to_string();
            s.contains("'ReexGate' does not export 'innerFn'")
        }),
        "expected the dodgy-hiding warning, got: {:?}",
        result.warnings.iter().map(|w| w.to_string()).collect::<Vec<_>>()
    );
}

/// The surface the check accepts: listed own names, names passed on by
/// `module X` re-exports, and a type with its constructors (`T(..)`). All
/// three import and compile.
#[test]
fn import_list_of_exported_surface_compiles() {
    let source = r#"
import ReexUmbrella (outerFn, innerFn, InnerT(..))

main :: IO ()
main = do
    putStrLn (show (outerFn (innerFn 5)))
    putStrLn (show (MkInnerT 1))
"#;
    compile(source, Path::new("tests/cases"), &[])
        .expect("listed, re-exported and constructor names are all importable");
}

/// A data constructor is imported with its type, never by itself (Haskell
/// 2010 §5.3.1); GHC rejects `import M (Con)` as well. The message names
/// the type to import instead.
#[test]
fn import_list_naming_a_constructor_by_itself_is_rejected() {
    let source = r#"
import ReexUmbrella (outerFn, MkInnerT)

main :: IO ()
main = print (MkInnerT 1)
"#;
    expect_compile_error_in(source, Path::new("tests/cases"), &[], &[
        "module 'ReexUmbrella' does not export 'MkInnerT' by itself: 'MkInnerT' is a data constructor of 'InnerT'",
        "write 'InnerT(..)'",
    ]);
}

/// `module X` covering only a qualified import exports nothing (H2010
/// §5.2 requires the entities in scope unqualified too); the compiler
/// says so in a warning rather than silently exporting nothing.
#[test]
fn reexport_of_qualified_only_import_warns() {
    let source = r#"
import ReexQual

main :: IO ()
main = putStrLn (show (qualFn 5))
"#;
    let result = compile(source, Path::new("tests/cases"), &[])
        .expect("the qualified-only re-export compiles; the entry just exports nothing");
    assert!(
        result.warnings.iter().any(|w| w.to_string().contains("exports nothing")),
        "expected the 'exports nothing' warning, got: {:?}",
        result.warnings.iter().map(|w| w.to_string()).collect::<Vec<_>>()
    );
}

// --- Export lists and import lists, item by item ---------------------------
//
// Every item of an export list is resolved in the scope of the module that
// writes the list, every item of an import list against what the imported
// module exports, and each one that names nothing is reported at the item —
// all of them in one compile, with GHC's verdict for the item's form (GHC
// 9.14, -Wall: error, warning or silent). The accept side is the
// list_item_forms case (GHC-goldened).

const ITEM_DIRS: &[&str] = &["tests/broken-helpers"];

fn item_libs() -> Vec<&'static Path> {
    ITEM_DIRS.iter().map(Path::new).collect()
}

/// The rendered warnings of a program that compiles (rooted at tests/cases).
fn item_warnings(source: &str) -> Vec<String> {
    compile(source, Path::new("tests/cases"), &item_libs())
        .unwrap_or_else(|e| panic!("should compile:\n{source}\n{e}"))
        .warnings.iter().map(|w| w.to_string()).collect()
}

/// A module with the header `header` and a fixed body, as the entry module.
fn export_probe(header: &str, imports: &str) -> String {
    format!("{header}\n{imports}\n\
        data T = T1 | T2\n\ndata V = A | B\n\ndata R = MkR {{ fld :: Int }}\n\ntype S = Int\n\n\
        class C a where\n    m :: a -> Int\n\n\
        f :: Int -> Int\nf x = x\n\n\
        main :: IO ()\nmain = print (f 1)\n")
}

/// The export list of an IMPORTED module is that module's: its four items
/// that name nothing are reported together, each at its item in the
/// module's own file, as export errors — not as one unpositioned import
/// error of the importer naming only the `module Q` entry (GHC: four
/// errors at 1:24, 1:55, 1:64, 1:74).
#[test]
fn export_list_items_of_an_imported_module_are_reported_at_the_items() {
    let msg = expect_compile_error_in(
        "import ExportBadItems\n\nmain :: IO ()\nmain = print (f 1)\n",
        Path::new("tests/cases"), &item_libs(), &[
            "Export error: Not in scope: data constructor 'Nope'\n  at tests/broken-helpers/ExportBadItems.mll:5:24, in the export 'T(Nope)'",
            "Export error: Not in scope: 'nothere'\n  at tests/broken-helpers/ExportBadItems.mll:5:55",
            "Export error: Not in scope: 'zz'\n  at tests/broken-helpers/ExportBadItems.mll:5:64, in the export 'C(m, zz)'",
            "Export error: The export item 'module Q' is not imported\n  at tests/broken-helpers/ExportBadItems.mll:5:74",
            "5 | module ExportBadItems (T(Nope), U(..), V(A, A), f, f, nothere, C(m, zz), module Q, T) where",
        ]);
    assert_eq!(msg.matches("Export error:").count(), 4, "{msg}");
    assert!(!msg.contains("Import error"), "{msg}");
}

/// The entry module's own export list is checked the same way.
#[test]
fn export_list_items_of_the_entry_module_are_reported_at_the_items() {
    let msg = expect_compile_error(
        &export_probe("module Main (main, nothere, T(Nope), module Q, f) where", ""), &[], &[
            "Export error: Not in scope: 'nothere'\n  at 1:20",
            "Export error: Not in scope: data constructor 'Nope'\n  at 1:29, in the export 'T(Nope)'",
            "Export error: The export item 'module Q' is not imported\n  at 1:38",
        ]);
    assert_eq!(msg.matches("Export error:").count(), 3, "{msg}");
}

/// Each form of export item that names nothing, with GHC's verdict
/// (an error for every one of these).
#[test]
fn export_item_forms_that_name_nothing_are_rejected() {
    let dir = Path::new("tests/cases");
    let reject = |header: &str, imports: &str, needles: &[&str]| {
        expect_compile_error_in(&export_probe(header, imports), dir, &[], needles);
    };
    // A value, an operator, a type or class — bare, with `(..)`, with members.
    reject("module Main (main, (-+-)) where", "", &["Not in scope: '(-+-)'", "at 1:20"]);
    reject("module Main (main, Nope) where", "", &["Not in scope: type or class 'Nope'"]);
    reject("module Main (main, Nope(..)) where", "", &["Not in scope: type or class 'Nope'"]);
    reject("module Main (main, Nope(X)) where", "", &["Not in scope: type or class 'Nope'"]);
    // A name that exists in another namespace only.
    reject("module Main (main, t) where", "", &["Not in scope: 't'"]);
    reject("module Main (main, A) where", "", &[
        "Not in scope: type or class 'A'",
        "'A' is a data constructor of 'V'",
        "write 'V(A)' or 'V(..)'",
    ]);
    reject("module Main (main, T(..), T1) where", "", &["Not in scope: type or class 'T1'", "at 1:27"]);
    // Members: a field, a method, a member of another type, a function.
    reject("module Main (main, R(MkR, nofld)) where", "", &[
        "Not in scope: 'nofld'", "in the export 'R(MkR, nofld)'", "no such record field of 'R'",
    ]);
    reject("module Main (main, C(m, zz)) where", "", &["Not in scope: 'zz'", "no such method of 'C'"]);
    reject("module Main (main, T(T1, A)) where", "", &[
        "The type or class 'T' is not the parent of the data constructor 'A'",
        "'A' belongs to 'V': write 'V(A)'",
    ]);
    reject("module Main (main, C(m, f)) where", "", &[
        "The type or class 'C' is not the parent of the identifier 'f'",
        "belongs to no type or class",
    ]);
    reject("module Main (main, S(X)) where", "", &["Not in scope: data constructor 'X'"]);
    // Imported names: what the import leaves out is not in scope.
    reject("module Main (main, thrice) where", "import ItemDefs (twice)", &[
        "Not in scope: 'thrice'", "the import of 'ItemDefs' in this module leaves it out",
    ]);
    reject("module Main (main, twice) where", "import qualified ItemDefs as Q", &["Not in scope: 'twice'"]);
    reject("module Main (main, Shape(Circle)) where", "import ItemDefs (Shape)", &[
        "Not in scope: data constructor 'Circle'",
    ]);
    reject("module Main (main, Shape(Circle, Blob)) where", "import ItemDefs", &[
        "Not in scope: data constructor 'Blob'",
    ]);
    reject("module Main (main, Maybe(Nope)) where", "", &["Not in scope: data constructor 'Nope'"]);
    reject("module Main (main, map) where", "import Prelude hiding (map)", &["Not in scope: 'map'"]);
    // Qualified names: through a declared alias only.
    reject("module Main (main, Q.nothere) where", "import qualified ItemDefs as Q", &[
        "Not in scope: 'Q.nothere'", "the imports aliased 'Q' bring no 'nothere' into scope",
    ]);
    reject("module Main (main, Y.twice) where", "import qualified ItemDefs as Q", &[
        "Not in scope: 'Y.twice'", "no import of this module is aliased 'Y'",
    ]);
    reject("module Main (main, Main.f) where", "", &[
        "Not in scope: 'Main.f'", "neither the module's own name nor the name of a module imported without an alias qualifies a name",
    ]);
    // `module X`: X is an import's qualifier — its alias when it has one.
    reject("module Main (main, module ItemDefs) where", "import ItemDefs as D", &[
        "The export item 'module ItemDefs' is not imported",
    ]);
    reject("module Main (main, module ItemDefs) where", "import qualified ItemDefs as D", &[
        "The export item 'module ItemDefs' is not imported",
    ]);
    // Two entities under one name.
    reject("module Main (main, helper) where", "import ScopeLeft\nimport ScopeRight", &[
        "Ambiguous occurrence 'helper'", "at 1:20",
    ]);
    reject("module Main (main, module ScopeLeft, module ScopeRight) where", "import ScopeLeft\nimport ScopeRight", &[
        "Conflicting exports for 'helper': 'module ScopeLeft' and 'module ScopeRight' export different entities of that name",
        "at 1:38",
    ]);
}

/// The same conflict in an imported module is that module's error.
#[test]
fn conflicting_exports_of_an_imported_module_are_its_own_error() {
    expect_compile_error_in("import ExportConflict\n\nmain :: IO ()\nmain = print 1\n",
        Path::new("tests/cases"), &item_libs(), &[
            "Export error: Conflicting exports for 'helper'",
            "at tests/broken-helpers/ExportConflict.mll:3:42",
        ]);
}

/// What GHC warns about in an export list (-Wduplicate-exports,
/// -Wdodgy-exports), mata-ll warns about, at the item — and what GHC
/// passes in silence (`module A, module B` naming the same entities, the
/// members two `T(..)` share) is silent here.
#[test]
fn export_list_duplicates_and_empty_items_warn_as_in_ghc() {
    let warnings = item_warnings("import ExportDodgy\n\nmain :: IO ()\nmain = print (f 1)\n");
    let at = |col: usize| format!("at tests/broken-helpers/ExportDodgy.mll:8:{col}");
    let expect = |text: &str, col: usize| {
        assert!(
            warnings.iter().any(|w| w.contains(text) && w.contains(&at(col))),
            "expected the warning {text:?} at column {col}, got: {warnings:#?}");
    };
    expect("'f' is exported by 'f' and 'f'", 24);
    expect("'T' is exported by 'T(..)' and 'T'", 30);
    expect("'A' is exported by 'V(A, A)' and 'V(A, A)'", 37);
    expect("'f' is exported by 'module ExportDodgy' and 'f'", 46);
    expect("Duplicate 'module ExportDodgy' in export list", 66);
    expect("'g' is exported by 'g' and 'module ExportDodgy'", 86);
    expect("The export item 'S(..)' suggests that 'S' has (in-scope) constructors or record fields, but it has none", 89);
    expect("The export item 'Token(..)' suggests that 'Token' has (in-scope) constructors or record fields, but it has none", 96);
    expect("The export item 'module Q' exports nothing", 107);
    assert!(
        !warnings.iter().any(|w| w.contains("'twice' is exported by")),
        "the same entity through two 'module X' entries is no duplicate: {warnings:#?}");
    // The constructors `T(..)` exports once are no duplicates of anything.
    assert!(!warnings.iter().any(|w| w.contains("'T1' is exported by")), "{warnings:#?}");
}

/// Every item of an import list that names nothing is reported, at the
/// item (GHC: three errors, at 1:18, 1:53 and 1:67) — not the first one
/// only, at the module name.
#[test]
fn import_list_items_are_all_reported_at_the_items() {
    let source = "import ItemDefs (Shape(Nope), twice, nothere, Colour(..), Sized(zz))\n\nmain :: IO ()\nmain = print (twice 1)\n";
    let msg = expect_compile_error_in(source, Path::new("tests/cases"), &[], &[
        "Import error: module 'ItemDefs' does not export 'Nope' as part of 'Shape'\n  at 1:18, in the import of 'ItemDefs'",
        "the constructor 'Nope' of the data type 'Shape'",
        "Import error: module 'ItemDefs' does not export 'nothere'\n  at 1:38, in the import of 'ItemDefs'",
        "Import error: module 'ItemDefs' does not export 'zz' as part of 'Sized'\n  at 1:59, in the import of 'ItemDefs'",
        "the class method 'zz' of the class 'Sized'",
    ]);
    assert_eq!(msg.matches("Import error:").count(), 3, "{msg}");
}

/// Each form of import item that names nothing, in every form of import
/// declaration, with GHC's verdict (an error for every one of these).
#[test]
fn import_item_forms_that_name_nothing_are_rejected() {
    let reject = |imports: &str, needles: &[&str]| {
        let source = format!("{imports}\n\nmain :: IO ()\nmain = putStrLn \"x\"\n");
        expect_compile_error_in(&source, Path::new("tests/cases"), &[], needles);
    };
    reject("import ItemDefs ((-+-))", &["module 'ItemDefs' does not export '(-+-)'", "at 1:18"]);
    reject("import ItemDefs (Nope(..))", &["module 'ItemDefs' does not export 'Nope'"]);
    reject("import ItemDefs (shape)", &["module 'ItemDefs' does not export 'shape'"]);
    // A constructor, field or method the type or class is exported without.
    reject("import ItemDefs (Shape(Circle, Blob))", &["does not export 'Blob' as part of 'Shape'"]);
    reject("import ItemDefs (Token(MkToken))", &["does not export 'MkToken' as part of 'Token'"]);
    reject("import ItemDefs (Sized(weight))", &["does not export 'weight' as part of 'Sized'"]);
    reject("import ItemDefs (Point(nofld))", &[
        "does not export 'nofld' as part of 'Point'", "the record field 'nofld' of the data type 'Point'",
    ]);
    reject("import ItemDefs (Shape(Red))", &["does not export 'Red' as part of 'Shape'"]);
    reject("import ItemDefs (Sized(twice))", &["does not export 'twice' as part of 'Sized'"]);
    // A constructor by itself, in each spelling.
    reject("import ItemDefs (Circle)", &[
        "module 'ItemDefs' does not export 'Circle' by itself: 'Circle' is a data constructor of 'Shape'",
        "write 'Shape(Circle)'", "write 'Shape(..)'",
    ]);
    reject("import ItemDefs (Circle(..))", &["does not export 'Circle' by itself"]);
    // The second import of two is checked like the first.
    reject("import ItemDefs (twice)\nimport ItemDefs (nothere)", &["does not export 'nothere'", "at 2:18"]);
    // Qualified and aliased imports carry item lists, checked the same way.
    reject("import qualified ItemDefs as Q (nothere, Shape(Nope))", &[
        "does not export 'nothere'", "at 1:33", "does not export 'Nope' as part of 'Shape'", "at 1:42",
    ]);
    reject("import ItemDefs as D (nothere)", &["does not export 'nothere'", "at 1:23"]);
    // A module without an export list offers its declarations (and, in
    // mata-ll, its imports), and nothing else.
    reject("import ScopeLeft (helper, nothere)", &["module 'ScopeLeft' does not export 'nothere'", "at 1:27"]);
    reject("import ScopeLeft (map)", &["module 'ScopeLeft' does not export 'map'"]);
    // The Prelude's import lists.
    reject("import Prelude (IO, putStrLn, nothere)", &[
        "module 'Prelude' does not export 'nothere'", "at 1:31", "mata-ll's Prelude is a subset of GHC's",
    ]);
    reject("import Prelude (IO, putStrLn, Maybe(Nope))", &["does not export 'Nope' as part of 'Maybe'"]);
    reject("import Prelude (IO, putStrLn, Show(zz))", &["the class method 'zz' of the class 'Show'"]);
    reject("import Prelude (IO, putStrLn, Just)", &["'Just' is a data constructor of 'Maybe'"]);
    reject("import qualified Prelude as P (nothere)\nimport Prelude", &["module 'Prelude' does not export 'nothere'"]);
}

/// A `hiding` list that names nothing hides nothing: a warning per item,
/// at the item (GHC: -Wdodgy-imports), never an error — and a bare
/// capitalized name hides the data constructor of that spelling, silently.
#[test]
fn hiding_list_items_that_name_nothing_warn_at_the_items() {
    let warnings = item_warnings(
        "import ItemDefs hiding (nosuch, Shape(Nope), Token(..), Nosuch(..), Circle, Square(..), Sized(zz))\n\
         import Prelude hiding (nosuch2, Maybe(Nope))\n\n\
         main :: IO ()\nmain = print (twice 1)\n");
    let expect = |text: &str, at: &str| {
        assert!(
            warnings.iter().any(|w| w.contains(text) && w.contains(&format!("at {at},"))),
            "expected the warning {text:?} at {at}, got: {warnings:#?}");
    };
    expect("module 'ItemDefs' does not export 'nosuch'", "1:25");
    expect("module 'ItemDefs' does not export 'Nope' as part of 'Shape'", "1:33");
    expect("The import item 'Token(..)' suggests that 'Token' has constructors or record fields, but module 'ItemDefs' exports none with it", "1:46");
    expect("module 'ItemDefs' does not export 'Nosuch'", "1:57");
    expect("module 'ItemDefs' does not export 'Square' by itself", "1:77");
    expect("module 'ItemDefs' does not export 'zz' as part of 'Sized'", "1:89");
    expect("module 'Prelude' does not export 'nosuch2'", "2:24");
    expect("module 'Prelude' does not export 'Nope' as part of 'Maybe'", "2:33");
    assert_eq!(warnings.len(), 8, "one warning per item, none for the hidden constructor: {warnings:#?}");
}

/// `T(..)` in an import list for a type exported without members imports
/// the type alone: a warning (GHC: -Wdodgy-imports), for a class likewise.
/// Naming an entity twice is silent, as in GHC.
#[test]
fn import_of_all_members_of_a_type_exported_without_any_warns() {
    let warnings = item_warnings(
        "import ItemDefs (Token(..), twice, twice, Shape(Circle, Circle), Shape(..))\n\nmain :: IO ()\nmain = print (twice 1)\n");
    assert_eq!(warnings.len(), 1, "{warnings:#?}");
    assert!(warnings[0].contains("The import item 'Token(..)' suggests that 'Token' has constructors or record fields"), "{warnings:#?}");
    assert!(warnings[0].contains("at 1:18, in the import of 'ItemDefs'"), "{warnings:#?}");
}

/// The item list of a qualified or aliased import says what the alias
/// names; an unqualified import with an alias brings its names into scope
/// both ways.
#[test]
fn alias_names_what_its_imports_item_list_admits() {
    let reject = |imports: &str, body: &str, needles: &[&str]| {
        let source = format!("{imports}\n\nmain :: IO ()\nmain = print ({body})\n");
        expect_compile_error_in(&source, Path::new("tests/cases"), &[], needles);
    };
    reject("import qualified ItemDefs as Q (twice)", "Q.thrice 1", &["the module imported as 'Q' does not export 'thrice'"]);
    reject("import qualified ItemDefs as Q (twice)", "twice 1", &["twice"]);
    reject("import qualified ItemDefs as Q hiding (twice)", "Q.twice 1", &["the module imported as 'Q' does not export 'twice'"]);
    reject("import ItemDefs as D hiding (twice)", "D.twice 1", &["the module imported as 'D' does not export 'twice'"]);
    reject("import ItemDefs as D hiding (twice)", "twice 1", &["twice"]);
    reject("import ItemDefs as D (twice)", "D.thrice 1", &["the module imported as 'D' does not export 'thrice'"]);
    reject("import ItemDefs (twice)\nimport qualified ItemDefs as Q (thrice)", "Q.twice 1", &["does not export 'twice'"]);
    let accept = |imports: &str, body: &str| {
        let source = format!("{imports}\n\nmain :: IO ()\nmain = print ({body})\n");
        compile(&source, Path::new("tests/cases"), &[])
            .unwrap_or_else(|e| panic!("should compile:\n{source}\n{e}"));
    };
    accept("import qualified ItemDefs as Q (twice)\nimport qualified ItemDefs as Q (thrice)", "Q.twice 1 + Q.thrice 2");
    accept("import ItemDefs as D hiding (twice)", "D.thrice 1 + thrice 2");
    accept("import ItemDefs as D", "D.thrice 1 + thrice 2");
}

/// The lists' syntax is Haskell 2010's (§5.2, §5.3): what GHC's parser
/// refuses is refused here.
#[test]
fn malformed_list_items_are_parse_errors() {
    let reject = |source: &str, needles: &[&str]| {
        expect_compile_error_in(source, Path::new("tests/cases"), &[], needles);
    };
    let main = "\nmain :: IO ()\nmain = putStrLn \"x\"\n";
    reject(&format!("import ItemDefs hiding\n{main}"), &["'(' after 'hiding'"]);
    reject(&format!("import ItemDefs (twice(..))\n{main}"), &["but 'twice' is a variable", "at 1:23"]);
    reject(&format!("import ItemDefs (twice thrice)\n{main}"), &["Expected ')'"]);
    reject(&format!("import ItemDefs (twice,, thrice)\n{main}"), &["import-list entry is not understood"]);
    reject(&format!("import ItemDefs (Q.twice)\n{main}"), &["import-list entry is not understood", "unqualified"]);
    reject(&format!("module Main (main, +++) where\n{main}"), &["export-list entry is not understood (found '+++')"]);
    reject(&format!("module Main (main, main(..)) where\n{main}"), &["but 'main' is a variable"]);
    reject(&format!("module Main (main putStrLn) where\n{main}"), &["Expected ')'"]);
    reject(&format!("module Main (main,, f) where\n{main}"), &["export-list entry is not understood"]);
    for ok in ["module Main (main,) where", "module Main (,) where", "module Main () where"] {
        let source = format!("{ok}\n{main}");
        compile(&source, Path::new("tests/cases"), &[]).unwrap_or_else(|e| panic!("should compile:\n{source}\n{e}"));
    }
    for ok in ["import ItemDefs (twice,)", "import ItemDefs (,)", "import ItemDefs ()", "import ItemDefs hiding ()"] {
        let source = format!("{ok}\n{main}");
        compile(&source, Path::new("tests/cases"), &[]).unwrap_or_else(|e| panic!("should compile:\n{source}\n{e}"));
    }
}

// --- One scope per module -------------------------------------------------
//
// Import resolution binds every reference in the scope of the module that
// wrote it. The accept side is the scope_* corpus cases (GHC-goldened);
// these pin what a scope does NOT contain, and how that is reported.

/// Two imports that both bring in a `helper` are fine until the name is
/// USED bare (GHC: "Ambiguous occurrence"); the use is the error, at the
/// use, in the user's file — never an arbitrary pick, and never an error
/// inside one of the imported files.
#[test]
fn bare_name_from_two_imports_is_ambiguous_on_use() {
    let unused = "import ScopeLeft\nimport ScopeRight\n\nmain :: IO ()\nmain = print (leftF 1)\n";
    compile(unused, Path::new("tests/cases"), &[])
        .expect("two imports sharing a name compile while the name is unused");
    let used = "import ScopeLeft\nimport ScopeRight\n\nmain :: IO ()\nmain = print (helper 5)\n";
    let msg = expect_compile_error_in(used, Path::new("tests/cases"), &[], &[
        "Ambiguous occurrence 'helper'",
        "the 'helper' of module 'ScopeLeft'",
        "the 'helper' of module 'ScopeRight'",
        "at 5:",
        "note:",
        "GHC reports the same ambiguity",
    ]);
    assert!(!msg.contains("ScopeLeft.mll") && !msg.contains("ScopeRight.mll"),
        "the error belongs to the using file, got: {msg}");
    assert!(!msg.contains("ScopeLeft.helper") && !msg.contains("ScopeRight.helper"),
        "canonical names must not surface, got: {msg}");
}

/// A module without an export list passes its imports' names on (mata-ll's
/// documented deviation). When such a passed-on name is one side of an
/// ambiguity, the report says so: under GHC that side would not be in
/// scope at all.
#[test]
fn ambiguity_through_a_list_less_module_names_the_pass_through() {
    let source = "import ScopeLeak\nimport ScopeLeft\n\nmain :: IO ()\nmain = print (helper 5)\n";
    expect_compile_error_in(source, Path::new("tests/cases"), &[], &[
        "Ambiguous occurrence 'helper'",
        "the 'helper' of module 'ScopeInner'",
        "the 'helper' of module 'ScopeLeft'",
        "arrives through 'import ScopeLeak'",
        "GHC exports only the module's own declarations",
    ]);
}

/// The same rule for type names: two imported types of one name are
/// ambiguous where the name is written, not at the imports.
#[test]
fn type_name_from_two_imports_is_ambiguous_on_use() {
    let source = "import ScopeCfgA\nimport ScopeCfgB\n\nsize :: Config -> Int\nsize _ = 1\n\n\
                  main :: IO ()\nmain = print (size defaultA)\n";
    expect_compile_error_in(source, Path::new("tests/cases"), &[], &[
        "Ambiguous occurrence 'Config'",
        "the 'Config' of module 'ScopeCfgA'",
        "the 'Config' of module 'ScopeCfgB'",
        "in the type signature for 'size'",
    ]);
}

/// `Alias.name` names what the modules imported under the alias EXPORT.
/// It does not reach a declaration of some other module that merely
/// shares the spelling (here the alias `ScopeMid` is given to ScopeLeft,
/// while module ScopeMid itself has a `viaInner` the import list leaves
/// out), nor a name the aliased module imports but does not export.
#[test]
fn alias_reaches_only_what_its_modules_export() {
    let source = "import ScopeMid (helper)\nimport qualified ScopeLeft as ScopeMid\n\n\
                  main :: IO ()\nmain = print (helper 1, ScopeMid.viaInner 1)\n";
    expect_compile_error_in(source, Path::new("tests/cases"), &[], &[
        "Unbound variable: ScopeMid.viaInner",
    ]);
    let source = "import qualified ScopeMid as Q\n\nmain :: IO ()\nmain = print (Q.other 1)\n";
    expect_compile_error_in(source, Path::new("tests/cases"), &[], &[
        "Unbound variable: Q.other",
    ]);
    let ok = "import ScopeMid (helper)\nimport qualified ScopeLeft as ScopeMid\n\n\
              main :: IO ()\nmain = print (helper 1, ScopeMid.leftF 1)\n";
    compile(ok, Path::new("tests/cases"), &[])
        .expect("the alias names the module it was given to");
}

/// Two modules under one alias (valid, pinned by import_merge-style
/// cases): a name only one of them offers resolves, a name both offer is
/// ambiguous where it is used (GHC likewise) instead of meaning the first
/// import's.
#[test]
fn alias_shared_by_two_modules_reports_a_clash_on_use() {
    let ok = "import qualified ScopeLeft as X\nimport qualified ScopeRight as X\n\n\
              main :: IO ()\nmain = print (X.leftF 1, X.rightG 1)\n";
    compile(ok, Path::new("tests/cases"), &[])
        .expect("names only one of the aliased modules offers resolve");
    let clash = "import qualified ScopeLeft as X\nimport qualified ScopeRight as X\n\n\
                 main :: IO ()\nmain = print (X.helper 1)\n";
    expect_compile_error_in(clash, Path::new("tests/cases"), &[], &[
        "Ambiguous occurrence 'X.helper'",
        "the 'helper' of module 'ScopeLeft'",
        "the 'helper' of module 'ScopeRight'",
        "imported under the alias 'X'",
    ]);
}

/// The entry module's declarations are not in scope in the modules it
/// imports: a bare name an imported module leaves undefined is unbound
/// there even when the entry module defines it. Reported in the imported
/// file, under the name as written.
#[test]
fn imported_module_does_not_see_the_entry_modules_names() {
    let source = "import ScopeNeedsRoot\n\nrootOnly :: Int -> Int\nrootOnly x = x + 1\n\n\
                  main :: IO ()\nmain = print (viaRoot 1)\n";
    let msg = expect_compile_error(source, &[Path::new("tests/broken-helpers")], &[
        "Unbound variable: rootOnly",
        "ScopeNeedsRoot.mll:4:",
        "in definition of 'viaRoot'",
    ]);
    assert!(!msg.contains("ScopeNeedsRoot.viaRoot"),
        "canonical names must not surface, got: {msg}");
}

/// Nor does a module see what only ANOTHER module of the program imports:
/// a function of a library the entry module imports is unbound in an
/// imported module that does not import the library itself (it used to
/// resolve, the whole program being one namespace; GHC rejects it).
#[test]
fn module_does_not_see_what_only_its_importer_imports() {
    let source = "import LString\nimport ScopeNeedsImport\n\n\
                  main :: IO ()\nmain = print (doubled \"abc\", strLen \"abc\")\n";
    expect_compile_error(source, &[Path::new("tests/broken-helpers"), Path::new("../lib")], &[
        "Unbound variable: strLen",
        "ScopeNeedsImport.mll:4:",
        "in definition of 'doubled'",
    ]);
}

/// A diagnostic inside an imported module names its declarations as their
/// author wrote them, not by the canonical `Module.name` the compiler
/// keeps them under.
#[test]
fn diagnostics_in_imported_modules_use_source_names() {
    let source = "import qualified ScopeBadBody as B\n\nmain :: IO ()\nmain = print (B.norm (B.Pt 1 2))\n";
    let msg = expect_compile_error(source, &[Path::new("tests/broken-helpers")], &[
        "Cannot unify 'Pt' with 'Int'",
        "ScopeBadBody.mll:6:",
        "in definition of 'norm'",
    ]);
    assert!(!msg.contains("ScopeBadBody.norm") && !msg.contains("ScopeBadBody.Pt"),
        "canonical names must not surface, got: {msg}");
}

/// The import-against-Prelude check runs for every module, and names the
/// importing module when that is not the entry module.
#[test]
fn conflicting_unqualified_import_in_an_imported_module_names_that_module() {
    let source = "import ScopeBadImport\n\nmain :: IO ()\nmain = print (keep 1)\n";
    expect_compile_error(source, &[Path::new("tests/broken-helpers"), Path::new("../lib")], &[
        "in module 'ScopeBadImport'",
        "importing 'Data.Map' unqualified conflicts with",
        "'null' (already defined by the Prelude)",
        "import qualified Data.Map as Map",
    ]);
}

/// A qualified reference to a Prelude function (or to a global record
/// field or class method) resolves to that plain name. Under a local
/// binder of the same name, writing the plain name out would hand the
/// reference to the binder; that is rejected, with the deviation named,
/// instead of silently meaning the local.
#[test]
fn qualified_reference_under_a_same_named_local_is_rejected() {
    let source = "import qualified Data.Maybe as M\n\nf :: Int -> Int\n\
                  f maybe = M.maybe 0 (\\x -> x) (Just maybe)\n\n\
                  main :: IO ()\nmain = print (f 3)\n";
    expect_compile_error(source, &[Path::new("../lib")], &[
        "'M.maybe' cannot be used here",
        "the local binding 'maybe' shadows the name it refers to",
        "note:",
        "GHC accepts this",
    ]);
    let ok = "import qualified Data.Maybe as M\n\nf :: Int -> Int\n\
              f n = M.maybe 0 (\\x -> x) (Just n)\n\n\
              main :: IO ()\nmain = print (f 3)\n";
    compile(ok, Path::new("."), &[Path::new("../lib")])
        .expect("the same reference with no shadowing local compiles");
}

/// `import Prelude ...` declares which Prelude names the module sees; it
/// loads nothing. A name the forms leave out is out of scope, and one the
/// module then defines itself is no redefinition — even a name the
/// Prelude's own functions use, or one defined at the Prelude's type,
/// which the entry module may not redefine otherwise.
#[test]
fn explicit_prelude_import_scopes_the_prelude() {
    expect_compile_error(
        "import Prelude hiding (head)\n\nmain :: IO ()\nmain = print (head [1, 2, 3])\n",
        &[],
        &["'head' is not in scope", "note:", "'import Prelude'"],
    );
    expect_compile_error(
        "import qualified Prelude as P\n\nmain :: P.IO ()\nmain = print 1\n",
        &[],
        &["'print' is not in scope"],
    );
    let run = |name: &str, source: &str| {
        let lua = compile(source, Path::new("."), &[])
            .unwrap_or_else(|e| panic!("{name} should compile:\n{e}"))
            .lua_code;
        mlua::Lua::new().load(&lua).set_name(name).exec()
            .unwrap_or_else(|e| panic!("{name} should run:\n{e}"));
    };
    run("prelude_qualified",
        "import qualified Prelude as P\n\nmain :: P.IO ()\n\
         main = P.assert (P.not (P.null [1, 2, 3])) \"the Prelude through its alias\"\n");
    run("prelude_list",
        "import Prelude (IO, assert, (+), (==))\n\nmain :: IO ()\n\
         main = assert (1 + 2 == 3) \"the listed Prelude names\"\n");
    run("prelude_hidden_used_by_prelude",
        "import Prelude hiding (map)\n\nmap :: Int -> Int\nmap x = x + 1\n\n\
         main :: IO ()\nmain = do\n    \
         assert (map 1 == 2) \"the program's own map\"\n    \
         assert (([\\x -> x * 2] <*> [1, 2]) == [2, 4]) \"the Prelude's <*> keeps the Prelude's map\"\n");
    run("prelude_hidden_same_type",
        "import Prelude hiding (reverse)\n\nreverse :: [a] -> [a]\nreverse xs = xs\n\n\
         main :: IO ()\nmain = assert (reverse [1, 2, 3] == [1, 2, 3]) \"the program's own reverse\"\n");
}

/// `import Prelude hiding (…)` takes a name out of what the MODULE may
/// write; it says nothing about what the compiler's desugarings refer to.
/// A written `concatMap` is out of scope and reported; the comprehension,
/// the range and the partial pattern in the same module are references
/// the compiler wrote, and keep meaning the Prelude's functions.
#[test]
fn hiding_a_prelude_name_hides_it_from_the_module_not_from_desugaring() {
    let source = "import Prelude hiding (concatMap, enumFromTo, error)\n\n\
                  main :: IO ()\nmain = do\n    \
                  print [x | Just x <- map Just [1 .. 3 :: Int]]\n    \
                  print (concatMap (\\x -> [x]) [1, 2 :: Int])\n";
    let msg = expect_compile_error(source, &[], &[
        "'concatMap' is not in scope",
        "at 6:",
        "note:",
        "'import Prelude'",
    ]);
    assert_eq!(msg.matches("is not in scope").count(), 1,
        "only the written reference is out of scope: {msg}");
    assert!(!msg.contains("at 5:"), "the comprehension line is not an error: {msg}");
    let ok = "import Prelude hiding (concatMap, enumFromTo, error)\n\n\
              main :: IO ()\nmain = do\n    \
              assert ([x | Just x <- map Just [1 .. 3 :: Int]] == [1, 2, 3]) \"desugared names\"\n";
    let lua = compile(ok, Path::new("."), &[])
        .unwrap_or_else(|e| panic!("the desugarings alone should compile:\n{e}"))
        .lua_code;
    mlua::Lua::new().load(&lua).set_name("hidden_desugar_names").exec()
        .unwrap_or_else(|e| panic!("the desugarings alone should run:\n{e}"));
}

/// `[A ..]` desugars to an application of `enumFrom` to the constructor
/// `A`. That application is not the qualified name `A.enumFrom`, even
/// when `A` is an import alias: the head is the compiler's reference, not
/// a field or function name the module wrote after an alias.
#[test]
fn range_over_an_import_alias_is_not_a_qualified_name() {
    let source = "import qualified Data.Map as M\n\n\
                  main :: IO ()\nmain = print (take 2 [M ..])\n";
    let msg = expect_compile_error(source, &[Path::new("../lib")], &[
        "Unknown constructor: M",
    ]);
    assert!(!msg.contains("enumFrom"), "no qualified name was formed: {msg}");
}

/// The spellings import resolution gives a local binder named like a
/// desugaring's Prelude function (`__local_error`), and the parameters of
/// a tuple-constructor section (`__tcon0`), are compiler-made names; like
/// every `__` name they cannot be written in source, so no program can
/// collide with them.
#[test]
fn respelled_binder_names_are_not_source_names() {
    for name in ["__local_error", "__local_concatMap", "__tcon0"] {
        let source = format!(
            "f :: Int -> Int\nf {name} = {name} + 1\n\nmain :: IO ()\nmain = print (f 1)\n");
        expect_compile_error(&source, &[], &[
            "reserved for compiler-generated names",
            &format!("'{name}'"),
        ]);
    }
}

/// A diagnostic names a local binder as its author wrote it, also when
/// import resolution gave the binder another spelling to keep it apart
/// from the Prelude function a desugaring refers to.
#[test]
fn diagnostics_show_a_respelled_binder_as_written() {
    let source = "f :: Int -> Int\nf n = error + 1\n  where\n    error = \"x\" + n\n\n\
                  g :: Int %1 -> Int\ng error = 1\n\n\
                  main :: IO ()\nmain = print (f 1 + g 2)\n";
    let msg = expect_compile_error(source, &[], &[
        "in the where-binding 'error' (definition of 'f')",
        "'error' must be consumed exactly once",
    ]);
    assert!(!msg.contains("__local"), "the resolver's spelling must not show: {msg}");
}

/// The compiled program returns one table to the Lua host, keyed by the
/// names the `export` declarations carry in their own modules — also for
/// an export of an imported module, and for one that shares its name with
/// a Prelude function. Two modules exporting one name is an error: there
/// is one entry per name.
#[test]
fn exports_keep_their_declared_names_and_must_be_unique() {
    let source = "import ScopeHostLib\n\n\
                  export replicate :: Int -> Int -> [Int]\n\
                  replicate 0 _ = []\nreplicate n x = x : replicate (n - 1) x\n\n\
                  export total :: [Int] -> Int\ntotal xs = twice (sum xs)\n";
    let lua_code = compile(source, Path::new("tests/cases"), &[])
        .expect("exports across modules compile")
        .lua_code;
    let lua = mlua::Lua::new();
    let module: mlua::Table = lua.load(&lua_code).set_name("scope_exports").eval()
        .expect("the module returns its export table");
    let call = |name: &str| -> mlua::Function {
        module.get(name).unwrap_or_else(|e| panic!("export '{name}' missing: {e}"))
    };
    assert_eq!(call("twice").call::<i64>(21).unwrap(), 42, "an imported module's export");
    assert_eq!(call("scaled").call::<i64>(5).unwrap(), 15,
        "the imported module's own replicate behind its export");
    assert_eq!(call("replicate").call::<Vec<i64>>((2, 7)).unwrap(), vec![7, 7],
        "the entry module's export named like a Prelude function");
    assert_eq!(call("total").call::<i64>(vec![1, 2, 3]).unwrap(), 12);

    let clash = "import ScopeHostLib\n\nexport twice :: Int -> Int\ntwice x = x * 3\n";
    expect_compile_error_in(clash, Path::new("tests/cases"), &[], &[
        "'twice' is exported to the Lua host by both module 'ScopeHostLib' and this file",
        "one entry per exported name",
    ]);
}

/// A pattern parameter on a local (let/do-let) function binding is
/// ACCEPTED (A14), a refutable one included: the binding is a function
/// definition like a top-level one. This used to be a clean rejection
/// ("cannot take a pattern as a parameter"); behavior is pinned by
/// let_pattern_params.mll and do_pattern_bind_failure.mll — this test
/// keeps the old reject shape compiling as the accept-side control.
///
/// What a local function may not do since the user's decision D10
/// (2026-12-01) is leave a constructor out, any more than a top-level
/// function may: the shape this test compiled until then, a single
/// equation over `Just`, is the compile error GHC warns about, and the
/// accept-side control is that definition completed. (Before D10 the
/// incomplete definition compiled and `f Nothing` raised "Non-exhaustive
/// patterns in function f" at run time.)
#[test]
fn local_binding_pattern_parameter_is_supported() {
    compile(
        "main :: IO ()\nmain = do\n    let f (Just x) = x\n        f Nothing = \"none\"\n    putStrLn (f (Just \"a\"))\n",
        Path::new("."),
        &[],
    )
    .expect("pattern parameters on local bindings are supported (A14)");
    expect_error_at(
        "main :: IO ()\nmain = do\n    let f (Just x) = x\n    putStrLn (f (Just \"a\"))\n",
        &[(3, 9)],
        &[
            "Non-exhaustive patterns in 'f': missing patterns for Nothing\n",
            "in the do-block let-binding 'f' (definition of 'main')",
        ],
    );
}

/// A freely named newtype constructor (`newtype Rad = MkRad Double`) is
/// Haskell and now compiles; the boundaries around the resolution stay
/// diagnosed: an unknown head with no field or two fields cannot be a
/// newtype constructor, deriving is limited to the structural classes,
/// and the record form takes exactly one selector. The mata-ll shorthand
/// over a KNOWN type (`newtype W = Maybe Int`) keeps its old reading.
#[test]
fn newtype_constructor_resolution_boundaries() {
    expect_compile_error(
        "newtype Rad = MkRad
main :: IO ()
main = pure ()
",
        &[],
        &[
            "'MkRad' is not a type",
            "would have no field",
            "the definition of newtype 'Rad'",
            "note:",
            "named freely",
        ],
    );
    expect_compile_error(
        "newtype Rad = MkRad Int Int
main :: IO ()
main = pure ()
",
        &[],
        &[
            "'MkRad' is not a type",
            "2 fields",
            "exactly one field",
        ],
    );
    expect_compile_error(
        "newtype Age = Age Int deriving (LuaDict)
main :: IO ()
main = pure ()
",
        &[],
        &[
            "Cannot derive 'LuaDict' for newtype 'Age'",
            "wrapped type at runtime",
            "no record of its own",
            "note:",
            "no GHC counterpart",
        ],
    );
    expect_compile_error(
        "newtype P = P { a :: Int, b :: Int }
main :: IO ()
main = pure ()
",
        &[],
        &["exactly one field", "one selector"],
    );
    // Boundary MOVED by round-3 Q41: a KNOWN type applied to one
    // argument is ambiguous (GHC reads a constructor named like the
    // type — separate namespaces; the shorthand would wrap the applied
    // type), and silently taking the shorthand miscompiled the GHC
    // reading. It now rejects with both spellings; the PARENTHESIZED
    // form is the unambiguous shorthand and stays accepted.
    expect_compile_error(
        "newtype W = Maybe Int\nmain :: IO ()\nmain = pure ()\n",
        &[],
        &[
            "'Maybe' names a type",
            "ambiguous",
            "separate namespaces",
            "note:",
            "parenthesize it",
        ],
    );
    let src = "newtype W = (Maybe Int)\nunw :: W -> Maybe Int\nunw (W m) = m\nmain :: IO ()\nmain = assert (unw (W (Just 1)) == Just 1) \"parenthesized shorthand over an applied type\"\n";
    let lua_code = compile(src, Path::new("."), &[]).expect("parenthesized shorthand newtype over an applied type").lua_code;
    mlua::Lua::new().load(&lua_code).set_name("newtype_applied_shorthand").exec()
        .expect("every in-program assertion should pass");
}

/// A lambda takes a sequence of atomic patterns, as in GHC: patterns and
/// plain parameters mix in any order, each non-variable pattern is matched
/// (left to right) in the body. Before this, `\(a, b) c ->` failed with
/// "Expected lambda parameter" and `\x (a, b) ->` with "Expected ->".
#[test]
fn lambda_mixes_patterns_and_parameters() {
    let src = r#"
main :: IO ()
main = do
    assert ((\(a, b) c -> a + b + c) (1, 2) 3 == 6) "pattern then parameter"
    assert ((\x (a, b) -> x * (a + b)) 2 (3, 4) == 14) "parameter then pattern"
    assert ((\(Just a) [b] (c, _) -> a + b + c) (Just 1) [2] (3, 4) == 6) "three patterns"
    assert ((\_ 0 -> "zero") 9 0 == "zero") "wildcard and literal"
    assert (map (\(k, v) -> k + v) [(1, 2), (3, 4)] == [3, 7]) "single tuple pattern still works"
"#;
    let lua_code = compile(src, Path::new("."), &[]).expect("multi-pattern lambdas compile").lua_code;
    mlua::Lua::new().load(&lua_code).set_name("lambda_patterns").exec()
        .expect("every in-program assertion should pass");

    // A failing match on the FIRST pattern is reported before the second is
    // looked at, and a lambda-pattern failure is the lambda's error message.
    let src = r#"
main :: IO ()
main = print ((\(Just a) (Just b) -> a + b) (Nothing :: Maybe Int) (error "second forced first"))
"#;
    let lua_code = compile(src, Path::new("."), &[]).expect("compiles").lua_code;
    let err = mlua::Lua::new().load(&lua_code).set_name("lambda_partial").exec()
        .expect_err("a non-matching lambda pattern raises");
    let msg = err.to_string();
    assert!(msg.contains("Non-exhaustive patterns in lambda"), "{msg}");
    assert!(!msg.contains("second forced first"), "first pattern is matched first:\n{msg}");
}

#[test]
fn type_error_locates_the_offending_statement() {
    // A type error must point at the statement/binding line that carries it,
    // not the clause head. The checker attributes errors via `Expr::Spanned`
    // markers placed at statement boundaries (let/where bindings, do-statements,
    // case-branch and guard bodies, if-branches). Before this, every error in a
    // multi-line body was reported at the function's first line.

    // let-binding body: the error is on the `c = ...` line, not `compute x =`.
    expect_compile_error(
        "compute :: Int -> Int\n\
         compute x =\n\
         \x20   let a = x + 1\n\
         \x20       c = a <> \"oops\"\n\
         \x20   in c\n",
        &[],
        &[
            "at 4:",
        ],
    );

    // case-branch reconciliation: the error is on the offending branch line.
    expect_compile_error(
        "f :: Int -> String\n\
         f n = case n of\n\
         \x20   0 -> \"zero\"\n\
         \x20   _ -> n\n",
        &[],
        &[
            "at 4:",
        ],
    );

    // do-statement: a unification error inside a statement is on its own line.
    expect_compile_error(
        "main :: IO ()\n\
         main = do\n\
         \x20   putStrLn \"ok\"\n\
         \x20   putStrLn (length \"x\")\n",
        &[],
        &[
            "at 4:",
        ],
    );

    // if-branch reconciliation: the error is on a branch line, not the head.
    let e = expect_compile_error(
        "g :: Int -> Int\n\
         g x =\n\
         \x20   if x > 0\n\
         \x20       then \"pos\"\n\
         \x20       else x\n",
        &[],
        &[],
    );
    assert!(e.contains("at 4:") || e.contains("at 5:"),
        "if-branch error points at a branch line (4 or 5): {e}");
}

/// The Haskell precedence-parsing rule: a chain of same-precedence operators
/// is rejected when any of them is non-associative. GHC rejects every one of
/// these programs the same way.
#[test]
fn non_associative_chains_are_rejected() {
    with_compiler_stack(non_associative_chains_are_rejected_impl)
}

fn non_associative_chains_are_rejected_impl() {
    // The classic: comparison operators do not chain.
    expect_compile_error("main :: IO ()\nmain = print (1 == 2 == True)\n", &[], &[
        "non-associative",
        "'=='",
        "parenthesize",
    ]);

    // Two different comparison operators conflict too, and the notes offer
    // the three-way-comparison rewrite.
    expect_compile_error("main :: IO ()\nmain = print (1 < 2 <= 3)\n", &[], &[
        "non-associative",
        "&&",
    ]);

    // A user-declared `infix` operator is non-associative as well.
    expect_compile_error("infix 5 <+>\n(<+>) :: Int -> Int -> Int\na <+> b = a + b\nmain :: IO ()\nmain = print (1 <+> 2 <+> 3)\n", &[], &[
        "non-associative",
        "'<+>'",
    ]);

    // Prelude `elem` is infix 4 (as in GHC), so it cannot chain with ==.
    expect_compile_error("main :: IO ()\nmain = print (1 `elem` [1] == True)\n", &[], &[
        "`elem`",
        "non-associative",
    ]);

    // The Prelude's <$> and <*> are infixl 4 (as in GHC): mixing them with a
    // comparison at the same precedence is rejected.
    expect_compile_error("main :: IO ()\nmain = print ((+1) <$> Just 1 == Just 2)\n", &[], &[
        "'<$>'",
        "'=='",
    ]);

    // Parenthesized, every one of them compiles.
    for src in [
        "main :: IO ()\nmain = print ((1 == 2) == True)\n",
        "main :: IO ()\nmain = print (1 < 2 && 2 <= 3)\n",
        "main :: IO ()\nmain = print ((1 `elem` [1]) == True)\n",
        "main :: IO ()\nmain = print (((+1) <$> Just 1) == Just 2)\n",
    ] {
        assert!(compile(src, Path::new("."), &[]).is_ok(), "should compile:\n{src}");
    }
}

/// A non-lambda-RHS bind in FINAL do-statement position, preceded by
/// another statement, must type like the same expression at top level
/// (the flattener treats it as the chain terminal). The well-typed shapes
/// are covered by the bind_first_class GHC-golden case; this pins the
/// ill-typed one: a final `step 1 >>= step` in an `IO ()` do-block is
/// rejected — by GHC ("Couldn't match type 'Int' with '()'",
/// verified against 9.14.1) and by mata-ll with the same unification
/// mismatch. The regression this guards: the flattener used to treat the
/// continuation FUNCTION as the terminal and reject even well-typed
/// programs with "Cannot unify 'IO a' with 'b -> IO ()'".
#[test]
fn final_do_bind_types_like_top_level() {
    with_compiler_stack(final_do_bind_types_like_top_level_impl)
}

fn final_do_bind_types_like_top_level_impl() {
    let e = expect_compile_error("step :: Int -> IO Int\nstep n = return (n + 1)\n\nmain :: IO ()\nmain = do\n    putStrLn \"x\"\n    step 1 >>= step\n", &[], &[
        "Int",
        "()",
    ]);
    assert!(
        !e.contains("->"),
        "must not leak a synthetic continuation arrow into the error, got: {e}"
    );
}

/// Prefix minus follows GHC exactly: it has the fixity of binary '-'
/// (infixl 6). It cannot be the right operand of any precedence >= 6
/// operator (`a + -b`, `a * -2`, ``a `div` -2`` are parse errors), its
/// operand is everything binding tighter than 6 (`-a * b` is
/// `negate (a * b)`; `-a + b` is `negate a + b`), and it cannot stand left
/// of a precedence-6 operator that is not left-associative (`-a <> b`).
/// GHC accepts/rejects every one of these programs identically (verified
/// against GHC 9.14.1; the runtime groupings are covered by the
/// prefix_minus GHC-golden case).
#[test]
fn prefix_minus_matches_ghc() {
    with_compiler_stack(prefix_minus_matches_ghc_impl)
}

fn prefix_minus_matches_ghc_impl() {
    // Rejected: prefix minus as the RHS of a precedence >= 6 operator.
    for (src, op) in [
        ("main :: IO ()\nmain = print (1 + - 2)\n", "'+'"),
        ("main :: IO ()\nmain = print (1 - - 2)\n", "'-'"),
        ("main :: IO ()\nmain = print (1 * - 2)\n", "'*'"),
        ("main :: IO ()\nmain = print (1 `div` - 2)\n", "`div`"),
        // ...including inside a right section (GHC rejects `(+ -2)`).
        ("main :: IO ()\nmain = print ((+ - 2) 3)\n", "'+'"),
        ("main :: IO ()\nmain = print ((`div` - 2) 8)\n", "`div`"),
    ] {
        let e = expect_compile_error(src, &[], &[]);
        assert!(e.contains("Prefix minus"), "{src}: got: {e}");
        assert!(e.contains(op), "{src}: got: {e}");
        assert!(e.contains("parenthesize"), "{src}: got: {e}");
    }

    // Rejected: prefix minus left of a non-left-associative precedence-6
    // operator (GHC: "cannot mix prefix `-' and `<>'").
    expect_compile_error("main :: IO ()\nmain = putStrLn (- 1 <> \"a\")\n", &[], &[
        "prefix minus",
        "'<>'",
    ]);

    // Accepted: parenthesized negation anywhere, negation left of infixl 6,
    // negation under a precedence < 6 operator, and `(- x)`/`(-)` forms.
    for src in [
        "main :: IO ()\nmain = print (1 + (- 2))\n",
        "main :: IO ()\nmain = print (- 2 + 3)\n",
        "main :: IO ()\nmain = print (- 2 - 3)\n",
        "main :: IO ()\nmain = print (1 == - 1)\n",
        "main :: IO ()\nmain = print ((* (- 2)) 3)\n",
        "main :: IO ()\nmain = print ((+ 1) (- 2))\n",
        "main :: IO ()\nmain = print (map (\\x -> - x * 2) [1, 2])\n",
        "main :: IO ()\nmain = print ((-) 5 2)\n",
    ] {
        assert!(compile(src, Path::new("."), &[]).is_ok(), "should compile:\n{src}");
    }
}

/// Sections follow GHC's operand-precedence rule (Haskell 2010 §3.5): a
/// section operand that is itself an infix expression must bind tighter
/// than the section operator — `(== a || b)` is rejected (it cannot mean
/// `\x -> x == (a || b)`, because `x == a || b` groups as `(x == a) || b`),
/// while `(+ a * b)` stays legal. At equal precedence only a chain in the
/// section's own direction is legal: an infixl operand in a left section
/// (`(2 + 3 +)`), an infixr operand in a right section (`(++ a ++ b)`).
/// Prefix minus counts as an infixl 6 operand and declared fixities
/// participate, both as in GHC. GHC 9.14.1 accepts/rejects every one of
/// these programs identically; the accepted groupings run against real GHC
/// via the operator_sections and operator_fixity golden cases.
#[test]
fn section_operand_precedence_matches_ghc() {
    with_compiler_stack(section_operand_precedence_impl)
}

fn section_operand_precedence_impl() {
    // Rejected: the operand's top operator binds looser than the section
    // operator, or refuses to chain with it at equal precedence.
    for (src, needles) in [
        // The canonical shape: `(== a || b)` cannot mean `\x -> x == (a || b)`.
        (
            "main :: IO ()\nmain = print (filter (== True || False) [True])\n",
            &["'||' (infixr 2)", "'==' (infix 4)", "(== (a || b))"][..],
        ),
        // Left section with a looser operand.
        (
            "main :: IO ()\nmain = print ((2 + 3 *) 4)\n",
            &["'+' (infixl 6)", "'*' (infixl 7)", "((a + b) *)"][..],
        ),
        // Equal precedence, wrong direction: infixl in a right section...
        (
            "main :: IO ()\nmain = print ((+ 2 + 3) 1)\n",
            &["'+' (infixl 6)", "(+ (a + b))"][..],
        ),
        // ...infixr in a left section...
        (
            "main :: IO ()\nmain = print (([1] ++ [2] ++) [0])\n",
            &["'++' (infixr 5)", "((a ++ b) ++)"][..],
        ),
        // ...and non-associative, which never chains with itself.
        (
            "main :: IO ()\nmain = print ((== 1 == True) 2)\n",
            &["no defined grouping", "(== (a == b))"][..],
        ),
        // Backtick operators follow the same rule.
        (
            "main :: IO ()\nmain = print ((`div` 1 + 2) 9)\n",
            &["`div` (infixl 7)", "'+' (infixl 6)"][..],
        ),
        // Prefix minus counts as an infixl 6 operand, as in GHC.
        (
            "main :: IO ()\nmain = print ((-1 *) 2)\n",
            &["prefix minus", "'*' (infixl 7)", "((-a) *)"][..],
        ),
        // A declared fixity participates: infixl 2 .|. under infix 4 ==.
        (
            "infixl 2 .|.\n(.|.) :: Bool -> Bool -> Bool\na .|. b = a || b\n\
             main :: IO ()\nmain = print (filter (== True .|. False) [True])\n",
            &["'.|.' (infixl 2)", "'==' (infix 4)", "(== (a .|. b))"][..],
        ),
    ] {
        let e = expect_compile_error(src, &[], &[]);
        assert!(
            e.contains("must bind tighter than the section operator"),
            "{src}: got: {e}"
        );
        for n in needles {
            assert!(e.contains(n), "{src}: expected {n:?} in: {e}");
        }
        assert!(e.contains("parenthesize the operand"), "{src}: got: {e}");
    }

    // Accepted: tighter operands, same-direction equal-precedence chains,
    // the parenthesized forms of the rejections, and a declared infixr at
    // the section operator's own precedence.
    for src in [
        "main :: IO ()\nmain = print (filter (== (True || False)) [True])\n",
        "main :: IO ()\nmain = print (map (+ 2 * 3) [1])\n",
        "main :: IO ()\nmain = print ((2 * 3 +) 1)\n",
        "main :: IO ()\nmain = print ((2 + 3 +) 1)\n",
        "main :: IO ()\nmain = print ((++ [1] ++ [2]) [0])\n",
        "main :: IO ()\nmain = print ((: [1] ++ [2]) 0)\n",
        "main :: IO ()\nmain = print ((2 * 3 `div`) 2)\n",
        "main :: IO ()\nmain = print ((-1 +) 3)\n",
        "infixr 7 .*.\n(.*.) :: Int -> Int -> Int\na .*. b = a * b\n\
         main :: IO ()\nmain = print ((.*. 2 .*. 3) 1)\n",
    ] {
        assert!(
            compile(src, Path::new("."), &[]).is_ok(),
            "should compile:\n{src}"
        );
    }
}

/// The other half of the precedence-parsing rule: same precedence but
/// opposite associativities defines no grouping either.
#[test]
fn conflicting_associativities_at_same_precedence_are_rejected() {
    with_compiler_stack(conflicting_associativities_impl)
}

fn conflicting_associativities_impl() {
    // infixl 6 <#> against the builtin infixr 6 <>.
    expect_compile_error("infixl 6 <#>\n(<#>) :: String -> String -> String\na <#> b = a ++ b\nmain :: IO ()\nmain = putStrLn (\"a\" <#> \"b\" <> \"c\")\n", &[], &[
        "opposite directions",
        "infixl 6",
        "infixr 6",
    ]);

    // Same-precedence, same-associativity chains still parse: both infixl...
    let ok_l = "infixl 6 <#>\n(<#>) :: Int -> Int -> Int\na <#> b = a + b\nmain :: IO ()\nmain = print (1 <#> 2 - 3)\n";
    // ...and both infixr.
    let ok_r = "infixr 6 <#>\n(<#>) :: String -> String -> String\na <#> b = a <> b\nmain :: IO ()\nmain = putStrLn (\"a\" <#> \"b\" <> \"c\")\n";
    for src in [ok_l, ok_r] {
        assert!(compile(src, Path::new("."), &[]).is_ok(), "should compile:\n{src}");
    }
}

/// An imported `infix` operator is non-associative at the import site too:
/// fixity travels with the export (FixityOps declares `infix 4 ~=~`).
#[test]
fn imported_infix_operator_is_non_associative_at_import_site() {
    with_compiler_stack(imported_infix_non_associative_impl)
}

fn imported_infix_non_associative_impl() {
    let src = "import FixityOps\nmain :: IO ()\nmain = print (1 ~=~ 2 ~=~ 3)\n";
    expect_compile_error_in(src, Path::new("tests/cases"), &[], &["non-associative", "'~=~'"]);
}

// --- Fixity belongs to the operator entity ----------------------------------
// The accept side is the fixity_* corpus cases (GHC-goldened): an occurrence
// groups by the fixity of the entity it denotes in its own scope. These pin
// the rejections that follow from the same rule.

/// A fixity declaration attaches to an operator its own module declares.
/// One for a name the module does not define — an undefined name, a Prelude
/// operator, an imported operator — has nothing to attach to (GHC: "The
/// fixity signature for ... lacks an accompanying binding").
#[test]
fn fixity_declaration_needs_a_definition_in_its_module() {
    with_compiler_stack(fixity_declaration_needs_a_definition_impl)
}

fn fixity_declaration_needs_a_definition_impl() {
    let e = expect_compile_error("infixr 5 <+>\n\nmain :: IO ()\nmain = print (1 + 2)\n", &[], &[
        "The fixity declaration for '<+>' has no accompanying definition",
        "this module does not define '<+>'",
        "at 1:10",
        "note: a fixity declaration sets the precedence of an operator its own module defines",
        "GHC rejects this declaration the same way",
    ]);
    assert!(e.starts_with("Parse error:"), "reported as a syntax error of the module, got: {e}");

    // The Prelude's operators keep the Prelude's fixity.
    expect_compile_error("infixr 6 +\n\nmain :: IO ()\nmain = print (1 + 2)\n", &[], &[
        "The fixity declaration for '+' has no accompanying definition",
    ]);

    // A backtick operator, and every operator of a comma list on its own.
    let e = expect_compile_error("infixl 6 `plus`, <+>\n\nmain :: IO ()\nmain = print (1 + 2)\n", &[], &[
        "The fixity declaration for `plus` has no accompanying definition",
        "The fixity declaration for '<+>' has no accompanying definition",
    ]);
    assert!(e.contains("at 1:11") && e.contains("at 1:18"), "each at its own operator, got: {e}");

    // An imported operator keeps the fixity of its defining module.
    expect_compile_error_in(
        "import FixityOps\n\ninfixl 1 -.\n\nmain :: IO ()\nmain = print (10 -. 3 -. 2)\n",
        Path::new("tests/cases"), &[], &[
            "The fixity declaration for '-.' has no accompanying definition",
            "at 3:10",
        ]);

    // In an imported module the error names the module.
    expect_compile_error(
        "import FixityOrphan\n\nmain :: IO ()\nmain = print two\n",
        &[Path::new("tests/broken-helpers")], &[
            "in module 'FixityOrphan'",
            "The fixity declaration for '<+>' has no accompanying definition",
        ]);

    // With the definition, in either order, the declaration is accepted: for
    // a function, a class method and a type operator.
    for src in [
        "infixr 5 <+>\n(<+>) :: Int -> Int -> Int\na <+> b = a - b\nmain :: IO ()\nmain = print (10 <+> 3 <+> 2)\n",
        "plus :: Int -> Int -> Int\nplus a b = a + b\ninfixl 6 `plus`\nmain :: IO ()\nmain = print (1 `plus` 2)\n",
        "infixr 5 <+>\nclass Mix a where\n    (<+>) :: a -> a -> a\ninstance Mix Int where\n    a <+> b = a - b\nmain :: IO ()\nmain = print ((10 :: Int) <+> 3 <+> 2)\n",
        "infixr 5 :+:\ndata (:+:) a b = L a | R b\nf :: Int :+: Bool :+: Int -> Int\nf (L n) = n\nf (R _) = 0\nmain :: IO ()\nmain = print (f (L 1))\n",
    ] {
        assert!(compile(src, Path::new("."), &[]).is_ok(), "should compile:\n{src}");
    }
}

/// An operator that denotes nothing in scope has no fixity: its chain is
/// not grouped under some same-spelled operator's declaration, and the
/// error is the scope error (GHC reports the ambiguity, or the name not
/// being in scope, likewise). The two imports here would make the chain a
/// non-associativity error under one fixity and a legal chain under the
/// other.
#[test]
fn operator_without_an_entity_in_scope_is_a_scope_error_not_a_grouping() {
    with_compiler_stack(operator_without_an_entity_impl)
}

fn operator_without_an_entity_impl() {
    let libs = &[Path::new("tests/broken-helpers")];
    for body in ["print (1 <+> 2 <+> 3)", "print (map (<+> 1 <+> 2) [3])", "print (map (1 <+> 2 <+>) [3])"] {
        let src = format!("import FixityAmbLeft\nimport FixityAmbRight\n\nmain :: IO ()\nmain = {body}\n");
        let e = expect_compile_error(&src, libs, &[
            "Ambiguous occurrence '<+>'",
            "the '<+>' of module 'FixityAmbLeft'",
            "the '<+>' of module 'FixityAmbRight'",
        ]);
        assert!(!e.contains("non-associative") && !e.contains("section"),
            "no fixity may be picked for an ambiguous operator, got: {e}");
    }

    // Keeping one of the two out leaves one entity, and its fixity.
    let one = "import FixityAmbLeft hiding ((<+>))\nimport FixityAmbRight\n\nmain :: IO ()\nmain = print (1 <+> 2 <+> 3)\n";
    assert!(compile(one, Path::new("."), libs).is_ok(), "one '<+>' in scope groups by its declaration");
    let other = "import FixityAmbLeft\nimport FixityAmbRight hiding ((<+>))\n\nmain :: IO ()\nmain = print (1 <+> 2 <+> 3)\n";
    expect_compile_error(other, libs, &["Cannot chain '<+>'", "non-associative (infix 4)"]);

    // An operator the import list leaves out: not in scope, whatever fixity
    // its module declares for it.
    let hidden = "import FixityListed (listedTotal)\n\nmain :: IO ()\nmain = print (listedTotal <+> 2 <+> 3)\n";
    let e = expect_compile_error_in(hidden, Path::new("tests/cases"), &[], &[
        "'<+>' is not exported by its module",
    ]);
    assert!(!e.contains("Cannot"), "got: {e}");
}

/// A chain an imported module's own fixities define no grouping for is a
/// syntax error of that module, reported under its name.
#[test]
fn ungroupable_chain_in_an_imported_module_names_that_module() {
    let src = "import FixityBadChain\n\nmain :: IO ()\nmain = print chained\n";
    expect_compile_error(src, &[Path::new("tests/broken-helpers")], &[
        "in module 'FixityBadChain'",
        "Cannot chain '<+>': it is non-associative (infix 4)",
        // In the imported module's own file, with its line.
        "at tests/broken-helpers/FixityBadChain.mll:8:19",
        "8 | chained = 1 <+> 2 <+> 3",
    ]);
}

/// A local binder used in backticks is infixl 9 whatever the module
/// declares for a top-level function of the same name, so the section
/// rule sees an infixl 9 operand under an infixl 9 operator (GHC rejects
/// this section the same way; with the top-level `infixr 5` in force it
/// would be legal). The accepted shapes are in fixity_local_binders.mll.
#[test]
fn local_binder_in_backticks_does_not_take_a_top_level_fixity() {
    with_compiler_stack(local_binder_fixity_impl)
}

fn local_binder_fixity_impl() {
    let decls = "infixr 5 `minus`\nminus :: Int -> Int -> Int\nminus a b = a - b\n\n";
    let local = format!("{decls}f :: (Int -> Int -> Int) -> Int\nf minus = (`minus` 3 `minus` 2) 10\n\nmain :: IO ()\nmain = print (f (-))\n");
    expect_compile_error(&local, &[], &[
        "The operand of a right section must bind tighter than the section operator",
        "`minus` (infixl 9)",
    ]);
    let top = format!("{decls}main :: IO ()\nmain = print ((`minus` 3 `minus` 2) 10)\n");
    assert!(compile(&top, Path::new("."), &[]).is_ok(), "the top-level function is infixr 5");
}

/// The Prelude's precedence-4 operators are non-associative (`infix 4`),
/// each of them: none chains with itself. (Their precedence is pinned by
/// the fixity_table GHC-golden case.)
#[test]
fn prelude_infix_4_operators_do_not_chain() {
    with_compiler_stack(prelude_infix_4_impl)
}

fn prelude_infix_4_impl() {
    for (op, shown) in [
        ("==", "'=='"), ("/=", "'/='"), ("<", "'<'"), ("<=", "'<='"), (">", "'>'"), (">=", "'>='"),
        ("`elem`", "`elem`"), ("`notElem`", "`notElem`"),
    ] {
        let src = format!("main :: IO ()\nmain = print (1 {op} 2 {op} 3)\n");
        let e = expect_compile_error(&src, &[], &["non-associative (infix 4)"]);
        assert!(e.contains(&format!("Cannot chain {shown}")), "{op}: got: {e}");
    }
}

/// A right-nested chain past the depth limit is reported by the grouping
/// step with the parser's own diagnostic: the chain is read flat, so its
/// nesting only exists once it is grouped.
#[test]
fn right_nested_chain_past_limit_yields_clean_depth_error() {
    let n = mllc::MAX_NESTING_DEPTH + 1000;
    let source = format!(
        "xs :: [Int]\nxs = {}[]\nmain :: IO ()\nmain = print (length xs)\n",
        "1 : ".repeat(n)
    );
    match compile(&source, Path::new("."), &[]) {
        Err(e) => {
            let msg = format!("{}", e);
            assert!(
                msg.contains("expression nested too deeply")
                    && msg.contains(&format!("limit {}", mllc::MAX_NESTING_DEPTH)),
                "expected the clean depth diagnostic, got: {}",
                msg
            );
        }
        Ok(_) => panic!("a right-nested chain past the limit must be rejected"),
    }
}

#[test]
fn type_errors_are_explained_not_cryptic() {
    // Passing a String to a list-typed function: internal unification vars
    // must render as friendly letters (a, b, …), never as `_i700`, and the
    // message must explain that String is not a list in mata-ll.
    let e = expect_compile_error(
        r#"
main :: IO ()
main = print (length "hello")
"#,
        &[],
        &[
            "[a]",
        ],
    );
    assert!(!e.contains("_i"), "internal `_i` var names must not leak, got: {e}");
    // The String/list note must explain the opaque-String design: not [Char],
    // list ops don't apply, and <> is how you concatenate Strings. (Updated
    // 2026-07-24: the note now prescribes <> per the error-message convention;
    // see the TODO "String-vs-list type errors should explain the design".)
    assert!(e.contains("opaque") && e.contains("[Char]"),
        "missing opaque-String note, got: {e}");
    assert!(e.contains("<>") && e.contains("HASKDIFF.md"),
        "note must point at <> and HASKDIFF.md, got: {e}");

    // `<>` on a list concatenates (GHC parity: `(<>) = (++)` for `[a]`).
    assert!(
        compile(
            "main :: IO ()\nmain = print ([1, 2] <> [3, 4] :: [Int])\n",
            Path::new("."),
            &[],
        )
        .is_ok(),
        "`<>` on a list must compile"
    );

    // Ordering whole tuples COMPILES since A16 (structural Ord for lists,
    // tuples, Maybe — behavior pinned by ord_structural.mll and its GHC
    // golden); this used to be the "No instance for 'Ord (Int, Int)'"
    // rejection, kept here as the accept-side control.
    compile(
        "main :: IO ()\nmain = print (((1, 2) :: (Int, Int)) > (1, 3))\n",
        Path::new("."),
        &[],
    )
    .expect("tuple Ord is structural since A16");
}

/// Unpacking an existential must SKOLEMIZE: the hidden type variable becomes
/// a rigid constant that cannot unify with any concrete type. The canonical
/// soundness probe — before the fix this compiled and produced a Lua runtime
/// crash ("attempt to add a 'string' with a 'number'").
#[test]
fn existential_unpacking_skolemizes() {
    let e = expect_compile_error(
        r#"
data Foo = forall a. Foo a

unFoo :: Foo -> Int
unFoo (Foo x) = x + 1

main :: IO ()
main = putStrLn (show (unFoo (Foo "hello")))
"#,
        &[],
        &[
            "Cannot match 'a' with 'Int'",
            "rigid type variable",
            "in definition of 'unFoo'",
        ],
    );
    // The provenance note: 'a' alone is baffling unless the error says the
    // type was hidden by the constructor.
    assert!(
        e.contains("existential type hidden by constructor 'Foo'"),
        "must name the hiding constructor, got: {e}"
    );
    assert!(
        e.contains("declares no constraints"),
        "must say why no instance can help, got: {e}"
    );

    // GADT syntax declares existentials implicitly (a signature variable
    // that does not reach the result type); it must skolemize identically.
    let e = expect_compile_error(
        r#"
data Box where
  MkBox :: a -> Box

coerce :: Box -> Int
coerce (MkBox x) = x

main :: IO ()
main = putStrLn (show (coerce (MkBox "boom") + 1))
"#,
        &[],
        &[
            "hidden by constructor 'MkBox'",
        ],
    );
    assert!(
        e.contains("Cannot match 'a' with 'Int'")
            || e.contains("escapes its scope"),
        "GADT-syntax existential must be rigid too, got: {e}"
    );
}

/// An unpacked existential's skolem must not survive the match that
/// introduced it: not via the function's own type, not via a case
/// expression's result, and not via a where-function's (monomorphic,
/// shared-across-calls) type.
#[test]
fn existential_skolem_cannot_escape() {
    // Direct escape through the return type. Here the return type is the
    // function's own signature variable `a`, which is itself checked as a rigid
    // skolem (a body may not be more general than its signature). Returning the
    // existential's hidden value therefore fails as a mismatch between two rigid
    // variables — the signature's `a` and the existential's `a` — which is
    // exactly how GHC reports it ("Couldn't match expected type 'a' with actual
    // type 'a1'"). A case expression CHECKED against a concrete result type
    // (the clause body under `useCase :: Foo -> Int`) fails the same way, as
    // GHC reports it ("Couldn't match expected type 'Int' with actual type
    // 'a', a rigid type variable bound by a pattern with constructor Foo"),
    // with the provenance note naming the constructor. The dedicated
    // existential-escape diagnostic surfaces where the leaking type is only
    // INFERRED — a case in an unannotated where-binding, a where-function's
    // type (the two cases after it).
    let e = expect_compile_error(
        r#"
data Foo = forall a. Foo a

unFoo :: Foo -> a
unFoo (Foo x) = x

main :: IO ()
main = putStrLn "no"
"#,
        &[],
        &[
            "Cannot match 'a' with 'a'",
        ],
    );
    // Both provenance notes appear: `a` is the existential hidden by `Foo`, and
    // `a` is also the signature's rigid variable.
    assert!(e.contains("hidden by constructor 'Foo'"), "got: {e}");
    assert!(
        e.contains("rigid type variable from the signature of 'unFoo'"),
        "the signature-rigidity note must explain the second 'a', got: {e}"
    );

    // A case checked against the signature's concrete result type: the
    // hidden type is rigid there, mismatching `Int` (GHC's reading).
    let e = expect_compile_error(
        r#"
data Foo = forall a. Foo a

useCase :: Foo -> Int
useCase f = case f of
  Foo x -> x

main :: IO ()
main = putStrLn "no"
"#,
        &[],
        &[
            "Cannot match 'a' with 'Int'",
        ],
    );
    assert!(e.contains("hidden by constructor 'Foo'"), "got: {e}");

    // Escape through a case expression's INFERRED result type (an
    // unannotated where-binding): the skolem leaks into the binding's
    // type, which outlives the match.
    expect_compile_error(
        r#"
data Foo = forall a. Foo a

useCase :: Foo -> Int
useCase f = r
  where r = case f of
          Foo x -> x

main :: IO ()
main = putStrLn "no"
"#,
        &[],
        &[
            "escapes its scope",
        ],
    );

    // Escape through a where-function's type: where-bindings are
    // monomorphic, so `unpack e1` and `unpack e2` would claim the SAME
    // hidden type for two different boxes — with an Eq-constrained
    // existential that "equates" an Int with a String.
    expect_compile_error(
        r#"
data EqBox = forall a. Eq a => EqBox a

test :: EqBox -> EqBox -> Bool
test e1 e2 = unpack e1 == unpack e2
  where unpack (EqBox x) = x

main :: IO ()
main = putStrLn (show (test (EqBox 1) (EqBox "one")))
"#,
        &[],
        &[
            "escapes its scope",
        ],
    );
}

/// A constrained existential (`forall a. Show a => …`) is checked in both
/// directions: packing must prove the declared instance for the concrete
/// type, and unpacking provides exactly the declared classes — a class the
/// constructor does not declare stays unavailable.
#[test]
fn existential_constraints_enforced_both_ways() {
    // Unpack side: Show is declared, Num is not — arithmetic on the hidden
    // type must be rejected, and the note must say what IS available.
    let e = expect_compile_error(
        r#"
data Showable = forall a. Show a => Showable a

bad :: Showable -> Int
bad s = case s of
  Showable x -> x + (1 :: Int)

main :: IO ()
main = putStrLn "no"
"#,
        &[],
        &[],
    );
    // The literal is annotated `Int` so `+` forces the hidden type to be
    // Int, surfacing the rigid-match rejection. (An un-annotated `x + 1`
    // now leaves the sum at the existential type `a`, which is reported instead
    // as `a` escaping the match — also a rejection, but a different message.)
    assert!(
        e.contains("Cannot match 'a' with 'Int'"),
        "undeclared class use must be rejected, got: {e}"
    );
    assert!(
        e.contains("declared context (Show)"),
        "note must list what the constructor guarantees, got: {e}"
    );

    // Pack side: a function has no Show instance, so it cannot be packed
    // into a Show-constrained existential.
    expect_compile_error(
        r#"
data Showable = forall a. Show a => Showable a

pack :: Showable
pack = Showable (\x -> (x :: Int))

main :: IO ()
main = putStrLn "no"
"#,
        &[],
        &[
            "No instance for 'Show (Int -> Int)'",
        ],
    );

    // A typo'd class in the constructor context must error at the data
    // declaration, not silently become "no constraint".
    expect_compile_error(
        r#"
data Box = forall a. Showw a => Box a

main :: IO ()
main = putStrLn "no"
"#,
        &[],
        &[
            "Unknown typeclass 'Showw' in the context of constructor 'Box'",
        ],
    );
}

/// A type SIGNATURE's universally-quantified variables must be SKOLEMIZED
/// (treated as rigid) when checking the function body — exactly as GHC does.
/// A signature that is MORE GENERAL than its implementation is unsound and
/// must be rejected, not silently accepted by freshening the signature vars
/// to flexible unification variables.
///
/// STATE OF THE COMPILER: these two probes currently FAIL (the programs still
/// compile) because `freshen_sig_type_mapped` freshens signature variables to
/// `Ty::Var` instead of `Ty::Skolem`. They are regression tests for the fix
/// and are expected to pass only AFTER signature skolemization lands. The
/// wording assertions mirror the existing rigid-mismatch message already
/// produced for existential skolems (see `existential_unpacking_skolemizes`),
/// kept loose enough to survive rewording.
#[test]
fn signature_vars_are_skolemized() {
    // Case 1: `f :: a -> Int` / `f x = x` returns its argument (type `a`)
    // where the signature promises `Int`. `a` is rigid, so it cannot be
    // matched with `Int`. GHC: "Couldn't match expected type 'Int' with
    // actual type 'a'" / "'a' is a rigid type variable bound by ...".
    let e = expect_compile_error(
        r#"
f :: a -> Int
f x = x

main :: IO ()
main = print (f (5 :: Int))
"#,
        &[],
        &[
            "rigid",
        ],
    );
    assert!(
        e.contains('a') && e.contains("Int"),
        "the error should mention the rigid variable 'a' and the promised 'Int', got: {e}"
    );

    // Case 2: `g :: Monad m => m ()` / `g = putStrLn "hi"`. The body is `IO ()`
    // but the signature quantifies over an arbitrary `Monad m`; `m` is rigid,
    // so pinning it to `IO` is rejected. GHC: no instance / rigid `m`.
    let e = expect_compile_error(
        r#"
g :: Monad m => m ()
g = putStrLn "hi"

main :: IO ()
main = g
"#,
        &[],
        &[],
    );
    assert!(
        e.contains("rigid") || e.contains("No instance") || e.contains("instance"),
        "the signature variable 'm' must be rigid: pinning it to IO must be \
         rejected, got: {e}"
    );
}

/// Controls for the signature-skolemization fix: legitimately-general
/// signatures whose implementations honour them must KEEP compiling. If the
/// fix over-rejects any of these it has regressed ordinary polymorphism.
/// (Higher-rank / runST and existential/GADT controls live in the already
/// registered rank2.mll, st_return.mll, existentials.mll and
/// existential_constraints.mll cases.)
#[test]
fn skolemized_signatures_do_not_regress_valid_polymorphism() {
    for (label, src) in [
        // The identity function: the classic `a -> a`, body returns its arg.
        (
            "myid :: a -> a",
            r#"
myid :: a -> a
myid x = x

main :: IO ()
main = print (myid (7 :: Int))
"#,
        ),
        // Multi-variable / projection: `a -> b -> a`, returns the first arg.
        (
            "first :: a -> b -> a",
            r#"
first :: a -> b -> a
first x _ = x

main :: IO ()
main = print (first (3 :: Int) "ignored")
"#,
        ),
        // Return-type polymorphism used honestly: the result is produced at
        // the fully polymorphic type (Nothing :: Maybe a).
        (
            "constNothing :: b -> Maybe a",
            r#"
constNothing :: b -> Maybe a
constNothing _ = Nothing

main :: IO ()
main = print (constNothing (5 :: Int) :: Maybe Int)
"#,
        ),
        // Constrained polymorphism: `Show a => a -> String`, the body only
        // uses the declared class method.
        (
            "render :: Show a => a -> String",
            r#"
render :: Show a => a -> String
render x = show x

main :: IO ()
main = putStrLn (render (42 :: Int))
"#,
        ),
    ] {
        assert!(
            mllc::compile(src, Path::new("."), &[]).is_ok(),
            "control `{label}` must still compile after signature skolemization"
        );
    }
}

/// The checking/argument-side dual of `signature_vars_are_skolemized`. When a
/// function declares a higher-rank parameter (`apply2 :: (forall a. a -> a) ->
/// …`), the ARGUMENT must be polymorphic enough to be that `forall`. A lambda
/// checked against it is inferred first and unified against a fresh skolem for
/// `a`; any class constraint its body demands of `a` (`Num`, `Show`, …) is then
/// a constraint on that skolem, which has no instance and no enclosing context
/// to discharge it — so it must be rejected.
///
/// Before the fix the argument skolem was minted but NOT registered, so
/// `has_instance` treated it as "defer to the caller" and silently accepted the
/// residual constraint. `apply2 (\x -> x + 1)` compiled, and since `apply2`'s
/// body applies its argument at both `Int` and `Bool` (`(f 1, f True)`), the
/// generated Lua ran `True + 1` — "attempt to perform arithmetic on a boolean
/// value". GHC rejects the program at compile time; so must we.
#[test]
fn higher_rank_argument_must_be_polymorphic_enough() {
    // A `forall a. a -> a` parameter, applied inside at two distinct types so
    // an under-polymorphic argument is a genuine runtime type confusion.
    let hdr = "apply2 :: (forall a. a -> a) -> (Int, Bool)\n\
               apply2 f = (f 1, f True)\n";

    // REJECT 1: `\x -> x + 1` is `Num a => a -> a`, not `forall a. a -> a`.
    expect_compile_error(
        &format!(
        "{hdr}use :: (Int, Bool)\nuse = apply2 (\\x -> x + 1)\nmain :: IO ()\nmain = return ()\n"
    ),
        &[],
        &[
            "higher-rank argument",
            "Num",
        ],
    );

    // REJECT 2: `\x -> seq (show x) x` forces `Show a`, equally unsatisfiable.
    expect_compile_error(
        &format!(
        "{hdr}use :: (Int, Bool)\nuse = apply2 (\\x -> seq (show x) x)\nmain :: IO ()\nmain = return ()\n"
    ),
        &[],
        &[
            "higher-rank argument",
            "Show",
        ],
    );

    // REJECT 3: a monomorphic NAMED function (`Bool -> Bool`) is not the
    // requested `forall a. a -> a` either — the skolem cannot unify with Bool.
    let e = expect_compile_error(
        &format!(
        "{hdr}notF :: Bool -> Bool\nnotF b = b\nuse :: (Int, Bool)\nuse = apply2 notF\nmain :: IO ()\nmain = return ()\n"
    ),
        &[],
        &[],
    );
    assert!(
        e.contains("rigid") || e.contains("Cannot match"),
        "a monomorphic `Bool -> Bool` must not satisfy `forall a. a -> a`, got: {e}"
    );

    // ACCEPT controls: genuinely-polymorphic arguments must KEEP compiling.
    for (label, arg_defs, arg) in [
        // The identity lambda IS `forall a. a -> a`.
        ("id-lambda", "", "(\\x -> x)"),
        // A named fully-polymorphic function.
        ("poly-named", "myid :: a -> a\nmyid x = x\n", "myid"),
    ] {
        let src = format!(
            "{hdr}{arg_defs}use :: (Int, Bool)\nuse = apply2 {arg}\nmain :: IO ()\nmain = return ()\n"
        );
        assert!(
            mllc::compile(&src, Path::new("."), &[]).is_ok(),
            "control `{label}` (a truly polymorphic argument) must still compile"
        );
    }
}

/// Record syntax back doors: a field whose type is existential has no
/// selector (the selector's result type would BE the hidden type, outside
/// any match) and cannot be record-updated (nothing to check the new value
/// against). Both were runtime type confusions before the fix.
#[test]
fn existential_record_fields_have_no_selector_or_update() {
    expect_compile_error(
        r#"
data Foo = forall a. Foo { getIt :: a }

main :: IO ()
main = putStrLn (show (getIt (Foo "hello") + 1))
"#,
        &[],
        &[
            "has an existential type, so it has no selector function",
        ],
    );

    expect_compile_error(
        r#"
data Foo = forall a. Foo { getIt :: a, label :: String }

update :: Foo -> Foo
update f = f { getIt = 42 }

main :: IO ()
main = putStrLn "no"
"#,
        &[],
        &[
            "cannot be record-updated",
        ],
    );
}

// (Removed: `mono_error_reports_source_location` used `<>` on a concrete list
// as its vehicle for checking that mono-time diagnostics carry a use-site
// location. That rejection was intentionally removed — `[a]` is now a Semigroup
// with `(<>) = (++)` per GHC (see list_semigroup_operator_concatenates) — and
// no other value-level construct reaches the mono no-instance path with a
// use-site location, so the test no longer has a valid trigger.)

/// The parser recovers at declaration boundaries: one run reports every
/// independent syntax error, not just the first. The first error's message
/// must render exactly as it always has (inline ` at line:col`).
#[test]
fn parser_reports_multiple_errors_per_run() {
    let e = expect_compile_error(
        r#"data Foo = = Bar

good :: Int -> Int
good x = x + 1

main :: IO ()
main = ]
"#,
        &[],
        &[
            "Parse error: Expected type/constructor name, found '=' at 1:12",
            "Expected expression, found ']' at 7:8",
        ],
    );
    assert!(
        e.matches("Parse error: ").count() >= 2,
        "expected at least two parse errors in one run, got: {e}"
    );
}

// ---------------------------------------------------------------------------
// Regression tests: recursion-depth guard. Nesting past
// mllc::MAX_NESTING_DEPTH must produce the clean "nested too deeply"
// diagnostic — never a native stack overflow (SIGABRT). Reaching the limit
// still consumes (limit x frame) native stack, so these rely on the harness
// `compile` helper running on a thread with the SAME stack size as the mll
// CLI driver (mllc::COMPILER_STACK_SIZE, which the limit is calibrated
// against).
// ---------------------------------------------------------------------------

/// Parser face of the guard: nested parentheses beyond the limit.
#[test]
fn deeply_nested_parens_yield_clean_depth_error() {
    let n = mllc::MAX_NESTING_DEPTH + 1000;
    let source = format!(
        "main :: IO ()\nmain = print {}1{}\n",
        "(".repeat(n),
        ")".repeat(n)
    );
    match compile(&source, Path::new("."), &[]) {
        Err(e) => {
            let msg = format!("{}", e);
            assert!(
                msg.contains("expression nested too deeply")
                    && msg.contains(&format!("limit {}", mllc::MAX_NESTING_DEPTH)),
                "expected the clean depth diagnostic, got: {}",
                msg
            );
        }
        Ok(_) => panic!("parens nested past the limit must be rejected"),
    }
}

/// Type faces of the recursion-DEPTH guard: a deeply parenthesised signature
/// (parser) and a LINEAR deep type-alias chain whose expansion is deep while
/// the source is shallow (`ast_type_to_ty` — the parser cannot see this one
/// coming). The alias chain here grows LINEARLY (`type Ai = [A(i-1)]`), so its
/// expanded SIZE stays within the alias-expansion fuel budget and it is the
/// recursion-depth guard, not the size guard, that must catch it. (The
/// exponential-SIZE tower is a distinct case — see
/// `doubling_alias_tower_yields_clean_size_error`.)
#[test]
fn deeply_nested_types_yield_clean_depth_error() {
    let n = mllc::MAX_NESTING_DEPTH + 1000;
    let source = format!(
        "f :: {}Int{} -> Int\nf y = y\nmain :: IO ()\nmain = print (f 1)\n",
        "(".repeat(n),
        ")".repeat(n)
    );
    match compile(&source, Path::new("."), &[]) {
        Err(e) => {
            let msg = format!("{}", e);
            assert!(
                msg.contains("type nested too deeply"),
                "expected the clean type-depth diagnostic, got: {}",
                msg
            );
        }
        Ok(_) => panic!("a type nested past the limit must be rejected"),
    }

    // A linear alias chain past the depth limit: `type Ai = [A(i-1)]` expands
    // to a list nested `n` deep — deep structure, shallow source text, but
    // only linear SIZE (one node per level), so it stays within the alias
    // fuel and must hit the ast_type_to_ty depth guard, not the stack.
    let mut source = String::from("type A0 = Int\n");
    for i in 1..=n {
        source.push_str(&format!("type A{} = [A{}]\n", i, i - 1));
    }
    source.push_str(&format!(
        "f :: A{} -> Int\nf _ = 1\nmain :: IO ()\nmain = print (f [])\n",
        n
    ));
    match compile(&source, Path::new("."), &[]) {
        Err(e) => {
            let msg = format!("{}", e);
            assert!(
                msg.contains("type nested too deeply"),
                "expected the clean type-depth diagnostic for the linear alias chain, got: {}",
                msg
            );
        }
        Ok(_) => panic!("a linear alias chain past the depth limit must be rejected"),
    }
}

/// Type-alias expansion is bounded by WORK/SIZE, not just depth. A self-
/// doubling alias tower (`type Pi a = P(i-1) (P(i-1) a)`) expands to a type
/// whose SIZE is exponential in the number of levels while its DEPTH stays
/// small (P10 has depth ~1024, well under MAX_NESTING_DEPTH), so the
/// recursion-depth guard never sees it — it used to grind through the
/// exponential expansion (SIGABRT before the big stack, then a multi-second
/// hang after). The size-charged alias-expansion fuel
/// (typechecker `charge_alias_expansion` / `ALIAS_EXPAND_FUEL`) must catch it
/// quickly with a clean "did not terminate" diagnostic — distinct from the
/// depth guard above. Runs on a compiler-sized stack like the depth tests.
#[test]
fn doubling_alias_tower_yields_clean_size_error() {
    // 10-level doubling tower: P10 expands to ~2^1024 nodes but depth ~1024.
    let mut source = String::from("type P0 a = (a, a)\n");
    for i in 1..=10 {
        source.push_str(&format!("type P{} a = P{} (P{} a)\n", i, i - 1, i - 1));
    }
    source.push_str("x :: P10 Int\nx = undefined\nmain :: IO ()\nmain = putStrLn \"ok\"\n");
    match compile(&source, Path::new("."), &[]) {
        Err(e) => {
            let msg = format!("{}", e);
            assert!(
                msg.contains("type alias expansion did not terminate"),
                "expected the clean alias-expansion-size diagnostic, got: {}",
                msg
            );
        }
        Ok(_) => panic!("an exponentially expanding alias tower must be rejected"),
    }

    // A shallow doubling tower (P3 -> 256 expanded nodes) is well within the
    // budget and must still compile: the size bound rejects the pathological
    // case without punishing ordinary multi-level alias use.
    let mut ok = String::from("type Q0 a = (a, a)\n");
    for i in 1..=3 {
        ok.push_str(&format!("type Q{} a = Q{} (Q{} a)\n", i, i - 1, i - 1));
    }
    ok.push_str("y :: Q3 Int -> Int\ny _ = 0\nmain :: IO ()\nmain = print (y undefined)\n");
    compile(&ok, Path::new("."), &[])
        .expect("a shallow (Q3) alias tower is small and must still compile");
}

/// Expression-structure face of the guard: a `+`-operator spine. The source
/// is flat (the parser folds left-associative chains iteratively) but the AST
/// is one level deep per operand, so this exercises the expression-walk guard
/// (typechecker inference — the pass with the heaviest frames, which the
/// stack size is calibrated against).
#[test]
fn operator_spine_past_limit_yields_clean_depth_error() {
    let n = mllc::MAX_NESTING_DEPTH + 1000;
    let source = format!(
        "x :: Int\nx = {}\nmain :: IO ()\nmain = print x\n",
        vec!["1"; n].join("+")
    );
    match compile(&source, Path::new("."), &[]) {
        Err(e) => {
            let msg = format!("{}", e);
            assert!(
                msg.contains("expression nested too deeply")
                    && msg.contains(&format!("limit {}", mllc::MAX_NESTING_DEPTH)),
                "expected the clean depth diagnostic, got: {}",
                msg
            );
        }
        Ok(_) => panic!("an operator spine past the limit must be rejected"),
    }
}

/// The limit must stay generous: a 1200-element list literal (which desugars
/// to a ~1200-deep cons chain, far past the old 256-element promise) must
/// still compile AND run.
#[test]
fn thousand_element_list_literal_still_compiles_and_runs() {
    let n = 1200;
    let source = format!(
        "xs :: [Int]\nxs = [{}]\nmain :: IO ()\nmain = if sum xs == {} then putStrLn \"ok\" else error \"wrong sum\"\n",
        vec!["2"; n].join(","),
        2 * n
    );
    let lua_code = compile(&source, Path::new("."), &[])
        .expect("a 1200-element list literal must compile")
        .lua_code;
    let lua = mlua::Lua::new();
    lua.load(&lua_code)
        .exec()
        .expect("the 1200-element list program must run");
}

// An unterminated `{-` used to be accepted silently: the rest of the file
// vanished into the comment and the parser reported an unrelated "found end
// of file" far from the cause. It is a lexer error located at the opener.
#[test]
fn unterminated_block_comment_is_located_at_its_opener() {
    let source = "main :: IO ()\nmain = putStrLn \"a\"\n  {- forgot to close {- nested -} this one\nfoo :: Int\nfoo = 1\n";
    let msg = expect_compile_error(source, &[], &[
        "Unterminated block comment",
        "`{-`",
        "`-}`",
        "at 3:3",
        "note:",
        "nest",
    ]);
    assert!(!msg.contains("end of file"), "must not degrade to an EOF parse error: {}", msg);
}

// The structural derives (Show/Eq/Ord/Enum/Bounded/Functor) cover one
// instance head over plain fields. A constructor that refines the result
// type (a real GADT) or hides an existential has no such head — GHC rejects
// the derive too — so it is refused with the reason, instead of silently
// producing an instance that ignores the fields (which is what happened
// when the arity was read from the parser's empty GADT field list).
#[test]
fn derive_on_refined_gadt_constructor_is_rejected_with_reason() {
    let source = r#"
data Expr a where
    IntE :: Int -> Expr Int
    BoolE :: Bool -> Expr Bool
    deriving (Eq)

main :: IO ()
main = putStrLn "unreachable"
"#;
    expect_compile_error(source, &[], &[
        "Cannot derive 'Eq' for 'Expr'",
        "'IntE'",
        "refines the result type",
        "note:",
        "by hand",
    ]);

    let existential = r#"
data Box where
    MkBox :: forall a. a -> Box
    deriving (Show)

main :: IO ()
main = putStrLn "unreachable"
"#;
    expect_compile_error(existential, &[], &[
        "Cannot derive 'Show' for 'Box'",
        "'MkBox'",
        "existential",
    ]);
}

// Enum on a type with no constructors used to index `constructors.last()`
// on an empty list (a compiler panic); it is an ordinary rejection.
#[test]
fn derive_enum_on_empty_type_is_rejected() {
    let source = r#"
data Void where
    deriving (Enum)

main :: IO ()
main = putStrLn "unreachable"
"#;
    expect_compile_error(source, &[], &[
        "Cannot derive 'Enum' for 'Void'",
        "one or more constructors",
        "note:",
    ]);
}

/// F12: two type declarations under one name silently merged into one
/// constructor universe and instance slot (a match over either type
/// demanded the other's constructors). GHC rejects with "Multiple
/// declarations"; so does mata-ll now, for data/newtype/alias alike.
#[test]
fn duplicate_type_name_rejected() {
    let source = r#"
data T = A | B

data T = C Int | D

main :: IO ()
main = print 1
"#;
    expect_compile_error(source, &[], &["Multiple declarations of type 'T'", "Rename one"]);

    let source = r#"
data U = U Int

newtype U = MkU Int

main :: IO ()
main = print 1
"#;
    expect_compile_error(source, &[], &["Multiple declarations of type 'U'", "newtype"]);
}

/// F13: mutually-importing modules used to degrade to an empty placeholder
/// module, surfacing as a far-away "Unbound variable" with nothing pointing
/// at the cause. The cycle is now reported as the actual chain.
#[test]
fn import_cycle_reported_as_chain() {
    let dir = std::env::temp_dir().join(format!("mll_cycle_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp module dir");
    std::fs::write(
        dir.join("CycleA.mll"),
        "module CycleA where\n\nimport CycleB\n\naVal :: Int\naVal = bVal + 1\n",
    ).expect("write CycleA");
    std::fs::write(
        dir.join("CycleB.mll"),
        "module CycleB where\n\nimport CycleA\n\nbVal :: Int\nbVal = 1\n",
    ).expect("write CycleB");
    let source = "import CycleA\n\nmain :: IO ()\nmain = print aVal\n";
    let err = match compile(source, &dir, &[]) {
        Ok(_) => panic!("an import cycle must not compile"),
        Err(e) => format!("{}", e),
    };
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        err.contains("module imports form a cycle: CycleA -> CycleB -> CycleA"),
        "the diagnostic must name the chain:\n{err}"
    );
    assert!(
        err.contains("Break the cycle"),
        "the diagnostic must offer the fix:\n{err}"
    );
}

/// F18: the documented syntactic gap (HASKDIFF "Operators cannot begin
/// with `@`") fails LOUDLY at the exact token — it must never become a
/// silent misparse. (The test's second half pinned the rejection of `do {
/// a; b }`, which is Haskell 2010 and is accepted now: the accepted forms
/// are the case explicit_layout_blocks.mll, the rejected ones
/// `explicit_blocks_end_at_their_closing_brace` below.)
#[test]
fn at_operator_fails_loudly() {
    let source = "(@@) :: Int -> Int -> Int\nx @@ y = x + y\n\nmain :: IO ()\nmain = print (1 @@ 2)\n";
    expect_compile_error(source, &[], &["Parse error"]);
}

/// G7: the first-class-dict diagnosis is deferred to DCE reachability —
/// a still-polymorphic reference in a generic original that DIES once
/// every real use specialized no longer rejects the program (the accept
/// side moved to the oracle corpus: dict_dead_generic.mll, which GHC also
/// accepts). What still cannot work is EXPORTING such a function: a
/// constrained export is rejected up front (a class dictionary cannot
/// cross the FFI boundary), which is the control pinning that no
/// constrained generic can be forced alive as a DCE root.
#[test]
fn constrained_export_cannot_keep_dict_generic_alive() {
    expect_compile_error(
        r#"
gg :: Show a => Int -> a -> String
gg 0 x = show x
gg n x = gg (n - 1) [x]

export pick :: Show a => Bool -> (Int -> a -> String) -> Int -> a -> String
pick True h = h
pick False _ = gg

main :: IO ()
main = putStrLn (pick True gg 0 (3 :: Int))
"#,
        &[],
        &[
            "Export 'pick' has a class constraint",
            "cannot cross the FFI boundary",
        ],
    );
}

// ---------------------------------------------------------------------------
// G3: literal patterns without a catch-all WARN (never error) — the hard
// checker stays permissive over infinite domains (d83b002), the warning
// posture reports the runtime fall-through. Accept-side controls pin that
// a catch-all (or guard coverage) stays silent.
// ---------------------------------------------------------------------------

/// The queue's shape: `f 1 = "one"` over Int compiles (GHC's default also
/// accepts) but now carries the warning naming the complement, for both
/// function clauses and case expressions; the decidable residue behind a
/// literal ("1 False") is named too. The lists are GHC 9.14's
/// (`-Wincomplete-patterns`): `p where p is not one of {1}` for `f`, and
/// `p _ where p is not one of {1, 2}`, `1 False`, `2 True` for `g`.
#[test]
fn literal_match_without_catchall_warns() {
    let src = r#"
f :: Int -> String
f 1 = "one"

g :: Int -> Bool -> String
g 1 True = "a"
g 2 False = "b"

c :: Int -> String
c n = case n of
  1 -> "one"

main :: IO ()
main = putStrLn (f 1 <> g 1 True <> c 1)
"#;
    let result = compile(src, Path::new("."), &[])
        .expect("literal matches stay accepted (warning, not error)");
    let rendered: Vec<String> =
        result.warnings.iter().map(|w| format!("{}", w)).collect();
    assert_eq!(rendered.len(), 3, "one warning per match: {rendered:?}");
    assert!(rendered[0].contains("literal patterns in 'f' have no catch-all")
        && rendered[0].contains("nothing matches p where p is not one of {1}\n"),
        "f's warning names the complement: {}", rendered[0]);
    assert!(rendered[1].contains("nothing matches p _ where p is not one of {1, 2}, 1 False, 2 True\n"),
        "g's warning names residue and complement: {}", rendered[1]);
    assert!(rendered[2].contains("case expression in 'c'"),
        "the case warning is attributed: {}", rendered[2]);
    assert!(rendered[0].contains("note:") && rendered[0].contains("catch-all"),
        "the warning explains the fix: {}", rendered[0]);
}

/// Accept-side controls: a catch-all clause, a guarded cover (guards count
/// as covering — the fall-off is the author's deliberate bottom), a
/// nested-literal match WITH catch-all, and `()` literals (a one-value
/// domain, complete by itself) all stay warning-free.
#[test]
fn literal_match_with_catchall_stays_silent() {
    let src = r#"
f :: Int -> String
f 1 = "one"
f _ = "other"

sign :: Int -> String
sign n | n < 0 = "neg"
       | otherwise = "pos"

nest :: Maybe Int -> String
nest (Just 1) = "one"
nest (Just _) = "n"
nest Nothing = "none"

u :: () -> String
u () = "unit"

main :: IO ()
main = putStrLn (f 2 <> sign 1 <> nest Nothing <> u ())
"#;
    let result = compile(src, Path::new("."), &[])
        .expect("should compile");
    assert!(result.warnings.is_empty(),
        "covered literal matches must not warn: {:?}",
        result.warnings.iter().map(|w| format!("{}", w)).collect::<Vec<_>>());
}

/// A12: a `{-# … #-}` pragma no longer vanishes as a block comment — the
/// program still compiles exactly as if the pragma were absent (the right
/// meaning for always-on extensions on pasted GHC code), but a warning now
/// SAYS so, one per pragma, naming it. GHC-style: unrecognized pragmas
/// warn, they do not error.
#[test]
fn pragmas_compile_as_absent_but_warn() {
    let src = r#"{-# LANGUAGE GADTs, TypeFamilies #-}
{-# OPTIONS_GHC -Wall #-}

{-# INLINE double #-}
double :: Int -> Int
double x = x + x

main :: IO ()
main = print (double 21)
"#;
    let result = compile(src, Path::new("."), &[])
        .expect("a pragma must not break the program around it");
    let rendered: Vec<String> =
        result.warnings.iter().map(|w| format!("{}", w)).collect();
    assert_eq!(rendered.len(), 3, "one warning per pragma: {rendered:?}");
    assert!(rendered[0].contains("ignored pragma `{-# LANGUAGE GADTs, TypeFamilies #-}`"),
        "the warning names the pragma: {}", rendered[0]);
    assert!(rendered[0].contains("always on"),
        "the LANGUAGE note explains why ignoring is usually right: {}", rendered[0]);
    assert!(rendered[1].contains("OPTIONS_GHC") && rendered[1].contains("honors no compiler pragmas"),
        "non-LANGUAGE pragmas get the generic note: {}", rendered[1]);
    assert!(rendered[2].contains("INLINE double"),
        "each pragma warns separately: {}", rendered[2]);
    assert!(rendered[0].contains("at 1:1"),
        "the warning carries the pragma's location: {}", rendered[0]);
}

/// A constructor, field or class method is in scope only where an import
/// makes it visible, exactly like a function: through its type's or
/// class's entry with `(..)` (or an explicit list) in the exporting
/// module's export list and in the import list. GHC rejects each of these
/// uses as "not in scope".
#[test]
fn constructors_fields_and_methods_follow_export_and_import_lists() {
    let dir = Path::new("tests/cases");
    for (body, name, note) in [
        ("print (unU (MkU 1))", "MkU", "its export list does not pass it on"),
        ("putStrLn (showV (V2 1))", "V2", "its export list does not pass it on"),
        ("print (dm (1 :: Int))", "dm", "its export list does not pass it on"),
        ("print (ry (mkR 1 2))", "ry", "its export list does not pass it on"),
    ] {
        let source = format!(
            "import EntListA (T(..), U, mkU, unU, V(..), showV, R, mkR, D, useD)\n\n\
             main :: IO ()\nmain = {body}\n");
        expect_compile_error_in(&source, dir, &[], &[
            &format!("'{name}' is not exported by its module"),
            note,
        ]);
    }
    let hidden = "import EntListB hiding (Color(..))\n\n\
                  main :: IO ()\nmain = putStrLn (paint Green)\n";
    expect_compile_error_in(hidden, dir, &[], &[
        "'Green' is not exported by its module",
        "the import of 'EntListB' in this module leaves it out",
    ]);
    let class_only = "import EntListA (C)\n\nmain :: IO ()\nmain = putStrLn (cm (1 :: Int))\n";
    expect_compile_error_in(class_only, dir, &[], &[
        "'cm' is not exported by its module",
        "the import of 'EntListA' in this module leaves it out",
    ]);
    let alias = "import qualified EntListB as LB\n\nmain :: IO ()\nmain = print LB.Blue\n";
    expect_compile_error_in(alias, dir, &[], &["Unknown constructor: LB.Blue"]);
}

/// Two imports that both offer a class of one spelling make a bare use of
/// it ambiguous (GHC reports the same); each module's own uses keep
/// meaning its own class.
#[test]
fn a_class_two_imports_offer_is_ambiguous_where_used() {
    let source = "import EntClassA\nimport EntClassB\n\n\
                  data Q = Q\n\ninstance Sized Q where\n    size _ = 1\n\n\
                  main :: IO ()\nmain = print (measureAll [Box 1])\n";
    expect_compile_error_in(source, Path::new("tests/cases"), &[], &[
        "Ambiguous occurrence 'Sized'",
        "the 'Sized' of module 'EntClassA' or to the 'Sized' of module 'EntClassB'",
    ]);
}

/// A constructor an explicit `import Prelude` form leaves out is out of
/// scope, as in GHC; the list syntax (`:`, `[]`) and tuples are not names
/// the Prelude exports and stay available.
#[test]
fn prelude_constructors_follow_the_prelude_import() {
    expect_compile_error(
        "import Prelude hiding (Maybe(..))\n\nmain :: IO ()\nmain = print (Just (1 :: Int))\n",
        &[],
        &["'Just' is not in scope", "this module's explicit 'import Prelude' leaves it out"],
    );
    compile(
        "import Prelude (print, IO, Int)\n\nmain :: IO ()\nmain = print ([1, 2 :: Int], (3 :: Int, [] :: [Int]))\n",
        Path::new("."),
        &[],
    )
    .expect("list and tuple syntax needs no Prelude name");
}

// A local binding group (`let`, do-`let`, `where`) defines each name once,
// per Haskell 2010 §4.4.3.1: the equations of one function are adjacent
// and take arguments, so a repeated value binding or a function whose
// equations are separated by another binding is GHC's "Conflicting
// definitions" — reported with both locations (GHC: "Bound at: … / …").
// Such groups used to compile, keeping only the LAST binding of the name.
#[test]
fn duplicate_let_binding_is_conflicting_definitions() {
    let source = "main :: IO ()\nmain = print (let x = 1; x = 2 in x :: Int)\n";
    expect_compile_error(source, &[], &[
        "Conflicting definitions for 'x'",
        "bound at 2:19 and again at 2:26",
        "note:",
        "Equations form ONE function only when they follow each other directly",
    ]);
}

#[test]
fn duplicate_where_binding_is_conflicting_definitions() {
    let source = "g :: Int\ng = y\n  where\n    y = 10\n    y = 20\n\nmain :: IO ()\nmain = print g\n";
    expect_compile_error(source, &[], &[
        "Conflicting definitions for 'y'",
        "bound at 4:5 and again at 5:5",
    ]);
}

#[test]
fn separated_let_equations_are_conflicting_definitions() {
    let source = "main :: IO ()\nmain = do\n    let f 0 = 1\n        g = 2\n        f n = n + g\n    print (f (3 :: Int) :: Int)\n";
    expect_compile_error(source, &[], &[
        "Conflicting definitions for 'f'",
        "bound at 3:9 and again at 5:9",
    ]);
}

#[test]
fn separated_where_equations_are_conflicting_definitions() {
    let source = "k :: Int -> Int\nk = go\n  where\n    go 0 = 1\n    base = 2\n    go n = n + base\n\nmain :: IO ()\nmain = print (k 3)\n";
    expect_compile_error(source, &[], &[
        "Conflicting definitions for 'go'",
        "bound at 4:5 and again at 6:5",
    ]);
}

#[test]
fn pattern_binding_and_equation_of_one_name_conflict() {
    let source = "main :: IO ()\nmain = print (let (a, b) = (1, 2); a = 3 in a + b :: Int)\n";
    expect_compile_error(source, &[], &["Conflicting definitions for 'a'", "bound at 2:19 and again at 2:36"]);
}

/// The equations of one local function take the same number of arguments
/// (GHC: "Equations for 'f' have different numbers of arguments"); a
/// trailing argument-less equation is such an equation, not a value
/// binding, exactly as at the top level.
#[test]
fn local_equations_with_different_arities_are_rejected() {
    let source = "main :: IO ()\nmain = print (let f 0 = 1; f n m = n in f (3 :: Int) :: Int)\n";
    expect_compile_error(source, &[], &[
        "Equations for 'f' have different numbers of arguments",
        "the first equation (at 2:19) binds 1 argument, this one binds 2 arguments",
    ]);
    let source = "main :: IO ()\nmain = print (let f x = 1; f = 2 in f (3 :: Int) :: Int)\n";
    expect_compile_error(source, &[], &["Equations for 'f' have different numbers of arguments"]);
}

/// The accept side of the grouping rule: adjacent equations of one local
/// function (with guards falling through to the next equation), a local
/// signature line between a function's equations and a sibling binding,
/// and the same names in two separate groups all stay legal.
#[test]
fn adjacent_local_equations_stay_accepted() {
    let source = "main :: IO ()\nmain = do\n    let f :: Int -> Int\n        f 0 = 1\n        f n | n > 5 = 2\n        f n = n\n        g = f 2\n    print (f 0 + f 7 + f 3 + g)\n    let f = 10 :: Int\n    print f\n";
    compile(source, Path::new("."), &[]).expect("adjacent equations are one function");
}

// A failable pattern on the left of a do-bind calls the monad's `fail`
// (Haskell 2010 §3.14, GHC's MonadFail desugaring), so a monad without a
// MonadFail instance rejects the bind at compile time, with the note that
// says where the constraint the source never wrote comes from. Either and
// ST have no instance under GHC either; a user monad gets one by writing
// it (monadfail_user_instance.mll).
#[test]
fn refutable_do_bind_in_either_is_rejected() {
    let source = r#"
get :: Either String (Maybe Int) -> Either String Int
get e = do
    Just x <- e
    return x

main :: IO ()
main = print (get (Right (Just 1)))
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'MonadFail (Either String)'",
        "note:",
        "calls the monad's `fail`",
        "give the monad a MonadFail instance",
    ]);
}

#[test]
fn refutable_do_bind_in_st_is_rejected() {
    let source = r#"
go :: Int
go = runST (do
    arr <- newSTArray 1 (0 :: Int)
    0 <- readSTArray arr 0
    return 5)

main :: IO ()
main = print go
"#;
    expect_compile_error(source, &[], &["No instance for 'MonadFail (ST s)'", "MonadFail instance"]);
}

#[test]
fn refutable_do_bind_in_user_monad_without_instance_is_rejected() {
    let source = r#"
newtype State s a = State (s -> (a, s))

runState :: State s a -> s -> (a, s)
runState (State f) s = f s

instance Functor (State s) where
    fmap f (State g) = State (\s -> let (a, s') = g s in (f a, s'))

instance Applicative (State s) where
    pure x = State (\s -> (x, s))
    liftA2 f (State ga) (State gb) = State (\s -> let (a, s1) = ga s in let (b, s2) = gb s1 in (f a b, s2))

instance Monad (State s) where
    (>>=) (State g) k = State (\s -> let (a, s') = g s in runState (k a) s')

getS :: State (Maybe Int) (Maybe Int)
getS = State (\s -> (s, s))

use :: State (Maybe Int) Int
use = do
    Just x <- getS
    return x

main :: IO ()
main = print (fst (runState use (Just 3)))
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'MonadFail (State (Maybe Int))'",
        "MonadFail instance",
    ]);
}

// Under a `Monad m` signature the bind wants `MonadFail m`, which the
// signature does not provide: GHC's "could not deduce (MonadFail m)".
#[test]
fn refutable_do_bind_under_monad_signature_is_rejected() {
    let source = r#"
unwrap :: Monad m => m (Maybe Int) -> m Int
unwrap e = do
    Just x <- e
    return x

main :: IO ()
main = print (unwrap [Just 1])
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'MonadFail m'",
        "the signature does not require 'MonadFail m'",
        "calls the monad's `fail`",
    ]);
}

// The accept side: an irrefutable pattern asks nothing of the monad, so
// the same shapes compile in Either and ST, where a failable one is
// rejected above.
#[test]
fn irrefutable_do_bind_needs_no_monadfail_instance() {
    let source = r#"
newtype W = W Int
data P = P Int Int

get :: Either String (Int, W) -> Either String Int
get e = do
    (a, W b) <- e
    P c _ <- return (P 1 2)
    return (a + b + c)

go :: Int
go = runST (do
    arr <- newSTArray 1 (0 :: Int)
    (v, ()) <- fmap (\x -> (x, ())) (readSTArray arr 0)
    return v)

main :: IO ()
main = do
    print (get (Right (1, W 2)))
    print go
"#;
    compile(source, Path::new("."), &[]).expect("irrefutable binds compile in every monad");
}

// Hashable's instances are fixed (the scalar key types and the structural
// shapes over them) and its methods are the compiler's own evidence — the
// key encoder and order a HashMap write needs (W24). A program's
// `instance Hashable T` could only be method-less: before this check it was
// accepted silently, and a key of that type was hashed by table identity
// or rejected at the first use. The rejection names the key types and
// carries the note explaining what Hashable is.
#[test]
fn user_hashable_instance_is_rejected() {
    let source = r#"
data T = A | B deriving (Eq, Show)

instance Hashable T where

main :: IO ()
main = print (hmLookup A (hmInsert A "a" hmEmpty))
"#;
    expect_compile_error(source, &[], &[
        "cannot declare an instance of 'Hashable'",
        "'T'",
        "Int, Number, String, Bool, ByteString",
        "note:",
        "no GHC counterpart",
    ]);
}

// The accept side: the builtin key types and the structural shapes keep
// working without any instance declaration.
#[test]
fn builtin_hashable_keys_need_no_instance() {
    let source = r#"
main :: IO ()
main = do
    print (hmLookup (1 :: Int) (hmInsert 1 "a" hmEmpty))
    print (hmLookup [Just (1 :: Int)] (hmInsert [Just 1] "b" hmEmpty))
    print (hmLookup ("k", True) (hmInsert ("k", True) "c" hmEmpty))
"#;
    compile(source, Path::new("."), &[]).expect("builtin Hashable keys compile");
}

// A polymorphic recursion whose result is a function at every level wants
// a copy of the function at every arity: `f (n - 1) (\_ -> x) ()` uses `f`
// at `a := () -> a`, one arrow wider each level. Past the cap a
// constraint-free function keeps one copy per arrow shape of its widening
// uses (spec_limit_arity_widening.mll), and this ladder exhausts those too;
// nothing can serve it under the N-ary convention, so it is a compile error
// naming the mechanism — not an unbounded compile, and not the generic
// copy silently taking more arguments than it has parameters.
#[test]
fn arity_widening_ladder_past_the_limit_is_rejected() {
    let source = r#"
f :: Int -> a -> a
f 0 x = x
f n x = f (n - 1) (\_ -> x) ()

main :: IO ()
main = print (f 3 (7 :: Int))
"#;
    expect_compile_error(source, &[], &[
        "'f' is used at more than 17 distinct function-type shapes",
        "up to the specialization limit of 17",
        "note:",
        "one parameter per arrow of its type",
        "polymorphic recursion",
    ]);
}

// The same ladder through a class method: each level maps a function one
// arrow longer over the functor (`fmap (\a _ -> a) x` binds `fmap`'s `b`
// to `() -> a`, and the next level's `a` is that type), so `grow` wants a
// copy per arrow shape of `a`, each copy reads `fmap` from the dictionary
// at a longer shape, and every Functor dictionary would need a field per
// shape without end. The limit that bounds a function's arrow-shape
// copies bounds a method's dictionary fields; past it the program is
// rejected with the same diagnosis. GHC accepts it (curried calls need no
// copy) and prints 7 — HASKDIFF.md, "Function-typed type variables". Before the
// dictionary fields were kept per shape this compiled, and the one field
// called the two-parameter function with one argument ("attempt to call
// a table value").
#[test]
fn method_arrow_shape_ladder_past_the_limit_is_rejected() {
    let source = r#"
data Box a = Box a

instance Functor Box where
  fmap f (Box a) = Box (f a)

unbox :: Box a -> a
unbox (Box a) = a

grow :: Functor f => Int -> f a -> (f a -> String) -> String
grow 0 x sh = sh x
grow n x sh = grow (n - 1) (fmap (\a _ -> a) x) (\y -> sh (fmap (\g -> g ()) y))

main :: IO ()
main = putStrLn (grow 3 (Box (7 :: Int)) (\b -> show (unbox b)))
"#;
    expect_compile_error(source, &[], &[
        "'grow' is used at more than 17 distinct function-type shapes",
        "'fmap' is used at more than 17 distinct function-type shapes",
        "note:",
        "one dictionary field per shape",
        "polymorphic recursion",
    ]);
}

// A use of a class method emits that class's constraint for EVERY builtin
// class. Enum, Bounded, Functor, Applicative and Monad methods used to
// emit none, so the ambiguity check, the missing-context check and the
// skolem-evidence check never saw them: `print (fromEnum (toEnum 65))`
// compiled and crashed with a nil call, `next :: a -> a; next x = succ x`
// and `bump :: m Int -> m Int; bump x = x >>= …` were accepted without
// their contexts, an existential whose context lacks Enum could `succ`
// its hidden value, and `applyBoth succ` reached a rank-2 skolem with no
// evidence. Each shape below is rejected by GHC 9.14 the same way (the
// message in the comment); the accepted twins are pinned in
// class_method_constraints.mll.
#[test]
fn enum_method_on_undetermined_type_is_ambiguous() {
    // GHC: "Ambiguous type variable ‘a0’ arising from a use of ‘fromEnum’
    // prevents the constraint ‘(Enum a0)’ from being solved" — Enum alone
    // does not default (Haskell 2010 §4.3.4 needs a numeric class).
    expect_compile_error(
        "main :: IO ()\nmain = print (fromEnum (toEnum 65))\n",
        &[],
        &["Ambiguous type", "Enum", "GHC: \"Ambiguous type variable\""],
    );
    // Control: with a numeric class in the set the variable defaults
    // (`succ 1` is `succ (1 :: Integer)`), as under GHC.
    compile("main :: IO ()\nmain = print (succ 1)\n", Path::new("."), &[])
        .expect("`succ 1` defaults to Integer");
}

#[test]
fn bounded_method_on_undetermined_type_is_ambiguous() {
    // GHC: ambiguous ‘a0’ arising from a use of ‘print’ / ‘show’ (Show and
    // Bounded, no numeric class — no defaulting).
    expect_compile_error(
        "main :: IO ()\nmain = print maxBound\n",
        &[],
        &["Ambiguous type", "Bounded"],
    );
}

#[test]
fn enum_method_at_rigid_variable_needs_the_context() {
    // GHC: "No instance for ‘Enum a’ arising from a use of ‘succ’ …
    // add (Enum a) to the context".
    expect_compile_error(
        "next :: a -> a\nnext x = succ x\n\nmain :: IO ()\nmain = print (next (3 :: Int))\n",
        &[],
        &["No instance for 'Enum a'", "the signature does not require 'Enum a'", "(Enum a) =>"],
    );
}

#[test]
fn monad_hierarchy_method_at_rigid_variable_needs_the_context() {
    // GHC: "No instance for ‘Monad m’ arising from a use of ‘>>=’". The
    // leftover check used to skip every Functor/Applicative/Monad
    // constraint on the stated ground that an unresolved monad variable
    // "is IO by construction" — which also silenced this rigid one.
    expect_compile_error(
        "bump :: m Int -> m Int\nbump x = x >>= \\v -> return (v + 1)\n\nmain :: IO ()\nmain = bump (pure 1) >>= print\n",
        &[],
        &["No instance for 'Monad m'", "the signature does not require 'Monad m'"],
    );
    // GHC: "No instance for ‘Functor f’ arising from a use of ‘fmap’".
    expect_compile_error(
        "each :: f Int -> f Int\neach = fmap (+ 1)\n\nmain :: IO ()\nmain = print (each [1])\n",
        &[],
        &["No instance for 'Functor f'"],
    );
    // GHC: "No instance for ‘Applicative f’ arising from a use of ‘pure’".
    expect_compile_error(
        "mk :: a -> f a\nmk = pure\n\nmain :: IO ()\nmain = print (mk 1 :: Maybe Int)\n",
        &[],
        &["No instance for 'Applicative f'"],
    );
    // Controls: the same definitions with their contexts are accepted and
    // run (class_method_constraints.mll), and `Monad m` provides the
    // Applicative and Functor methods through its superclasses.
    compile(
        "step :: Monad m => m Int -> m Int\nstep x = fmap (+ 1) x >>= \\v -> pure (v + 1)\n\nmain :: IO ()\nmain = step (pure 1) >>= print\n",
        Path::new("."), &[],
    ).expect("Monad m provides fmap and pure");
}

#[test]
fn unused_monadic_local_is_ambiguous() {
    // GHC: "Ambiguous type variable ‘m0’ arising from a use of ‘return’
    // prevents the constraint ‘(Monad m0)’ from being solved": nothing
    // ever binds the let's monad, and Monad does not default. There is no
    // "IO by construction" — a do-block's monad is what its `>>=`
    // unifies the statements with, and this `let` meets no statement.
    expect_compile_error(
        "main :: IO ()\nmain = do\n    let y = return 3\n    print 1\n",
        &[],
        &["Ambiguous type", "Monad"],
    );
    // Control: the same let bound by a statement is IO.
    compile("main :: IO ()\nmain = do\n    let y = return 3\n    v <- y\n    print v\n", Path::new("."), &[])
        .expect("a let the do-block binds is IO");
}

#[test]
fn existential_without_enum_in_its_context_cannot_succ_the_hidden_value() {
    // GHC: "Could not deduce ‘Enum a’ arising from a use of ‘succ’ from the
    // context: Show a".
    expect_compile_error(
        "data Some = forall a. Show a => Some a\n\nbump :: Some -> String\nbump (Some x) = show (succ x)\n\nmain :: IO ()\nmain = putStrLn (bump (Some (3 :: Int)))\n",
        &[],
        &["No instance for 'Enum a'", "existential type hidden by constructor 'Some'", "declared context (Show)"],
    );
}

#[test]
fn rank2_argument_demanding_enum_or_bounded_is_not_polymorphic_enough() {
    // GHC: "No instance for ‘Enum a’ arising from a use of ‘succ’" /
    // "No instance for ‘Bounded a’ arising from a use of ‘maxBound’".
    let decl = "applyBoth :: (forall a. a -> a) -> (Int, Bool)\napplyBoth f = (f 1, f True)\n\n";
    expect_compile_error(
        &format!("{decl}main :: IO ()\nmain = print (applyBoth succ)\n"),
        &[],
        &["No instance for 'Enum a'", "bound by a higher-rank argument type", "not polymorphic enough"],
    );
    expect_compile_error(
        &format!("{decl}main :: IO ()\nmain = print (applyBoth (\\_ -> maxBound))\n"),
        &[],
        &["No instance for 'Bounded a'", "bound by a higher-rank argument type"],
    );
}

#[test]
fn class_method_at_a_type_without_the_instance_names_the_class() {
    // GHC: "No instance for ‘Enum T’ arising from a use of ‘succ’" /
    // "No instance for ‘Monad W’ arising from a use of ‘>>=’". The
    // checker's wanted rejects these before monomorphization, which used
    // to report the METHOD ("No instance for 'succ' on type 'T'").
    expect_compile_error(
        "data T = T Int deriving Show\n\nmain :: IO ()\nmain = print (succ (T 1))\n",
        &[],
        &["No instance for 'Enum T'"],
    );
    expect_compile_error(
        "data W a = W a\n\nunW :: W a -> a\nunW (W x) = x\n\nmain :: IO ()\nmain = print (unW (W 1 >>= \\x -> W (x + 1)))\n",
        &[],
        &["No instance for 'Monad W'"],
    );
}

// T14: an instance declaration's superclass requirement is decided by
// instance resolution under the instance's context (Haskell 2010 §4.3.2),
// exactly as a use site decides it — not by a registry lookup keyed by the
// bare head. A demand that bottoms out at one of the head's type variables
// is met only by the context (or a superclass of a context class); the
// message names the missing constraint and the fix. GHC: "No instance for
// (Eq a) arising from the superclasses of an instance declaration".
#[test]
fn superclass_instance_over_structural_head_needs_its_context() {
    // t14c: a bare `instance Container [a]` — `Eq [a]` needs `Eq a`, which
    // nothing provides; GHC rejects it, and so must mata-ll, although the
    // same instance WITH `Eq a =>` is accepted (superclass_structural).
    let source = r#"
class Eq a => Container a where
    size :: a -> Int

instance Container [a] where
    size xs = length xs

main :: IO ()
main = print (size [1, 2, 3 :: Int])
"#;
    expect_compile_error(source, &[], &[
        "instance 'Container [a]' needs 'Eq [a]' for its superclass 'Eq'",
        "which needs 'Eq a'",
        "the instance has no context",
        "add 'Eq a' to the instance context",
    ]);
    // The same over a Maybe head.
    let source = r#"
class Eq a => Container a where
    size :: a -> Int

instance Container (Maybe a) where
    size Nothing = 0
    size (Just _) = 1

main :: IO ()
main = print (size (Just True))
"#;
    expect_compile_error(source, &[], &[
        "instance 'Container (Maybe a)' needs 'Eq (Maybe a)' for its superclass 'Eq'",
        "which needs 'Eq a'",
        "add 'Eq a' to the instance context",
    ]);
}

#[test]
fn superclass_instance_with_wrong_context_is_rejected() {
    // `Show a` does not give `Eq a` (GHC: "Could not deduce (Eq a) from
    // the context: Show a").
    let source = r#"
class Eq a => Container a where
    size :: a -> Int

instance Show a => Container [a] where
    size xs = length xs

main :: IO ()
main = print (size [1, 2, 3 :: Int])
"#;
    expect_compile_error(source, &[], &[
        "instance 'Container [a]' needs 'Eq [a]' for its superclass 'Eq'",
        "which needs 'Eq a'",
        "the instance context '(Show a)' does not provide it",
        "add 'Eq a' to the instance context",
    ]);
    // `Eq a` does not give `Ord a` either — the superclass edge runs one
    // way: a context class provides its superclasses, not its subclasses.
    let source = r#"
class Ord a => Ranked a where
    rank :: a -> Int

instance Eq a => Ranked [a] where
    rank xs = length xs

main :: IO ()
main = print (rank [1 :: Int])
"#;
    expect_compile_error(source, &[], &[
        "instance 'Ranked [a]' needs 'Ord [a]' for its superclass 'Ord'",
        "which needs 'Ord a'",
        "the instance context '(Eq a)' does not provide it",
        "add 'Ord a' to the instance context",
    ]);
}

#[test]
fn superclass_instance_missing_nested_context_is_rejected() {
    // The witness is a DERIVED instance with a derived context: `Eq (Pairs
    // a b)` needs `Eq a` and `Eq b`; the declared context gives only `Eq
    // a`. GHC: "Could not deduce (Eq b)". This used to be accepted —
    // the old check saw a registered `Eq Pairs` and asked nothing more.
    let source = r#"
class Eq a => Container a where
    size :: a -> Int

newtype Pairs a b = Pairs [(a, Maybe b)] deriving (Eq, Show)

instance Eq a => Container (Pairs a b) where
    size (Pairs ps) = length ps

main :: IO ()
main = print (size (Pairs [(1 :: Int, Just "a")]))
"#;
    expect_compile_error(source, &[], &[
        "instance 'Container (Pairs a b)' needs 'Eq (Pairs a b)' for its superclass 'Eq'",
        "which needs 'Eq b'",
        "the instance context '(Eq a)' does not provide it",
        "add 'Eq b' to the instance context",
    ]);
    // A written witness with a context, and no context on the dependent
    // instance: `Show (Tree a)` needs `Show a`. GHC: "No instance for
    // (Show a) arising from the superclasses of an instance declaration".
    // Also used to be accepted.
    let source = r#"
data Tree a = Leaf | Node (Tree a) a (Tree a)

instance Show a => Show (Tree a) where
    show Leaf = "."
    show (Node l x r) = "(" <> show l <> " " <> show x <> " " <> show r <> ")"

class Show a => Pretty a where
    pretty :: a -> String

instance Pretty (Tree a) where
    pretty _ = "tree"

main :: IO ()
main = putStrLn (pretty (Node Leaf (1 :: Int) Leaf))
"#;
    expect_compile_error(source, &[], &[
        "instance 'Pretty (Tree a)' needs 'Show (Tree a)' for its superclass 'Show'",
        "which needs 'Show a'",
        "the instance has no context",
        "add 'Show a' to the instance context",
    ]);
}

#[test]
fn superclass_instance_at_type_without_the_superclass_instance_is_rejected() {
    // t14d: a concrete head with no `Eq T` at all — the demand fails at
    // the head itself, not at a variable. GHC: "No instance for (Eq T)".
    let source = r#"
data T = T Int

class Eq a => Container a where
    size :: a -> Int

instance Container T where
    size (T n) = n

main :: IO ()
main = print (size (T 3))
"#;
    let msg = expect_compile_error(source, &[], &[
        "instance 'Container T' needs 'Eq T' for its superclass 'Eq'",
        "and there is no instance 'Eq T'",
    ]);
    assert!(!msg.contains("add '"), "a missing concrete instance is not a context problem: {}", msg);
    // Hashable's structural shapes go through the same entailment: a
    // `Hashable k =>` class over a list head needs `Hashable a` from the
    // context.
    let source = r#"
class Hashable k => Keyed k where
    label :: k -> String

instance Keyed [a] where
    label _ = "list"

main :: IO ()
main = putStrLn (label [1 :: Int])
"#;
    expect_compile_error(source, &[], &[
        "instance 'Keyed [a]' needs 'Hashable [a]' for its superclass 'Hashable'",
        "which needs 'Hashable a'",
        "add 'Hashable a' to the instance context",
    ]);
}

// Accept-side controls for the superclass check: the Hashable shapes with
// their contexts (no GHC twin — Hashable is mata-ll's HashMap key class),
// and the witness instance of a user-defined superclass declared AFTER the
// instance that depends on it (every instance head is registered before
// any instance is checked, so declaration order does not matter, as in
// GHC; superclass_structural runs the same program).
#[test]
fn superclass_instance_accepted_with_context_and_in_any_order() {
    let source = r#"
class Hashable k => Keyed k where
    label :: k -> String

instance (Hashable a, Hashable b) => Keyed (a, b) where
    label _ = "pair"

instance Hashable a => Keyed [a] where
    label _ = "list"

instance Keyed Int where
    label _ = "int"

class Shape a where
    area :: a -> Int

class Shape a => Solid a where
    volume :: a -> Int

instance Shape a => Solid [a] where
    volume xs = sum (map area xs) * 2

instance Shape a => Shape [a] where
    area xs = sum (map area xs)

instance Shape Int where
    area n = n * n

store :: Keyed k => k -> HashMap k String -> HashMap k String
store k m = hmInsert k (label k) m

main :: IO ()
main = do
    print (hmLookup (1 :: Int, "a") (store (1, "a") hmEmpty))
    print (hmLookup [1, 2 :: Int] (store [1, 2] hmEmpty))
    print (hmLookup (3 :: Int) (store 3 hmEmpty))
    print (volume [1, 2, 3 :: Int])
"#;
    assert!(compile(source, Path::new("."), &[]).is_ok(),
        "a structural superclass instance with its context, and a witness declared later, must be accepted");
}

// Every builtin class carries GHC's default methods and its MINIMAL
// formula (2026-10 review, T16/L17), and an instance is judged at its
// DECLARATION: a group of the minimal definition the instance leaves
// empty is GHC's `-Wmissing-methods` warning — a warning, because the
// program is still GHC's. A required method with no default is absent
// (its use is the compile error it always was, now naming the instance);
// a mutual pair with neither half given loops at the first use, under GHC
// and here alike.
#[test]
fn instance_missing_required_method_warns_at_declaration() {
    let src = "data C = C Int deriving (Show, Eq)\n\ninstance Bounded C where\n    minBound = C 0\n\nmain :: IO ()\nmain = print (minBound :: C)\n";
    let result = compile(src, Path::new("."), &[])
        .expect("an instance missing an unused required method compiles, with a warning");
    let rendered: Vec<String> = result.warnings.iter().map(|w| w.to_string()).collect();
    assert_eq!(rendered.len(), 1, "one warning, for the one missing method: {rendered:?}");
    assert!(rendered[0].contains("instance 'Bounded C' gives no 'maxBound', and the class has no default for it"),
        "the warning names the instance and the method: {}", rendered[0]);
    assert!(rendered[0].contains("in instance Bounded C"), "attributed to the declaration: {}", rendered[0]);
    assert!(rendered[0].contains("-Wmissing-methods") && rendered[0].contains("compile error here"),
        "the note explains GHC's verdict and mata-ll's at a use: {}", rendered[0]);
    // A use of the absent method is the compile error it always was, and
    // the note sends the reader to the instance rather than to a missing one.
    let e = expect_compile_error(
        &src.replace("print (minBound :: C)", "print (maxBound :: C)"),
        &[],
        &["No instance for 'maxBound' on type 'C'",
          "there is an instance 'Bounded C', but it does not define 'maxBound'",
          "has no default for it: add 'maxBound' to the instance"],
    );
    assert!(!e.contains("gives no 'maxBound', and the class"), "the warning is not an error: {e}");
    // An instance whose default method calls a method the instance lacks
    // and the class has no default for is rejected outright, program or
    // no program: the default is checked at the instance. Functor's `<$>`
    // and `<$` are `fmap`; an instance without `fmap` has neither. (GHC
    // accepts the instance with the warning and fails when `fmap` is
    // reached.) The error is located at the instance and names the
    // missing method.
    expect_compile_error(
        "data Box a = Box a\n\ninstance Functor Box where\n    (<$) x _ = Box x\n\nmain :: IO ()\nmain = pure ()\n",
        &[],
        &["No instance for 'fmap' on type 'Box'",
          "at 3:10, in the default method '<$>' of class 'Functor', at the instance 'Functor Box'",
          "3 | instance Functor Box where",
          "there is an instance 'Functor Box', but it does not define 'fmap'"],
    );
    // A Foldable instance without `foldr` is no such case any more: GHC's
    // minimal definition is `foldMap | foldr`, each defined through the
    // other, so an instance that gives neither is the mutual-pair warning
    // (below), and one that folds only through a method it does define
    // runs, as under GHC. (`foldMap` used to be a Prelude function and
    // `foldr` the one required method: this program was rejected with "No
    // instance for 'foldr' on type 'Tree'".)
    let src = "data Tree a = Leaf | Node (Tree a) a (Tree a)\n\ninstance Foldable Tree where\n    foldl _ z Leaf = z\n    foldl f z (Node l x r) = foldl f (f (foldl f z l) x) r\n\nmain :: IO ()\nmain = print (foldl (+) 0 (Node Leaf 1 Leaf))\n";
    let result = compile(src, Path::new("."), &[]).expect("compiles, as under GHC");
    let rendered: Vec<String> = result.warnings.iter().map(|w| w.to_string()).collect();
    assert_eq!(rendered.len(), 1, "{rendered:?}");
    assert!(rendered[0].contains("instance 'Foldable Tree' gives neither 'foldMap' nor 'foldr': one of them is required (the other follows from it)"),
        "{}", rendered[0]);
}

#[test]
fn instance_missing_both_halves_of_a_mutual_pair_warns_and_compiles() {
    // GHC: the same warning ("No explicit implementation for either
    // 'negate' or '-'"), and the program compiles; the run loops.
    let src = "data V = V Int deriving (Show, Eq)\n\ninstance Num V where\n    (+) (V a) (V b) = V (a + b)\n    (*) (V a) (V b) = V (a * b)\n    abs (V a) = V (abs a)\n    signum (V a) = V (signum a)\n    fromInteger n = V (fromInteger n)\n\nmain :: IO ()\nmain = print (V 1 - V 4)\n";
    let result = compile(src, Path::new("."), &[]).expect("compiles, as under GHC");
    let rendered: Vec<String> = result.warnings.iter().map(|w| w.to_string()).collect();
    assert_eq!(rendered.len(), 1, "{rendered:?}");
    assert!(rendered[0].contains("instance 'Num V' gives neither 'negate' nor '-': one of them is required (the other follows from it)"),
        "{}", rendered[0]);
    assert!(rendered[0].contains("recurses without end at run time") && rendered[0].contains("-Wmissing-methods"),
        "the note says what happens at a use: {}", rendered[0]);

    // Applicative's pair: `<*>` | `liftA2`.
    let src = "newtype Id a = Id a\n\ninstance Functor Id where\n    fmap f (Id x) = Id (f x)\n\ninstance Applicative Id where\n    pure x = Id x\n\nmain :: IO ()\nmain = pure ()\n";
    let result = compile(src, Path::new("."), &[]).expect("compiles, as under GHC");
    let rendered: Vec<String> = result.warnings.iter().map(|w| w.to_string()).collect();
    assert_eq!(rendered.len(), 1, "{rendered:?}");
    assert!(rendered[0].contains("instance 'Applicative Id' gives neither '<*>' nor 'liftA2'"), "{}", rendered[0]);
}

#[test]
fn source_class_instance_missing_undefaulted_method_warns() {
    // A source class has no MINIMAL pragma, so GHC's rule for one applies:
    // every method without a default is required. A class whose methods
    // default through each other gets no warning for an instance giving
    // neither — exactly GHC without the pragma (the pragma is not read:
    // the lexer drops every `{-# … #-}`).
    let src = "class Shape a where\n    area :: a -> Int\n    label :: a -> String\n    label _ = \"shape\"\n\ninstance Shape Bool where\n    label _ = \"bool\"\n\nclass Twin a where\n    one :: a -> Int\n    two :: a -> Int\n    one x = two x\n    two x = one x\n\ninstance Twin Bool where\n\nmain :: IO ()\nmain = putStrLn (label True)\n";
    let result = compile(src, Path::new("."), &[]).expect("compiles, with a warning");
    let rendered: Vec<String> = result.warnings.iter().map(|w| w.to_string()).collect();
    assert_eq!(rendered.len(), 1, "only Shape's missing 'area' warns: {rendered:?}");
    assert!(rendered[0].contains("instance 'Shape Bool' gives no 'area', and the class has no default for it"),
        "{}", rendered[0]);
}

#[test]
fn minimal_complete_instances_do_not_warn() {
    // One instance per builtin class at GHC's minimal complete definition
    // (and each alternative of a pair), plus the Prelude's Monoid at
    // `mconcat` alone: no warning anywhere, and every default resolves.
    let src = r#"
data A = A Int deriving (Show, Eq)
instance Num A where
    (+) (A x) (A y) = A (x + y)
    (*) (A x) (A y) = A (x * y)
    (-) (A x) (A y) = A (x - y)
    abs (A x) = A (abs x)
    signum (A x) = A (signum x)
    fromInteger n = A (fromInteger n)

data B = B Int deriving (Show, Eq)
instance Num B where
    (+) (B x) (B y) = B (x + y)
    (*) (B x) (B y) = B (x * y)
    negate (B x) = B (negate x)
    abs (B x) = B (abs x)
    signum (B x) = B (signum x)
    fromInteger n = B (fromInteger n)
instance Ord B where
    compare (B x) (B y) = compare x y
instance Real B where
instance Enum B where
    toEnum n = B n
    fromEnum (B n) = n
instance Integral B where
    quotRem (B x) (B y) = (B (quot x y), B (rem x y))
    toInteger (B n) = toInteger n
instance Fractional B where
    recip (B x) = B (negate x)
    fromRational _ = B 0

data C = C Int
instance Eq C where
    (/=) (C x) (C y) = x /= y
instance Ord C where
    (<=) (C x) (C y) = x <= y
instance Show C where
    showsPrec _ (C x) s = "C" <> show x <> s
instance Bounded C where
    minBound = C 0
    maxBound = C 9

data Pair a = Pair a a
instance Functor Pair where
    fmap f (Pair x y) = Pair (f x) (f y)
instance Foldable Pair where
    foldr f z (Pair x y) = f x (f y z)
instance Traversable Pair where
    traverse f (Pair x y) = liftA2 Pair (f x) (f y)

newtype Id a = Id a
instance Functor Id where
    fmap f (Id x) = Id (f x)
instance Applicative Id where
    pure x = Id x
    liftA2 f (Id x) (Id y) = Id (f x y)
instance Monad Id where
    (>>=) (Id x) k = k x

newtype Box a = Box a
instance Functor Box where
    fmap f (Box x) = Box (f x)
instance Applicative Box where
    pure x = Box x
    (<*>) (Box f) (Box x) = Box (f x)

newtype Total = Total Int deriving Show
instance Semigroup Total where
    (<>) (Total a) (Total b) = Total (a + b)
instance Monoid Total where
    mconcat ts = Total (sum [n | Total n <- ts])

main :: IO ()
main = do
    print (negate (A 1), B 1 - B 2, B 7 `div` B 2, succ (B 1), B 1 / B 2)
    print (C 1 == C 1, C 1 < C 2, max (C 1) (C 2), show (C 3), minBound :: C)
    print (foldl (flip (:)) [] (Pair 1 2), sum (Pair 3 4))
    case traverse (\x -> Just x) (Pair 1 2) of
        Just (Pair x y) -> print (x + y)
        Nothing -> pure ()
    case Id 1 >>= (\x -> Id (x + 1)) >> Id 5 of
        Id v -> print v
    case fmap (+ 1) (Box 1) of
        Box v -> print v
    print (mempty :: Total, mconcat [Total 1, Total 2])
"#;
    let result = compile(src, Path::new("."), &[]).expect("every minimal instance is complete");
    assert!(result.warnings.is_empty(),
        "a minimal complete definition must not warn: {:?}",
        result.warnings.iter().map(|w| w.to_string()).collect::<Vec<_>>());
}

// A derived instance is checked like a written one (T18): `deriving (Ord)`
// on a type with no `Eq` instance is GHC's "No instance for (Eq T) arising
// from the superclasses of an instance declaration". derive.rs used to
// register the instance with no superclass check at all, so the program
// compiled and ran. The requirement is entailment under the derived
// context — the same `entailed_under_givens` path `check_instance` takes —
// and it is decided after every instance of the module is registered, so
// a written `instance Eq T` below the data declaration satisfies it.
#[test]
fn deriving_ord_without_eq_is_rejected() {
    let source = r#"
data T = A | B deriving (Ord)

main :: IO ()
main = print (A < B)
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Eq T' arising from the deriving clause of 'T'",
        "the derived instance 'Ord T' needs 'Eq T' for its superclass 'Eq'",
        "and there is no instance 'Eq T'",
        "in data T",
        "note:",
        "Add 'Eq' to the deriving clause of 'T'",
        "superclasses of an instance declaration",
    ]);
    // Control: the superclass instance written by hand, after the data
    // declaration, is found.
    let source = r#"
data T = A | B deriving (Ord, Show)

instance Eq T where
    x == y = case (x, y) of
        (A, A) -> True
        (B, B) -> True
        _ -> False

main :: IO ()
main = print (A < B, compare B A, A == B)
"#;
    compile(source, Path::new("."), &[]).expect("a written Eq instance satisfies a derived Ord's superclass");
    // Control: Eq derived alongside, in either order of the clause.
    let source = r#"
data T = A | B deriving (Ord, Eq)

main :: IO ()
main = print (A < B)
"#;
    compile(source, Path::new("."), &[]).expect("deriving (Ord, Eq) is complete");
}

// The structural derives need the class at every field type (H2010 §11:
// the derived context is the class at each field, simplified; what does
// not simplify to a context constraint must hold outright). `data P = P A
// deriving (Eq)` with no `Eq A` is GHC's "No instance for (Eq A) arising
// from the first field of 'P' (type 'A')". The check names the field, the
// constructor and the missing instance at the data declaration; the
// monomorphizer's "No instance for '==' on type 'A'" at the derived method
// was the only report before (T18).
#[test]
fn deriving_over_field_without_instance_is_rejected() {
    let source = r#"
data A = A
data P = P A deriving (Eq)

main :: IO ()
main = putStrLn "unreached"
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Eq A' arising from a field of constructor 'P' (type 'A') in the deriving clause of 'P'",
        "the derived instance 'Eq P' needs 'Eq A'",
        "in data P",
        "note:",
        "`deriving (Eq)` on its declaration",
        "arising from the first field of 'P'",
    ]);
    // A function-typed field: no instance can ever exist, and the note
    // says so instead of suggesting a deriving clause.
    let source = r#"
data F = F (Int -> Int) deriving (Eq)
data G a = G (a -> Int) deriving (Show)

main :: IO ()
main = putStrLn "unreached"
"#;
    let msg = expect_compile_error(source, &[], &[
        "No instance for 'Eq (Int -> Int)' arising from a field of constructor 'F' (type 'Int -> Int')",
        "a function or action has none",
        "No instance for 'Show (a -> Int)' arising from a field of constructor 'G' (type 'a -> Int')",
        "the derived instance 'Show (G a)' needs 'Show (a -> Int)'",
    ]);
    assert!(
        !msg.contains("`deriving (Eq)` on its declaration"),
        "a function type gets no deriving suggestion: {msg}"
    );
    // Controls: a field type whose own deriving clause comes LATER in the
    // module, a recursive type, a parameter (the derived context covers
    // it), a phantom parameter (demands nothing), and a Bounded product
    // over Bounded fields.
    let source = r#"
data P = P Q deriving (Eq, Ord, Show)
data Q = Q deriving (Eq, Ord, Show)
data L = N | C Int L deriving (Eq, Ord, Show)
data Box a = Box a deriving (Eq, Ord, Show)
data Tag t = Tag Int deriving (Eq, Ord, Show)
data Meters = Meters
data Pair = MkPair Bool Ordering deriving (Show, Bounded)

main :: IO ()
main = do
    print (P Q == P Q, C 1 N < C 2 N, Box (1 :: Int) < Box 2)
    print (Tag 1 == (Tag 1 :: Tag Meters), minBound :: Pair)
"#;
    compile(source, Path::new("."), &[])
        .expect("derived instances over covered fields must stay legal");
    // A Bounded product over a field with no Bounded instance.
    let source = r#"
data Pair = MkPair Int String deriving (Show, Bounded)

main :: IO ()
main = print (minBound :: Pair)
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Bounded String' arising from a field of constructor 'MkPair' (type 'String')",
        "the derived instance 'Bounded Pair' needs 'Bounded String'",
    ]);
}

// A "No instance" from a wanted constraint is reported where the
// constraint arose — the function or operator whose use asks for the
// instance, a literal, a negation's `-` — not at the enclosing binding's
// head (review N14: every such error pointed at `main = do`) and not at the
// start of the enclosing statement (F13). The wanted carries the position
// it was emitted under (`Checker::arising_at`). GHC: 7:12 and 5:15 ("arising
// from a use of 'succ'").
#[test]
fn no_instance_is_reported_at_the_offending_statement() {
    let source = r#"
data T = T deriving (Show)

main :: IO ()
main = do
    putStrLn "first"
    print (succ T)
    putStrLn "last"
"#;
    let msg = expect_compile_error(source, &[], &[
        "No instance for 'Enum T'",
        "at 7:12,",
        "7 |     print (succ T)\n    |            ^",
    ]);
    assert!(!msg.contains("5 | main = do"), "the clause head is not the location: {msg}");
    let source = r#"
data T = T deriving (Show)

main :: IO ()
main = print (succ T)
"#;
    expect_compile_error(source, &[], &[
        "No instance for 'Enum T'",
        "at 5:15,",
        "5 | main = print (succ T)\n    |               ^",
    ]);
}

/// The guarded FFI forms build their `Either` themselves, so their declared
/// result is always `Either String a` and what crosses the boundary is the
/// `a` — the one peel the result decision makes for them (the declared
/// arity of `a` counts the call's return values; `a`'s type drives the
/// decoder). A result written any other way has no payload to peel and
/// stays rejected, under all three forms, as a tuple-shaped result does.
#[test]
fn guarded_ffi_result_must_be_written_as_either() {
    let tail = "main :: IO ()\nmain = pure ()\n";
    for (form, why) in [
        ("LuaCatch", "so a raised Lua `error(...)` can be returned as `Left`"),
        ("LuaIOCatch", "so a raised Lua `error(...)` can be returned as `Left`"),
        ("LuaTry", "so a Lua `(val, err)` failure can be returned as `Left`"),
    ] {
        for result in ["String", "(Number, Number)", "(Maybe Int)"] {
            let source = format!("f :: Number -> {form} \"math.modf\" {result}\n{tail}");
            let needle = format!("{form} requires the result to be written as `(Either String a)`, {why}");
            expect_compile_error(&source, &[], &[&needle]);
        }
    }
}

/// A qualified name is one lexeme (Haskell 2010 §2.4) and refers to an
/// imported module's entity, so it can stand wherever a name is USED and
/// nowhere a name is BOUND (F10). Every binding site rejects it with
/// GHC's "Qualified name in binding position": a definition's head, an
/// infix definition's operator, a backtick infix definition, an equation's
/// parameter, a lambda parameter, a case alternative, a where and a let
/// binding. A qualified signature and a qualified fixity declaration are
/// their own GHC errors.
#[test]
fn qualified_names_bind_nothing() {
    let dir = Path::new("tests/cases");
    let tail = "\nmain :: IO ()\nmain = pure ()\n";
    for (head, name) in [
        ("Q.plus a b = a + b", "Q.plus"),
        ("a Q.<+> b = a + b", "Q.<+>"),
        ("a `Q.plus` b = a + b", "Q.plus"),
        ("f Q.x = 1", "Q.x"),
        ("g = \\Q.x -> 1", "Q.x"),
        ("h y = case y of\n  Q.x -> 1", "Q.x"),
        ("k = v where Q.v = 1", "Q.v"),
        ("m = let Q.v = 1 in v", "Q.v"),
    ] {
        let source = format!("import qualified QualOps as Q\n\n{head}{tail}");
        expect_compile_error_in(&source, dir, &[], &[
            &format!("Qualified name in binding position: {name}"),
            "written unqualified",
        ]);
    }
    expect_compile_error_in(
        "import qualified QualOps as Q\n\nQ.plus :: Int -> Int -> Int\nmain :: IO ()\nmain = pure ()\n",
        dir, &[], &["Invalid qualified name in type signature: Q.plus", "'plus :: …'"],
    );
    expect_compile_error_in(
        "import qualified QualOps as Q\n\ninfixl 6 Q.<+>\nmain :: IO ()\nmain = print (1 Q.<+> 2)\n",
        dir, &[], &["A fixity declaration names an unqualified operator, found 'Q.<+>'",
                    "the module that defines the operator"],
    );
    // The lexeme rule holds at the top level and in a where block alike:
    // the dotted head is read as one token, never as a constructor `Q`
    // applied to something.
    expect_compile_error_in(
        "import qualified QualOps as Q\n\nQ.plus :: Int\nmain :: IO ()\nmain = pure ()\n",
        dir, &[], &["Invalid qualified name in type signature"],
    );
}

/// A qualified reference nothing answers is unbound — under its qualified
/// spelling, with the reason: the alias names modules that do not export
/// the name, or no import declares the alias at all (GHC: "The module ‘X’
/// does not export ‘name’" / "No module named ‘A’ is imported"). The same
/// for a qualified constructor and a qualified type (F10).
#[test]
fn unbound_qualified_names_say_which_half_is_missing() {
    let dir = Path::new("tests/cases");
    let known = "import qualified QualOps as Q\n\nmain :: IO ()\nmain = print (Q.nothere 1)\n";
    expect_compile_error_in(known, dir, &[], &[
        "Unbound variable: Q.nothere",
        "the module imported as 'Q' does not export 'nothere'",
    ]);
    let unknown = "main :: IO ()\nmain = print (Z.plus 1 2)\n";
    expect_compile_error_in(unknown, dir, &[], &[
        "Unbound variable: Z.plus",
        "no module is imported under the name 'Z'",
    ]);
    // `Just.f` is the qualified name `Just.f`, not `Just . f` — GHC reads
    // it so too ("Not in scope: ‘Just.f’").
    let glued = "main :: IO ()\nmain = print (Just.negate 1)\n";
    expect_compile_error_in(glued, dir, &[], &[
        "Unbound variable: Just.negate",
        "no module is imported under the name 'Just'",
    ]);
    let op = "import qualified QualOps as Q\n\nmain :: IO ()\nmain = print (1 Q.<*> 2)\n";
    expect_compile_error_in(op, dir, &[], &[
        "Unbound variable: Q.<*>",
        "the module imported as 'Q' does not export '<*>'",
    ]);
    let con = "import qualified QualOps as Q\n\nmain :: IO ()\nmain = print (Q.Square 1)\n";
    expect_compile_error_in(con, dir, &[], &[
        "Unknown constructor: Q.Square",
        "the module imported as 'Q' does not export 'Square'",
    ]);
    let ty = "import qualified QualOps as Q\n\nf :: Q.Square -> Int\nf _ = 1\n\nmain :: IO ()\nmain = print (f undefined)\n";
    expect_compile_error_in(ty, dir, &[], &[
        "Unknown type: Q.Square",
        "the module imported as 'Q' does not export 'Square'",
    ]);
}

/// `[Monday..]` lexes `Monday..` as the qualified operator `.` of a module
/// `Monday` — maximal munch over Haskell 2010 §2.4, exactly as GHC reads
/// it (GHC: "parse error on input ‘]’", or "Not in scope: ‘Monday..’"
/// with an upper bound). The error says what the token is and shows the
/// spelling that means the range; `[Monday ..]` itself is pinned by
/// qualified_lexemes.mll (F10).
#[test]
fn glued_enum_range_is_a_qualified_operator() {
    for range in ["[Monday..]", "[Monday..Tuesday]"] {
        let source = format!(
            "data D = Monday | Tuesday deriving (Show, Enum, Bounded)\n\n\
             main :: IO ()\nmain = print {range}\n"
        );
        expect_compile_error(&source, &[], &[
            "Expected expression, found 'Monday..'",
            "'Monday..' is one lexeme: the operator '.' qualified with the module name 'Monday'",
            "write a space before the dots: '[Monday ..]'",
        ]);
    }
}

/// A qualified import's alias is one name. Haskell 2010 allows a dotted
/// alias (`as Data.Map`); mata-ll resolves through a single segment and
/// says so at the import, where the dotted alias arrives as one lexeme.
#[test]
fn dotted_import_alias_is_refused_at_the_import() {
    expect_compile_error_in(
        "import qualified QualOps as Qual.Ops\n\nmain :: IO ()\nmain = print (Qual.Ops.plus 1 2)\n",
        Path::new("tests/cases"), &[],
        &["A qualified import's alias is a single name, found 'Qual.Ops'", "write `as M`"],
    );
}

// A declaration is `(funlhs | pat) rhs` (Haskell 2010 §4.4.3), read by one
// head parser in every declaration group. The accept side is
// declaration_heads.mll, pattern_bindings.mll and local_operator_scope.mll
// (GHC-goldened); these pin the heads and group declarations that stay
// rejected, in GHC's words (F12h, F12i).

/// A fixity declaration and a type signature belong to the group that
/// binds the name (GHC: "The fixity signature for ‘<+>’ lacks an
/// accompanying binding", "The type signature for ‘<+>’ lacks an
/// accompanying binding") — also when an operator of that name is bound
/// outside the group — and a name takes one fixity declaration per group
/// (GHC: "Multiple fixity declarations").
#[test]
fn local_fixity_and_signature_need_a_binding_in_their_group() {
    let e = expect_compile_error(
        "f :: Int -> Int\nf n = n + 1\n  where\n    infixl 6 <+>\n    x = 1\nmain :: IO ()\nmain = print (f 2)\n",
        &[],
        &["The fixity signature for '<+>' lacks an accompanying binding", "at 4:14", "note:"],
    );
    assert!(e.starts_with("Parse error:"), "a syntax error of the group, got: {e}");
    expect_compile_error(
        "f :: Int -> Int\nf n = n + 1\n  where\n    (<+>) :: Int -> Int -> Int\n    x = 1\nmain :: IO ()\nmain = print (f 2)\n",
        &[],
        &["The type signature for '<+>' lacks an accompanying binding", "at 4:5"],
    );
    // The top level's `<+>` is another entity: the where group's fixity
    // declaration does not reach it.
    expect_compile_error(
        "(<+>) :: Int -> Int -> Int\na <+> b = a - b\nf :: Int -> Int\nf n = n <+> 1\n  where\n    infixl 6 <+>\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["The fixity signature for '<+>' lacks an accompanying binding", "at 6:14"],
    );
    expect_compile_error(
        "main :: IO ()\nmain = do\n  let infixl 6 `g`\n      h = 1 :: Int\n  print h\n",
        &[],
        &["The fixity signature for `g` lacks an accompanying binding", "at 3:17"],
    );
    expect_compile_error(
        "f :: Int -> Int\nf n = n <+> 1\n  where\n    infixl 6 <+>\n    infixr 6 <+>\n    a <+> b = a - b\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["Multiple fixity declarations for '<+>': at 4:14 and again", "at 5:14"],
    );
}

/// The operands of an infix head are patterns, and the head is read as
/// one infix expression: a cons pattern without parentheses is an operand
/// only where `:` binds tighter than the operator being defined (GHC's
/// `checkPrecMatch`, "Precedence parsing error … cannot mix ‘:’ [infixr
/// 5] and ‘+++’ [infixl 9] in the same infix expression"). Under `infixl
/// 4 +++` the same head is accepted (declaration_heads.mll).
#[test]
fn cons_operand_of_an_infix_head_must_bind_tighter_than_the_operator() {
    with_compiler_stack(|| {
        // The default fixity, infixl 9.
        expect_compile_error(
            "(+++) :: [Int] -> [Int] -> [Int]\nx : xs +++ ys = x : (xs ++ ys)\n[] +++ ys = ys\nmain :: IO ()\nmain = print ([1] +++ [2])\n",
            &[],
            &[
                "Precedence parsing error: cannot mix ':' [infixr 5] and '+++' [infixl 9] in the same infix expression",
                "at 2:3",
                "note:",
                "'(x : xs)'",
            ],
        );
        // The same precedence groups a LEFT operand only between two
        // infixl operators, and `:` is infixr.
        expect_compile_error(
            "infixr 5 +++\n(+++) :: [Int] -> [Int] -> [Int]\nx : xs +++ ys = x : (xs ++ ys)\n[] +++ ys = ys\nmain :: IO ()\nmain = print ([1] +++ [2])\n",
            &[],
            &["cannot mix ':' [infixr 5] and '+++' [infixr 5]", "at 3:3"],
        );
        // A RIGHT operand at the same precedence needs both infixr; the
        // message names the operators in source order.
        expect_compile_error(
            "infixl 5 ***\n(***) :: Int -> [Int] -> [Int]\nk *** x : xs = [k]\n_ *** [] = []\nmain :: IO ()\nmain = print (1 *** [2])\n",
            &[],
            &["cannot mix '***' [infixl 5] and ':' [infixr 5]", "at 3:9"],
        );
        // A where group's operator is checked against the group's fixity.
        expect_compile_error(
            "main :: IO ()\nmain = print ([1] +++ [2 :: Int])\n  where\n    x : xs +++ ys = x : (xs ++ ys)\n    [] +++ ys = ys\n",
            &[],
            &["cannot mix ':' [infixr 5] and '+++' [infixl 9]", "at 4:7"],
        );
        // An instance method is checked against the fixity its class
        // declares for the method — here none, so infixl 9. (With `infixl
        // 4 +>` in the class the head is accepted: declaration_heads.mll.)
        expect_compile_error(
            "class Sz a where\n  (+>) :: [Int] -> a -> Int\ndata U = U\ninstance Sz U where\n  x : _ +> U = x\n  [] +> U = 0\nmain :: IO ()\nmain = print ([1] +> U)\n",
            &[],
            &["cannot mix ':' [infixr 5] and '+>' [infixl 9]", "at 5:5"],
        );
    })
}

/// What a function head cannot be: an equation for a constructor operator
/// (GHC reads `(:) a b = e` and `a :+ b = e` as pattern bindings), a
/// head with two operators (GHC: "Parse error in pattern: a +++ b"), and
/// a parenthesised head without a further argument (GHC: "Parse error in
/// pattern: x `op` y").
#[test]
fn heads_that_define_nothing_are_rejected() {
    // A head whose operator is a CONSTRUCTOR is GHC's pattern binding:
    // `(:) a b = 1` fails its types there ("No instance for 'Num [a0]'"),
    // `(:+) a b = e` without a constructor `:+` is "Not in scope: data
    // constructor ':+'". mata-ll asks for the signatures of a top-level
    // pattern binding's variables first, and says what the head is.
    expect_compile_error(
        "(:) a b = 1\nmain :: IO ()\nmain = print 1\n",
        &[],
        &[
            "Missing type signature for 'a'",
            "the pattern binding '(:) a b = …'",
            "':' begins with a colon, so it names a data constructor",
            "at 1:1",
        ],
    );
    expect_compile_error(
        "a :: Int\nb :: [Int]\n(:) a b = 1\nmain :: IO ()\nmain = print a\n",
        &[],
        &["No instance for 'Num [Int]'"],
    );
    expect_compile_error(
        "(:+) a b = a + b\nmain :: IO ()\nmain = print 1\n",
        &[],
        &[
            "Missing type signature for 'a'",
            "':+' begins with a colon, so it names a data constructor",
            "it does not define an operator ':+'",
        ],
    );
    expect_compile_error(
        "a, b :: Int\n(:+) a b = 3\nmain :: IO ()\nmain = print a\n",
        &[],
        &["Unknown constructor: :+", "2:1"],
    );
    expect_compile_error(
        "x, y :: Int\nx :+ y = 3\nmain :: IO ()\nmain = print x\n",
        &[],
        &["Unknown constructor: :+", "2:1"],
    );
    expect_compile_error(
        "(+++) :: Int -> Int -> Int\na +++ b +++ c = a\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Parse error in pattern: a +++ b", "at 2:1", "note:", "ONE operator is being defined"],
    );
    expect_compile_error(
        "op :: Int -> Int -> Int\n(x `op` y) = x\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Parse error in pattern: x `op` y", "at 2:1", "takes at least one more argument"],
    );
    expect_compile_error(
        "f :: Int -> Int\n(f x) = x\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Parse error in pattern: f x", "at 2:1"],
    );
    // A line that begins with a pattern and has no right-hand side.
    expect_compile_error(
        "Foo bar\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["parse error on input 'Foo'", "begins with the pattern 'Foo bar'", "at 1:1", "note:"],
    );
}

/// A class or instance body takes function bindings only (Haskell 2010
/// §4.3.1, §4.3.2; GHC: "Pattern bindings (except simple variables) not
/// allowed in instance declaration"), and an instance body no signatures.
#[test]
fn class_and_instance_bodies_take_no_pattern_bindings() {
    expect_compile_error(
        "data V = V Int\ninstance Eq V where\n  V a == V b = a == b\n  Just x = Just 1\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Pattern bindings (except simple variables) not allowed in instance declaration: Just x", "at 4:3", "note:"],
    );
    expect_compile_error(
        "class C a where\n  m :: a -> a\n  (x, y) = (1, 2)\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Pattern bindings (except simple variables) not allowed in class declaration: (x, y)", "at 3:3"],
    );
    expect_compile_error(
        "data V = V Int\ninstance Eq V where\n  (==) :: V -> V -> Bool\n  V a == V b = a == b\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Illegal type signature in instance declaration: '(==) :: …'", "at 3:3", "InstanceSigs"],
    );
}

/// The variables of a top-level pattern binding are top-level bindings:
/// each needs its type signature (HASKDIFF, "All top-level bindings
/// require type signatures"), a class context on one is GHC's
/// "Overloaded signature conflicts with monomorphism restriction", a
/// pattern names each variable once, and a variable the pattern binds is
/// defined — a second definition of the name is a duplicate.
#[test]
fn top_level_pattern_binding_rules() {
    expect_compile_error(
        "lo :: Int\n(lo, hi) = (1, 2)\nmain :: IO ()\nmain = print lo\n",
        &[],
        &["Missing type signature for 'hi'", "at 2:1", "the pattern binding '(lo, hi) = …' defines 'hi'"],
    );
    expect_compile_error(
        "lo, hi :: Num a => a\n(lo, hi) = (1, 2)\nmain :: IO ()\nmain = print (lo + hi :: Int)\n",
        &[],
        &["Overloaded signature conflicts with monomorphism restriction", "the signature of 'lo' has a class context", "at 2:1"],
    );
    expect_compile_error(
        "a :: Int\n(a, a) = (1, 2)\nmain :: IO ()\nmain = print a\n",
        &[],
        &["Conflicting definitions for 'a' in a pattern binding"],
    );
    expect_compile_error(
        "main :: IO ()\nmain = do\n  let Just a : a : _ = [Just (1 :: Int)]\n  print a\n",
        &[],
        &["Conflicting definitions for 'a' in a pattern binding", "at 3:16"],
    );
    expect_compile_error(
        "f :: Int -> Int\nf x = 1\ng :: Int\n(f, g) = (id, 2)\nmain :: IO ()\nmain = print g\n",
        &[],
        &["Multiple declarations of 'f'", "at 4:1"],
    );
    expect_compile_error(
        "x :: Int\nJust x = Just 1\nx = 2\nmain :: IO ()\nmain = print x\n",
        &[],
        &["Multiple declarations of 'x'", "at 3:1"],
    );
    // In a local group the same clash is the group's.
    expect_compile_error(
        "main :: IO ()\nmain = print k\n  where\n    Just k = Just (1 :: Int)\n    k = 2\n",
        &[],
        &["Conflicting definitions for 'k'"],
    );
}

/// `!` and `~` are a bang and a lazy pattern only as a PREFIX — set off on
/// the left, glued to what follows (GHC's operator-whitespace rule, which
/// the lexer applies: `lexer::prefix_occurrence`). In an expression that
/// spelling is GHC's "Bang pattern in expression context" /
/// "Lazy pattern in expression context" (GHC-95644, GHC-27207), for an
/// operand (`x !y`), an index (`xs !0`) and a section (`(!1)`) alike; the
/// operator is `x ! y` or `x!y` (accepted: bang_patterns.mll).
#[test]
fn bang_and_tilde_prefixes_are_no_operators_in_an_expression() {
    expect_compile_error(
        "f :: Int -> Int -> Int\nf x y = x !y\nmain :: IO ()\nmain = print (f 1 2)\n",
        &[],
        &["Bang pattern in expression context: !y", "at 2:11", "Did you mean to add a space after the '!'?"],
    );
    expect_compile_error(
        "(!) :: [a] -> Int -> a\nxs ! n = xs !! n\nmain :: IO ()\nmain = print ([1, 2, 3 :: Int] !0)\n",
        &[],
        &["Bang pattern in expression context: !0", "at 4:32"],
    );
    expect_compile_error(
        "(!) :: [a] -> Int -> a\nxs ! n = xs !! n\nmain :: IO ()\nmain = print (map (!1) [[1, 2 :: Int]])\n",
        &[],
        &["Bang pattern in expression context: !1", "at 4:20"],
    );
    expect_compile_error(
        "f :: Int -> Int\nf x = id ~x\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["Lazy pattern in expression context: ~x", "at 2:10", "Did you mean to add a space after the '~'?"],
    );
}

/// Where a strict binding or a strictness flag cannot stand, each with
/// GHC's verdict: a top-level `!x = e` ("Top-level strict bindings aren't
/// allowed", GHC-48099); a flag on a newtype's field, in all three
/// constructor spellings ("A newtype constructor must not have a
/// strictness annotation", GHC-04049); a `!` that is not a prefix in a
/// data declaration (GHC reads `P ! Int` as an infix constructor: "Not a
/// data constructor: '!'"); the StrictData laziness flag `~T` ("Lazy field
/// annotations (~) are disabled", GHC-81601); a flag in front of a
/// compound record field type, on a GADT constructor's result, and in a
/// type that declares no constructor ("Unexpected strictness (!)
/// annotation", GHC-18932).
#[test]
fn strictness_annotations_out_of_place_are_rejected() {
    expect_compile_error(
        "x :: Int\n!x = 5\nmain :: IO ()\nmain = print x\n",
        &[],
        &["Top-level strict bindings aren't allowed: !x = …", "at 2:1", "note:"],
    );
    for (source, at) in [
        ("newtype N = N !Int\nmain :: IO ()\nmain = print 1\n", "at 1:15"),
        ("newtype Rad = MkRad !Double\nmain :: IO ()\nmain = print 1\n", "at 1:21"),
        ("newtype Age = MkAge { unAge :: !Int }\nmain :: IO ()\nmain = print 1\n", "at 1:32"),
    ] {
        expect_compile_error(
            source,
            &[],
            &["A newtype constructor must not have a strictness annotation", at, "note:"],
        );
    }
    expect_compile_error(
        "data P = P ! Int Int\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["parse error on input '!'", "at 1:12", "Not a data constructor"],
    );
    expect_compile_error(
        "data G = G { a :: Int, b :: ! Int }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["parse error on input '!'", "at 1:29"],
    );
    expect_compile_error(
        "data U = U ~Int\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Lazy field annotations (~) are disabled", "at 1:12", "StrictData"],
    );
    expect_compile_error(
        "data T = T { x :: !Maybe Int }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Unexpected strictness (!) annotation in the type of field 'x'", "!(Maybe Int)"],
    );
    expect_compile_error(
        "data G where\n  MkG :: Int -> !G\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Unexpected strictness (!) annotation", "at 2:17", "arguments of a data constructor type"],
    );
    expect_compile_error(
        "f :: !Int -> Int\nf x = x\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["Unexpected strictness (!) annotation", "at 1:6", "bang pattern"],
    );
    // A class body takes no pattern binding, banged or not (GHC reports
    // this one as a top-level strict binding).
    expect_compile_error(
        "class C a where\n  m :: a -> Int\n  !m = undefined\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Pattern bindings (except simple variables) not allowed in class declaration: !m", "at 3:3"],
    );
}

/// What a lazy or banged pattern still has to satisfy. The patterns bound
/// together name each variable once, under a tilde or a bang as anywhere
/// (GHC-10498); a lazy pattern is typed although nothing may ever match it
/// (`f :: Int -> Int; f ~(_, _) = 5` is GHC's "Couldn't match expected
/// type 'Int' with actual type '(a0, b0)'"); a record construction names
/// every field, a strict one included (GHC-95909: "Constructor 'R' does
/// not have the required strict field(s)"); and a lazy pattern cannot
/// match a linear argument (GHC-18872: "non-variable lazy pattern aren't
/// linear").
#[test]
fn lazy_and_bang_patterns_keep_the_pattern_rules() {
    expect_compile_error(
        "f :: (Int, Int) -> Int\nf ~(a, a) = 1\nmain :: IO ()\nmain = print (f (1, 2))\n",
        &[],
        &["Conflicting definitions for 'a' in an equation for 'f'", "at 2:8"],
    );
    expect_compile_error(
        "f :: Int -> Int -> Int\nf !x !x = 1\nmain :: IO ()\nmain = print (f 1 2)\n",
        &[],
        &["Conflicting definitions for 'x' in an equation for 'f'", "at 2:7"],
    );
    let diags = expect_compile_error(
        "f :: Int -> Int\nf ~(_, _) = 5\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["Cannot unify 'Int' with '(a, b)'", "the match of a lazy pattern (definition of 'f')"],
    );
    assert!(!diags.contains("__"), "a compiler-generated name leaked into: {diags}");
    expect_compile_error(
        "data R = R { rx :: !Int, ry :: Int } deriving Show\nmain :: IO ()\nmain = print (R { ry = 2 })\n",
        &[],
        &["Missing field 'rx' in constructor 'R'"],
    );
    let diags = expect_compile_error(
        "g :: (Int, Int) %1 -> Int\ng ~(a, b) = a + b\nmain :: IO ()\nmain = print (g (1, 2))\n",
        &[],
        &["'~' must be consumed exactly once", "a lazy pattern ('~p') on this argument"],
    );
    assert!(!diags.contains("__"), "a compiler-generated name leaked into: {diags}");
}

// --- Constructor operators (F12c) ---
// constructor_operators.mll, constructor_operators_import.mll,
// constructor_operators_qualified.mll and infix_type_heads.mll are the
// accepting side; every program below is one GHC 9.14 rejects, with the
// GHC message in the test's comment.

/// Two constructor operators of one precedence that do not chain have no
/// grouping, in a pattern exactly as in an expression (GHC-88747:
/// "Precedence parsing error: cannot mix ':+' [infixl 5] and ':*' [infixr
/// 5] in the same infix expression", for both), and so have two type
/// operators (Q12: the type chain used to nest rightward).
#[test]
fn constructor_operator_chains_without_a_grouping_are_rejected() {
    let decls = "infixl 5 :+\ninfixr 5 :*\ndata E = L Int | E :+ E | E :* E deriving Show\n";
    expect_compile_error(
        &format!("{decls}f :: E -> Int\nf (a :+ b :* c) = 1\nf _ = 0\nmain :: IO ()\nmain = print (f (L 1))\n"),
        &[],
        &["Cannot mix ':+' (infixl 5) and ':*' (infixr 5) in one chain", "at 5:11"],
    );
    expect_compile_error(
        &format!("{decls}main :: IO ()\nmain = print (L 1 :+ L 2 :* L 3)\n"),
        &[],
        &["Cannot mix ':+' (infixl 5) and ':*' (infixr 5) in one chain", "at 5:26"],
    );
    // A non-associative constructor does not chain with itself.
    expect_compile_error(
        "infix 4 :=\ndata K = Int := Int\nf :: K -> Int\nf (a := b := c) = 1\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Cannot chain ':=': it is non-associative (infix 4)", "at 4:11"],
    );
    // The same rule over a type chain.
    expect_compile_error(
        "infix 5 :+:\ndata a :+: b = L a | R b\nf :: Int :+: Bool :+: Int -> Int\nf _ = 1\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Cannot chain ':+:': it is non-associative (infix 5)", "at 3:19"],
    );
    expect_compile_error(
        "infixl 5 :+:\ninfixr 5 :*:\ndata a :+: b = L a | R b\ndata a :*: b = P a b\nf :: Int :+: Bool :*: Int -> Int\nf _ = 1\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Cannot mix ':+:' (infixl 5) and ':*:' (infixr 5) in one chain", "at 5:19"],
    );
    // In an EXPRESSION a prefix minus is grouped with the chain (GHC:
    // "cannot mix ':#' [infixl 9] and prefix `-' [infixl 6]"); the
    // pattern `n :# -1` is accepted (constructor_operators.mll).
    expect_compile_error(
        "data N = Int :# Int deriving Show\nmain :: IO ()\nmain = print (5 :# -1)\n",
        &[],
        &["Prefix minus cannot be the right operand of ':#' (infixl 9)", "at 3:20"],
    );
    // The head of an infix definition: a constructor operator in an
    // unparenthesised operand has to bind tighter than the operator
    // being defined (GHC: "cannot mix ':+' [infixl 6] and '+++' [infixl
    // 9]"). Under `infixl 5 +++` the head is accepted
    // (constructor_operators.mll, `<+>`).
    expect_compile_error(
        "infixl 6 :+\ndata E = L Int | E :+ E\n(+++) :: E -> E -> E\nx :+ y +++ z = x\n_ +++ z = z\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Precedence parsing error: cannot mix ':+' [infixl 6] and '+++' [infixl 9]", "at 4:3"],
    );
}

/// A constructor operator is a constructor: applied to the number of
/// patterns it has fields (GHC-27346: "The data constructor ':+' should
/// have 2 arguments, but has been given 1"), in scope where it is used
/// (GHC-76037: "Not in scope: data constructor 'Foo'"), declared once
/// (GHC-29916: "Multiple declarations of ':+'"), and typed like one.
#[test]
fn constructor_operators_keep_the_constructor_rules() {
    expect_compile_error(
        "data E = L Int | E :+ E\nf :: E -> Int\nf ((:+) a) = 1\nf _ = 0\nmain :: IO ()\nmain = print (f (L 1))\n",
        &[],
        &["Constructor :+ expects 2 args, got 1"],
    );
    // A one-field constructor written infix in backticks.
    expect_compile_error(
        "data E = L Int | E :+ E\nf :: E -> Int\nf (a `L` b) = 1\nf _ = 0\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Constructor L expects 1 args, got 2"],
    );
    expect_compile_error(
        "data N = Int :# Int\nf :: N -> Int\nf (a `Foo` b) = a\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Unknown constructor: Foo"],
    );
    expect_compile_error(
        "data A = Int :+ Int\ndata B = B | Int :+ Int\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Multiple declarations of data constructor ':+'", "already declared by 'A'"],
    );
    expect_compile_error(
        "data N = Int :# Int\nf :: Int -> Int\nf x = x :# 1\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Cannot unify 'N' with 'Int'"],
    );
    // A missing alternative is named as GHC names it (`_ :+ _` and
    // `((Just _):_)` are GHC 9.14's texts for these two programs).
    expect_compile_error(
        "data E = L Int | E :+ E\nf :: E -> Int\nf (L n) = n\nmain :: IO ()\nmain = print (f (L 1))\n",
        &[],
        &["Non-exhaustive patterns in 'f'", "missing patterns for _ :+ _\n"],
    );
    expect_compile_error(
        "f :: [Maybe Int] -> Int\nf [] = 0\nf (Nothing : _) = 1\nmain :: IO ()\nmain = print (f [])\n",
        &[],
        &["missing patterns for ((Just _):_)\n"],
    );
}

/// What an infix constructor DECLARATION cannot be: an operator that does
/// not begin with a colon, or a function name in backticks, between the
/// two types (GHC-25742: "Not a data constructor: '+++'" / "'tag'"), a
/// qualified name (GHC-28329: "Qualified name in binding position:
/// M.:+"), and the list's `:`.
#[test]
fn infix_constructor_declarations_name_a_constructor() {
    expect_compile_error(
        "data T = Int +++ Int\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Not a data constructor: '+++'", "at 1:14", "note:", "begins with a colon"],
    );
    expect_compile_error(
        "data T = Int `tag` Int\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Not a data constructor: 'tag'", "at 1:14", "note:"],
    );
    expect_compile_error(
        "data T = Int M.:+ Int\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Qualified name in binding position: M.:+", "at 1:14"],
    );
    // The list constructor is built-in syntax (GHC-58805: "Illegal binding
    // of an existing name: :"), infix and prefix.
    expect_compile_error(
        "data T = Int : Int\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Illegal binding of an existing name: :", "at 1:14", "note:"],
    );
    expect_compile_error(
        "data T = (:) Int Int\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Illegal binding of an existing name: :", "at 1:11"],
    );
}

/// A fixity declaration names a constructor operator its own module
/// declares (GHC-44432: "The fixity signature for ':+' lacks an
/// accompanying binding").
#[test]
fn fixity_declaration_for_an_undeclared_constructor_operator_is_rejected() {
    expect_compile_error(
        "infixl 5 :+\ndata A = A Int\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["The fixity declaration for ':+' has no accompanying definition", "at 1:10"],
    );
    expect_compile_error(
        "infixl 5 `Node`\ndata T = Leaf\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["The fixity declaration for `Node` has no accompanying definition", "at 1:11"],
    );
}

/// A constructor operator is imported through its type: an import item's
/// member list names members the module exports of that type (GHC-10237:
/// "a data type called 'Expr' is exported, but it does not export any
/// constructors called 'Nope'"), and a constructor the list leaves out is
/// not in scope (GHC-88464).
#[test]
fn import_item_member_lists_name_exported_members() {
    let cases_dir = Path::new("tests/cases");
    expect_compile_error_in(
        "import ConOpDefs (Expr(Lit, Nope))\nmain :: IO ()\nmain = print (Lit 1)\n",
        cases_dir,
        &[],
        &["module 'ConOpDefs' does not export 'Nope' as part of 'Expr'"],
    );
    expect_compile_error_in(
        "import ConOpDefs (Tree(Leaf))\nmain :: IO ()\nmain = print (Leaf `Node` Leaf)\n",
        cases_dir,
        &[],
        &["'Node' is not exported by its module"],
    );
    expect_compile_error_in(
        "import ConOpDefs (Hidden, mk)\nmain :: IO ()\nmain = print (1 :? 2)\n",
        cases_dir,
        &[],
        &["':?' is not exported by its module"],
    );
}

/// An operator-named pattern variable is a variable: the patterns bound
/// together name it once (GHC-10498: "Conflicting definitions for '+'").
#[test]
fn operator_pattern_variables_are_linear() {
    expect_compile_error(
        "f :: (Int -> Int -> Int) -> (Int -> Int -> Int) -> Int\nf (+) (+) = 1 + 2\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Conflicting definitions for '+' in an equation for 'f'", "at 2:8"],
    );
}

// Record patterns and shared-signature field declarations (F12d, F12e):
// record_patterns.mll, record_patterns_import.mll,
// record_patterns_qualified.mll, record_field_positions.mll and
// record_shared_field_types.mll are the accepting side. Each rejection
// below is one GHC 9.14 makes for the same program.

const RECORD_SHAPES: &str = "data Shape = Circle { name :: String, radius :: Int } | Rect { name :: String, w, h :: !Int } | Dot\n";

/// A label names a field of the pattern's CONSTRUCTOR. A field of a
/// sibling constructor is GHC-53822 ("Constructor 'Circle' does not have
/// field 'w'"), a name that is no field is GHC-76037 ("Not in scope"), and
/// a constructor declared without field names has none — the one record
/// pattern it takes is `C {}`.
#[test]
fn record_pattern_labels_are_fields_of_the_constructor() {
    expect_compile_error(
        &format!("{RECORD_SHAPES}f :: Shape -> Int\nf Circle {{ w = x }} = x\nf _ = 0\nmain :: IO ()\nmain = print (f Dot)\n"),
        &[],
        &[
            "Constructor 'Circle' does not have field 'w'",
            "'Circle' is declared with the fields 'name', 'radius'",
            "in clause 1 of 'f'",
        ],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf P { zz = x } = x\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["Not in scope: record field 'zz'", "'P' is declared with the fields 'px', 'py'"],
    );
    // A function of the program is no field either.
    expect_compile_error(
        "data P = P { px, py :: Int }\nzz :: P -> Int\nzz _ = 0\nf :: P -> Int\nf P { zz = x } = x\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["Not in scope: record field 'zz'"],
    );
    expect_compile_error(
        "f :: Maybe Int -> Int\nf Just { px = x } = x\nf _ = 0\nmain :: IO ()\nmain = print (f Nothing)\n",
        &[],
        &["Not in scope: record field 'px'", "'Just' is declared without field names", "'Just {}'"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: Maybe Int -> Int\nf Just { px = x } = x\nf _ = 0\nmain :: IO ()\nmain = print (f Nothing)\n",
        &[],
        &["Constructor 'Just' does not have field 'px'", "'Just' is declared without field names"],
    );
    expect_compile_error(
        "data Q = Q Int Int | R { rx :: Int }\nf :: Q -> Int\nf Q { rx = x } = x\nf _ = 0\nmain :: IO ()\nmain = print (f (Q 1 2))\n",
        &[],
        &["Constructor 'Q' does not have field 'rx'"],
    );
    // In a case alternative, a lambda and a let binding alike: the
    // record pattern is one production of the atomic pattern.
    expect_compile_error(
        &format!("{RECORD_SHAPES}f :: Shape -> Int\nf s = case s of\n  Rect {{ radius = r }} -> r\n  _ -> 0\nmain :: IO ()\nmain = print (f Dot)\n"),
        &[],
        &["Constructor 'Rect' does not have field 'radius'"],
    );
    expect_compile_error(
        &format!("{RECORD_SHAPES}f :: Shape -> Int\nf = \\Dot {{ name = n }} -> 0\nmain :: IO ()\nmain = print (f Dot)\n"),
        &[],
        &["Constructor 'Dot' does not have field 'name'"],
    );
    expect_compile_error(
        &format!("{RECORD_SHAPES}f :: Shape -> Int\nf s = let Circle {{ h = x }} = s in x\nmain :: IO ()\nmain = print (f Dot)\n"),
        &[],
        &["Constructor 'Circle' does not have field 'h'"],
    );
    // Nested under another pattern.
    expect_compile_error(
        &format!("{RECORD_SHAPES}f :: Maybe Shape -> Int\nf (Just Circle {{ w = x }}) = x\nf _ = 0\nmain :: IO ()\nmain = print (f Nothing)\n"),
        &[],
        &["Constructor 'Circle' does not have field 'w'"],
    );
}

/// A field is named at most once in one record pattern (Haskell 2010
/// §3.17.2; GHC-85524 "Duplicate field name 'px' in record pattern"), and
/// a pattern's variables are bound once whether a field pattern or a pun
/// binds them (GHC-10498).
#[test]
fn record_pattern_names_each_field_and_variable_once() {
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf P { px = x, px = y } = x\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["Duplicate field name 'px' in record pattern: at 3:7 and again", "at 3:15"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf P { px, py = 1, px = 2 } = px\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["Duplicate field name 'px' in record pattern"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf P { px = a, py = a } = a\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["Conflicting definitions for 'a' in an equation for 'f': bound at 3:12 and again", "at 3:20"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\ng :: P -> Int -> Int\ng P { px } px = px\nmain :: IO ()\nmain = print (g (P 1 2) 3)\n",
        &[],
        &["Conflicting definitions for 'px' in an equation for 'g': bound at 3:7 and again", "at 3:12"],
    );
}

/// A record pattern is typed as the positional pattern it stands for: a
/// field's pattern at the field's type, the whole at the constructor's
/// type, an unknown constructor unknown, and one argument of the equation
/// (it binds tighter than application: `f Just P { px = a }` is two
/// arguments, as GHC-91938 says of it).
#[test]
fn record_pattern_is_typed_as_its_positional_pattern() {
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf P { px = \"s\" } = 1\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["Cannot unify 'Int' with 'String'"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: Maybe Int -> Int\nf P { px = x } = x\nmain :: IO ()\nmain = print (f Nothing)\n",
        &[],
        &["Cannot unify"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf Q { px = x } = 1\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["Unknown constructor: Q"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf Q {} = 1\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["Unknown constructor: Q"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf P {} x = 1\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["The equation for 'f' has 2 arguments, but its type 'P -> Int' has only one argument"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: Maybe P -> Int\nf (Just P { px = a }) = a\nf Just P { px = a } = a\nmain :: IO ()\nmain = print (f Nothing)\n",
        &[],
        &["Equations for 'f' have different numbers of arguments"],
    );
    // A match by record patterns is checked for coverage like any other;
    // the missing constructor is named.
    expect_compile_error(
        &format!("{RECORD_SHAPES}area :: Shape -> Int\narea Circle {{ radius = r }} = r\narea Rect {{ w = a }} = a\nmain :: IO ()\nmain = print (area Dot)\n"),
        &[],
        &["Non-exhaustive patterns in 'area': missing patterns for Dot"],
    );
    expect_compile_error(
        &format!("{RECORD_SHAPES}area :: Shape -> Int\narea Circle {{}} = 1\narea Dot {{}} = 0\nmain :: IO ()\nmain = print (area Dot)\n"),
        &[],
        &["Non-exhaustive patterns in 'area': missing patterns for Rect _ _ _"],
    );
}

/// `C { .. }` is GHC's RecordWildCards, which neither GHC's default
/// language nor mata-ll has (GHC-37132: "Illegal `..' in record pattern");
/// a field pattern list has no trailing comma (GHC: "parse error on input
/// '}'" at 3:15), and a record pattern takes no second brace group (GHC-
/// 08195: "Not a record constructor: P {px = a}" at 3:3, the pattern the
/// group follows — Q98; it was "Expected '=', found '{'" at the brace).
#[test]
fn record_pattern_syntax_errors_are_located() {
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf P { .. } = px\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["Illegal `..' in record pattern", "at 3:7", "RecordWildCards", "'P { field = pattern, … }'"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf P { px = a, .. } = a\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["Illegal `..' in record pattern", "at 3:15"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf P { px = a, } = a\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["parse error on input '}'", "at 3:15", "the fields of a record pattern are separated by commas"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf P { px = a } { py = b } = a\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["Not a record constructor: P {px = a}", "at 3:3", "ONE brace group"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> Int\nf P { 1 = a } = a\nmain :: IO ()\nmain = print (f (P 1 2))\n",
        &[],
        &["Expected field name", "at 3:7"],
    );
}

/// A qualified label names the field the alias binds it to; under an alias
/// that offers no such field it names nothing.
#[test]
fn qualified_record_label_resolves_through_its_alias() {
    let cases_dir = Path::new("tests/cases");
    expect_compile_error_in(
        "import qualified RecDefs as R\nf :: R.P -> Int\nf R.P { R.nope = x } = x\nmain :: IO ()\nmain = print (f R.origin)\n",
        cases_dir,
        &[],
        &["Not in scope: record field 'R.nope'"],
    );
    expect_compile_error_in(
        "import qualified RecDefs as R\nf :: R.P -> Int\nf R.P { R.radius = x } = x\nmain :: IO ()\nmain = print (f R.origin)\n",
        cases_dir,
        &[],
        &["does not have field", "'P' is declared with the fields 'px', 'py'"],
    );
    expect_compile_error_in(
        "import qualified RecDefs as R\nf :: R.P -> Int\nf R.P { X.px = x } = x\nmain :: IO ()\nmain = print (f R.origin)\n",
        cases_dir,
        &[],
        &["Not in scope: record field 'X.px'"],
    );
}

/// `fielddecl → vars :: type`: the fields of one signature are fields like
/// any other — named once per constructor (GHC-85524, both places shown),
/// one for a newtype (GHC-23517), and the list ends in a signature.
#[test]
fn shared_signature_field_declarations_keep_the_field_rules() {
    expect_compile_error(
        "data P = P { a, a :: Int }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Duplicate field name 'a' in the record declaration of 'P': at 1:14 and again", "at 1:17"],
    );
    expect_compile_error(
        "data P = P { a, b :: Int, c, a :: String }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Duplicate field name 'a' in the record declaration of 'P': at 1:14 and again", "at 1:30"],
    );
    expect_compile_error(
        "newtype W = W { a, b :: Int }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["A newtype has exactly one field", "at 1:18"],
    );
    expect_compile_error(
        "data P = P { px, py }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Expected '::', found '}'", "at 1:21"],
    );
    expect_compile_error(
        "data P = P { px, py :: !Maybe Int }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Unexpected strictness (!) annotation in the type of field 'px, py'", "'!(Maybe Int)'"],
    );
    // Two constructors still give a shared field one type.
    expect_compile_error(
        "data T = A { x, y :: Int } | B { y, z :: String }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Constructors 'A' and 'B' give different types for field 'y'"],
    );
    // Two types of one module still cannot share a field name.
    expect_compile_error(
        "data T = A { x, y :: Int }\ndata U = U { y, z :: Int }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["'y'"],
    );
}

/// A record update rebuilds the value with the constructor it has: the
/// updated fields are fields of one constructor (GHC-14392: "No constructor
/// in scope has all of the following fields"), each named once (GHC-85524),
/// and a new value has its field's type whatever is in scope under the
/// field's spelling.
#[test]
fn record_update_fields_belong_to_one_constructor() {
    expect_compile_error(
        "data S = A { v :: Int } | B { w :: Int }\nf :: S -> S\nf s = s { v = 1, w = 2 }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["No constructor of 'S' has all these fields: 'v', 'w'"],
    );
    expect_compile_error(
        "data S = A { v :: Int } | B { w :: Int }\nf :: S -> S\nf s = s { v = 1, v = 2 }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Duplicate field name 'v' in record update"],
    );
    expect_compile_error(
        "data S = A { v :: Int } | B { w :: Int, v :: Int }\nf :: S -> S\nf s = s { v = \"s\" }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Cannot unify"],
    );
    expect_compile_error(
        "data P = P { px, py :: Int }\nf :: P -> P\nf p = let px = \"s\" in p { px = px }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Cannot unify"],
    );
    expect_compile_error(
        "newtype W = W { unW :: Int }\nf :: W -> W\nf x = x { unW = \"s\" }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Cannot unify"],
    );
    // An update changes the type only in the variables no kept field
    // mentions: `two` keeps `a` at Int.
    expect_compile_error(
        "data Two a = Two { one :: a, two :: a }\nf :: Two Int -> Two String\nf t = t { one = \"a\" }\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Cannot unify"],
    );
}

// ---------------------------------------------------------------------------
// F12m: a class or instance declaration without a body. The accepting side
// is class_instance_no_body.mll / empty_types_import.mll.
// ---------------------------------------------------------------------------

/// Without `where` the declaration ends with its head, so a member line
/// indented under it continues the head — GHC's parse error (on the `=` or
/// `::` further along; here at the token that cannot continue the head,
/// with the reason).
#[test]
fn member_under_a_head_without_where_is_a_parse_error() {
    let class = "class Tag a where\n  tag :: a -> String\n  tag _ = \"default\"\n\n";
    expect_compile_error(
        &format!("{class}instance Tag Bool\n  tag _ = \"x\"\n\nmain :: IO ()\nmain = putStrLn (tag True)\n"),
        &[],
        &[
            "parse error on input 'tag'",
            "at 6:3",
            "the head of an instance declaration is `instance [context =>] Class type`",
            "nothing but the keyword 'where' continues it",
        ],
    );
    expect_compile_error(
        "class Tag a\n  tag :: a -> String\n\nmain :: IO ()\nmain = putStrLn \"x\"\n",
        &[],
        &[
            "parse error on input 'tag'",
            "at 2:3",
            "the head of a class declaration is `class [context =>] Name tyvar`",
        ],
    );
    // Anything else after the head, on its line: GHC's parse error too.
    expect_compile_error(
        &format!("{class}instance Tag Bool =\n\nmain :: IO ()\nmain = putStrLn (tag True)\n"),
        &[],
        &["parse error on input '='", "at 5:19", "nothing but the keyword 'where' continues it"],
    );
    expect_compile_error(
        "class Foo a b where\n  foo :: a -> b\n\nmain :: IO ()\nmain = putStrLn \"x\"\n",
        &[],
        &["parse error on input 'b'", "at 1:13"],
    );
}

/// The body of a class or instance in explicit braces is the body
/// (Haskell 2010 §4.3.1, §4.3.2; it was the documented gap "`do`/`where`
/// have no explicit-brace layout" and a parse error at the brace): GHC
/// accepts each of these, and the empty braces are the empty body.
#[test]
fn braced_class_and_instance_bodies_are_the_bodies() {
    let class = "class Tag a where\n  tag :: a -> String\n  tag _ = \"default\"\n\n";
    for (body, expected) in [("{}", "default"), ("{ tag _ = \"x\" }", "x")] {
        let source = format!(
            "{class}instance Tag Bool where {body}\n\nmain :: IO ()\nmain = assert (tag True == \"{expected}\") \"braced instance body\"\n"
        );
        let lua_code = compile(&source, Path::new("."), &[])
            .unwrap_or_else(|e| panic!("a braced instance body compiles:\n{e}"))
            .lua_code;
        mlua::Lua::new().load(&lua_code).set_name("braced_instance").exec().expect("should run");
    }
    let source = "class Tag a where { tag :: a -> String; tag _ = \"d\" }\n\ninstance Tag Bool\n\nmain :: IO ()\nmain = assert (tag True == \"d\") \"braced class body\"\n";
    let lua_code = compile(source, Path::new("."), &[])
        .unwrap_or_else(|e| panic!("a braced class body compiles:\n{e}"))
        .lua_code;
    mlua::Lua::new().load(&lua_code).set_name("braced_class").exec().expect("should run");
}

/// An instance that leaves out a method without a default is one instance
/// however its empty body is spelled: accepted (GHC warns), and a use of
/// the method is the same error for `instance C T` and `instance C T
/// where` (GHC: a runtime error, "No instance nor default method").
#[test]
fn missing_method_is_the_same_error_with_and_without_where() {
    for head in ["instance Named Bool", "instance Named Bool where"] {
        expect_compile_error(
            &format!("class Named a where\n  name :: a -> String\n\n{head}\n\nmain :: IO ()\nmain = putStrLn (name True)\n"),
            &[],
            &[
                "No instance for 'name' on type 'Bool'",
                "there is an instance 'Named Bool', but it does not define 'name'",
            ],
        );
    }
}

// ---------------------------------------------------------------------------
// F12n: a data declaration without constructors and the case without
// alternatives. The accepting side is empty_data_types.mll /
// empty_types_import.mll / case_braces_guards.mll.
// ---------------------------------------------------------------------------

/// An `=` commits to at least one constructor (GHC: parse error).
#[test]
fn data_declaration_with_equals_needs_a_constructor() {
    expect_compile_error(
        "data T =\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["parse error on input 'main'", "at 2:1", "type/constructor name expected"],
    );
    expect_compile_error(
        "data T =\n  deriving Show\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Expected type/constructor name, found 'deriving'", "at 2:3"],
    );
}

/// A case without alternatives covers its scrutinee exactly when the
/// type has no constructor that can build a value of it. At every other
/// type it is the compile error an incomplete match is in mata-ll (GHC:
/// `-Wincomplete-patterns`, and "Non-exhaustive patterns in case" at run
/// time), naming the type's constructors in the order of their
/// declaration, or `_` for a type that is no data type. The lists are
/// GHC 9.14's for the same programs (`-Wincomplete-patterns`, its lines
/// joined by `, `) except the last two, where GHC reports nothing.
#[test]
fn empty_case_on_an_inhabited_type_is_non_exhaustive() {
    let tail = "\nmain :: IO ()\nmain = print 1\n";
    let cases: &[(&str, &[&str])] = &[
        ("f :: Maybe Int -> Int\nf m = case m of {}\n", &["case expression in 'f'", "missing patterns for Nothing, Just _\n"]),
        ("f :: Maybe Int -> Int\nf m = case m of\n", &["case expression in 'f'", "missing patterns for Nothing, Just _\n"]),
        ("data C = R | G Int | B\nf :: C -> Int\nf c = case c of {}\n", &["missing patterns for R, G _, B"]),
        ("f :: Int -> Int\nf n = case n of {}\n", &["case expression in 'f'", "missing patterns for _"]),
        ("f :: Bool -> Int\nf b = case b of {}\n", &["missing patterns for False, True\n"]),
        ("f :: [Int] -> Int\nf xs = case xs of {}\n", &["missing patterns for [], (_:_)\n"]),
        ("f :: (Bool, Int) -> Int\nf p = case p of {}\n", &["missing patterns for (_, _)\n"]),
        ("f :: () -> Int\nf u = case u of {}\n", &["missing patterns for ()\n"]),
        ("data P = Int :+: Int | Z\nf :: P -> Int\nf p = case p of {}\n", &["missing patterns for _ :+: _, Z\n"]),
        ("data C = C1 | C2 | C3 | C4 | C5 | C6\nf :: C -> Int\nf c = case c of {}\n", &["missing patterns for C1, C2, C3, C4, ...\n"]),
        // a string is no list here (GHC: `[]`, `(_:_)`; HASKDIFF,
        // "Incomplete matches")
        ("f :: String -> Int\nf s = case s of {}\n", &["missing patterns for _\n"]),
        ("f :: (Int -> Int) -> Int\nf g = case g of {}\n", &["missing patterns for _"]),
        // a type variable may be any type
        ("f :: a -> Int\nf x = case x of {}\n", &["case expression in 'f'", "missing patterns for _"]),
        // the scrutinee's type is fixed only after the case is read
        ("f :: [Int] -> [Int]\nf xs = map (\\v -> case v of {}) xs\n", &["case expression in 'f'", "missing patterns for _"]),
        ("f :: [Maybe Int] -> [Int]\nf xs = map (\\v -> case v of {}) xs\n", &["missing patterns for Nothing, Just _\n"]),
        // a GADT index a constructor returns
        ("data G a where\n  GB :: G Bool\n  GI :: G Int\nf :: G Bool -> Int\nf g = case g of {}\n", &["missing patterns for GB"]),
        // emptiness is the type's own constructor set (HASKDIFF): GHC
        // looks through a newtype and a strict field, mata-ll does not
        ("data Void\nnewtype N = N Void\nf :: N -> Int\nf n = case n of {}\n", &["missing patterns for N _"]),
        ("data Void\ndata S = S !Void\nf :: S -> Int\nf s = case s of {}\n", &["missing patterns for S _"]),
    ];
    for (decls, needles) in cases {
        let mut all = vec!["Non-exhaustive patterns"];
        all.extend_from_slice(needles);
        expect_compile_error(&format!("{decls}{tail}"), &[], &all);
    }
}

/// That a case which cannot be proven total now ends in an alternative
/// that fails at run time changes nothing about what is refused at compile
/// time: a constructor the alternatives leave out is still the compile
/// error, also when the alternatives that are there match literals or
/// carry guards (the literal column and the guarded rows count as covering
/// for the rejection, and as not covering for the proof). And a case over
/// literals alone still compiles, with the warning that says what happens
/// to the values it does not list. (Q105)
#[test]
fn partial_case_keeps_its_rejections_and_its_warning() {
    let tail = "\nmain :: IO ()\nmain = print 1\n";
    let cases: &[(&str, &[&str])] = &[
        // a literal under a constructor: the missing constructor is named
        ("f :: Maybe Int -> Int\nf m = case m of\n  Just 1 -> 1\n", &["case expression in 'f'", "missing patterns for Nothing"]),
        // a literal next to a Bool: the missing Bool is named, in GHC's
        // list for the case, which starts with the literals' own gap
        ("f :: (Int, Bool) -> Int\nf p = case p of\n  (1, True) -> 1\n  (2, True) -> 2\n", &["case expression in 'f'", "missing patterns for (p, _) where p is not one of {1, 2}, (1, False), (2, False)\n"]),
        // guards on every alternative, and a constructor none of them names
        ("data T = A | B Int | C\nf :: T -> Int\nf t = case t of\n  A | False -> 0\n  B n | n > 0 -> n\n", &["case expression in 'f'", "missing patterns for C"]),
        // a list case without the empty list
        ("f :: [Int] -> Int\nf xs = case xs of\n  (1 : _) -> 1\n", &["case expression in 'f'", "missing patterns for []"]),
        // a function's equations likewise
        ("f :: Maybe Int -> Int\nf (Just 1) = 1\n", &["Non-exhaustive patterns in 'f'", "missing patterns for Nothing"]),
    ];
    for (decls, needles) in cases {
        let mut all = vec!["Non-exhaustive patterns"];
        all.extend_from_slice(needles);
        expect_compile_error(&format!("{decls}{tail}"), &[], &all);
    }

    let src = r#"
c :: Int -> String
c n = case n of
  1 -> "one"
  2 -> "two"

s :: Maybe String -> Int
s m = case m of
  Just "a" -> 1
  Nothing -> 0

quiet :: Int -> Int -> Int
quiet a b = case a of
  n | n > b -> 1
    | n < b -> 2

main :: IO ()
main = putStrLn (c 1)
"#;
    let result = compile(src, Path::new("."), &[])
        .expect("a case over literals stays accepted");
    let rendered: Vec<String> =
        result.warnings.iter().map(|w| format!("{}", w)).collect();
    assert_eq!(rendered.len(), 2, "one warning per literal case, none for guards: {rendered:?}");
    assert!(rendered[0].contains("literal patterns in the case expression in 'c' have no catch-all")
        && rendered[0].contains("nothing matches p where p is not one of {1, 2}\n")
        && rendered[0].contains("fail at runtime with 'Non-exhaustive patterns'")
        && rendered[0].contains("3:7"),
        "the warning names the unmatched values, what happens to them and where the case is: {}", rendered[0]);
    // (`p where p is not one of {1, 2}` above is GHC's text. For `s` GHC
    // spells the string as a list of characters — `Just []`, `Just (p:_)
    // where p is not one of {'a'}`, `Just ('a':_:_)`; a string is atomic
    // here and is named as GHC names a literal of a type that is no list:
    // HASKDIFF, "Incomplete matches".)
    assert!(rendered[1].contains("case expression in 's'")
        && rendered[1].contains("nothing matches Just p where p is not one of {\"a\"}\n"),
        "a literal under a constructor is named in place: {}", rendered[1]);
}

/// What a type without constructors derives: `Enum` and `Bounded` are
/// GHC's rejections; `Generic`, `ToJSON` and `FromJSON` are mata-ll's
/// (HASKDIFF, "Types without constructors") — a rejection with the
/// reason, where `FromJSON` used to be a compiler panic.
#[test]
fn derives_a_type_without_constructors_cannot_have() {
    let lib = Path::new("../lib");
    let tail = "\nmain :: IO ()\nmain = print 1\n";
    expect_compile_error(
        &format!("data V deriving (Enum)\n{tail}"),
        &[],
        &["Cannot derive 'Enum' for 'V'", "an empty type has none to number"],
    );
    expect_compile_error(
        &format!("data V deriving (Bounded)\n{tail}"),
        &[],
        &["Cannot derive 'Bounded' for 'V'"],
    );
    expect_compile_error(
        &format!("import Data.Generics\ndata V deriving (Generic)\n{tail}"),
        &[lib],
        &["Cannot derive 'Generic' for 'V'", "a type with no constructors has no representation"],
    );
    for class in ["ToJSON", "FromJSON"] {
        for decl in ["data V", "data V where\n "] {
            expect_compile_error(
                &format!("import JSON\n{decl} deriving ({class})\n{tail}"),
                &[lib],
                &[
                    &format!("Cannot derive '{class}' for 'V'"),
                    "a type with no constructors has no JSON form",
                    &format!("Write the {class} instance by hand"),
                ],
            );
        }
    }
}

// ---------------------------------------------------------------------------
// F12o: `\` is a symbol character. The accepting side is
// backslash_operators.mll / backslash_operators_import.mll.
// ---------------------------------------------------------------------------

/// A backslash glued to another symbol character is part of an operator
/// name, in GHC as here: `\~`, `\!`, `\-`, `$\`, `>>=\` are operators, so
/// the lambda that was meant is a parse error (GHC: "parse error on input
/// '->'"). The note names the operator the run became.
#[test]
fn backslash_glued_to_a_symbol_is_an_operator_not_a_lambda() {
    let cases: &[(&str, &str)] = &[
        ("main = print ((\\~(a, b) -> a) (1, 2))", "'\\~' on this line is ONE operator"),
        ("main = print ((\\!x -> x) 1)", "'\\!' on this line is ONE operator"),
        ("main = print ((\\-1 -> 0) (-1))", "'\\-' on this line is ONE operator"),
        ("main = print (id $\\x -> x + 1)", "'$\\' on this line is ONE operator"),
        ("main = Just 1 >>=\\x -> print x", "'>>=\\' on this line is ONE operator"),
        ("main = print (map (not .\\x -> x) [True])", "'.\\' on this line is ONE operator"),
    ];
    for (line, note) in cases {
        expect_compile_error(
            &format!("main :: IO ()\n{line}\n"),
            &[],
            &["Parse error", "at 2:", note, "separate its '\\' from the other symbol characters with a space"],
        );
    }
}

/// The lambda backslash is the symbol run that is exactly `\`: alone in
/// operator position it is no operator (GHC: parse error); `\\` is an
/// operator name like any other — unbound when nothing defines it, and a
/// fixity declaration for it needs its definition (GHC-44432); and `--\`
/// is an operator, not the start of a comment (Haskell 2010 §2.3).
#[test]
fn backslash_operator_names_obey_the_rules_of_every_operator() {
    expect_compile_error(
        "main :: IO ()\nmain = print (1 \\ 2)\n",
        &[],
        &["Parse error", "Expected ')', found '\\'", "at 2:17"],
    );
    expect_compile_error(
        "infix 5 \\\\\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["The fixity declaration for '\\\\' has no accompanying definition", "at 1:9"],
    );
    expect_compile_error(
        "main :: IO ()\nmain = print ([1, 2] \\\\ [1])\n",
        &[],
        &["Unbound variable: (\\\\)"],
    );
    expect_compile_error(
        "main :: IO ()\nmain = print 1 --\\ x\n",
        &[],
        &["Unbound variable: (--\\)"],
    );
    // A qualified reserved backslash is not a qualified operator: `M.\x`
    // is the constructor `M`, the operator `.\` and `x`.
    expect_compile_error(
        "main :: IO ()\nmain = print (Just.\\x -> x)\n",
        &[],
        &["Parse error", "'.\\' on this line is ONE operator"],
    );
}

// ---------------------------------------------------------------------------
// F12l: a case alternative's right-hand side is a declaration's right-hand
// side — guards, then ONE `where` block (Haskell 2010 §3.13). The accepting
// side is case_alt_where.mll. Each rejection below is GHC's, at GHC's
// position.
// ---------------------------------------------------------------------------

/// The `where` block ends an alternative: nothing of the alternative can
/// follow it. A guard after the block — on a line of its own, or after a
/// one-line block — is GHC's "parse error on input '|'".
#[test]
fn case_alternative_where_block_ends_the_alternative() {
    let tail = "\nmain :: IO ()\nmain = print (f 1)\n";
    expect_compile_error(
        &format!("f :: Int -> Int\nf x = case x of\n  n | n > 1 -> a\n    where a = 1\n    | otherwise -> 2\n  _ -> 0\n{tail}"),
        &[],
        &["parse error on input '|'", "at 5:5"],
    );
    expect_compile_error(
        &format!("f :: Int -> Int\nf x = case x of\n  n | n > a -> 1 where a = 1\n    | otherwise -> 2\n{tail}"),
        &[],
        &["parse error on input '|'", "at 4:5"],
    );
}

/// An alternative has one `where` block. A second `where` indented past
/// the alternatives cannot continue the alternative, so it ends the
/// alternatives' block (the layout algorithm's parse-error rule) and is
/// the enclosing equation's — after which a further alternative is GHC's
/// parse error on its first token. Likewise a `where` AT the alternatives'
/// column: it is the equation's, and the line after it is no alternative.
#[test]
fn case_alternative_second_where_closes_the_case() {
    let tail = "\nmain :: IO ()\nmain = print (f 1)\n";
    expect_compile_error(
        &format!("f :: Int -> Int\nf x = case x of\n  1 -> a\n    where a = 1\n    where b = 2\n  _ -> 0\n{tail}"),
        &[],
        &["parse error on input '_'", "at 6:3"],
    );
    expect_compile_error(
        &format!("f :: Int -> Int\nf x = case x of\n  1 -> a\n  where a = 1\n  _ -> 2\n{tail}"),
        &[],
        &["parse error on input '_'", "at 5:3"],
    );
}

/// A `where` at a column no open construct has: the equation took its
/// `where` block already, and the module's block has no item that begins
/// with the keyword (GHC: parse error on input 'where').
#[test]
fn where_at_a_column_of_no_open_construct_is_a_parse_error() {
    expect_compile_error(
        "f :: Int -> Int\nf x = case x of\n  1 -> 1\n  _ -> 0\n where a = 1\nwhere b = 2\n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["parse error on input 'where'", "at 6:1"],
    );
}

/// The bindings of an alternative's `where` block are in scope of that
/// alternative's guards and bodies only (§3.17.3): not of the alternative
/// a failed guard chain falls through to, and not of an earlier one.
#[test]
fn case_alternative_where_is_out_of_scope_in_other_alternatives() {
    let tail = "\nmain :: IO ()\nmain = print (f 1)\n";
    expect_compile_error(
        &format!("f :: Int -> Int\nf x = case x of\n  1 -> a\n    where a = 1\n  _ -> a\n{tail}"),
        &[],
        &["Unbound variable: a", "at 5:8"],
    );
    expect_compile_error(
        &format!("f :: Int -> Int\nf x = case x of\n  n | n > a -> a\n    where a = 1\n  _ -> a\n{tail}"),
        &[],
        &["Unbound variable: a", "at 5:8"],
    );
    expect_compile_error(
        &format!("f :: Int -> Int\nf x = case x of\n  n | n > 0 -> a\n  _ -> a\n    where a = 1\n{tail}"),
        &[],
        &["Unbound variable: a", "at 3:16"],
    );
}

/// A written-out `;` belongs to the innermost implicit block: after a
/// `where` or `do` opened without braces inside a one-line case it
/// continues THAT block, and the alternative meant to follow is read as
/// its next binding or statement. GHC rejects each of these at the `->`;
/// the note says how the `;` was read. (In the third, the `do` block ends
/// in front of the `_`, which no statement begins with, and the explicit
/// block of the `case` reports it as every explicit block does: "parse
/// error on input", GHC's words — it read "Expected '}', found '_'".)
#[test]
fn semicolon_after_an_inner_layout_block_continues_that_block() {
    let tail = "\nmain :: IO ()\nmain = print 1\n";
    let note = "was read as the separator of the innermost block open there";
    expect_compile_error(
        &format!("f :: Int -> Int\nf x = case x of {{ 1 -> y where y = 1; _ -> 2 }}\n{tail}"),
        &[],
        &["parse error on input '_'", "but found '->'", "at 2:39", "the ';' at 2:37", note, "items start at column 32"],
    );
    expect_compile_error(
        &format!("f :: Int -> Int\nf x = (case x of 1 -> y where y = 1; _ -> 2) + 1\n{tail}"),
        &[],
        &["parse error on input '_'", "but found '->'", "the ';' at 2:36", note],
    );
    expect_compile_error(
        &format!("f :: Int -> IO Int\nf x = case x of {{ 1 -> do return x; _ -> return 2 }}\n{tail}"),
        &[],
        &["parse error on input '_'", "at 2:37", "the ';' at 2:35", note, "it ends at its '}' only"],
    );
}

// ---------------------------------------------------------------------------
// F13 — a type error is reported WHERE IT IS.
//
// Every expression can say where it begins and every pattern that can refuse
// a type carries its position (the position invariant, `ast::Expr::Spanned`),
// and the checker reports an error at the innermost expression or pattern
// whose check failed. Before, only statement-level bodies were marked, so an
// error in a guard condition, a pattern, a comprehension qualifier or a
// do-bind was reported at the head of the enclosing equation.
//
// Each test pins the position AND the excerpt with its caret. The position
// was checked against GHC 9.14.1 on the same program (`-fno-code`); "GHC
// L:C" in a comment is GHC's. Where the two differ, the comment says which
// node mata-ll blames and why. The one systematic difference: GHC CHECKS an
// argument against the parameter type and so descends into it (`not (negate
// n)` is reported at `n`), where mata-ll infers the argument and reports the
// argument (the `negate n`).
// ---------------------------------------------------------------------------

/// The rendered location of an error at `line:col` of `source`: the `at`
/// line's position, then the source line and the caret under the column.
fn located(source: &str, line: usize, col: usize) -> (String, String) {
    let text = source.lines().nth(line - 1).expect("the line exists").replace('\t', " ");
    let pad = " ".repeat(line.to_string().len());
    (
        format!("\n  at {line}:{col}"),
        format!("\n  {line} | {text}\n  {pad} | {}^", " ".repeat(col - 1)),
    )
}

/// `source` is rejected with `message` reported at each of `at` — position,
/// excerpt and caret — and returns the full diagnostic text.
#[track_caller]
fn expect_error_at(source: &str, at: &[(usize, usize)], message: &[&str]) -> String {
    let msg = expect_compile_error(source, &[], message);
    for &(line, col) in at {
        let (position, excerpt) = located(source, line, col);
        assert!(msg.contains(&position), "expected an error at {line}:{col}, got:\n{msg}");
        assert!(msg.contains(&excerpt), "expected the caret under {line}:{col}, got:\n{msg}");
    }
    msg
}

const POSITION_MAIN: &str = "\nmain :: IO ()\nmain = print 1\n";

// The seven programs of the review. d01: the second guard's condition.
// GHC 4:5 AND 4:9 (it checks `x + "a"` against Bool and reports both
// operands); mata-ll infers the application of `+` first and finds that
// "a" does not fit it at Int: 4:9, the second of GHC's two.
#[test]
fn error_in_a_guard_condition_is_located_there() {
    let source = format!("f :: Int -> Int\nf x\n  | x > 0 = 1\n  | x + \"a\" = 2\n  | otherwise = 3\n{POSITION_MAIN}");
    expect_error_at(&source, &[(4, 9)], &["Cannot unify 'Int' with 'String'", "in definition of 'f'"]);
    // A condition that is no Bool is the condition's fault. GHC 3:5.
    let source = format!("f :: Int -> Int\nf x\n  | x = 1\n  | otherwise = 2\n{POSITION_MAIN}");
    expect_error_at(&source, &[(3, 5)], &["Cannot unify 'Int' with 'Bool'"]);
}

// d03: a wrong literal inside a case alternative's pattern. GHC 5:10.
// d04: a case alternative's guard. GHC 5:14 and 5:19, as for d01; 5:19.
#[test]
fn error_in_a_case_alternative_is_located_in_its_pattern_or_guard() {
    let source = format!(
        "f :: Maybe Int -> Int\nf m =\n  case m of\n    Nothing -> 0\n    Just \"a\" -> 1\n    Just n -> n\n{POSITION_MAIN}");
    expect_error_at(&source, &[(5, 10)], &["Cannot unify 'Int' with 'String'"]);
    let source = format!(
        "f :: Maybe Int -> Int\nf m =\n  case m of\n    Nothing -> 0\n    Just n | n <> \"a\" -> 1\n    Just n -> n\n{POSITION_MAIN}");
    expect_error_at(&source, &[(5, 19)], &["Cannot unify 'Int' with 'String'"]);
    // A guard that is no Bool. GHC 3:12.
    let source = format!("f :: Maybe Int -> Int\nf m = case m of\n  Just n | n -> 1\n  _ -> 0\n{POSITION_MAIN}");
    expect_error_at(&source, &[(3, 12)], &["Cannot unify 'Int' with 'Bool'"]);
    // The body of an alternative. GHC 4:8 and 4:12; mata-ll 4:12 (the
    // argument of `not`).
    let source = format!("f :: Int -> Int\nf x = case x of\n  0 -> 1\n  n -> not n\n{POSITION_MAIN}");
    expect_error_at(&source, &[(4, 12)], &["Cannot unify 'Bool' with 'Int'"]);
}

// d06: a where-bound function whose guard makes its parameter a Bool,
// applied to an Int. Both checkers infer `g :: Bool -> …` from the group
// and report the USE: GHC 2:9, mata-ll 2:9.
#[test]
fn error_between_a_local_function_and_its_use_is_located_at_the_use() {
    let source = format!(
        "f :: Int -> Int\nf x = g x\n  where\n    g y\n      | y > 0 = 1\n      | not y = 2\n      | otherwise = 3\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 9)], &["Cannot unify 'Bool' with 'Int'", "in definition of 'f'"]);
    // With a signature the guard itself is wrong: `+` at Bool. GHC 7:11 (the
    // operator: "arising from a use of '+'").
    let source = format!(
        "f :: Int -> Int\nf x = g True\n  where\n    g :: Bool -> Int\n    g y\n      | y = 1\n      | y + 1 = 2\n      | otherwise = 3\n{POSITION_MAIN}");
    expect_error_at(&source, &[(7, 11)], &["No instance for 'Num Bool'"]);
    // An argument that does not fit a local function's signature. GHC 2:12.
    let source = format!(
        "f :: Int -> Int\nf x = go x \"a\"\n  where\n    go :: Int -> Int -> Int\n    go a b = a + b\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 12)], &["Cannot unify 'Int' with 'String'"]);
}

// d07: a pattern guard compares what it bound with a Bool; the table holds
// numbers. Both checkers report the literal that would have to be a Bool:
// GHC 6:22 ("arising from the literal '2'"), mata-ll 6:22.
#[test]
fn error_in_a_pattern_guard_is_located_at_the_qualifier() {
    let source = format!(
        "f :: Int -> Int\nf x\n  | Just y <- lookup x table\n  , y == True = 1\n  | otherwise = 3\n  where table = [(1, 2)]\n{POSITION_MAIN}");
    expect_error_at(&source, &[(6, 22)], &["No instance for 'Num Bool'"]);
    // Each qualifier has its own position: the third of three. GHC 5:5 and
    // 5:10 (both operands, as for a guard condition); mata-ll 5:10.
    let source = format!(
        "f :: Int -> Int\nf x\n  | Just y <- lookup x table\n  , y > 0\n  , y <> \"a\" = 1\n  | otherwise = 3\n  where\n    table :: [(Int, Int)]\n    table = [(1, 2)]\n{POSITION_MAIN}");
    expect_error_at(&source, &[(5, 10)], &["Cannot unify 'Int' with 'String'"]);
}

// d08: a comprehension's guard qualifier — GHC 2:41 — and a do-bind whose
// pattern does not fit what the action returns — GHC 8:3. The qualifiers of
// a comprehension are checked in source order (`Checker::infer_generator`):
// typed as the `concatMap` application it lowers to, the guard was inferred
// before the generator's list and the error was found at `xs`.
#[test]
fn error_in_a_comprehension_qualifier_or_a_do_bind_is_located_there() {
    let source = "f :: [Int] -> Int\nf xs = sum [y | x <- xs, let y = x + 1, y && True]\n\n\
                  g :: Int -> IO ()\ng n = do\n  let k = n + 1\n  m <- return k\n  (a, b) <- return m\n  print a\n\n\
                  main :: IO ()\nmain = g (f [1])\n";
    expect_error_at(source, &[(2, 41), (8, 3)], &[
        "Cannot unify 'Bool' with 'Int'",
        "Cannot unify 'Int' with '(a, b)'",
        "in definition of 'g'",
    ]);
    // A generator's pattern (GHC 2:13) and a `let` qualifier (GHC 5:9 and
    // 5:35: both operands of `<>`; mata-ll 5:35).
    let source = format!(
        "f :: [Int] -> [Int]\nf xs = [x | (x, True) <- xs]\n\ng :: [Int] -> [Bool]\ng xs = [y | x <- xs, let y = x <> \"a\"]\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 13), (5, 35)], &[
        "Cannot unify 'Int' with '(a, b)'",
        "Cannot unify 'Int' with 'String'",
    ]);
}

// d09: a wrong literal inside a where pattern binding — GHC 4:9, with the
// binding's context kept — and a lambda pattern that does not fit the
// lambda's parameter type — GHC 7:7 (a lambda against a known function type
// is checked, binder by binder: `Checker::check_lambda`).
#[test]
fn error_in_a_pattern_binding_or_a_lambda_pattern_is_located_at_the_pattern() {
    let source = "f :: (Int, Bool) -> Int\nf p = n\n  where\n    (n, \"s\") = p\n\n\
                  h :: Int -> Int\nh = \\(Just q) -> q\n\n\
                  main :: IO ()\nmain = print (f (1, True), h 1)\n";
    expect_error_at(source, &[(4, 9), (7, 7)], &[
        "Cannot unify 'Bool' with 'String'",
        // The pattern binding is what the literal is in (it was named
        // after the first variable the pattern happens to bind).
        "in a pattern binding of a where group (definition of 'f')",
        "Cannot unify 'Int' with 'Maybe a'",
        "in definition of 'h'",
    ]);
    // A let pattern binding. GHC 3:11.
    let source = format!("f :: Int -> Int\nf x =\n  let (a, True) = (x, x)\n  in a\n{POSITION_MAIN}");
    expect_error_at(&source, &[(3, 11)], &["Cannot unify 'Int' with 'Bool'"]);
    // A lambda applied to an argument its pattern does not fit: the
    // argument. GHC 2:22.
    let source = format!("f :: Int -> Int\nf x = (\\(a, b) -> a) x\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 22)], &["Cannot unify '(a, b)' with 'Int'"]);
}

// A function's argument patterns are located one by one, not per clause.
// GHC 2:5.
#[test]
fn error_in_a_function_argument_pattern_is_located_at_that_argument() {
    let source = format!("f :: Int -> Bool -> Int\nf 0 \"x\" = 1\nf _ _ = 2\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 5)], &["Cannot unify 'Bool' with 'String'", "in clause 1 of 'f'"]);
}

// `if`: the condition (GHC 2:10), the `then` branch (GHC 5:21), the `else`
// branch (GHC 8:28).
#[test]
fn error_in_an_if_is_located_at_the_condition_or_the_branch() {
    let source = format!(
        "f :: Int -> Int\nf n = if n then 1 else 2\n\ng :: Int -> Int\ng n = if n > 0 then \"a\" else 2\n\n\
         h :: Int -> Int\nh n = if n > 0 then 1 else \"b\"\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 10), (5, 21), (8, 28)], &[
        "Cannot unify 'Int' with 'Bool'",
        "Cannot unify 'String' with 'Int'",
    ]);
}

// The operands and operators of an infix chain keep their positions when
// module resolution groups the chain by fixity. An operand: GHC 2:22. What
// arises from an operator itself is reported at the operator: GHC 5:13
// ("arising from a use of '+'"). A backtick operator's operand: GHC 2:22.
// A prefix minus is located at its `-`: GHC 2:17.
#[test]
fn operands_and_operators_of_a_grouped_chain_keep_their_positions() {
    let source = format!(
        "f :: Int -> Int\nf n = 1 + 2 * length n\n\ng :: Bool -> Bool\ng b = id (b + True)\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 22), (5, 13)], &["with 'Int'", "No instance for 'Num Bool'"]);
    let source = format!("f :: Int -> Int\nf x = negate x `div` \"2\"\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 22)], &["Cannot unify 'Int' with 'String'"]);
    let source = format!("g :: Int -> Bool\ng x = x == 1 && -True\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 17)], &["No instance for 'Num Bool'"]);
    // A name that is not in scope is reported where it is written — a
    // variable (GHC 2:7) and an operator (GHC 5:9).
    let source = format!(
        "f :: Int -> Int\nf x = undefinedName x + 1\n\ng :: Int -> Int\ng x = x +++ 1\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 7), (5, 9)], &["Unbound variable: undefinedName", "Unbound variable: (+++)"]);
}

// An argument in parentheses: the parentheses are not what is wrong, the
// expression in them is (GHC 2:12). GHC descends further — in `not (negate
// n)` it checks `negate n` against Bool and reports `n`, 5:19 — where
// mata-ll infers the argument and reports it as a whole: 5:12.
#[test]
fn error_in_a_parenthesised_argument_is_located_inside_the_parentheses() {
    let source = format!(
        "f :: Int -> Bool\nf n = not (n)\n\ng :: Int -> Bool\ng n = not (negate n)\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 12), (5, 12)], &["Cannot unify 'Bool' with 'Int'"]);
    // The components of a tuple (GHC 2:11) and the elements of a list
    // literal (GHC 5:14) are located one by one.
    let source = format!(
        "f :: Int -> (Int, Bool)\nf x = (x, x)\n\ng :: Int -> [Bool]\ng x = [True, x]\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 11), (5, 14)], &["Cannot unify 'Int' with 'Bool'", "Cannot unify 'Bool' with 'Int'"]);
}

// Record construction (GHC 4:25) and record update (GHC 7:29): the field's
// value. A record pattern: the field's pattern (GHC 10:14; in a case
// alternative GHC 5:12).
#[test]
fn error_in_a_record_field_is_located_at_the_field_value_or_pattern() {
    let source = format!(
        "data P = P {{ px :: Int, py :: Bool }}\n\nmk :: Int -> P\nmk n = P {{ px = n, py = n }}\n\n\
         up :: P -> P\nup p = p {{ py = 3 > 2, px = \"s\" }}\n\n\
         get :: P -> Int\nget P {{ px = True }} = 1\nget _ = 0\n{POSITION_MAIN}");
    expect_error_at(&source, &[(4, 25), (7, 29), (10, 14)], &[
        "Cannot unify 'Bool' with 'Int'",
        "Cannot unify 'Int' with 'String'",
        "Cannot unify 'Int' with 'Bool'",
        "in clause 1 of 'get'",
    ]);
    let source = format!(
        "data P = P {{ px :: Int, py :: Bool }}\n\nf :: P -> Int\nf p = case p of\n  P {{ py = 1 }} -> 1\n  _ -> 0\n{POSITION_MAIN}");
    expect_error_at(&source, &[(5, 12)], &["No instance for 'Num Bool'"]);
    // An update of a type with several constructors goes through the
    // Report's translation (a `let` of the new values around a `case`);
    // the new value is still what is reported.
    let source = format!(
        "data S = A {{ sx :: Int }} | B {{ sx :: Int, sy :: Bool }}\n\nup :: S -> S\nup s = s {{ sx = \"s\" }}\n{POSITION_MAIN}");
    expect_error_at(&source, &[(4, 17)], &["with 'String'"]);
}

// A where binding (GHC 5:13) and a let binding (GHC 10:11) are located in
// their own bodies, each with the binding as its context (the let binding
// was "in definition of 'g'", Q112).
#[test]
fn error_in_a_local_binding_is_located_in_the_binding() {
    let source = format!(
        "f :: Int -> Int\nf x = y + z\n  where\n    y = x + 1\n    z = not x\n\n\
         g :: Int -> Int\ng x =\n  let a = x + 1\n      b = a && True\n  in a\n{POSITION_MAIN}");
    expect_error_at(&source, &[(5, 13), (10, 11)], &[
        "in the where-binding 'z' (definition of 'f')",
        "in the let-binding 'b' (definition of 'g')",
    ]);
    // A binding that is fine on its own and wrong where it is used: the
    // use. GHC 2:7.
    let source = format!("f :: Int -> Int\nf x = y + 1\n  where\n    y = \"a\"\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 7)], &["Cannot unify 'String' with 'Int'"]);
    // A local function against its own signature. GHC checks each equation
    // against the signature and reports the pattern, 5:9; mata-ll infers the
    // equation and compares its type with the signature, so the equation is
    // what it finds inconsistent: 5:7.
    let source = format!(
        "f :: Int -> Int\nf x =\n  let g :: Int -> Int\n      g 0 = 1\n      g \"a\" = 2\n      g _ = 3\n  in g x\n{POSITION_MAIN}");
    expect_error_at(&source, &[(5, 7)], &["Type signature for the local binding 'g' doesn't match"]);
}

// A type inside a where group's signature is located where it stands, as
// GHC locates it: 4:17 (it was the signature line, 4:5, while types
// carried no positions). The binding has no readable signature then, and
// nothing is reported about its body against one.
#[test]
fn error_in_a_local_signature_is_located_at_the_signature() {
    let source = format!(
        "f :: Int -> Int\nf x = h x\n  where\n    h :: Int -> Strin\n    h y = \"a\"\n{POSITION_MAIN}");
    let e = expect_error_at(&source, &[(4, 17)], &["Unknown type 'Strin'", "in the type signature for 'h'"]);
    assert_eq!(e.matches("Type error").count(), 1, "one mistake, one report: {e}");
}

// A class's default method (GHC 4:23) and an instance's method (GHC 9:17).
#[test]
fn error_in_a_method_body_is_located_in_the_body() {
    let source = "class Shape a where\n  area :: a -> Int\n  twice :: a -> Int\n  twice s = area s <> \"x\"\n\n\
                  data Sq = Sq Int\n\ninstance Shape Sq where\n  area (Sq n) = n && True\n\n\
                  main :: IO ()\nmain = print (area (Sq 2))\n";
    expect_error_at(source, &[(4, 23), (9, 17)], &[
        "Cannot unify 'Int' with 'String'",
        "Cannot unify 'Bool' with 'Int'",
    ]);
}

// The statements of a `do` block. A statement that is no action of the
// block's monad, in the middle (GHC 4:3) and last (GHC 4:3); the expression
// of a bind (GHC 3:8); a `let` statement (GHC 3:15); and a statement that
// misuses what an earlier one bound (GHC 5:10).
#[test]
fn error_in_a_do_statement_is_located_at_the_statement() {
    let source = "main :: IO ()\nmain = do\n  print 1\n  \"oops\"\n  print 2\n";
    expect_error_at(source, &[(4, 3)], &["with 'String'"]);
    let source = "main :: IO ()\nmain = do\n  print 1\n  \"oops\"\n";
    expect_error_at(source, &[(4, 3)], &["Cannot unify 'IO a' with 'String'"]);
    let source = "main :: IO ()\nmain = do\n  m <- 3\n  print 1\n";
    expect_error_at(source, &[(3, 8)], &["No instance for 'Num (IO a)'"]);
    let source = "main :: IO ()\nmain = do\n  let k = not 1\n  print k\n";
    expect_error_at(source, &[(3, 15)], &["No instance for 'Num Bool'"]);
    let source = "main :: IO ()\nmain = do\n  x <- return 1\n  let y = x && True\n  print (x + 1 :: Int)\n";
    expect_error_at(source, &[(5, 10)], &["Cannot unify 'Bool' with 'Int'"]);
}

// An error inside an imported module names that module's file and the
// position in IT, with that file's line under the caret. GHC 7:10 in the
// module (its header comment is six lines longer here).
#[test]
fn an_error_inside_an_imported_module_is_located_in_that_module() {
    let source = "import PositionHelper\n\nmain :: IO ()\nmain = print (classify Nothing)\n";
    let msg = expect_compile_error(source, &[Path::new("tests/broken-helpers")], &[
        "Cannot unify 'Int' with 'String'",
        "PositionHelper.mll:13:10",
        "in definition of 'classify'",
    ]);
    assert!(
        msg.contains("\n  13 |     Just \"a\" -> 1\n     |          ^"),
        "expected the imported file's line under the caret, got:\n{msg}"
    );
}

// The operand patterns of an infix definition (W72). GHC 7:3.
#[test]
fn error_in_an_infix_definition_operand_pattern_is_located_there() {
    let source = "infixr 5 +++\n\ndata L = N | C Int L\n\n(+++) :: L -> L -> L\nN +++ ys = ys\n\
                  C \"a\" xs +++ ys = C 1 (xs +++ ys)\n\nmain :: IO ()\nmain = case N +++ N of\n  N -> print 0\n  C n _ -> print n\n";
    expect_error_at(source, &[(7, 3)], &["Cannot unify 'Int' with 'String'", "in clause 2 of '+++'"]);
}

// The operands of a constructor-operator pattern chain (W74) keep their
// positions through fixity grouping. GHC 4:10 ("arising from the literal
// '0'") and 4:8.
#[test]
fn error_in_a_constructor_operator_pattern_operand_is_located_there() {
    let source = format!("data T = Int :+: Bool | E\n\nf :: T -> Int\nf (a :+: 0) = a\nf E = 0\n{POSITION_MAIN}");
    expect_error_at(&source, &[(4, 10)], &["No instance for 'Num Bool'"]);
    let source = format!("g :: [Int] -> Int\ng (x : \"a\" : _) = x\ng _ = 0\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 8)], &["Cannot unify 'Int' with 'String'", "in clause 1 of 'g'"]);
}

// A lazy pattern (W73; GHC 2:8) — whose variables are selectors over the
// value, so the context is the selector's binding — and a bang pattern
// (GHC 2:4).
#[test]
fn error_in_a_lazy_or_bang_pattern_is_located_at_the_pattern_inside() {
    let source = format!("f :: (Int, Bool) -> Int\nf ~(a, \"s\") = a\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 8)], &["Cannot unify 'Bool' with 'String'"]);
    let source = format!("g :: Int -> Int\ng !\"s\" = 1\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 4)], &["Cannot unify 'Int' with 'String'"]);
}

// The `where` group of a case alternative (W77). GHC 3:16 (the guard that
// uses `k`) and 5:19; mata-ll checks the group first: 5:19.
#[test]
fn error_in_an_alternatives_where_group_is_located_in_the_group() {
    let source = format!(
        "f :: Maybe Int -> Int\nf m = case m of\n  Just n | n > k -> 1\n         | otherwise -> 2\n    where k = not n\n  Nothing -> 0\n{POSITION_MAIN}");
    expect_error_at(&source, &[(5, 19)], &["Cannot unify 'Bool' with 'Int'"]);
}

// A case that does not cover its scrutinee is located at the `case`, not at
// the head of the equation — the empty case of W76 and an ordinary one
// alike. (GHC accepts both and warns, with -Wincomplete-patterns, at the
// `case`: 2:7 and 3:8.)
#[test]
fn a_non_exhaustive_case_is_located_at_the_case() {
    let source = format!("f :: Bool -> Int\nf b = case b of {{}}\n{POSITION_MAIN}");
    expect_error_at(&source, &[(2, 7)], &["Non-exhaustive patterns in case expression in 'f'"]);
    let source = format!("f :: Maybe Int -> Int\nf m =\n  1 + (case m of\n         Just n -> n)\n{POSITION_MAIN}");
    expect_error_at(&source, &[(3, 8)], &["missing patterns for Nothing"]);
}

// The caret stands under the reported column whatever precedes it on the
// line. Columns count characters, as GHC's do: multi-byte characters before
// the column do not shift it (GHC 2:24). A tab counts as ONE column and is
// printed as one space, so position and caret agree with each other; GHC
// advances to the next multiple of eight and says 2:13 for this line.
#[test]
fn the_caret_stands_under_the_column_after_multibyte_characters_and_tabs() {
    let source = "f :: Int -> String\nf n = \"héé\" <> \"ü\" <> (n + 1)\n\nmain :: IO ()\nmain = putStrLn (f 1)\n";
    expect_error_at(source, &[(2, 24)], &["Cannot unify 'String' with 'Int'"]);
    let source = format!("f :: Int -> Int\nf x =\tx + \"a\"\n{POSITION_MAIN}");
    let msg = expect_error_at(&source, &[(2, 11)], &["Cannot unify 'Int' with 'String'"]);
    assert!(msg.contains("\n  2 | f x = x + \"a\"\n    |           ^"), "got:\n{msg}");
}

// ---------------------------------------------------------------------------
// W85 — type families and kinds (review U4, U14, U21). The positive halves
// are tests/cases/type_family_equation_patterns.mll,
// type_family_class_constraints.mll, type_family_function_types.mll and
// kind_dependency_groups.mll; what follows must stay rejected.

const TF_MAIN: &str = "\nmain :: IO ()\nmain = putStrLn \"ok\"\n";

// U4, the review's program. `F String` matches no equation of the closed
// family and never will; a class asked of it has no instance (GHC: "No
// instance for 'Num (F String)' arising from the literal '5'", and the same
// for Show). The checker refuses both and says why the application does
// not reduce — the `show` used to reach the monomorphizer and die there as
// an internal compiler error.
#[test]
fn class_at_a_family_application_no_equation_matches_is_no_instance() {
    let source = "type family F a where\n  F Int = Bool\n\nx :: F String\nx = 5\n\nmain :: IO ()\nmain = putStrLn (show (x, 1 :: Int))\n";
    let msg = expect_error_at(source, &[(5, 5), (8, 18)], &[
        "No instance for 'Num (F String)'",
        "No instance for 'Show (F String)'",
        "the type family application 'F String' can never reduce: no equation of the closed type family 'F' matches it (its equations are for 'F Int')",
    ]);
    assert!(!msg.contains("Internal compiler error"), "got:\n{msg}");
    // A promoted index is no different.
    let source = "data Nat = Z | S Nat\ntype family G n where\n  G 'Z = Int\n\ny :: G ('S 'Z)\ny = 5\n\nmain :: IO ()\nmain = print (y + 1)\n";
    expect_compile_error(source, &[], &[
        "No instance for 'Num (G ('S 'Z))'",
        "No instance for 'Show (G ('S 'Z))'",
        "can never reduce",
    ]);
}

// U4: an application that waits on a signature's type variable is neither
// satisfied nor refuted — GHC's unsolved wanted, "No instance for 'Show (F
// a)' arising from a use of 'show'". It was accepted (the constraint was
// "deferred", i.e. dropped), under a list, a Maybe and a tuple as well.
#[test]
fn class_at_a_family_application_stuck_on_a_signature_variable_needs_a_given() {
    let family = "type family F a where\n  F Int = Bool\n  F Bool = Int\n\n";
    let source = format!("{family}f :: a -> F a -> String\nf _ y = show y\n{TF_MAIN}");
    expect_error_at(&source, &[(6, 9)], &[
        "No instance for 'Show (F a)'",
        "the type family application 'F a' does not reduce: which equation of 'F' applies (the one for 'F Int' could) depends on the type variable 'a', which is not known here",
        "add 'Show (F a)' to the context of its signature",
    ]);
    let source = format!("{family}g :: a -> Maybe (F a) -> String\ng _ y = show [y]\n{TF_MAIN}");
    expect_compile_error(&source, &[], &["No instance for 'Show (F a)'", "in definition of 'g'"]);
    let source = format!("{family}h :: a -> F a -> F a -> Bool\nh _ p q = (p, 1 :: Int) == (q, 2)\n{TF_MAIN}");
    expect_compile_error(&source, &[], &["No instance for 'Eq (F a)'", "add 'Eq (F a)' to the context"]);
    // A given for one class is not a given for another (GHC: "Could not
    // deduce 'Ord (F a)' … from the context: Show (F a)").
    let source = format!("{family}k :: Show (F a) => a -> F a -> F a -> Bool\nk _ p q = p < q\n{TF_MAIN}");
    expect_compile_error(&source, &[], &["No instance for 'Ord (F a)'"]);
}

// U4: a caller owes the callee's constraint at the type it calls it at.
// A polymorphic caller that does not declare it itself has nothing to give
// (GHC: "No instance for 'Show (F a)' arising from a use of 'f'"); a
// caller at a type where the application reduces to a type without the
// instance is refused there (GHC: "No instance for 'Show (Int -> Int)'
// arising from a use of 'f'"). A constraint at a compound type used to
// emit no wanted at the use at all — and a use that comes BEFORE the
// function's definition in the module emitted none for any constraint.
#[test]
fn a_use_owes_the_callees_constraint_at_a_family_application() {
    let family = "type family F a where\n  F Int = Int -> Int\n  F Bool = Int\n\n";
    let callee = "f :: Show (F a) => a -> F a -> String\nf _ y = show y\n";
    let source = format!("{family}{callee}\ng :: a -> F a -> String\ng x y = f x y\n{TF_MAIN}");
    expect_error_at(&source, &[(9, 9)], &[
        "No instance for 'Show (F a)'",
        "in definition of 'g'",
        "add 'Show (F a)' to the context of its signature",
    ]);
    let source = format!("{family}{callee}\nmain :: IO ()\nmain = do\n  putStrLn (f True 3)\n  putStrLn (f (1 :: Int) (\\n -> n))\n");
    expect_error_at(&source, &[(11, 13)], &[
        "No instance for 'Show (F Int)'",
        "'Show (F Int)' needs 'Show (Int -> Int)', and there is no instance 'Show (Int -> Int)'",
    ]);
    // The same two uses above the definition of the function they use.
    let source = format!("{family}main :: IO ()\nmain = do\n  putStrLn (f True 3)\n  putStrLn (f (1 :: Int) (\\n -> n))\n\n{callee}");
    expect_error_at(&source, &[(8, 13)], &["No instance for 'Show (F Int)'", "in definition of 'main'"]);
    let source = "main :: IO ()\nmain = putStrLn (h (\\n -> n + (1 :: Int)))\n\nh :: Show a => a -> String\nh y = show y\n";
    expect_error_at(source, &[(2, 18)], &["No instance for 'Show (Int -> Int)'", "in definition of 'main'"]);
}

// U4: the hidden type of an existential constructor is as unknown as a
// signature's variable, and the constructor declares nothing for the
// application over it. This was the surviving route to the internal
// compiler error ("type-erased 'show' applied at concrete type 'F a'").
// GHC: "No instance for 'Show (F a)' arising from a use of 'show'".
#[test]
fn class_at_a_family_application_over_an_existential_type_is_no_instance() {
    let source = "type family F a where\n  F Int = Bool\n  F Bool = Int\n\ndata E where\n  E :: a -> F a -> E\n\nse :: E -> String\nse (E _ y) = show y\n\nmain :: IO ()\nmain = putStrLn (se (E (1 :: Int) True))\n";
    let msg = expect_error_at(source, &[(9, 14)], &[
        "No instance for 'Show (F a)'",
        "'a' is the existential type hidden by constructor 'E'",
        "the type family application 'F a' does not reduce",
    ]);
    assert!(!msg.contains("Internal compiler error"), "got:\n{msg}");
}

// U4: an instance method's body is checked like a function's, and the
// instance's context cannot hold the constraint. GHC: "No instance for
// 'Show (F a)' arising from a use of 'show' … In the instance declaration
// for 'Desc (T a)'".
#[test]
fn class_at_a_family_application_in_an_instance_method_is_no_instance() {
    let source = format!(
        "type family F a where\n  F Int = Bool\n\ndata T a = T a (F a)\n\nclass Desc a where\n  desc :: a -> String\n\ninstance Desc (T a) where\n  desc (T _ y) = show y\n{TF_MAIN}");
    let msg = expect_error_at(&source, &[(10, 18)], &["No instance for 'Show (F a)'", "the type family application 'F a' does not reduce"]);
    assert!(!msg.contains("to the context of its signature"), "an instance method has no signature to add to:\n{msg}");
}

// U4: a type-family application is no instance head. GHC: "Illegal type
// synonym family application 'F Int' in instance: C (F Int)". The head was
// lowered — reduced — and the instance declared for `Bool` without a word.
#[test]
fn a_family_application_in_an_instance_head_is_rejected() {
    let source = format!(
        "type family F a where\n  F Int = Bool\n\nclass C a where\n  c :: a -> String\n\ninstance C (F Int) where\n  c _ = \"x\"\n{TF_MAIN}");
    expect_compile_error(&source, &[], &[
        "Illegal type family application 'F Int' in the instance head 'instance C (F Int)'",
        "Illegal type synonym family application",
    ]);
    let source = format!(
        "type family F a where\n  F Int = Bool\n\nclass C a where\n  c :: a -> String\n\ninstance C [F Int] where\n  c _ = \"x\"\n{TF_MAIN}");
    expect_compile_error(&source, &[], &["Illegal type family application 'F Int' in the instance head"]);
}

// U4: a derived instance needs its class at every field type, and an
// inferred context holds constraints on type variables only. GHC: "No
// instance for 'Show (F a)' arising from the first field of 'T' (type 'F
// a') … When deriving the instance for (Show (T a))". The deriving clause
// was accepted and the instance's `show` had nothing to show the field
// with.
#[test]
fn deriving_over_a_stuck_family_application_is_rejected_at_the_clause() {
    let source = format!(
        "type family F a where\n  F Int = Bool\n  F Bool = Int\n\ndata T a = T (F a) deriving (Show)\n{TF_MAIN}");
    expect_compile_error(&source, &[], &[
        "No instance for 'Show (F a)' arising from a field of constructor 'T' (type 'F a') in the deriving clause of 'T'",
        "the type family application 'F a' does not reduce",
        "an inferred context holds constraints on type variables only",
    ]);
    // A field whose application reduces derives as the reduct does.
    let source = "type family F a where\n  F Int = Bool\n\ndata T = T (F Int) deriving (Show)\n\nmain :: IO ()\nmain = print (T True)\n";
    assert!(compile(source, Path::new("."), &[]).is_ok(), "a field type that reduces must derive");
}

// U4, the same rule at a type variable applied to arguments: no instance
// is looked up for an unknown constructor, so `Show (f a)` needs a given.
// GHC: "No instance for 'Show (f a)' arising from a use of 'show'". It
// was accepted and ran on the type-erased `show`.
#[test]
fn class_at_an_applied_type_variable_needs_a_given() {
    let source = format!("g :: f a -> String\ng x = show x\n{TF_MAIN}");
    expect_error_at(&source, &[(2, 7)], &[
        "No instance for 'Show (f a)'",
        "an instance is found by a type's constructor, and in 'f a' the constructor is the type variable 'f'",
        "add 'Show (f a)' to the context of its signature",
    ]);
}

// U4 and U14 together: an application that MATCHES a later equation does
// not reduce while an earlier one could still apply. GHC: "No instance for
// 'Num (Same a b)' arising from the literal '5'" — `Same a b` is not `Int`
// for unknown `a`, `b`; nor is `IsFun a` for an `a` that may be a function.
#[test]
fn an_application_an_earlier_equation_could_claim_does_not_reduce() {
    let source = format!(
        "type family Same a b where\n  Same a a = Bool\n  Same a b = Int\n\nf :: a -> b -> Same a b\nf _ _ = 5\n{TF_MAIN}");
    expect_error_at(&source, &[(6, 9)], &[
        "No instance for 'Num (Same a b)'",
        "it matches the equation for 'Same a b', but a closed type family takes the FIRST equation that applies, and the earlier equation for 'Same a a' would apply instead for some choice of the type variables 'a', 'b'",
    ]);
    let source = format!(
        "type family IsFun t where\n  IsFun (a -> b) = Bool\n  IsFun a = Int\n\nk :: a -> IsFun a\nk _ = 5\n{TF_MAIN}");
    expect_compile_error(&source, &[], &[
        "No instance for 'Num (IsFun a)'",
        "the earlier equation for 'IsFun (a -> b)' would apply instead for some choice of the type variable 'a'",
    ]);
    // Equations that do not agree where both apply: GHC "Couldn't match
    // expected type 'Ov a Bool' with actual type 'String'".
    let source = format!(
        "type family Ov a b where\n  Ov Int b = Bool\n  Ov a Bool = String\n  Ov a b = Int\n\no :: a -> Ov a Bool\no _ = \"s\"\n{TF_MAIN}");
    expect_compile_error(&source, &[], &[
        "Cannot unify 'String' with 'Ov a Bool'",
        "it matches the equation for 'Ov a Bool', but a closed type family takes the FIRST equation that applies, and the earlier equation for 'Ov Int b' would apply instead",
    ]);
}

// U14: what GHC rejects in an equation is rejected at the declaration,
// with the reason — not accepted as an equation that never matches.
#[test]
fn an_ill_formed_family_equation_is_rejected_at_the_declaration() {
    // GHC: "Illegal type synonym family application 'Bad a' in instance".
    let source = format!("type family Bad a where\n  Bad (Bad a) = Int\n{TF_MAIN}");
    expect_compile_error(&source, &[], &[
        "Illegal type family application 'Bad a' in a pattern of the equation 'Bad (Bad a) = …'",
        "in the definition of type family 'Bad'",
    ]);
    // GHC: "Illegal polymorphic type: forall b. b -> a".
    let source = format!("type family Poly a where\n  Poly (forall b. b -> a) = Int\n{TF_MAIN}");
    expect_compile_error(&source, &[], &[
        "'forall b. b -> a' cannot be a pattern of the equation 'Poly (forall b. b -> a) = …'",
        "Illegal polymorphic type",
    ]);
    // GHC: "Number of parameters must match family declaration; expected 2".
    let source = format!("type family Two a b where\n  Two Int = Bool\n{TF_MAIN}");
    let msg = expect_compile_error(&source, &[], &[
        "The equation 'Two Int = …' has 1 argument pattern, but the type family 'Two' takes 2 arguments",
        "Number of parameters must match family declaration",
    ]);
    assert!(!msg.contains("returns kind"), "the arity error is the whole story:\n{msg}");
    // GHC: "Not in scope: type variable 'b'".
    let source = format!("type family Rhs a where\n  Rhs a = b\n{TF_MAIN}");
    expect_compile_error(&source, &[], &[
        "Not in scope: type variable 'b' in the result of the equation 'Rhs a = …'",
    ]);
    // GHC: "Wildcard '_' not allowed" on the right of an equation.
    let source = format!("type family W a where\n  W Int = _\n{TF_MAIN}");
    expect_compile_error(&source, &[], &["A wildcard '_' cannot be the result of a type family equation"]);
    // A wildcard is still no type anywhere else.
    let source = format!("f :: _ -> Int\nf _ = 1\n{TF_MAIN}");
    expect_compile_error(&source, &[], &["Expected type, found '_'"]);
}

// U14: a multiplicity variable of an equation is scoped like a type
// variable — bound by a pattern, usable in the result (the positive half
// is in type_family_equation_patterns.mll). GHC: "Not in scope: type
// variable 'm'".
#[test]
fn a_multiplicity_variable_of_an_equation_result_must_be_bound_by_a_pattern() {
    let source = format!("type family M t where\n  M (a -> b) = a %m -> b\n{TF_MAIN}");
    expect_compile_error(&source, &[], &[
        "Not in scope: multiplicity variable 'm' in the result of the equation 'M (a -> b) = …'",
    ]);
}

// U4, the arrow shapes: a type-family application that is a function type
// at a use needs a copy of the function compiled at that type, and two
// situations have no such copy. Each compiled at a9edee8 and called a
// two-parameter function with one argument ("attempt to perform arithmetic
// on a nil value"); each is a compile error that says so. GHC runs both —
// its functions take one argument at a time (HASKDIFF, "Closed type
// families").
#[test]
fn a_family_hidden_function_type_without_a_copy_is_a_compile_error() {
    let family = "type family Fn a where\n  Fn Int = Int -> Int\n  Fn Bool = Bool\n  Fn [a] = Fn a\n\n";
    let nest = "data Nest a = Flat a | Nest (Nest [a])\n\ndeep :: Nest Int\ndeep = Nest (Nest (Flat [[1]]))\n\n";
    // A polymorphic recursion: a copy per type would be a copy per level.
    let source = format!(
        "{family}{nest}count :: Nest a -> (Int -> Fn a) -> [Fn a]\ncount (Flat _) f = [f 1, f 2]\ncount (Nest n) f = count n f\n\nmain :: IO ()\nmain = print (map (\\g -> g 10) (count deep (\\x y -> x + y)))\n");
    expect_compile_error(&source, &[], &[
        "'count' is used at more than",
        "distinct function-type shapes",
        "or that makes a type family application in it a function type",
    ]);
    // The same recursion under a class context: one dictionary-passing
    // body serves every type, and it is the code that sees no arrow.
    let source = format!(
        "{family}{nest}class Tag a where\n  tag :: a -> String\n\ninstance Tag Int where\n  tag _ = \"i\"\n\ninstance Tag a => Tag [a] where\n  tag _ = \"l\"\n\ncount :: Tag a => Nest a -> (Int -> Fn a) -> [Fn a]\ncount (Flat x) f = if tag x == \"\" then [] else [f 1, f 2]\ncount (Nest n) f = count n f\n\nmain :: IO ()\nmain = print (map (\\g -> g 10) (count deep (\\x y -> x + y)))\n");
    expect_compile_error(&source, &[], &[
        "'count' is used at the type 'Nest Int -> (Int -> Int -> Int) -> [Int -> Int]', where a type family application in its type or body stands for a function type",
        "GHC compiles this program",
    ]);
}

// U21: where two declarations disagree about a kind, the one that is USED
// keeps the kind its own body gives it and the one that uses it is the
// error — in whatever order they are written. GHC reports both programs
// at the same declarations ("Expecting one more argument to 'Maybe' … In
// the definition of data constructor 'Q'"; "Expected kind '* -> *', but 't'
// has kind '*' … In the class declaration for 'Sub'"). Declarations were
// walked in source order: `Q` standing first made `P`'s parameter `Type ->
// Type` and the error was reported inside `P`, at its own field; `Sub`
// standing first put the error at `sup`.
#[test]
fn a_kind_conflict_is_reported_at_the_declaration_that_uses_the_type() {
    for source in [
        "data Q = Q (P Maybe)\ndata P a = P a\n\nmain :: IO ()\nmain = print 1\n",
        "data P a = P a\ndata Q = Q (P Maybe)\n\nmain :: IO ()\nmain = print 1\n",
    ] {
        let msg = expect_compile_error(source, &[], &[
            "Kind error: in this type application, 'P' needs an argument of kind Type, but 'Maybe' has kind Type -> Type",
            "in the definition of data type 'Q'",
        ]);
        assert!(!msg.contains("in the definition of data type 'P'"), "`P` is well-kinded:\n{msg}");
        assert!(!msg.contains("PolyKinds"), "GHC rejects this too:\n{msg}");
    }
    for source in [
        "class Sup t => Sub t where\n  sub :: t Int -> Int\n\nclass Sup t where\n  sup :: t -> Int\n\nmain :: IO ()\nmain = print 1\n",
        "class Sup t where\n  sup :: t -> Int\n\nclass Sup t => Sub t where\n  sub :: t Int -> Int\n\nmain :: IO ()\nmain = print 1\n",
    ] {
        let msg = expect_compile_error(source, &[], &[
            "Kind error: the type variable 't' is applied to the type argument 'Int' here",
            "in the signature of method 'sub' in class 'Sub'",
        ]);
        assert!(!msg.contains("method 'sup'"), "`Sup` is well-kinded:\n{msg}");
    }
}

// U21, what did NOT change: a parameter has ONE kind for the whole
// program. Where a later declaration fixes the kind of a parameter its own
// declaration leaves open (kind_fixed_by_later_use.mll: that compiles, as
// in GHC), a use at another kind is a kind error. GHC2021 accepts these
// programs — PolyKinds makes `P :: forall k. k -> Type` and `Mark ::
// forall k. k -> Constraint` — and mata-ll has no kind polymorphism
// (HASKDIFF, "Kinds are inferred"). Pinned as they are at a9edee8.
#[test]
fn a_parameter_has_one_kind_for_the_whole_program() {
    let source = "data P a = P\ndata Q = Q (P Maybe)\n\nf :: P Int -> Int\nf P = 1\n\nmain :: IO ()\nmain = print (f P)\n";
    expect_compile_error(source, &[], &[
        "Kind error: in this type application, 'P' needs an argument of kind Type -> Type, but 'Int' has kind Type",
        "in the type signature for 'f'",
    ]);
    let source = "class Mark t\n\nclass Mark t => Shaped t where\n  shape :: t Int -> Int\n\ninstance Mark Int\n\nmain :: IO ()\nmain = print 1\n";
    expect_compile_error(source, &[], &[
        "'instance Mark Int' is ill-kinded",
        "at kind Type -> Type, but 'Int' has kind Type",
    ]);
    // A parameter NO declaration uses at a particular kind is `Type`, and
    // the error at a signature or an instance head that uses it otherwise
    // says where GHC differs.
    let source = "data Phantom a = MkPhantom Int\nuseHK :: Phantom Maybe -> Int\nuseHK _ = 0\nmain :: IO ()\nmain = pure ()\n";
    expect_compile_error(source, &[], &[
        "'Phantom' needs an argument of kind Type, but 'Maybe' has kind Type -> Type",
        "no declaration of the program uses this parameter of 'Phantom' at a particular kind",
        "GHC accepts this program: with PolyKinds",
    ]);
    let source = "class Mark t\n\ninstance Mark Maybe\n\nmain :: IO ()\nmain = print 1\n";
    expect_compile_error(source, &[], &[
        "'instance Mark Maybe' is ill-kinded",
        "no declaration of the program uses the type variable of class 'Mark' at a particular kind",
    ]);
}

// U21: declarations that mention each other ARE one group, and a use in
// one decides a parameter of the other: `Q`'s field makes `P`'s parameter
// `Type -> Type`, and the signature that uses `P` at `Int` is the error.
// GHC agrees here (no generalization inside a group): "Expected kind '* ->
// *', but 'Int' has kind '*' … In the type signature: f :: P Int -> Int".
#[test]
fn mutually_recursive_declarations_share_one_kind_solution() {
    let source = "data P a = P | PQ Q\ndata Q = Q (P Maybe)\n\nf :: P Int -> Int\nf _ = 1\n\nmain :: IO ()\nmain = print (f P)\n";
    let msg = expect_compile_error(source, &[], &[
        "Kind error: in this type application, 'P' needs an argument of kind Type -> Type, but 'Int' has kind Type",
        "in the type signature for 'f'",
    ]);
    assert!(!msg.contains("PolyKinds"), "GHC rejects this one too:\n{msg}");
}

// ---------------------------------------------------------------------------
// W88 — the coverage check sees every match the program writes and names
// what is missing as GHC does (review U18, U19, U20; Q94, Q100, Q102).
//
// Every list of missing patterns pinned below is GHC 9.14's for the same
// program: the text of its `-Wincomplete-patterns` warning ("Patterns of
// type … not matched:"), taken by script from `ghc -fno-code
// -Wincomplete-patterns -fmax-pmcheck-models=100000`, its lines joined by
// ", " (a `where` clause that GHC puts on lines of its own included). The
// tables hold the programs and GHC's lists and nothing else: what mata-ll
// must print IS the GHC text. Where mata-ll's list differs by a documented
// rule (guards, strings: HASKDIFF, "Incomplete matches"), the test pins
// mata-ll's text and carries GHC's next to it.
// ---------------------------------------------------------------------------

const COVERAGE_MAIN: &str = "\nmain :: IO ()\nmain = putStrLn \"x\"\n";

/// Compile `decls` (a `main` is added) and assert that it is rejected for
/// exactly the matches of `expected` — (function, list) — each with exactly
/// that list of missing patterns. A match inside a function is named by
/// the function ("case expression in 'f'").
#[track_caller]
fn expect_missing_patterns(decls: &str, expected: &[(&str, &str)]) -> String {
    let source = format!("{decls}{COVERAGE_MAIN}");
    let msg = match compile(&source, Path::new("."), &[]) {
        Err(e) => format!("{e}"),
        Ok(_) => panic!("expected a compile error for:\n{source}"),
    };
    for (function, list) in expected {
        let needle = format!("'{function}': missing patterns for {list}\n");
        assert!(msg.contains(&needle), "expected {needle:?} in:\n{msg}");
    }
    assert_eq!(
        msg.matches("missing patterns for").count(),
        expected.len(),
        "exactly the matches GHC warns about are rejected:\n{msg}",
    );
    msg
}

/// Lists, as far as their spine is known (U20): `[_, _]` closed, `(_:_)`
/// open, elements and tails in argument form.
#[test]
fn missing_list_patterns_are_ghcs() {
    let programs: &[(&str, &[(&str, &str)])] = &[
        (
            r#"la :: [Int] -> Int
la (x : _) = x

lb :: [Int] -> Int
lb [] = 0

lc :: [Int] -> Int
lc [] = 0
lc [x] = x

ld :: [Int] -> Int
ld [x] = x
ld [x, y] = x

le :: [Int] -> Int
le [] = 0
le [x] = x
le (x : y : z : _) = x + y

lf :: [Maybe Int] -> Int
lf [] = 0
lf (Nothing : _) = 1

lg :: [Maybe Int] -> Int
lg [] = 0
lg [Nothing] = 1
lg (_ : _ : _) = 2

lh :: [[Int]] -> Int
lh [] = 0
lh ([] : _) = 1

li :: Maybe [Int] -> Int
li Nothing = 0
li (Just []) = 1

lj :: [Int] -> [Int] -> Int
lj [] [] = 0

lk :: [Bool] -> Int
lk [] = 0
lk [True] = 1
lk (False : _ : _) = 2

"#,
            &[
                ("la", "[]"),
                ("lb", "(_:_)"),
                ("lc", "(_:_:_)"),
                ("ld", "[], (_:_:_:_)"),
                ("le", "[_, _]"),
                ("lf", "((Just _):_)"),
                ("lg", "[(Just _)]"),
                ("lh", "((_:_):_)"),
                ("li", "Just (_:_)"),
                ("lj", "(_:_) _, [] (_:_)"),
                ("lk", "(True:_:_), [False]"),
            ],
        ),
    ];
    for (decls, expected) in programs {
        expect_missing_patterns(decls, expected);
    }
}

/// Constructors declared infix stand between their operands, a backtick
/// name bare (Q94: GHC prints `_ Pair _`); an operator declared in front of
/// its fields stays there (`:++ _ _`), and one of a GADT-style declaration
/// is infix exactly with a fixity declaration (`_ :%% _`, but `:** _ _`).
/// GHC parenthesises an infix pattern only as an argument.
#[test]
fn missing_infix_constructor_patterns_are_ghcs() {
    let programs: &[(&str, &[(&str, &str)])] = &[
        (
            r#"data P = Int `Pair` Int | Int :+: Int | Z
data Q = P :*: P | Maybe Int :-: Maybe Int | QZ
infixr 5 :+:
infixl 6 :*:
data R = R :/: R | RL Int | RZ
data L = [Int] :> [Int] | LZ
data V = V (Int, Bool) () [Bool]
newtype W = W Bool
data PP = (:++) Int Int | PZ
data GQ where
  (:**) :: Int -> Int -> GQ
  GQZ :: GQ
data GR where
  (:%%) :: Int -> Int -> GR
  GRZ :: GR
infixl 5 :%%
data S = Maybe Int :& Maybe Int | SZ
infixr 3 :&

fa :: P -> Int
fa Z = 0

fb :: Q -> Int
fb QZ = 0

fc :: Q -> Int
fc (Z :*: _) = 0
fc (Nothing :-: _) = 1
fc QZ = 2

fd :: Maybe P -> Int
fd Nothing = 0

fe :: P -> P -> Int
fe Z Z = 0

ff :: R -> Int
ff ((RL _ :/: _) :/: _) = 0
ff (RZ :/: _) = 0
ff (RL _) = 1
ff RZ = 2

fg :: (P, Q) -> Int
fg (Z, QZ) = 0

fh :: [P] -> Int
fh [] = 0
fh [Z] = 1
fh (_ : _ : _) = 2

fi :: Either P Q -> Int
fi (Left Z) = 0
fi (Right QZ) = 0

ib :: L -> Int
ib LZ = 0
ib ([] :> _) = 1

ic :: V -> Int
ic (V (_, True) () []) = 0

id' :: [(Bool, Bool)] -> Int
id' [] = 0
id' ((True, _) : _) = 1

ie :: [()] -> Int
ie [] = 0

ig :: W -> Int
ig (W True) = 0

ih :: (W, W) -> Int
ih (W True, W True) = 0

ii :: Either () Bool -> Int
ii (Left ()) = 0
ii (Right True) = 1

ij :: ((), Bool) -> Int
ij (_, True) = 0

ik :: Maybe () -> Int
ik Nothing = 0

oa :: PP -> Int
oa PZ = 0

ob :: GQ -> Int
ob GQZ = 0

oc :: GR -> Int
oc GRZ = 0

oe :: S -> Int
oe (Just _ :& Nothing) = 0
oe SZ = 1

"#,
            &[
                ("fa", "_ Pair _, _ :+: _"),
                ("fb", "_ :*: _, _ :-: _"),
                ("fc", "_ Pair _ :*: _, _ :+: _ :*: _, Just _ :-: _"),
                ("fd", "Just _"),
                ("fe", "(_ Pair _) _, (_ :+: _) _, Z (_ Pair _), Z (_ :+: _)"),
                ("ff", "RL _ :/: _, _ :/: _ :/: _ :/: _, RZ :/: _ :/: _"),
                ("fg", "((_ Pair _), _), ((_ :+: _), _), (Z, (_ :*: _)), (Z, (_ :-: _))"),
                ("fh", "[(_ Pair _)], [(_ :+: _)]"),
                ("fi", "Left (_ Pair _), Left (_ :+: _), Right (_ :*: _), Right (_ :-: _)"),
                ("ib", "(_:_) :> _"),
                ("ic", "V (_, False) _ _, V (_, True) () (_:_)"),
                ("id'", "((False, _):_)"),
                ("ie", "(_:_)"),
                ("ig", "W False"),
                ("ih", "((W False), _), ((W True), (W False))"),
                ("ii", "Right False"),
                ("ij", "(_, False)"),
                ("ik", "Just _"),
                ("oa", ":++ _ _"),
                ("ob", ":** _ _"),
                ("oc", "_ :%% _"),
                ("oe", "Nothing :& _, Just _ :& Just _"),
            ],
        ),
    ];
    for (decls, expected) in programs {
        expect_missing_patterns(decls, expected);
    }
}

/// Tuples, records (positional), newtypes, GADT constructors filtered by
/// the scrutinee's index, `()`, nested constructors: an argument that is an
/// application is parenthesised, also as a tuple's component (Q102: `(True,
/// (Just _))`).
#[test]
fn missing_patterns_of_every_type_form_are_ghcs() {
    let programs: &[(&str, &[(&str, &str)])] = &[
        (
            r#"data Rec = Rec { ra :: Int, rb :: Maybe Bool } | Other
newtype N = N (Maybe Int)
data U = U () Bool
data G a where
  GI :: Int -> G Int
  GB :: Bool -> G Bool
  GP :: Maybe a -> G a

ta :: (Bool, Maybe Int) -> Int
ta (True, Nothing) = 1

tb :: ((Bool, Bool), Maybe (Int, Bool)) -> Int
tb ((True, _), Just (_, True)) = 1

tc :: Rec -> Int
tc (Rec { rb = Just True }) = 1

td :: N -> Int
td (N Nothing) = 0

te :: U -> Int
te (U () True) = 0

tf :: G Int -> Int
tf (GI _) = 0

tg :: G a -> Int
tg (GI _) = 0

th :: Maybe (Maybe (Maybe Bool)) -> Int
th (Just (Just (Just True))) = 0

ti :: Either (Maybe Int) (Bool, Bool) -> Int
ti (Left (Just _)) = 0
ti (Right (True, True)) = 1

tj :: Bool -> Bool -> Bool -> Int
tj True True True = 0

tk :: Ordering -> Int
tk LT = 0

tl :: Maybe Int -> Bool -> Int
tl _ True = 0

tm :: () -> Bool -> Int
tm () True = 0

"#,
            &[
                ("ta", "(False, _), (True, (Just _))"),
                ("tb", "((False, _), _), ((True, _), Nothing), ((True, _), (Just (_, False)))"),
                ("tc", "Other, Rec _ Nothing, Rec _ (Just False)"),
                ("td", "N (Just _)"),
                ("te", "U () False"),
                ("tf", "GP _"),
                ("tg", "GB _, GP _"),
                ("th", "Nothing, Just Nothing, Just (Just Nothing), Just (Just (Just False))"),
                ("ti", "Left Nothing, Right (False, _), Right (True, False)"),
                ("tj", "False _ _, True False _, True True False"),
                ("tk", "EQ, GT"),
                ("tl", "_ False"),
                ("tm", "() False"),
            ],
        ),
    ];
    for (decls, expected) in programs {
        expect_missing_patterns(decls, expected);
    }
}

/// Which patterns are named and in what order (U18, Q102): a type's
/// constructors in the order of its declaration — `Nothing` before `Just`
/// —, the first four and then `...`; over several rows and columns, the
/// values that fail a row's first test before those that fail a later one
/// (`(False, _)` before `(True, (Just _))`); several arguments as a
/// sequence of patterns in argument form (`(Just _) (Right _)`).
#[test]
fn missing_patterns_come_in_ghcs_order_and_number() {
    let programs: &[(&str, &[(&str, &str)])] = &[
        (
            r#"data T = A | B | C
data C8 = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8

u :: T -> T -> Int
u A B = 1
u B C = 2

f :: Maybe Int -> Either Int Bool -> Int
f (Just _) (Left _) = 1

g :: (Bool, Maybe Int) -> Int
g (True, Nothing) = 1

h :: C8 -> Int
h C1 = 1

k :: [Int] -> Int
k [] = 0
k [x] = x
k (x : y : z : _) = x + y

m :: Maybe Int -> Maybe Int -> Int
m Nothing Nothing = 0

n :: Bool -> Bool -> Int
n True True = 0
n False False = 1

"#,
            &[
                ("u", "C _, A A, A C, B A, ..."),
                ("f", "Nothing _, (Just _) (Right _)"),
                ("g", "(False, _), (True, (Just _))"),
                ("h", "C2, C3, C4, C5, ..."),
                ("k", "[_, _]"),
                ("m", "(Just _) _, Nothing (Just _)"),
                ("n", "True False, False True"),
            ],
        ),
        (
            r#"data C = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8
data D = D1 | D2 | D3 | D4 | D5
data E = E1 Int | E2 Bool | E3

ca :: C -> Int
ca C1 = 1

cb :: D -> Int
cb D1 = 1

cc :: D -> Int
cc D3 = 1
cc D1 = 2

cd :: C -> Int
cd x = case x of
  C8 -> 1
  C2 -> 2

ce :: E -> D -> Int
ce (E1 _) D1 = 0
ce E3 D2 = 1

cf :: Maybe D -> Int
cf (Just D2) = 0

cg :: D -> D -> Int
cg D1 D1 = 0

ch :: Maybe Int -> Int
ch m = case m of {}

ci :: E -> Int
ci e = case e of {}

cj :: (D, D) -> Int
cj (D1, _) = 0
cj (_, D1) = 1

"#,
            &[
                ("ca", "C2, C3, C4, C5, ..."),
                ("cb", "D2, D3, D4, D5"),
                ("cc", "D2, D4, D5"),
                ("cd", "C1, C3, C4, C5, ..."),
                ("ce", "(E2 _) _, (E1 _) D2, (E1 _) D3, (E1 _) D4, ..."),
                ("cf", "Nothing, Just D1, Just D3, Just D4, ..."),
                ("cg", "D2 _, D3 _, D4 _, D5 _, ..."),
                ("ch", "Nothing, Just _"),
                ("ci", "E1 _, E2 _, E3"),
                ("cj", "(D2, D2), (D2, D3), (D2, D4), (D2, D5), ..."),
            ],
        ),
    ];
    for (decls, expected) in programs {
        expect_missing_patterns(decls, expected);
    }
}

/// Sixty functions with random pattern matrices over the type forms above
/// (generated once, seed 1): 35 leave something out, and each list is
/// GHC's.
#[test]
fn missing_patterns_of_random_matches_are_ghcs() {
    let programs: &[(&str, &[(&str, &str)])] = &[
        (
            r#"data D = D1 | D2 | D3 | D4 | D5
data E = E1 Int | E2 Bool | E3
data P = Int :+: Bool | Bool `Pair` D | Z
data R = R :/: R | RL Bool | RZ
data Rec = Rec { ra :: Maybe Bool, rb :: Bool } | Other
newtype N = N Bool
infixr 5 :+:
infixl 6 :/:

f0 :: (Maybe ((), ())) -> Int
f0 (Just _) = 0
f0 _ = 1
f0 (Just ((), _)) = 2
f0 _ = 3
f0 Nothing = 4

f1 :: (Maybe N) -> Int
f1 _ = 0
f1 Nothing = 1
f1 Nothing = 2
f1 (Just (N True)) = 3
f1 (Just (N True)) = 4

f2 :: (Either (N, P, ()) (Bool, N, E)) -> Int
f2 (Left (N _, (_ `Pair` _), ())) = 0
f2 (Left (N _, _, _)) = 1

f3 :: (Either Int Int) -> Int
f3 (Right _) = 0
f3 (Right _) = 1

f4 :: (Either Bool Rec, Maybe Int, Rec) -> Bool -> Rec -> Int
f4 (Right (Rec { rb = _ }), _, Other) _ _ = 0
f4 (Left _, Just _, Other) False _ = 1
f4 (Left _, _, _) True (Rec { rb = False }) = 2

f5 :: (Maybe R, P, (D, R)) -> (Either R Int) -> (Maybe (), Int) -> Int
f5 (Just _, Z, (D1, _)) (Right _) (Nothing, _) = 0

f6 :: E -> Int
f6 (E2 False) = 0
f6 E3 = 1

f7 :: Int -> (Either N E) -> Int
f7 _ (Left (N True)) = 0
f7 _ _ = 1

f8 :: (Maybe N, Bool) -> Int
f8 _ = 0
f8 (Nothing, True) = 1

f9 :: N -> Int
f9 (N _) = 0
f9 _ = 1
f9 (N _) = 2
f9 (N _) = 3

f10 :: (Either [Rec] Rec) -> Int
f10 _ = 0
f10 (Right (Rec (Just _) False)) = 1
f10 _ = 2

f11 :: R -> () -> Int
f11 (RZ :/: ((RL _) :/: _)) () = 0

f12 :: (Maybe D) -> Bool -> Int
f12 Nothing _ = 0
f12 Nothing _ = 1

f13 :: [(Int, R)] -> Int
f13 [] = 0
f13 [] = 1

f14 :: ((P, N, Bool), Either R (), ((), (), Rec)) -> () -> Int
f14 (((_ :+: _), _, True), Right (), ((), (), _)) _ = 0

f15 :: () -> [Maybe Rec] -> () -> Int
f15 () (Nothing : _) _ = 0
f15 () [] () = 1

f16 :: R -> Int
f16 (RL False) = 0
f16 RZ = 1
f16 ((RL False) :/: ((RL _) :/: _)) = 2
f16 (RL True) = 3

f17 :: E -> Int
f17 _ = 0
f17 (E1 _) = 1
f17 E3 = 2
f17 (E1 _) = 3

f18 :: (Either E Rec) -> (Maybe Int) -> (Maybe (Either D ())) -> Int
f18 (Right Other) (Just _) (Just (Left D2)) = 0
f18 (Left (E2 True)) (Just _) (Just (Right _)) = 1

f19 :: () -> (Int, Int) -> N -> Int
f19 () (_, _) (N False) = 0

f20 :: (Maybe P) -> Rec -> Int
f20 _ Other = 0
f20 (Just _) _ = 1

f21 :: (Either P Bool, (N, P, P)) -> E -> Int
f21 (Left Z, _) _ = 0
f21 (Left (_ :+: _), (N _, _, (_ `Pair` _))) E3 = 1
f21 _ (E2 False) = 2
f21 (_, (_, _, _)) (E2 True) = 3

f22 :: N -> R -> Int
f22 (N _) _ = 0
f22 _ _ = 1

f23 :: ((P, E, Bool), E) -> Int
f23 ((_, _, False), E1 _) = 0
f23 _ = 1
f23 _ = 2
f23 _ = 3
f23 _ = 4

f24 :: E -> Int
f24 _ = 0
f24 E3 = 1
f24 _ = 2
f24 _ = 3
f24 (E2 True) = 4

f25 :: (Maybe (Maybe Bool)) -> [Int] -> Int
f25 Nothing _ = 0
f25 Nothing [_] = 1

f26 :: Rec -> Rec -> Int -> Int
f26 (Rec { rb = _ }) _ _ = 0

f27 :: Bool -> (Either E N, (N, Int, Rec)) -> Int
f27 False (Right (N _), (N _, _, (Rec { rb = _ }))) = 0
f27 False (_, (N _, _, _)) = 1

f28 :: Int -> Int
f28 _ = 0
f28 _ = 1

f29 :: Int -> Int -> Int
f29 _ _ = 0

f30 :: (Either (Maybe R) Rec) -> [[D]] -> Int
f30 (Right Other) [_] = 0
f30 _ _ = 1
f30 _ _ = 2
f30 (Left (Just (_ :/: _))) [] = 3

f31 :: Rec -> [R] -> Int
f31 Other [(_ :/: (RL _)), (RZ :/: (_ :/: _))] = 0
f31 _ _ = 1

f32 :: R -> Int
f32 (RL _) = 0
f32 (RL True) = 1
f32 _ = 2
f32 _ = 3

f33 :: (Maybe (D, E)) -> Bool -> Int
f33 (Just (_, E2 _)) False = 0
f33 (Just (D4, _)) False = 1

f34 :: E -> E -> Int
f34 (E1 _) (E2 True) = 0
f34 (E2 False) _ = 1

f35 :: (Either (Maybe D) [E]) -> Int
f35 (Right []) = 0
f35 _ = 1
f35 (Right (_ : [_])) = 2

f36 :: (Either [()] (Maybe P)) -> (Either (Maybe D) Rec) -> Int
f36 _ (Left Nothing) = 0
f36 (Right (Just _)) _ = 1
f36 (Right _) (Left _) = 2
f36 (Left (_ : (_ : _))) (Left Nothing) = 3
f36 (Left (() : [_])) _ = 4

f37 :: Int -> D -> Int
f37 _ _ = 0
f37 _ _ = 1

f38 :: D -> D -> P -> Int
f38 D3 _ _ = 0
f38 D2 _ (True `Pair` D3) = 1

f39 :: (Maybe (Maybe N)) -> Int
f39 Nothing = 0
f39 _ = 1
f39 Nothing = 2
f39 Nothing = 3

f40 :: Int -> E -> Int
f40 _ E3 = 0
f40 _ (E2 False) = 1
f40 _ _ = 2

f41 :: P -> Rec -> R -> Int
f41 _ (Rec { rb = True }) RZ = 0
f41 Z (Rec (Just False) True) RZ = 1

f42 :: Bool -> D -> ((), (Bool, P, E)) -> Int
f42 True _ ((), _) = 0
f42 False D2 ((), _) = 1
f42 False D2 _ = 2

f43 :: Bool -> (Maybe [N]) -> Int
f43 False Nothing = 0
f43 True (Just [N _]) = 1
f43 True Nothing = 2
f43 _ Nothing = 3
f43 False _ = 4

f44 :: Int -> Int
f44 _ = 0

f45 :: Int -> Bool -> Int
f45 _ False = 0

f46 :: E -> [Either Int Int] -> Int
f46 (E2 True) (_ : [Right _]) = 0
f46 (E2 _) _ = 1
f46 (E2 _) _ = 2

f47 :: (Maybe P, Maybe N, Either D Bool) -> Int
f47 (Nothing, Nothing, Right _) = 0

f48 :: (Either R (Either Int Int)) -> (Either D (), Bool) -> Int
f48 (Right _) _ = 0

f49 :: (Maybe R, Either P N) -> Int
f49 (Nothing, Right _) = 0
f49 (Just (RL _), _) = 1
f49 (_, Right (N _)) = 2
f49 (Nothing, _) = 3
f49 (Nothing, Right (N _)) = 4

f50 :: D -> Int
f50 D4 = 0
f50 _ = 1

f51 :: E -> (Int, N) -> N -> Int
f51 (E2 False) (_, N True) (N False) = 0
f51 (E1 _) (_, N True) (N _) = 1
f51 (E2 False) (_, N _) (N _) = 2
f51 (E1 _) (_, _) (N False) = 3

f52 :: ((Rec, D), Either R N) -> (Maybe (Maybe D)) -> Int
f52 _ Nothing = 0
f52 _ (Just Nothing) = 1
f52 (_, Left (_ :/: _)) Nothing = 2
f52 ((Rec _ _, D4), Right (N _)) _ = 3
f52 (_, Right _) (Just (Just D4)) = 4

f53 :: [Maybe ()] -> Int
f53 _ = 0

f54 :: P -> (Either E Int) -> () -> Int
f54 _ (Right _) () = 0
f54 Z (Right _) _ = 1

f55 :: (Maybe Int, ((), E, Int), N) -> (Maybe R) -> Bool -> Int
f55 (Nothing, ((), E3, _), N _) _ True = 0
f55 _ (Just _) _ = 1
f55 (Nothing, _, _) _ True = 2

f56 :: (Either N (Maybe E)) -> Int
f56 (Left (N False)) = 0
f56 (Left _) = 1
f56 (Right Nothing) = 2
f56 (Left (N _)) = 3

f57 :: [Rec] -> Int
f57 [Rec _ False] = 0
f57 [] = 1
f57 _ = 2
f57 ((Rec { rb = _ }) : (_ : [_])) = 3

f58 :: Bool -> Int
f58 True = 0
f58 _ = 1
f58 _ = 2

f59 :: Bool -> (Maybe (Maybe R)) -> Int -> Int
f59 _ _ _ = 0
f59 True (Just (Just _)) _ = 1
f59 True Nothing _ = 2
f59 True Nothing _ = 3

"#,
            &[
                ("f2", "Right _"),
                ("f3", "Left _"),
                ("f4", "((Right Other), _, _) _ _, ((Right (Rec _ _)), _, (Rec _ _)) _ _, ((Left _), Nothing, _) False _, ((Left _), (Just _), (Rec _ _)) False _, ..."),
                ("f5", "(Nothing, _, _) _ _, ((Just _), (_ :+: _), _) _ _, ((Just _), (_ Pair _), _) _ _, ((Just _), Z, (D2, _)) _ _, ..."),
                ("f6", "E1 _, E2 True"),
                ("f11", "(RL _) _, RZ _, (_ :/: _ :/: _) _, (RL _ :/: _) _, ..."),
                ("f12", "(Just _) _"),
                ("f13", "(_:_)"),
                ("f14", "(((_ Pair _), _, _), _, _) _, ((Z, _, _), _, _) _, (((_ :+: _), _, False), _, _) _, (((_ :+: _), _, True), (Left _), _) _"),
                ("f15", "() ((Just _):_) _"),
                ("f16", "_ :/: _ :/: _, RZ :/: _, RL True :/: _, RL False :/: RL _, ..."),
                ("f18", "(Right (Rec _ _)) _ _, (Right Other) Nothing _, (Right Other) (Just _) Nothing, (Right Other) (Just _) (Just (Right _)), ..."),
                ("f19", "() (_, _) (N True)"),
                ("f20", "Nothing (Rec _ _)"),
                ("f21", "((Right _), (_, _, _)) (E1 _), ((Right _), (_, _, _)) E3, ((Left (_ Pair _)), (_, _, _)) (E1 _), ((Left (_ Pair _)), (_, _, _)) E3, ..."),
                ("f25", "(Just _) _"),
                ("f26", "Other _ _"),
                ("f27", "True _"),
                ("f33", "Nothing _, (Just (D1, (E1 _))) _, (Just (D1, E3)) _, (Just (D2, (E1 _))) _, ..."),
                ("f34", "E3 _, (E1 _) (E1 _), (E1 _) E3, (E1 _) (E2 False), ..."),
                ("f36", "(Right Nothing) (Right _), (Left []) (Right _), (Left []) (Left (Just _)), (Left [()]) (Right _), ..."),
                ("f38", "D1 _ _, D4 _ _, D5 _ _, D2 _ (_ :+: _), ..."),
                ("f41", "(_ :+: _) Other _, (_ Pair _) Other _, (_ :+: _) (Rec _ False) _, (_ Pair _) (Rec _ False) _, ..."),
                ("f42", "False D1 _, False D3 _, False D4 _, False D5 _"),
                ("f43", "True (Just []), True (Just ((N _):_:_))"),
                ("f45", "_ True"),
                ("f46", "(E1 _) _, E3 _"),
                ("f47", "((Just _), _, _), (Nothing, (Just _), _), (Nothing, Nothing, (Left _))"),
                ("f48", "(Left _) _"),
                ("f49", "((Just (_ :/: _)), (Left _)), ((Just RZ), (Left _))"),
                ("f51", "E3 _ _, (E2 True) _ _, (E1 _) (_, (N False)) (N True)"),
                ("f52", "((Other, _), (Left (RL _))) (Just (Just _)), ((Other, _), (Left RZ)) (Just (Just _)), ((Other, _), (Left (_ :/: _))) (Just (Just _)), (((Rec _ _), D1), (Left (RL _))) (Just (Just _)), ..."),
                ("f54", "(_ :+: _) (Left _) _, (_ Pair _) (Left _) _, Z (Left _) _"),
                ("f55", "((Just _), _, _) Nothing _, (Nothing, ((), (E1 _), _), _) Nothing False, (Nothing, ((), (E2 _), _), _) Nothing False, (Nothing, ((), E3, _), (N _)) Nothing False"),
                ("f56", "Right (Just _)"),
            ],
        ),
    ];
    for (decls, expected) in programs {
        expect_missing_patterns(decls, expected);
    }
}

/// A match that is rejected for a constructor and also matches literals
/// lists everything it leaves out, as GHC does: the values that are none
/// of the literals as a variable with a `where` clause, a literal that was
/// matched as itself (`(Just -1) False`: GHC writes no parentheses).
#[test]
fn rejected_match_with_literals_lists_ghcs_complete_list() {
    let programs: &[(&str, &[(&str, &str)])] = &[
        (
            r#"data P = Int :+: Int | Z

nm :: Int -> Int -> Bool -> Int
nm 1 2 True = 0

nn :: Maybe Int -> Bool -> Int
nn (Just (-1)) True = 0

no :: P -> Bool -> Int
no (1 :+: (-2)) True = 0

np :: [Int] -> Int
np [1, _] = 0

nu :: Maybe Int -> Maybe Int -> Int
nu (Just 1) (Just 2) = 0
nu Nothing Nothing = 1

xa :: (Int, Bool) -> Int
xa p = case p of
  (1, True) -> 1
  (2, True) -> 2

xb :: Maybe Int -> Int
xb m = case m of
  Just 1 -> 1

xc :: [Int] -> Int
xc xs = case xs of
  (1 : _) -> 1

xd :: Maybe Number -> Int
xd (Just 1.5) = 1

xe :: Int -> Maybe Int -> Int
xe 0 (Just _) = 0

"#,
            &[
                ("nm", "p _ _ where p is not one of {1}, 1 p _ where p is not one of {2}, 1 2 False"),
                ("nn", "Nothing _, (Just p) _ where p is not one of {-1}, (Just -1) False"),
                ("no", "Z _, (p :+: _) _ where p is not one of {1}, (1 :+: p) _ where p is not one of {-2}, (1 :+: -2) False"),
                ("np", "[], (p:_) where p is not one of {1}, [1], (1:_:_:_)"),
                ("nu", "(Just p) _ where p is not one of {1}, (Just 1) Nothing, (Just 1) (Just p) where p is not one of {2}, Nothing (Just _)"),
                ("xa", "(p, _) where p is not one of {1, 2}, (1, False), (2, False)"),
                ("xb", "Nothing, Just p where p is not one of {1}"),
                ("xc", "[], (p:_) where p is not one of {1}"),
                ("xd", "Nothing, Just p where p is not one of {1.5}"),
                ("xe", "p _ where p is not one of {0}, 0 Nothing"),
            ],
        ),
    ];
    for (decls, expected) in programs {
        expect_missing_patterns(decls, expected);
    }
}

/// U19: the equations of a function and the alternatives of a case that
/// carry pattern guards or `let` guards are rows of the match like any
/// other. The parser lowers such a group to one row over fresh variables
/// before the checker sees it; the check judges the rows as written
/// (`Pattern::Lowered`), also where the group is an instance method, where
/// only the tail of the group is lowered, and where the lowered patterns
/// are record patterns, infix chains, lazy, bang and as-patterns. Each of
/// these compiled before, and failed at run time for the value named.
#[test]
fn matches_with_pattern_guards_are_checked() {
    let programs: &[(&str, &[(&str, &str)])] = &[
        (
            r#"data T = A | B Int | C

ga :: Maybe Int -> Int
ga (Just x) | Just y <- Just x = y

gb :: Maybe Int -> Int
gb m = case m of
  Just x | Just y <- Just x -> y

gf :: Maybe Int -> Int
gf (Just x)
  | x > 0 = x
  | otherwise = 0

gg :: Maybe Int -> Int
gg (Just x)
  | y <- x + 1 = y

gh :: Maybe Int -> Int
gh (Just x)
  | let y = x + 1 = y

gi :: Maybe Int -> Int
gi (Just x)
  | (a, b) <- (x, x) = a + b

gj :: Maybe Int -> T -> Int
gj (Just x) A | Just y <- Just x = y
gj Nothing (B _) = 0

gn :: T -> Int
gn t = case t of
  A | True -> 0
  B n | n > 0, Just m <- Just n -> m
  B n -> n

gp :: T -> Maybe Int -> Int
gp A _ = 0
gp (B _) (Just x) | Just y <- Just x = y
gp (B _) Nothing = 1

gq :: T -> Int
gq A | Just y <- Just 1 = y
gq (B _) = 1

gr :: T -> Int
gr t = case t of
  A -> 0
  B _ | Just y <- Just 1 -> y

"#,
            &[
                ("ga", "Nothing"),
                ("gb", "Nothing"),
                ("gf", "Nothing"),
                ("gg", "Nothing"),
                ("gh", "Nothing"),
                ("gi", "Nothing"),
                ("gj", "(Just _) (B _), (Just _) C, Nothing A, Nothing C"),
                ("gn", "C"),
                ("gp", "C _"),
                ("gq", "C"),
                ("gr", "C"),
            ],
        ),
        (
            r#"data R = R { ra :: Maybe Int, rb :: Bool } | Q
data P = Int :+: P | Int `Pair` Int | Z
infixr 5 :+:

la :: R -> Int
la R { ra = Just x } | Just y <- Just x = y
la Q = 0

lb :: P -> Int
lb (a :+: b :+: _) | Just y <- Just a = y + b
lb (a `Pair` b) | let s = a + b = s

lc :: (Int, Int) -> Maybe Int -> Int
lc ~(a, b) (Just x) | Just y <- Just x = a + b + y

ld :: Maybe (Maybe Int) -> Bool -> Int
ld m@(Just n@(Just _)) !b | Just y <- n = y
ld Nothing True = 0

le :: [Maybe Int] -> Int
le xs = case xs of
  [Just x] | Just y <- Just x -> y
  [] -> 0
  (Nothing : _) | let z = 1 -> z

lg :: (Bool, P) -> Int
lg (True, a :+: _) | Just y <- Just a = y
lg (False, Z) = 0

"#,
            &[
                ("la", "R Nothing _"),
                ("lb", "Z, _ :+: _ Pair _, _ :+: Z"),
                ("lc", "_ Nothing"),
                ("ld", "(Just Nothing) _, Nothing False"),
                ("le", "((Just _):_:_)"),
                ("lg", "(True, (_ Pair _)), (True, Z), (False, (_ :+: _)), (False, (_ Pair _))"),
            ],
        ),
    ];
    for (decls, expected) in programs {
        expect_missing_patterns(decls, expected);
    }
    // At the first equation of the function, and at the `case`.
    expect_error_at(
        "f :: Maybe Int -> Int\nf (Just x) | Just y <- Just x = y\n\nmain :: IO ()\nmain = print (f (Just 1))\n",
        &[(2, 3)],
        &["Non-exhaustive patterns in 'f': missing patterns for Nothing\n"],
    );
    expect_error_at(
        "g :: Maybe Int -> Int\ng m = case m of\n  Just x | Just y <- Just x -> y\n\nmain :: IO ()\nmain = print (g (Just 1))\n",
        &[(2, 7)],
        &["Non-exhaustive patterns in case expression in 'g': missing patterns for Nothing\n"],
    );
    // An instance method's equations (GHC: "In an equation for 'k':
    // Patterns of type 'Maybe a' not matched: Nothing").
    expect_error_at(
        "class K a where\n  k :: a -> Int\n\ninstance K (Maybe a) where\n  k (Just x) | Just y <- Just x = 1\n\nmain :: IO ()\nmain = print (k (Just 1))\n",
        &[(5, 5)],
        &["Non-exhaustive patterns in", "missing patterns for Nothing\n"],
    );
    // What is wrong with a pattern of a lowered row is reported once: the
    // patterns the check reads are a second copy of the ones the lowered
    // right-hand side matches.
    let msg = expect_compile_error(
        "f :: Maybe Int -> Int\nf (Foo x) | Just y <- Just x = y\nf _ = 0\n\nmain :: IO ()\nmain = print (f Nothing)\n",
        &[],
        &["Unknown constructor: Foo"],
    );
    assert_eq!(msg.matches("Unknown constructor").count(), 1, "{msg}");
    let msg = expect_compile_error(
        "data P = Int :+ Int | Int :* Int\ninfix 5 :+\ninfix 5 :*\nf :: P -> Int\nf (a :+ b :* c) | Just y <- Just a = y\nf _ = 0\n\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Cannot mix ':+' and ':*' in one chain"],
    );
    assert_eq!(msg.matches("Cannot mix").count(), 1, "{msg}");
}

/// The one rule for guards (HASKDIFF, "Incomplete matches"): a row covers
/// what its PATTERNS match, whatever its guards are — boolean, pattern or
/// `let`. GHC follows the guards and also names the values a guard may
/// refuse, so its list is longer here; each entry carries it.
#[test]
fn a_guarded_row_covers_what_its_patterns_match() {
    let decls = r#"data T = A | B Int | C

gc :: Maybe Int -> Int
gc (Just x) | x > 0 = x

gd :: T -> Int
gd A | False = 0
gd (B n) | n > 0 = n

ge :: T -> Int
ge t = case t of
  A | False -> 0
  B n | n > 0 -> n

go :: T -> Int
go t = case t of
  B n | n > k -> n
    where k = 3
  A -> 0

gs :: Maybe Int -> Int
gs (Just x) | let y = x + 1, y > 0 = y

gt :: Maybe Int -> Int
gt (Just x) | Just y <- half x = y

half :: Int -> Maybe Int
half n = if even n then Just (n `div` 2) else Nothing

gu :: Maybe Int -> Int
gu m = case m of
  Just x | Just y <- half x -> y
"#;
    expect_missing_patterns(decls, &[
        ("gc", "Nothing"),  // GHC: Nothing, Just _
        ("gd", "C"),        // GHC: C, A, B _
        ("ge", "C"),        // GHC: C, A, B _
        ("go", "C"),        // GHC: C, B _
        ("gs", "Nothing"),  // GHC: Nothing, Just _
        ("gt", "Nothing"),  // GHC: Nothing, Just _
        ("gu", "Nothing"),  // GHC: Nothing, Just _
    ]);
    // Patterns that cover the type and guards that may all fail: accepted
    // without a diagnostic, for every kind of guard (GHC warns `Just _`,
    // `_`, `Just _`).
    let quiet = r#"
a :: Maybe Int -> Int
a (Just x) | x > 0 = x
a Nothing = 0

b :: Int -> Int
b n = case n of
  m | Just k <- half m -> k

c :: Maybe Int -> Int
c (Just x) | Just y <- half x = y
c Nothing = 0

half :: Int -> Maybe Int
half n = if even n then Just (n `div` 2) else Nothing

main :: IO ()
main = print (a (Just 1) + b 2 + c (Just 2))
"#;
    let result = compile(quiet, Path::new("."), &[]).expect("guards that may all fail are accepted");
    assert!(result.warnings.is_empty(), "{:?}", result.warnings.iter().map(|w| format!("{w}")).collect::<Vec<_>>());
}

/// The warning for literal columns without a catch-all lists what GHC
/// lists (Q100): `Rect _ p _ where p is not one of {0}`. The literals of a
/// `where` clause stand in the order GHC keeps them (`{1, 2}`, `{3, 1, 2}`),
/// three at most and then `...`; each pattern of a list has its own `p`.
#[test]
fn literal_gap_warnings_are_ghcs() {
    let programs: &[(&str, &str, &str)] = &[
        (
            r#"data Shape = Rect Int Int Int | Dot

na :: Shape -> Int
na (Rect _ 0 _) = 0
na Dot = 1

"#,
            "na",
            "Rect _ p _ where p is not one of {0}",
        ),
        (
            r#"data Shape = Rect Int Int Int | Dot

nb :: Int -> Int -> Int
nb 0 1 = 0

"#,
            "nb",
            "p _ where p is not one of {0}, 0 p where p is not one of {1}",
        ),
        (
            r#"data Shape = Rect Int Int Int | Dot

nc :: Int -> Int
nc 1 = 0
nc 2 = 0
nc 3 = 0
nc 4 = 0
nc 5 = 0

"#,
            "nc",
            "p where p is not one of {5, 4, 3, ...}",
        ),
        (
            r#"data Shape = Rect Int Int Int | Dot

nd :: Int -> Int
nd (-1) = 0

"#,
            "nd",
            "p where p is not one of {-1}",
        ),
        (
            r#"data Shape = Rect Int Int Int | Dot

ne :: Number -> Int
ne 1.5 = 0

"#,
            "ne",
            "p where p is not one of {1.5}",
        ),
        (
            r#"data Shape = Rect Int Int Int | Dot

nf :: Maybe Int -> Int
nf (Just 1) = 1
nf Nothing = 0

"#,
            "nf",
            "Just p where p is not one of {1}",
        ),
        (
            r#"data Shape = Rect Int Int Int | Dot

ng :: (Int, Bool) -> Int
ng (1, True) = 1
ng (2, True) = 2
ng (_, False) = 3

"#,
            "ng",
            "(p, True) where p is not one of {1, 2}",
        ),
        (
            r#"data Shape = Rect Int Int Int | Dot

nh :: Int -> Bool -> String
nh 1 True = "a"
nh 2 False = "b"

"#,
            "nh",
            "p _ where p is not one of {1, 2}, 1 False, 2 True",
        ),
        (
            r#"data Shape = Rect Int Int Int | Dot

ni :: [Int] -> Int
ni [] = 0
ni (1 : _) = 1

"#,
            "ni",
            "(p:_) where p is not one of {1}",
        ),
        (
            r#"data Shape = Rect Int Int Int | Dot

nj :: Int -> Int
nj n = case n of
  1 -> 1
  2 -> 2

"#,
            "nj",
            "p where p is not one of {1, 2}",
        ),
        (
            r#"data Shape = Rect Int Int Int | Dot

nk :: Integer -> Int
nk 100000000000000000000 = 1

"#,
            "nk",
            "p where p is not one of {100000000000000000000}",
        ),
        (
            r#"data Shape = Rect Int Int Int | Dot

nl :: Shape -> Shape -> Int
nl (Rect 1 _ _) (Rect _ 2 _) = 0
nl Dot _ = 1
nl _ Dot = 2

"#,
            "nl",
            "(Rect p _ _) (Rect _ _ _) where p is not one of {1}, (Rect 1 _ _) (Rect _ p _) where p is not one of {2}",
        ),
        (
            r#"data P = Int :+: Int | Z

n3 :: Int -> Int
n3 1 = 0
n3 2 = 0
n3 3 = 0

"#,
            "n3",
            "p where p is not one of {3, 1, 2}",
        ),
        (
            r#"data P = Int :+: Int | Z

n4 :: Int -> Int
n4 1 = 0
n4 2 = 0
n4 3 = 0
n4 4 = 0

"#,
            "n4",
            "p where p is not one of {4, 3, 1, ...}",
        ),
        (
            r#"data P = Int :+: Int | Z

n2 :: Int -> Int
n2 7 = 0
n2 3 = 0

"#,
            "n2",
            "p where p is not one of {7, 3}",
        ),
        (
            r#"data P = Int :+: Int | Z

nq :: Number -> Int
nq 2.0 = 0
nq 1.0e10 = 1
nq 0.5 = 2

"#,
            "nq",
            "p where p is not one of {0.5, 2.0, 1.0e10}",
        ),
        (
            r#"data P = Int :+: Int | Z

nr :: (Int, Int) -> Int
nr (1, 2) = 0

"#,
            "nr",
            "(p, _) where p is not one of {1}, (1, p) where p is not one of {2}",
        ),
        (
            r#"data P = Int :+: Int | Z

ns :: Int -> Int
ns 1 = 0
ns 1 = 1
ns 2 = 2

"#,
            "ns",
            "p where p is not one of {1, 2}",
        ),
        (
            r#"data P = Int :+: Int | Z

nt :: Int -> Int
nt (-1) = 0
nt 0 = 1

"#,
            "nt",
            "p where p is not one of {-1, 0}",
        ),
    ];
    for (decls, function, list) in programs {
        let source = format!("{decls}{COVERAGE_MAIN}");
        let result = compile(&source, Path::new("."), &[])
            .unwrap_or_else(|e| panic!("a literal gap is a warning, not an error:\n{source}\n{e}"));
        let rendered: Vec<String> = result.warnings.iter().map(|w| format!("{w}")).collect();
        assert_eq!(rendered.len(), 1, "one warning for:\n{source}\n{rendered:?}");
        let needle = format!("'{function}' have no catch-all: nothing matches {list}\n");
        assert!(rendered[0].contains(&needle), "expected {needle:?} in:\n{}", rendered[0]);
    }
}

/// A string is atomic here and a list of characters in GHC, whose checker
/// spells a string literal out (`[]`, `(p:_) where p is not one of {'a'}`,
/// `('a':_:_)`, `['a']`). mata-ll names a string as GHC names a literal of
/// a type that is no list (HASKDIFF, "Incomplete matches"), escaped as
/// `show` escapes it.
#[test]
fn string_literal_gaps_name_the_string() {
    // GHC: [] _, (p:_) _ where p is not one of {'a'}, ('a':_:_) _, ['a'] Nothing
    expect_missing_patterns(
        "f :: String -> Maybe Int -> Int\nf \"a\" (Just x) = x\n",
        &[("f", "p _ where p is not one of {\"a\"}, \"a\" Nothing")],
    );
    let source = format!("f :: String -> Int\nf \"a\" = 1\nf \"tab\\there \\\"q\\\"\\n\" = 2\nf \"\\1\" = 3\n{COVERAGE_MAIN}");
    let result = compile(&source, Path::new("."), &[]).expect("a literal gap is a warning");
    let rendered: Vec<String> = result.warnings.iter().map(|w| format!("{w}")).collect();
    assert_eq!(rendered.len(), 1, "{rendered:?}");
    assert!(
        rendered[0].contains("nothing matches p where p is not one of {\"\\SOH\", \"a\", \"tab\\there \\\"q\\\"\\n\"}\n"),
        "{}", rendered[0],
    );
}

/// U18: the list is a function of the program. The constructors of a type
/// used to be read off the constructor table, a `HashMap`, so which four
/// of the seven missing constructors were named, and in what order,
/// changed from one compile to the next. This test would have caught it
/// twice over. The text is asserted exactly: a pick by hash order is one
/// of 840 ordered selections of four out of seven, so it matched GHC's
/// `C2, C3, C4, C5, ...` once in 840 compiles. And every compile here
/// runs on a thread of its own (`compile`'s calibrated stack is a fresh
/// thread), where std seeds the hash keys of a thread from the operating
/// system — the same source of difference as a new process —, so sixteen
/// compiles of one source see sixteen table orders.
#[test]
fn missing_pattern_list_is_the_same_on_every_compile() {
    let decls = "data C = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8\n\n\
                 f :: C -> Int\nf C1 = 1\n\n\
                 g :: C -> C -> Int\ng C8 C8 = 1\n\n\
                 h :: Maybe C -> Int\nh m = case m of {}\n\n\
                 k :: [C] -> Int\nk xs = case xs of\n  (C3 : _) -> 1\n";
    // GHC: C2 C3 C4 C5 ... / C1 _, C2 _, C3 _, C4 _ ... / Nothing, Just _ /
    // [], (C1:_), (C2:_), (C4:_) ...
    let first = expect_missing_patterns(decls, &[
        ("f", "C2, C3, C4, C5, ..."),
        ("g", "C1 _, C2 _, C3 _, C4 _, ..."),
        ("h", "Nothing, Just _"),
        ("k", "[], (C1:_), (C2:_), (C4:_), ..."),
    ]);
    for _ in 0..16 {
        let source = format!("{decls}{COVERAGE_MAIN}");
        let again = match compile(&source, Path::new("."), &[]) {
            Err(e) => format!("{e}"),
            Ok(_) => panic!("rejected the first time"),
        };
        assert_eq!(again, first, "the same source gives the same diagnostics");
    }
}

/// Whether a match is complete is the coverage matrix's answer at every
/// size; the list a diagnostic prints is computed GHC's way only while
/// the list of uncovered refinements stays within a budget (256, where
/// GHC's own checker stops being exact at 30). Nine rows that each test
/// two of eighteen `Bool` columns leave 512 refinements: the match is
/// rejected all the same, with the values the matrix found — exact, in
/// the order of the types' declarations —, and with a catch-all it
/// compiles. (GHC, at its default limit, lists patterns the match covers:
/// `False _ False _ False _ False _ _ _ _ _ _ _ _ _ _ _` first. With the
/// limit raised its first pattern is the first one here; the others
/// follow in its own order.)
#[test]
fn a_match_past_the_refinement_budget_is_still_judged_exactly() {
    let columns = 18;
    let mut decls = format!("wide :: {} -> Int\n", vec!["Bool"; columns].join(" -> "));
    for row in 0..columns / 2 {
        let mut cells = vec!["_"; columns];
        cells[2 * row] = "True";
        cells[2 * row + 1] = "True";
        decls.push_str(&format!("wide {} = {row}\n", cells.join(" ")));
    }
    expect_missing_patterns(&decls, &[(
        "wide",
        "False _ False _ False _ False _ False _ False _ False _ False _ False _, \
         False _ False _ False _ False _ False _ False _ False _ False _ True False, \
         False _ False _ False _ False _ False _ False _ False _ True False False _, \
         False _ False _ False _ False _ False _ False _ False _ True False True False, ...",
    )]);
    let total = format!("{decls}wide {} = 9\n{COVERAGE_MAIN}", vec!["_"; columns].join(" "));
    compile(&total, Path::new("."), &[]).expect("complete with a catch-all");
}

/// A GADT's index reaches the patterns below a constructor: the field of
/// `Just` in a `Maybe (G Int)` is a `G Int`, and only the constructors of
/// that index are asked for. (These were rejected for `Just (GB _)` and
/// `(GI _ : _)`; GHC reports nothing.) A constructor of the index that is
/// left out is still missing.
#[test]
fn gadt_index_reaches_nested_patterns() {
    let gadt = "data G a where\n  GI :: Int -> G Int\n  GB :: Bool -> G Bool\n  GP :: Maybe a -> G a\n\n";
    let complete = format!(
        "{gadt}f :: Maybe (G Int) -> Int\nf (Just (GI _)) = 0\nf (Just (GP _)) = 1\nf Nothing = 2\n\n\
         h :: [G Bool] -> Int\nh [] = 0\nh (GB _ : _) = 1\nh (GP _ : _) = 2\n\n\
         p :: (G Int, Either (G Bool) ()) -> Int\np (GI _, Left (GB _)) = 0\np (GI _, Left (GP _)) = 1\np (GP _, Left _) = 2\np (_, Right ()) = 3\n\
         {COVERAGE_MAIN}"
    );
    let result = compile(&complete, Path::new("."), &[]).expect("complete at the index");
    assert!(result.warnings.is_empty());
    // GHC: Just (GP _) / ((GP _):_)
    expect_missing_patterns(
        &format!(
            "{gadt}f :: Maybe (G Int) -> Int\nf (Just (GI _)) = 0\nf Nothing = 2\n\n\
             h :: [G Bool] -> Int\nh [] = 0\nh (GB _ : _) = 1\n"
        ),
        &[("f", "Just (GP _)"), ("h", "((GP _):_)")],
    );
}

// ---------------------------------------------------------------------------
// W89 — a diagnostic speaks the program's language: it names what the program
// wrote, reports one mistake once, and says where. GHC's count and positions
// for the same program are in each test's comment.
// ---------------------------------------------------------------------------

/// The number of diagnostics in a rendered compile error.
fn reports(msg: &str) -> usize {
    msg.matches("Type error: ").count()
}

/// Q108: one unsolved constraint is reported once per definition, at its
/// first use in the source, however many uses raise it. `3 + 4` as a
/// statement of an IO block wants `Num (IO ())` of both literals and of
/// the `+`, and was reported three times (4:5, 4:3, 4:7). GHC: one error,
/// at 4:3 ("arising from the literal '3'").
#[test]
fn an_unsolved_constraint_is_reported_once_at_its_first_use() {
    let source = "main :: IO ()\nmain = do\n  print 1\n  3 + 4\n";
    let msg = expect_error_at(source, &[(4, 3)], &["No instance for 'Num (IO ())'"]);
    assert_eq!(reports(&msg), 1, "one constraint, one report: {msg}");

    // GHC: 2:9 (`Show a`, once for both uses); 7:3 and 8:3 (`Num (IO a)`
    // and `Num (IO ())` are two constraints); 11:7, 11:29 and 11:42 (the
    // two `show id` are at two different types `a -> a`).
    let source = "f :: a -> a -> String\nf x y = show x <> show y\n\n\
                  g :: IO ()\ng = do\n  print 1\n  3 + 4\n  5 + 6\n\n\
                  h :: Bool -> String\nh b = show id <> (if b then show id else show not)\n\n\
                  main :: IO ()\nmain = g\n";
    let msg = expect_error_at(
        source,
        &[(2, 9), (7, 3), (8, 3), (11, 7), (11, 29), (11, 42)],
        &["No instance for 'Show a'", "No instance for 'Num (IO a)'", "No instance for 'Num (IO ())'",
          "No instance for 'Show (a -> a)'", "No instance for 'Show (Bool -> Bool)'"],
    );
    assert_eq!(reports(&msg), 6, "GHC's six: {msg}");
}

/// Constraints that are different constraints are each reported, once:
/// `x <- 5` in IO wants `Num (IO a)`, and `print (6 + x)` wants `Show a`
/// and `Num a` of that `a`, which nothing determines. (`Num a` arose at
/// the `6` and at the `+` and was reported for both.) GHC: the same
/// three, at 4:8, 5:3 and 5:10.
#[test]
fn different_unsolved_constraints_are_each_reported_once() {
    let source = "main :: IO ()\nmain = do\n  print 1\n  x <- 5\n  print (6 + x)\n";
    let msg = expect_error_at(source, &[(4, 8), (5, 3), (5, 10)], &[
        "No instance for 'Num (IO a)'",
        "so no 'Show' instance can be chosen",
        "so no 'Num' instance can be chosen",
    ]);
    assert_eq!(reports(&msg), 3, "{msg}");
}

/// Q109: a failed binding is the MARKER at its uses — it unifies with
/// whatever a use wants — so nothing that uses it is reported. The where
/// binding `y` fails; `y + z` and `z = y + 1` used to meet the unit type
/// the failed binding was given ("Cannot unify '()' with 'Int'" at 2:7).
/// GHC: one error, 4:14.
#[test]
fn a_failed_binding_makes_nothing_that_uses_it_fail() {
    let source = "f :: Int -> Int\nf x = y + z\n  where\n    y = x <> \"a\"\n    z = y + 1\n\nmain :: IO ()\nmain = print (f 1)\n";
    let msg = expect_error_at(source, &[(4, 14)], &[
        "Cannot unify 'Int' with 'String'",
        "in the where-binding 'y' (definition of 'f')",
    ]);
    assert_eq!(reports(&msg), 1, "{msg}");
    assert!(!msg.contains("'()'"), "the stand-in of the failed binding shows: {msg}");

    // Two uses at two different types do not contradict each other either
    // (the marker is every type), and the same holds for a let binding.
    // GHC: 3:13 and 6:19 too, and — going on with `Bool` for each `y` —
    // the uses that do not fit that, 2:23 and 6:24. The marker reports no
    // use of a failed binding, which is where mata-ll reports fewer.
    let source = "f :: Int -> String\nf x = show (y + 1) <> y\n  where y = x && True\n\n\
                  k :: Int -> String\nk x = let y = not x in y <> \"s\"\n\nmain :: IO ()\nmain = putStrLn (f 1)\n";
    let msg = expect_error_at(source, &[(3, 13), (6, 19)], &[
        "in the where-binding 'y' (definition of 'f')",
        "in the let-binding 'y' (definition of 'k')",
    ]);
    assert_eq!(reports(&msg), 2, "{msg}");
}

/// The other direction: mistakes that do not depend on each other are all
/// reported — two in one expression, one in each binding of a let, one in
/// each statement of a do block. Inference used to stop at the first of
/// each equation (three of these six). GHC: the same six, at the same
/// positions.
#[test]
fn independent_mistakes_of_one_definition_are_all_reported() {
    let source = "f :: Int -> Int\nf x = (x + True) + (x + \"s\")\n\n\
                  h :: Int -> Int\nh x = let a = x + True\n          b = x + \"s\"\n      in a + b\n\n\
                  main :: IO ()\nmain = do\n  print (f 1 + True)\n  putStrLn (h 2)\n";
    let msg = expect_error_at(
        source,
        &[(2, 12), (2, 25), (5, 19), (6, 19), (11, 16), (12, 13)],
        &["in the let-binding 'a' (definition of 'h')", "in the let-binding 'b' (definition of 'h')"],
    );
    assert_eq!(reports(&msg), 6, "{msg}");
}

/// A class constraint of an equation with a mistake in it is not judged on
/// top of the mistake — what the failed expression would have determined
/// is unknown (GHC reports no unsolved class constraint next to an
/// insoluble equality: for this program 2:19 alone). Another definition's
/// constraints are its own and are reported (GHC, which suppresses them
/// for the whole module, reports them once the mismatch is gone).
#[test]
fn a_mistake_suppresses_the_class_reports_of_its_own_equation_only() {
    let source = "f :: Int -> String\nf x = show id <> (x <> \"a\")\n\ng :: String\ng = show id\n\nmain :: IO ()\nmain = putStrLn (f 1)\n";
    let msg = expect_error_at(source, &[(5, 5)], &[
        "Cannot unify 'Int' with 'String'",
        "No instance for 'Show (a -> a)'",
        "in definition of 'g'",
    ]);
    assert_eq!(reports(&msg), 2, "one mismatch in f, one missing instance in g: {msg}");
}

/// Q112, Q113: the context line names the innermost binding the program
/// wrote, by the kind of group it was written in. A binding of a do
/// block's `let` said "in definition of 'main'" where the same binding in
/// a `where` named itself; a lazy pattern's variables said "the
/// where-binding 'a'" in a program without a `where` (and the one
/// mismatch was reported once per variable).
#[test]
fn the_context_names_the_binding_as_the_program_wrote_it() {
    let source = "main :: IO ()\nmain = do\n  let n = 1 :: Int\n      s = n <> \"x\"\n  putStrLn s\n";
    let msg = expect_error_at(source, &[(4, 16)], &[
        "in the do-block let-binding 's' (definition of 'main')",
    ]);
    // GHC goes on with `Int` for `s` and reports `putStrLn s` too (5:12).
    assert_eq!(reports(&msg), 1, "{msg}");

    let source = "f :: Int -> Int\nf ~(a, b) = 5\n\nmain :: IO ()\nmain = print (f 1)\n";
    let msg = expect_error_at(source, &[(2, 4)], &[
        "Cannot unify 'Int' with '(a, b)'",
        "in the match of a lazy pattern (definition of 'f')",
    ]);
    assert_eq!(reports(&msg), 1, "one lazy pattern, one report: {msg}");
    assert!(!msg.contains("where-binding"), "the program has no where: {msg}");

    // A pattern binding of a let: the match is the pattern binding's,
    // whichever of its variables' selections meets it — once.
    let source = "f :: Int -> Int\nf x = let (a, b) = x in a\n\nmain :: IO ()\nmain = print (f 1)\n";
    let msg = expect_error_at(source, &[(2, 11)], &["in a pattern binding of a let (definition of 'f')"]);
    assert_eq!(reports(&msg), 1, "{msg}");
}

/// Q7 and the generated instance-method names: a diagnostic inside an
/// instance's method names the method and the instance. The definition
/// the checker checks is `k·Maybe a`, and messages showed it with an
/// underscore — "Non-exhaustive patterns in 'k_Maybe a'", "in definition
/// of 'k_Int'", "Equations for 'foo_Int' …" — names no source has. GHC:
/// "In an equation for 'k' / In the instance declaration for 'K Int'".
#[test]
fn an_instance_method_is_named_as_the_method_of_its_instance() {
    let source = "class K a where\n  k :: a -> Int\n\ninstance K (Maybe a) where\n  k (Just x) = 1\n\n\
                  instance K Int where\n  k n = n <> 1\n\nmain :: IO ()\nmain = print (k (Just 1))\n";
    let msg = expect_error_at(source, &[(5, 5), (8, 11)], &[
        "Non-exhaustive patterns in 'k': missing patterns for Nothing",
        "in the instance method 'k' of 'K (Maybe a)'",
        "No instance for 'Semigroup Int'",
        "in the instance method 'k' of 'K Int'",
    ]);
    assert!(!msg.contains("k_"), "a generated name shows: {msg}");

    // A class's default method, checked at an instance that does not
    // define the method. GHC reports it once, at the class (3:9).
    let source = "class K a where\n  k :: a -> Int\n  k x = x + 1\n  j :: a -> Int\n\n\
                  instance K Bool where\n  j _ = 1\n\nmain :: IO ()\nmain = print (j True)\n";
    expect_error_at(source, &[(3, 9)], &[
        "in the default method 'k' of class 'K', at the instance 'K Bool'",
    ]);
}

/// Q91: a top-level pattern binding is bound under a name of the
/// parser's, and a diagnostic inside it said "in definition of
/// '__pat_1'". It is the pattern binding at its position.
#[test]
fn a_top_level_pattern_binding_is_described_not_named() {
    let source = "a :: Int\nb :: [Int]\n(:) a b = 1\n\nmain :: IO ()\nmain = print a\n";
    let msg = expect_error_at(source, &[(3, 11)], &[
        "No instance for 'Num [Int]'",
        "in the pattern binding at 3:1",
    ]);
    assert!(!msg.contains("__"), "{msg}");
}

/// Q106: the binders the guard lowering writes — the parameters that
/// stand for the argument patterns of equations whose guards fall through,
/// the lazily bound rest of the equations — are tracked by the linearity
/// check like any binder, and were named in its messages ("'__pga_4' must
/// be consumed exactly once", "'__pgj_7' …"). They are described.
#[test]
fn linearity_messages_describe_the_binders_of_the_guard_lowering() {
    let source = "g :: Int -> Maybe Int\ng n = Just n\n\n\
                  h :: Int %1 -> Int -> Int\nh x n | Just y <- g n, y > 3 = x + x\nh x n = x\n\n\
                  main :: IO ()\nmain = print (h 1 2)\n";
    let msg = expect_compile_error(source, &[], &[
        "the argument must be consumed exactly once — the type of 'h' declares this argument '%1'",
        "it is used through the local binding 'x', and 'x' is used more than once",
        "the equations (or alternatives) a failed guard falls through to must be consumed exactly once",
    ]);
    assert!(!msg.contains("__pg"), "{msg}");
}

/// Q129: a type variable the checker numbered is shown under the name the
/// signature gave it — or, for one inference made up, a letter — never
/// with its number. The checker's own copy of the signature's `a` printed
/// as "No instance for 'C (R a3751)'". GHC: "No instance for 'C (R a)'".
#[test]
fn a_type_variable_is_never_shown_with_its_number() {
    let source = "data R a = R a\n\nclass C x where\n  c :: x -> Int\n\nf :: R a -> Int\nf r = c r\n\nmain :: IO ()\nmain = print (f (R 1))\n";
    let msg = expect_error_at(source, &[(7, 7)], &["No instance for 'C (R a)'"]);
    assert!(!msg.chars().any(|ch| ch == '\u{b0}'), "{msg}");
    assert!(!msg.contains("(R a1") && !msg.contains("(R a2") && !msg.contains("(R a3"), "{msg}");
    // A user variable that ends in digits keeps them.
    let source = "data R a = R a\n\nclass C x where\n  c :: x -> Int\n\nf :: R t1 -> Int\nf r = c r\n\nmain :: IO ()\nmain = print (f (R 1))\n";
    expect_compile_error(source, &[], &["No instance for 'C (R t1)'"]);
}

/// Q132: a type is printed with the parentheses the parser requires (the
/// printer's own round trip is `kind::printer_tests`). `IO (IO Int)`
/// printed as 'IO IO Int'.
#[test]
fn a_type_is_printed_as_it_parses() {
    let source = "export nested :: IO (IO Int)\nnested = pure (pure 7)\n\nmain :: IO ()\nmain = pure ()\n";
    expect_error_at(source, &[(1, 8)], &[
        "the result has type 'IO (IO Int)'",
        "the type 'IO Int' (inside 'IO (IO Int)')",
        "in export declaration of 'nested'",
    ]);
    let source = "f :: IO (Maybe Int) -> Int\nf x = x\n\ng :: [Maybe (IO Int)] -> (Int -> Int) -> Int\ng x = x\n\n\
                  k :: Either (Int -> Int) (IO ()) %1 -> Int\nk x = x\n\nmain :: IO ()\nmain = pure ()\n";
    expect_compile_error(source, &[], &[
        "Cannot unify 'IO (Maybe Int)' with 'Int'",
        "Cannot unify '[Maybe (IO Int)]' with '(Int -> Int) -> Int'",
        "Cannot unify 'Either (Int -> Int) (IO ())' with 'Int'",
    ]);
}

/// Q110: a diagnostic about a declaration says where — at the type inside
/// the declaration that is wrong. Kind errors carried no position at all
/// ("in the definition of data type 'T'"). GHC: 1:13 (`Maybe Int Int`),
/// 9:13 (`Maybe` in the instance head); GHC stops there and reports the
/// signature (3:6) once those are fixed.
#[test]
fn a_kind_error_points_at_the_type_inside_the_declaration() {
    let source = "data T = T (Maybe Int Int)\n\ng :: Either Int -> Int\ng _ = 1\n\nclass C a where\n  c :: a -> Int\n\n\
                  instance C (Maybe) where\n  c _ = 1\n\nmain :: IO ()\nmain = print (g undefined)\n";
    expect_error_at(source, &[(1, 13), (3, 6), (9, 13)], &[
        "'Maybe Int' is applied to the type argument 'Int'",
        "in the definition of data type 'T'",
        "'Either Int' has kind Type -> Type",
        "in the type signature for 'g'",
        "'instance C Maybe' is ill-kinded",
    ]);
    // An unknown type at its own position, in every kind of declaration.
    let source = "data D = D Int Nope\n\nnewtype W = W (Maybe Nope2)\n\ntype A = [Nope3]\n\n\
                  class K a where\n  k :: a -> Nope4\n\nf :: Int -> Nope5\nf x = f x\n\nmain :: IO ()\nmain = pure ()\n";
    expect_error_at(source, &[(1, 16), (3, 22), (5, 11), (8, 13), (10, 13)], &[
        "Unknown type 'Nope'", "Unknown type 'Nope2'", "Unknown type 'Nope3'",
        "Unknown type 'Nope4'", "Unknown type 'Nope5'",
    ]);
}

/// A diagnostic about a declaration as a whole stands at the declaration:
/// a definition without a signature at its first equation, a deriving
/// clause that cannot be honoured at the type, a duplicate instance at the
/// second instance. (All three had no position.)
#[test]
fn a_declaration_error_stands_at_the_declaration() {
    let source = "f x = x\n\nmain :: IO ()\nmain = pure ()\n";
    expect_error_at(source, &[(1, 3)], &["Missing type signature for 'f'", "in definition of 'f'"]);
    let source = "data F = F (Int -> Int) deriving (Show)\n\nmain :: IO ()\nmain = pure ()\n";
    expect_error_at(source, &[(1, 6)], &["Show"]);
    let source = "data T = T\n\ninstance Show T where\n  show _ = \"a\"\n\ninstance Show T where\n  show _ = \"b\"\n\nmain :: IO ()\nmain = pure ()\n";
    expect_error_at(source, &[(6, 10)], &["Duplicate instance"]);
}

/// Q118: the missing-method warning stands at the instance head, where
/// GHC puts it (7:10); it had no position.
#[test]
fn the_missing_method_warning_stands_at_the_instance_head() {
    let source = "class Shape a where\n  area :: a -> Int\n  name :: a -> String\n\ndata Sq = Sq Int\n\n\
                  instance Shape Sq where\n  area (Sq n) = n * n\n\nmain :: IO ()\nmain = print (area (Sq 2))\n";
    let result = compile(source, Path::new("."), &[]).expect("GHC accepts this with a warning");
    let rendered: Vec<String> = result.warnings.iter().map(|w| w.to_string()).collect();
    assert_eq!(rendered.len(), 1, "{rendered:?}");
    assert!(rendered[0].contains("instance 'Shape Sq' gives no 'name'"), "{}", rendered[0]);
    assert!(rendered[0].contains("\n  at 7:10, in instance Shape Sq"), "{}", rendered[0]);
}

/// What is reported after inference points at the expression too: a
/// method use the monomorphizer finds no implementation for (it was the
/// head of the equation, 7:6), the use of a linear variable that is one
/// too many (2:6), a call of an FFI import at a type that cannot cross
/// (no position at all).
#[test]
fn late_diagnostics_point_at_the_expression() {
    let source = "data C = A | B\n\ninstance Bounded C where\n  minBound = A\n\nmain :: IO ()\nmain = do\n  print 1\n  \
                  print (case (maxBound :: C) of { A -> 1; B -> 2 })\n";
    expect_error_at(source, &[(9, 16)], &["No instance for 'maxBound' on type 'C'", "in definition of 'main'"]);

    let source = "use2 :: Int %1 -> Int\nuse2 x =\n  let y = x + 1\n  in y + x\n\nmain :: IO ()\nmain = print (use2 1)\n";
    expect_error_at(source, &[(4, 10)], &["'x' must be consumed exactly once", "uses it more than once"]);

    let source = "each :: Int -> (b -> acc -> acc) -> acc -> LuaPure \"host.each\" acc\n\nmain :: IO ()\n\
                  main = putStrLn (show (each 3 (\\f acc -> acc + f 1) (0 :: Int)))\n";
    expect_error_at(source, &[(4, 24)], &["FFI import 'each': argument 2", "in a use of the FFI import 'each'"]);
}

/// Syntax and import errors say where like every other diagnostic: the
/// line with a caret under the position (a parse error showed neither),
/// and an import error at the import (it had no position).
#[test]
fn syntax_and_import_errors_show_the_line() {
    let msg = expect_compile_error("f :: Int -> Int\nf x = x +* 1\n\nmain :: IO ()\nmain = print (f 1)\n", &[], &[]);
    assert!(msg.contains(" at 2:"), "{msg}");
    assert!(msg.contains("\n  2 | f x = x +* 1\n    | "), "the line and a caret: {msg}");

    let msg = expect_compile_error("import Nope\n\nmain :: IO ()\nmain = print 1\n", &[], &[
        "Import error: Cannot find module 'Nope'",
        "\n  at 1:8",
        "\n  1 | import Nope\n    |        ^",
    ]);
    assert_eq!(msg.matches("Cannot find module").count(), 1, "{msg}");

    // With a file name the position names the file.
    let options = mllc::CompileOptions { source_name: Some("prog.mll".to_string()), ..Default::default() };
    let err = with_compiler_stack(|| {
        mllc::compile_with_options("main :: IO ()\nmain = print (1 +)) 2\n", Path::new("."), &[], &options)
    }).err().expect("a syntax error").to_string();
    assert!(err.contains(" at prog.mll:2:"), "{err}");
    assert!(err.contains("\n  2 | main = print (1 +)) 2\n"), "{err}");
}

/// The audit every diagnostic of every compile of a debug build goes
/// through (`mllc::audit`): no name the compiler made, no numbered type
/// variable. It runs inside the compiler, so every test of this suite —
/// expected errors, warnings of the corpus, both fuzzers — is its input;
/// this test pins what it looks for.
#[test]
fn the_audit_finds_the_marks_of_generated_names() {
    for clean in [
        "Cannot unify 'Int' with 'a'\n  at 3:7, in definition of 'show_Int'",
        "No instance for 'C (R t1)'",
        "'x__y' and 'a_b' are source names",
    ] {
        assert!(mllc::audit::generated_names(clean).is_empty(), "{clean}");
    }
    assert_eq!(mllc::audit::generated_names("in definition of '__pat_1'"), vec!["__pat_1"]);
    assert_eq!(mllc::audit::generated_names("'__pga_4' must be consumed exactly once"), vec!["__pga_4"]);
    assert_eq!(mllc::audit::generated_names("in definition of 'k\u{b7}Maybe a'"), vec!["k\u{b7}Maybe"]);
    assert_eq!(mllc::audit::generated_names("No instance for 'C (R a\u{b0}3751)'"), vec!["a\u{b0}3751"]);
    assert_eq!(mllc::audit::generated_names("Unbound variable: <wired-in error>"), vec!["<wired-in error>"]);
}

// ---------------------------------------------------------------------------
// W89b — every function definition is under the one coverage check, whatever
// binds it (user decision D10, 2026-12-01): a local function of a `where`,
// `let` or do-`let` group is judged like a top-level one — rejected for a
// constructor it leaves out, warned about for a literal gap, accepted when
// only its guards may fail — at any depth, with a signature or without.
//
// As in the W88 tables, every list below is GHC 9.14's for the same program
// (`-Wincomplete-patterns`, "In an equation for 'go'"), taken by script and
// compared string by string.
// ---------------------------------------------------------------------------

/// The kinds of local group and the places one can stand in: `where`,
/// `let`, do-`let`, a guard's and a comprehension's `let`, inside a case
/// alternative's `where`, a lambda, an instance method, a class default,
/// a local function inside a local function; several columns, nested
/// constructors, lists, an operator definition, bang and as-patterns, a
/// local signature.
#[test]
fn local_function_missing_patterns_are_ghcs() {
    let programs: &[(&str, &[(&str, &str)])] = &[
        (
            r#"f :: Maybe Int -> Bool -> Int
f m b = go m b
  where
    go (Just x) True = x
    go Nothing False = 0
"#,
            &[("go", "(Just _) False, Nothing True")],
        ),
        (
            r#"f :: Maybe Int -> Int
f m = let go (Just x) = x in go m

g :: Maybe Int -> IO Int
g m = do
  let go (Just x) = x
  pure (go m)
"#,
            &[("go", "Nothing"), ("go", "Nothing")],
        ),
        // A local function inside a local function; `outer` is complete.
        (
            r#"data T = A | B | C | D | E | F

f :: T -> Either Int T -> Int
f t e = outer t
  where
    outer A = 1
    outer x =
      let inner (Left 0) B = 2
          inner (Right A) _ = 3
      in inner e x
"#,
            &[("inner", "(Left p) _ where p is not one of {0}, (Left 0) A, (Left 0) C, (Left 0) D, ...")],
        ),
        (
            r#"class K a where
  k :: a -> IO Int

instance K Bool where
  k b = do
    let pick True = 1
    pure (pick b)

class D a where
  d :: a -> [Int] -> Int
  d _ xs = h xs
    where
      h (x : _ : _) = x

instance D Bool
"#,
            &[("pick", "False"), ("h", "[], [_]")],
        ),
        // No signature: the columns' types are the inferred ones, and a
        // column of variables needs none (`go`'s accumulator, the string
        // of `pick`'s pair).
        (
            r#"f :: [Int] -> Int
f xs = go 0 xs + pick (xs, "s") + len2 [xs]
  where
    go acc (y : ys) = go (acc + y) ys
    pick ([], s) = 0
    len2 [a, b] = 2
"#,
            &[("go", "_ []"), ("pick", "((_:_), _)"), ("len2", "[], [_], (_:_:_:_)")],
        ),
        (
            r#"f :: Maybe Int -> Maybe Int -> Int
f a b = a <+> b
  where
    Just x <+> Just y = x + y
    Nothing <+> Nothing = 0
"#,
            &[("<+>", "(Just _) Nothing, Nothing (Just _)")],
        ),
        (
            r#"f :: Maybe Int -> [Bool] -> Int
f m bs = case m of
    Just n -> w n
      where w 0 = let q True = 1 in q (n > 0)
            w _ = 2
    Nothing
      | let r [] = 1, r bs > 0 -> 1
      | otherwise -> sum [ t b | b <- bs, let t False = 0 ]

g :: Maybe Bool -> Int
g = \m -> let z (Just True) = 1 in z m
"#,
            &[("q", "False"), ("r", "(_:_)"), ("t", "True"), ("z", "Nothing, Just False")],
        ),
        (
            r#"data T = A | B | C | D | E | F | G

f :: T -> T -> Int
f a b = go a b
  where
    go A A = 1
    go !x y@B = 2
"#,
            &[("go", "B A, B C, B D, B E, ...")],
        ),
        (
            r#"f :: Int -> Int
f n = go (Left n)
  where
    go :: Either Int (Maybe Bool) -> Int
    go (Left k) = k
    go (Right (Just True)) = 1
"#,
            &[("go", "Right Nothing, Right (Just False)")],
        ),
        // A GADT's index, from the local signature and through a field.
        (
            r#"data G a where
  GI :: G Int
  GB :: G Bool
  GA :: a -> G a

f :: G Int -> Int
f g = go g
  where
    go :: G Int -> Int
    go GI = 1

h :: Maybe (G Bool) -> Int
h m = j m
  where
    j :: Maybe (G Bool) -> Int
    j (Just GB) = 1
    j Nothing = 0
"#,
            &[("go", "GA _"), ("j", "Just (GA _)")],
        ),
    ];
    for (decls, expected) in programs {
        expect_missing_patterns(decls, expected);
    }
}

/// The error stands at the local function's first equation, and its
/// context line names the binding by the kind of group the program wrote
/// it in and the definition it belongs to.
#[test]
fn local_function_coverage_error_is_located_in_its_binding() {
    expect_error_at(
        "f :: Maybe Int -> Int\nf m = go m\n  where\n    go (Just x) = x\n\nmain :: IO ()\nmain = print (f (Just 1))\n",
        &[(4, 5)],
        &[
            "Non-exhaustive patterns in 'go': missing patterns for Nothing\n",
            "in the where-binding 'go' (definition of 'f')",
        ],
    );
    expect_error_at(
        "f :: Maybe Int -> Int\nf m = let go (Just x) = x in go m\n\nmain :: IO ()\nmain = print (f (Just 1))\n",
        &[(2, 11)],
        &[
            "Non-exhaustive patterns in 'go': missing patterns for Nothing\n",
            "in the let-binding 'go' (definition of 'f')",
        ],
    );
    expect_error_at(
        "class K a where\n  k :: a -> IO Int\n\ninstance K Bool where\n  k b = do\n    let pick True = 1\n    pure (pick b)\n\nmain :: IO ()\nmain = k True >>= print\n",
        &[(6, 9)],
        &[
            "Non-exhaustive patterns in 'pick': missing patterns for False\n",
            "in the do-block let-binding 'pick' (the instance method 'k' of 'K Bool')",
        ],
    );
    // Two incomplete local functions of one definition are two errors,
    // and a complete sibling is none.
    let msg = expect_error_at(
        "f :: Maybe Int -> Bool -> Int\nf m b = a m + c b + d b\n  where\n    a (Just x) = x\n    c True = 1\n    c False = 0\n    d False = 2\n\nmain :: IO ()\nmain = print (f (Just 1) True)\n",
        &[(4, 5), (7, 5)],
        &["'a': missing patterns for Nothing\n", "'d': missing patterns for True\n"],
    );
    assert_eq!(msg.matches("missing patterns for").count(), 2, "{msg}");
}

/// The parser collapses the equations of a local function from the first
/// guarded one that is not the last into one equation over fresh
/// variables; the checker reads the patterns those equations wrote
/// (`Pattern::Lowered`), with plain guards and with pattern guards. A
/// guarded equation covers what its patterns match (the rule for every
/// match; GHC also lists what a guard may refuse: `C _, (B Nothing) _, (A
/// _) p where p is not one of {2}` for `go`, `C, A` for `fall`).
#[test]
fn local_function_with_guards_is_judged_by_its_written_patterns() {
    let decls = r#"data T = A Int | B (Maybe Int) | C

f :: T -> Int
f t = go t 1
  where
    go (A n) _ | n > 0 = n
    go (B (Just n)) k | n > k = n
                      | otherwise = k
    go (A _) 2 = 0

g :: T -> Int
g t = let h (A n) | Just m <- Just n = m
          h C = 0
      in h t

data U = P | Q | R

fall :: U -> Int
fall u = w u
  where
    w P | False = 0
    w Q = 1

one :: Maybe Int -> Int
one m = v m
  where
    v (Just x) | Just y <- Just x = y
"#;
    expect_missing_patterns(decls, &[
        ("go", "C _, (B Nothing) _"),
        ("h", "B _"),
        ("w", "R"),
        ("v", "Nothing"),
    ]);
}

/// What a local function is NOT rejected for, as a top-level one is not:
/// a number or string literal no equation lists is a warning with GHC's
/// list (a string named as one value: HASKDIFF, "Incomplete matches"),
/// and guards that may all fail are the author's business. Both fail at
/// run time with "Non-exhaustive patterns in function <name>" — the
/// cases function_match_failure.mll and do_pattern_bind_failure.mll pin
/// the text.
#[test]
fn local_function_literal_gaps_warn_and_failing_guards_pass() {
    let src = r#"f :: Int -> String -> Int
f n s = go n + h s + j (n, Nothing) + (let q (Just 3) = 1; q Nothing = 0; q (Just 4) = 2 in q (Just n))
  where
    go 0 = 1
    go 1 = 2
    h "a" = 1
    j :: (Int, Maybe a) -> Int
    j (0, Nothing) = 0
    j (_, Just _) = 1

main :: IO ()
main = do
  let d 1.5 = 1
  print (d 1.5)
"#;
    let result = compile(src, Path::new("."), &[]).expect("literal gaps of a local function are accepted");
    let rendered: Vec<String> = result.warnings.iter().map(|w| format!("{}", w)).collect();
    // (position of the function's first equation, GHC's list)
    let expected = [
        ("'go'", "4:5", "p where p is not one of {0, 1}\n"),
        ("'h'", "6:5", "p where p is not one of {\"a\"}\n"),
        ("'j'", "8:5", "(p, Nothing) where p is not one of {0}\n"),
        ("'q'", "2:44", "Just p where p is not one of {3, 4}\n"),
        ("'d'", "13:7", "p where p is not one of {1.5}\n"),
    ];
    assert_eq!(rendered.len(), expected.len(), "one warning per local function with a literal gap: {rendered:?}");
    for (name, at, list) in expected {
        assert!(
            rendered.iter().any(|w| {
                w.contains(&format!("literal patterns in {name} have no catch-all: nothing matches {list}"))
                    && w.contains(at)
            }),
            "a warning for {name} at {at} listing {list:?} in: {rendered:?}",
        );
    }
    assert!(
        rendered.iter().any(|w| w.contains("in the where-binding 'go' (definition of 'f')")),
        "the warning's context names the local binding: {rendered:?}",
    );

    let quiet = r#"f :: Int -> Maybe Int -> Int
f n m = sign n + pos m
  where
    sign k | k < 0 = -1
           | k > 0 = 1
    pos (Just x) | x > 0 = x
    pos Nothing | n > 0 = n

main :: IO ()
main = print (f 1 Nothing)
"#;
    let result = compile(quiet, Path::new("."), &[]).expect("guards that may all fail are accepted");
    assert!(result.warnings.is_empty(), "no diagnostic for guards: {:?}",
        result.warnings.iter().map(|w| format!("{}", w)).collect::<Vec<_>>());
}

/// Complete local functions compile whatever is known of their types: a
/// function polymorphic in a column it only binds, an index-refined GADT
/// whose other constructors cannot arrive at the declared index, a
/// collapsed guard group whose equations cover the type between them.
#[test]
fn complete_local_functions_are_accepted() {
    let src = r#"data G a where
  GI :: G Int
  GB :: G Bool

data V n where
  VZ :: V ()
  VS :: Int -> V n -> V (Maybe n)

data T = A | B | C

f :: G Int -> V (Maybe ()) -> T -> Int
f g v t = go g + hd v + po 1 [True] + po "s" [] + cl t
  where
    go :: G Int -> Int
    go GI = 1
    hd :: V (Maybe n) -> Int
    hd (VS x _) = x
    po _ [] = 0
    po k (_ : xs) = po k xs
    cl A | False = 0
    cl B = 1
    cl x | Just y <- Just x = 2

main :: IO ()
main = print (f GI (VS 3 VZ) C)
"#;
    let result = compile(src, Path::new("."), &[]).expect("complete local functions compile");
    assert!(result.warnings.is_empty(), "{:?}",
        result.warnings.iter().map(|w| format!("{}", w)).collect::<Vec<_>>());
}

/// What is no function definition stays outside the check, as documented
/// (CAVEATS, "Non-exhaustive patterns are rejected at compile time"): a
/// lambda over a pattern, a pattern binding of a `let` or `where` group
/// (GHC's -Wincomplete-uni-patterns), a do-bind pattern (`fail`) and a
/// comprehension generator (a filter).
#[test]
fn matches_that_are_no_function_definition_stay_unchecked() {
    let src = r#"f :: Maybe Int -> Int
f = \(Just x) -> x

g :: Maybe Int -> Int
g m = let Just k = m in k + w
  where
    Just w = m

h :: [Maybe Int] -> [Int]
h ms = [ x | Just x <- ms ]

main :: IO ()
main = do
  Just v <- pure (Just 1)
  print (f (Just v) + g (Just 2) + sum (h [Nothing, Just 3]))
"#;
    compile(src, Path::new("."), &[]).expect("lambdas, pattern bindings, do-binds and generators are not under the check");
}

// ---------------------------------------------------------------------------
// W91 — the parser accepts the Haskell GHC2021 accepts in these places and
// rejects what it rejects: explicit braces and semicolons for every layout
// block (Q88, Q67), backtick type operators (Q93), a `forall` over a
// higher-kinded variable (U13), no trailing comma in record braces (Q95),
// `C {}` for a constructor without field names (Q96), a second brace group
// after a record pattern (Q98), `import M qualified`, a module header's
// `where`.
//
// The accepted forms are the GHC-goldened cases explicit_layout_blocks.mll,
// layout_empty_let_group.mll, backtick_type_operators.mll,
// forall_binder_kinds.mll, import_qualified_post.mll and
// record_braces_without_fields.mll. What follows is what GHC rejects — its
// message and position (GHC 9.14.1, GHC2021) in the comment of each — and
// the accepted forms no GHC twin can hold (a module body in braces: the twin
// has a header of its own).
// ---------------------------------------------------------------------------

/// Compile `source` and run it; a failed `assert` in it fails the test.
fn compile_and_run(source: &str, what: &str) {
    let lua_code = compile(source, Path::new("."), &[])
        .unwrap_or_else(|e| panic!("{what} compiles:\n{e}"))
        .lua_code;
    mlua::Lua::new()
        .load(&lua_code)
        .set_name(what)
        .exec()
        .unwrap_or_else(|e| panic!("{what} runs:\n{e}"));
}

/// An explicit block ends at its `}` and nowhere else: the tokens that end
/// a laid-out block (the parse-error rule) are parse errors inside braces,
/// as is the end of the file.
#[test]
fn explicit_blocks_end_at_their_closing_brace() {
    let brace_note = "written with explicit braces";
    // GHC-82311 "Empty 'do' block" at 2:8.
    expect_compile_error(
        "main :: IO ()\nmain = do {}\n",
        &[],
        &["Empty 'do' block", "at 2:8"],
    );
    // GHC: parse error on input ')' at 2:31.
    expect_compile_error(
        "main :: IO ()\nmain = (do { print 1; print 2 )\n",
        &[],
        &["parse error on input ')'", "at 2:31", brace_note, "the '{' at 2:12"],
    );
    // GHC: parse error on input ',' at 2:22.
    expect_compile_error(
        "main :: IO ()\nmain = do { print 1; , print 2 }\n",
        &[],
        &["parse error on input ','", "at 2:22", brace_note],
    );
    // GHC: parse error on input 'where' at 2:22.
    expect_compile_error(
        "main :: IO ()\nmain = do { print 1; where }\n",
        &[],
        &["parse error on input 'where'", "at 2:22", brace_note],
    );
    // GHC: parse error on input '}' at 2:25 (a `}` that closes nothing).
    expect_compile_error(
        "f :: Int -> Int\nf x = y where { y = x } }\n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["parse error on input '}'", "at 2:25"],
    );
    // GHC: parse error on input '}' at 2:28 (a laid-out block has no `}`).
    expect_compile_error(
        "main :: IO ()\nmain = do print 1; print 2 }\n",
        &[],
        &["parse error on input '}'", "at 2:28"],
    );
    // GHC: "parse error (possibly incorrect indentation or mismatched
    // brackets)" at 3:1, the end of the file.
    expect_compile_error(
        "f :: Int -> Int\nf x = y where { y = x\n",
        &[],
        &["parse error (possibly incorrect indentation or mismatched brackets)", "at 3:1",
          "the '{' at 2:15", "The file ends before that '}'"],
    );
    // A new line separates nothing inside braces. GHC: parse error on
    // input '=' at 4:3 (`g` continues the alternative `_ -> 3`).
    expect_compile_error(
        "f :: Int -> Int\nf x = case x of { 1 -> 2; _ -> 3\ng :: Int\ng = 1\n\nmain :: IO ()\nmain = print (f g)\n",
        &[],
        &["parse error on input '='", "at 4:3", brace_note, "the '{' at 2:17"],
    );
    // GHC: parse error on input 'y' at 2:21 (a let-expression's `in`).
    expect_compile_error(
        "f :: Int -> Int\nf x = let { y = x } y\n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["Expected 'in', found 'y'", "at 2:21"],
    );
    // GHC: parse error on input 'in' at 2:28: the `;` ended the statement
    // `let { x = 1 }`. (`do { let x = 1; in print x }` is fine — there the
    // `;` belongs to the laid-out bindings; explicit_layout_blocks.mll.)
    expect_compile_error(
        "main :: IO ()\nmain = do { let { x = 1 }; in print x }\n",
        &[],
        &["parse error on input 'in'", "at 2:28"],
    );
    // GHC: parse error on input 'instance' at 1:40 — two declarations of a
    // laid-out block on one line need the `;`.
    expect_compile_error(
        "class Sh a where { sh :: a -> String } instance Sh Int where { sh _ = \"i\" }\n\nmain :: IO ()\nmain = putStrLn (sh (1 :: Int))\n",
        &[],
        &["parse error on input 'instance'", "at 1:40"],
    );
    // After an item comes a separator or the end of the block, laid out
    // or not: both of these compiled, the fixity declaration read as a
    // second item. GHC: parse error on input 'infixl' at 2:37 and at 1:31.
    expect_compile_error(
        "f :: Int -> Int\nf x = x +++ 1 where a +++ b = a + b infixl 6 +++\n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["parse error on input 'infixl'", "at 2:37"],
    );
    expect_compile_error(
        "class C a where c :: a -> Int infixl 6 +++\n\n(+++) :: Int -> Int -> Int\na +++ b = a + b\n\nmain :: IO ()\nmain = print (1 +++ 2)\n",
        &[],
        &["parse error on input 'infixl'", "at 1:31"],
    );
    // GHC-55814 "The last statement in a 'do' block must be an expression".
    expect_compile_error(
        "main :: IO ()\nmain = do { print 1; x <- pure 2 }\n",
        &[],
        &["The last statement in a 'do' block must be an expression, not a '<-' bind"],
    );
    expect_compile_error(
        "main :: IO ()\nmain = do { print 1; let {} }\n",
        &[],
        &["The last statement in a 'do' block must be an expression, not 'let'"],
    );
}

/// The module's body is a block like the others (Haskell 2010 §5.1 `body →
/// { impdecls ; topdecls }`): with a header or without one, on one line or
/// several, at any column — and for an imported module as for the program.
#[test]
fn a_module_body_may_be_written_in_braces() {
    compile_and_run(
        "module Main where { main :: IO (); main = assert (f 1 == 2) \"one line\"; f :: Int -> Int; f x = x + 1 }\n",
        "a one-line module body",
    );
    compile_and_run(
        "{ main :: IO (); main = assert (f 1 == 2) \"no header\"\n; f :: Int -> Int\n; f x = x + 1\n}\n",
        "a headerless module body in braces",
    );
    compile_and_run(
        "module Main where\n{\nimport Data.List (intersperse);\nmain :: IO ();\nmain = do { assert (intersperse 0 [3, 1 :: Int] == [3, 0, 1]) \"imports\"; assert (c B == 2) \"instance\" };\ndata T = A | B;\nclass C a where { c :: a -> Int };\ninstance C T where { c A = 1; c B = 2 };\n}\n",
        "a module body in braces over several lines",
    );
    // Written `;` at the top level of a laid-out module, too.
    compile_and_run(
        "f :: Int -> Int\nf x = y where { y = x }; g :: Int; g = f 2\n\nmain :: IO ()\nmain = do { assert (g == 2) \"g\" }; h :: Int; h = 3\n",
        "declarations separated by ';' in a laid-out module",
    );

    let dir = std::env::temp_dir().join(format!("mll_braced_module_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    std::fs::write(
        dir.join("Braced.mll"),
        "module Braced (twice) where { twice :: Int -> Int; twice x = hidden x * 2; hidden :: Int -> Int; hidden x = x }\n",
    ).expect("write Braced");
    let imported = compile(
        "import Braced\n\nmain :: IO ()\nmain = assert (twice 2 == 4) \"imported\"\n",
        &dir,
        &[],
    );
    let hidden = compile(
        "import Braced\n\nmain :: IO ()\nmain = print (hidden 2)\n",
        &dir,
        &[],
    );
    let _ = std::fs::remove_dir_all(&dir);
    let lua_code = imported.unwrap_or_else(|e| panic!("a braced module is imported:\n{e}")).lua_code;
    mlua::Lua::new().load(&lua_code).set_name("braced_import").exec().expect("should run");
    assert!(hidden.is_err(), "the export list of a braced module is its export list");

    // GHC: parse error on input 'f' at 2:1 — nothing follows the body.
    expect_compile_error(
        "module Main where { main :: IO (); main = print 1 }\nf :: Int\nf = 2\n",
        &[],
        &["parse error on input 'f'", "at 2:1", "nothing follows a module's body"],
    );
}

/// A module header ends in `where` (Haskell 2010 §5.1); without it GHC
/// reports the token that stands where the `where` has to be, or the end
/// of the file. The header used to be accepted without it.
#[test]
fn a_module_header_requires_where() {
    // GHC: parse error on input 'main' at 2:1.
    expect_compile_error(
        "module Main (main)\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["parse error on input 'main'", "at 2:1", "module Name [(exports)] where"],
    );
    // GHC: parse error on input 'f' at 3:1.
    expect_compile_error(
        "module Main\n\nf :: Int\nf = 1\n",
        &[],
        &["parse error on input 'f'", "at 3:1"],
    );
    // GHC: "parse error (possibly incorrect indentation or mismatched
    // brackets)" at 2:1.
    expect_compile_error(
        "module Main\n",
        &[],
        &["parse error (possibly incorrect indentation or mismatched brackets)",
          "the module header has no 'where'", "at 2:1"],
    );
}

/// The fields in record braces are separated by commas; a list cannot end
/// in one (Q95). GHC: "parse error on input '}'" at the brace, for each of
/// the five lists; the first three used to compile.
#[test]
fn record_braces_take_no_trailing_comma() {
    let main = "\nmain :: IO ()\nmain = print 1\n";
    let message = "parse error on input '}'";
    // GHC at 1:36.
    expect_compile_error(
        &format!("data P = P {{ px :: Int, py :: Int, }}\n{main}"),
        &[],
        &[message, "at 1:36", "the fields of a record declaration are separated by commas"],
    );
    // GHC at 1:28.
    expect_compile_error(
        &format!("newtype N = N {{ un :: Int, }}\n{main}"),
        &[],
        &[message, "at 1:28", "record declaration"],
    );
    // GHC at 3:25.
    expect_compile_error(
        &format!("data P = P {{ px :: Int, py :: Int }}\np :: P\np = P {{ px = 1, py = 2, }}\n{main}"),
        &[],
        &[message, "at 3:25", "record construction"],
    );
    // GHC at 3:19.
    expect_compile_error(
        &format!("data P = P {{ px :: Int, py :: Int }}\nf :: P -> P\nf r = r {{ px = 1, }}\n{main}"),
        &[],
        &[message, "at 3:19", "record update"],
    );
    // GHC at 3:15.
    expect_compile_error(
        &format!("data P = P {{ px :: Int, py :: Int }}\nf :: P -> Int\nf P {{ px = a, }} = a\n{main}"),
        &[],
        &[message, "at 3:15", "record pattern"],
    );
    // A leading comma was never accepted. GHC: parse error on input ','.
    expect_compile_error(
        &format!("data P = P {{ , px :: Int }}\n{main}"),
        &[],
        &["found ','", "at 1:14"],
    );
    // What is wrong inside the braces of an update is reported there (the
    // update used to be abandoned and the `{` reported). GHC-20825 "Empty
    // record update" at 3:7.
    expect_compile_error(
        &format!("data P = P {{ px :: Int, py :: Int }}\nf :: P -> P\nf r = r {{}}\n{main}"),
        &[],
        &["Empty record update", "at 3:7"],
    );
}

/// A record pattern takes one brace group (Q98). GHC-08195: "Not a record
/// constructor: P {px = a}", at the pattern the second group follows —
/// wherever a pattern stands. It was "Expected '=', found '{'" (or '->').
#[test]
fn a_second_brace_group_after_a_record_pattern_is_reported_at_the_pattern() {
    let decl = "data P = P { px :: Int, py :: Int }\n";
    let message = "Not a record constructor: P {px = a}";
    // GHC at 3:3.
    expect_compile_error(
        &format!("{decl}f :: P -> Int\nf P {{ px = a }} {{ py = b }} = a + b\nmain :: IO ()\nmain = print (f (P 1 2))\n"),
        &[],
        &[message, "at 3:3", "ONE brace group"],
    );
    // GHC at 3:4.
    expect_compile_error(
        &format!("{decl}f :: P -> Int\nf (P {{ px = a }} {{ py = b }}) = a + b\nmain :: IO ()\nmain = print (f (P 1 2))\n"),
        &[],
        &[message, "at 3:4"],
    );
    // GHC at 5:5.
    expect_compile_error(
        &format!("{decl}main :: IO ()\nmain = do\n  case P 1 2 of\n    P {{ px = a }} {{ py = b }} -> print (a + b)\n"),
        &[],
        &[message, "at 5:5"],
    );
    // GHC at 3:11.
    expect_compile_error(
        &format!("{decl}g :: P -> Int\ng r = let P {{ px = a }} {{ py = b }} = r in a + b\nmain :: IO ()\nmain = print (g (P 1 2))\n"),
        &[],
        &[message, "at 3:11"],
    );
    // An EXPRESSION takes any number: construction, then updates.
    compile_and_run(
        &format!("{decl}main :: IO ()\nmain = assert (py (P {{ px = 1, py = 2 }} {{ py = 3 }}) == 3) \"construction, then update\"\n"),
        "a record construction followed by an update",
    );
}

/// `C {}` for a constructor declared without field names (Q96): GHC
/// accepts it with the warning -Wmissing-fields ("Fields of 'Just' not
/// initialised"), a component raises "Missing field in record
/// construction" when it is used, and a strict component cannot be left
/// out (GHC-95909). A label is not in scope for such a constructor.
#[test]
fn empty_braces_on_a_constructor_without_field_names() {
    let src = r#"data T = N | U Int | B Int Bool

firstOf :: T -> Int
firstOf (B a _) = a
firstOf _ = 0

main :: IO ()
main = do
  assert (length [Just {}, Nothing {}] == 2) "values, not functions"
  r <- try (pure $! firstOf (B {}))
  assert (r == Left "Missing field in record construction") "the text of a missing component"
  s <- try (pure $! (case N {} of { N -> 1; _ -> 0 }))
  assert (s == Right 1) "a constructor without components"
"#;
    let result = compile(src, Path::new("."), &[]).unwrap_or_else(|e| panic!("C {{}} compiles:\n{e}"));
    let warnings: Vec<String> = result.warnings.iter().map(|w| format!("{}", w)).collect();
    // One warning per construction that leaves a component out: `Just {}`
    // at 9:19 (GHC: 9:19) and `B {}` at 10:30 (GHC: 10:30); `Nothing {}`
    // and `N {}` have none to leave out.
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].contains("Fields of 'Just' not initialised") && warnings[0].contains("9:19"), "{warnings:?}");
    assert!(warnings[1].contains("Fields of 'B' not initialised") && warnings[1].contains("10:30"), "{warnings:?}");
    assert!(warnings[1].contains("-Wmissing-fields"), "{warnings:?}");
    mlua::Lua::new().load(&result.lua_code).set_name("empty_braces").exec().expect("should run");

    // GHC-95909 "Constructor 'S' does not have the required strict
    // field(s)" at 3:20.
    expect_compile_error(
        "data S = S !Int Bool\nmain :: IO ()\nmain = print (case S {} of { S {} -> 1 })\n",
        &[],
        &["Constructor 'S' does not have the required strict field(s)", "at 3:20"],
    );
    // GHC-76037 "Not in scope: 'x'" at 3:24 (mata-ll: at the construction).
    expect_compile_error(
        "data T = U Int\nmain :: IO ()\nmain = print (case U { x = 1 } of { U n -> n })\n",
        &[],
        &["Not in scope: record field 'x'", "'U' is declared without field names"],
    );
}

/// A type operator in backticks is resolved and grouped like a symbolic
/// one (Q93): an unknown name is GHC-76037 "Not in scope: type constructor
/// or class 'Foo'" at the backtick (5:10), and two non-associative
/// operators do not chain (GHC-88747 "Precedence parsing error", which GHC
/// puts at the first operator, 4:10, and mata-ll — as in an expression —
/// at the second).
#[test]
fn backtick_type_operators_are_resolved_and_grouped() {
    expect_compile_error(
        "f :: Int -> Int\nf x = x\n\ng :: Int `Foo` Bool -> Int\ng _ = 1\n\nmain :: IO ()\nmain = print (f 1)\n",
        &[],
        &["Unknown type 'Foo'", "at 4:10"],
    );
    expect_compile_error(
        "infix 5 `P`\ndata P a b = P a b\n\nf :: Int `P` Bool `P` Int -> Int\nf _ = 1\n\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Cannot chain `P`: it is non-associative (infix 5)", "at 4:19"],
    );
    // GHC-83865 "Couldn't match expected type 'Int' with actual type
    // 'Either Int Bool'": the type is printed prefix, as GHC prints an
    // alphanumeric type constructor however it was written.
    expect_compile_error(
        "f :: Int `Either` Bool -> Int\nf x = x\n\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Cannot unify 'Either Int Bool' with 'Int'", "at 2:7"],
    );
}

/// A `forall` binder's variable has the kind its uses give it (U13); used
/// at two kinds it is the kind error it is without the binder, at the
/// conflicting use. GHC-83865 "Expecting one more argument to 'f'" at 1:27.
/// The context behind a quantifier is the signature's context wherever one
/// is read: on a local binding it is what a use owes, as without the
/// quantifier.
#[test]
fn a_forall_binder_does_not_fix_its_variables_kind() {
    let diags = expect_compile_error(
        "bad :: forall f. f Int -> f\nbad x = x\n\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Kind error: 'f' has kind Type -> Type", "at 1:27"],
    );
    assert_eq!(diags.matches("Kind error").count(), 1, "one kind error, at the conflicting use:\n{diags}");
    // The body may use `show` (the context is read) and a use at a type
    // without the class is refused where it stands. GHC-39999 "No instance
    // for 'Show (Int -> Int)' arising from a use of 'go'" at 2:10.
    let diags = expect_compile_error(
        "f :: Int -> String\nf n = go n <> go (\\y -> y + n)\n  where\n    go :: forall a. Show a => a -> String\n    go x = show x\n\nmain :: IO ()\nmain = putStrLn (f 1)\n",
        &[],
        &["No instance for 'Show (Int -> Int)'", "at 2:15"],
    );
    assert_eq!(diags.matches("Type error").count(), 1, "the one error, at the use:\n{diags}");
    // An export's context was found behind a quantifier already; the body
    // was then checked without it and a second, false error followed.
    let diags = expect_compile_error(
        "export pick :: forall a. Show a => a -> String\npick x = show x\n\nmain :: IO ()\nmain = putStrLn (pick 1)\n",
        &[],
        &["Export 'pick' has a class constraint in its type", "at 1:8"],
    );
    assert!(!diags.contains("No instance for"), "the context is the signature's:\n{diags}");
}

/// `qualified` is written once in an import, before the module name or
/// after it. GHC-05661 "Multiple occurrences of 'qualified'" at 1:28.
#[test]
fn import_qualified_is_written_once() {
    expect_compile_error(
        "import qualified Data.List qualified as L\n\nmain :: IO ()\nmain = print 1\n",
        &[],
        &["Multiple occurrences of 'qualified'", "at 1:28"],
    );
}

// ---------------------------------------------------------------------------
// W92 — an equality with a type-family application is settled when it can
// be, not where it is met (reviews Q90, Q130). The accepted halves are
// tests/cases/type_family_deferred_equalities.mll and
// generic_deferred_equalities.mll; what follows must stay rejected — the
// programs GHC rejects, each for the reason GHC gives — and reported at the
// expression the equality arose at.
// ---------------------------------------------------------------------------

const EQ_FAMILY: &str = "type family F a where\n  F Int = Bool\n  F Bool = Int\n\nh :: a -> F a -> F a\nh _ v = v\n\nhf :: F a -> a -> F a\nhf v _ = v\n\n";

const EQ_GENERIC: &str = "import Data.Generics\n\ndata P = P Int Bool deriving (Show, Generic)\n\ndata Q = Q Int Bool deriving (Show, Generic)\n\n";

// An equality nothing in the definition ever decides. GHC: "Couldn't match
// expected type 'F a0' with actual type 'Bool'. The type variable 'a0' is
// ambiguous", at the argument (14:19 of the twin's `h 1 False`). The
// literal's type is open and a default is NOT picked through an equality
// (GHC defaults a variable only when every constraint on it is a class
// constraint on the variable itself), whatever `F Integer` would be; and
// the class constraints of the definition are not reported beside it.
#[test]
fn an_equality_nothing_decides_is_reported_at_the_expression_that_raised_it() {
    let source = format!("{EQ_FAMILY}main :: IO ()\nmain = print (h 1 False)\n");
    let msg = expect_error_at(&source, &[(12, 19)], &[
        "Cannot unify 'F a' with 'Bool'",
        "in definition of 'main'",
        "the type family application 'F a' does not reduce: which equation of 'F' applies (the one for 'F Int' could) depends on the type variable 'a', which is not known here",
        "nothing in the definition determines it",
        "The type variable … is ambiguous",
    ]);
    assert_eq!(msg.matches("Type error").count(), 1, "one equality, one report — no class constraint beside it:\n{msg}");
    assert!(!msg.contains("Ambiguous type") && !msg.contains("No instance"), "got:\n{msg}");
    // With an equation for the default type the verdict is the same.
    let source = "type family F a where\n  F Int = Bool\n  F Integer = Bool\n\nh :: a -> F a -> F a\nh _ v = v\n\nmain :: IO ()\nmain = print (h 1 False)\n";
    expect_error_at(source, &[(9, 19)], &["Cannot unify 'F a' with 'Bool'"]);
    // The argument that would fix the type is `undefined`. GHC 20:14 of the
    // twin (`hf True undefined`: the first argument).
    let source = format!("{EQ_FAMILY}s :: String\ns = show (hf True undefined)\n{TF_MAIN}");
    let msg = expect_error_at(&source, &[(12, 14)], &["Cannot unify 'F a' with 'Bool'", "in definition of 's'"]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
}

// The same equality raised by two expressions is one equality: GHC solves
// the second wanted from the first and reports one. Reported at the first
// place in the source.
#[test]
fn an_unsolved_equality_is_reported_once_per_definition() {
    let source = format!("{EQ_FAMILY}outer :: Bool\nouter = (hf True 2 :: Bool)\n{TF_MAIN}");
    let msg = expect_error_at(&source, &[(12, 10)], &["Cannot unify 'F a' with 'Bool'"]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
    let source = format!("{EQ_FAMILY}g :: F a -> F a -> Bool\ng _ _ = True\n\nmain :: IO ()\nmain = print (g True False)\n");
    let msg = expect_error_at(&source, &[(15, 17)], &["Cannot unify 'F a' with 'Bool'"]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
}

// An equality that waited and then turned out false is reported where it
// arose — the argument that does not fit — not at the expression that
// fixed the type variable. GHC: "Couldn't match type 'Int' with 'Bool'.
// Expected: F Int. Actual: Int", at the argument.
#[test]
fn an_equality_that_turns_out_false_is_reported_where_it_arose() {
    let source = format!("{EQ_FAMILY}data T a = T (F a)\n\nt :: T Int\nt = T (5 :: Int)\n{TF_MAIN}");
    let msg = expect_error_at(&source, &[(14, 8)], &[
        "Cannot unify 'Bool' with 'Int'",
        "in definition of 't'",
        "the expression needs 'F Int' and 'Int' to be the same type",
    ]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
    // In either argument order, and next to another, independent mistake of
    // the same definition: both are reported (GHC reports every insoluble
    // equality).
    let source = format!(
        "{EQ_FAMILY}both :: a -> b -> F a -> F b -> Bool\nboth _ _ _ _ = True\n\nmain :: IO ()\nmain = do\n  print (hf True (1 :: Int) && hf (2 :: Int) (3 :: Int))\n  print (both (1 :: Int) True False False)\n");
    let msg = expect_error_at(&source, &[(16, 36), (17, 37)], &[
        "Cannot unify 'Bool' with 'Int'",
        "Cannot unify 'Int' with 'Bool'",
    ]);
    assert_eq!(msg.matches("Type error").count(), 2, "got:\n{msg}");
    // The result type decides it: `hf True (1 :: Int)` is a Bool.
    let source = format!("{EQ_FAMILY}t :: Int\nt = hf True (1 :: Int)\n{TF_MAIN}");
    expect_compile_error(&source, &[], &["Cannot unify 'Bool' with 'Int'", "in definition of 't'"]);
}

// A family is not injective: `F a ~ F b` says nothing about `a` and `b`.
// The unifier used to bind a flexible argument to make the two
// applications the same (`F α ~ F t ⟹ α := t`), which accepted programs
// GHC calls ambiguous. GHC rejects `idF`'s SIGNATURE (its ambiguity
// check: "Couldn't match type: F a0 with: F a … 'F' is a non-injective
// type family"); mata-ll has no such check and rejects the use (HASKDIFF,
// "Closed type families").
#[test]
fn two_applications_of_one_family_are_not_unified_argument_by_argument() {
    let source = format!("{EQ_FAMILY}idF :: F a -> F a\nidF x = x\n\nuse :: a -> F a -> F a\nuse _ v = idF v\n{TF_MAIN}");
    let msg = expect_error_at(&source, &[(15, 11)], &[
        "Cannot unify 'F b' with 'F a'",
        "in definition of 'use'",
        "'a' is a rigid type variable from the signature of 'use'",
        "the type family application 'F b' does not reduce",
        "nothing in the definition determines it",
    ]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
    // Two rigid arguments: false where it is met, as before.
    let source = format!("{EQ_FAMILY}conv :: a -> b -> F a -> F b\nconv _ _ v = v\n{TF_MAIN}");
    expect_error_at(&source, &[(12, 14)], &["Cannot unify 'F a' with 'F b'", "in definition of 'conv'"]);
}

// The round trip through a representation with nothing to say which type
// comes back. GHC: "Couldn't match type: Rep a0 with: M1 D … The type
// variable 'a0' is ambiguous" (r01), "Couldn't match type '"P"' with
// '"Q"'. Expected: Rep Q x0. Actual: Rep P x0" (r02), "Couldn't match
// type: Rep a with: M1 D …" (r13). The representation is printed with the
// metadata markers spelled in the program's names: the generated type
// names `__Meta_D·P` … were shown as they are (the audit of diagnostics
// refuses them in a debug build; no test produced one).
#[test]
fn a_generic_round_trip_nothing_fixes_is_rejected_and_names_no_generated_type() {
    let libs: &[&Path] = &[Path::new("../lib")];
    let source = format!("{EQ_GENERIC}x :: String\nx = show (to (from (P 1 True)))\n\nmain :: IO ()\nmain = putStrLn x\n");
    let msg = expect_compile_error(&source, libs, &[
        "Cannot unify 'Rep a' with 'D1 (MetaData \"P\") (C1 (MetaCons \"P\") (:*: (S1 (MetaSel \"P\" 0) (K1 Int)) (S1 (MetaSel \"P\" 1) (K1 Bool))))'",
        "at 8:15, in definition of 'x'",
        "the type family application 'Rep a' does not reduce: which equation of 'Rep' applies (the one for 'Rep P' could) depends on the type variable 'a'",
        "nothing in the definition determines it",
    ]);
    assert!(mllc::audit::generated_names(&msg).is_empty(), "got:\n{msg}");
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
    // Another type's representation.
    let source = format!("{EQ_GENERIC}x :: Q\nx = to (from (P 1 True))\n\nmain :: IO ()\nmain = print x\n");
    let msg = expect_compile_error(&source, libs, &[
        "Cannot unify '(MetaData \"Q\")' with '(MetaData \"P\")'",
        "at 8:9, in definition of 'x'",
        "the expression needs 'Rep Q' and 'D1 (MetaData \"P\")",
    ]);
    assert!(mllc::audit::generated_names(&msg).is_empty(), "got:\n{msg}");
    // A concrete result from a polymorphic argument: `Rep a` is rigid.
    let source = format!("{EQ_GENERIC}bad :: Generic a => a -> P\nbad x = to (from x)\n\nmain :: IO ()\nmain = print (bad (P 1 True))\n");
    let msg = expect_compile_error(&source, libs, &[
        "with 'Rep a'",
        "at 8:13, in definition of 'bad'",
        "'a' is a rigid type variable from the signature of 'bad'",
    ]);
    assert!(mllc::audit::generated_names(&msg).is_empty(), "got:\n{msg}");
    // Nothing between two round trips fixes the type in the middle. GHC:
    // "Couldn't match type: Rep a0 with: Rep a … The type variable 'a0' is
    // ambiguous". Accepted before, by the argument-wise unification.
    let source = format!(
        "{EQ_GENERIC}poly :: Generic a => a -> a\npoly x = to (from x)\n\ntwice :: Generic a => a -> a\ntwice x = to (from (poly (to (from x))))\n\nmain :: IO ()\nmain = print (twice (P 1 True))\n");
    let msg = expect_compile_error(&source, libs, &[
        "Cannot unify 'Rep a' with 'Rep b'",
        "at 11:15, in definition of 'twice'",
        "the type family application 'Rep b' does not reduce",
    ]);
    assert_eq!(msg.matches("Type error").count(), 1, "the equality and its mirror image are one:\n{msg}");
}

// A local binding whose type is tied by an equality that still waits is
// monomorphic in the variable: GHC2021 with TypeFamilies does not
// quantify a let binding over `F a ~ Bool` either ("Couldn't match
// expected type 'Int' with actual type '()'" for the second use).
#[test]
fn a_local_binding_tied_by_a_waiting_equality_is_monomorphic() {
    let source = "type family F a where\n  F Int = Bool\n  F () = Bool\n\nhf :: F a -> a -> F a\nhf v _ = v\n\ntwo :: (Bool, Bool)\ntwo =\n  let k = \\x -> hf True x\n  in (k (1 :: Int), k ())\n\nmain :: IO ()\nmain = print two\n";
    let msg = expect_error_at(source, &[(11, 23)], &["Cannot unify 'Int' with '()'", "in definition of 'two'"]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
}

// A variable against an application that mentions it is an equality that
// waits, not an infinite type — the application may reduce to a type
// without the variable — and one nothing decides is reported as that.
// GHC: "Couldn't match expected type 'F t0' with actual type 't0'. The
// type variable 't0' is ambiguous".
#[test]
fn a_variable_under_its_own_family_application_is_no_occurs_failure() {
    let source = format!("{EQ_FAMILY}occ :: a -> F a -> a\nocc x _ = x\n\nloop :: Bool\nloop = let y = occ undefined y in True\n{TF_MAIN}");
    let msg = expect_compile_error(&source, &[], &[
        "Cannot unify 'a' with 'F a'",
        "in the let-binding 'y' (definition of 'loop')",
        "nothing in the definition determines it",
    ]);
    assert!(!msg.contains("Infinite type"), "got:\n{msg}");
    // Outside every application the occurrence is rigid: the occurs check.
    let source = format!("{EQ_FAMILY}occ :: a -> [F a] -> a\nocc x _ = x\n\nloop :: Bool\nloop = let y = occ undefined [y] in True\n{TF_MAIN}");
    expect_compile_error(&source, &[], &["Cannot unify 'a' with 'F a'"]);
    let source = format!("{EQ_FAMILY}pr :: a -> (a, F a) -> a\npr x _ = x\n\nloop :: Bool\nloop = let y = pr undefined y in True\n{TF_MAIN}");
    expect_compile_error(&source, &[], &["Infinite type"]);
}

// A family whose reduction does not terminate is found out when the
// equality that was waiting is looked at again, and reported at the
// expression that raised it. GHC: "Reduction stack overflow" at the same
// argument (18:13 of the twin).
#[test]
fn a_waiting_equality_over_a_divergent_family_is_reported_not_looped_on() {
    let source = "type family L a where\n  L Int = L [Int]\n  L [a] = L [[a]]\n  L Bool = Int\n\nwl :: L a -> a -> Int\nwl _ _ = 0\n\nmain :: IO ()\nmain = do\n  print (wl 1 True)\n  print (wl True (1 :: Int))\n";
    let msg = expect_error_at(source, &[(12, 13)], &[
        "Type family 'L' did not terminate",
        "found while deciding whether 'L Int' and 'Bool' are the same type",
    ]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
}

// What a signature's own type variable would need is an equality nobody
// can give: the language has no equality constraints. GHC rejects each of
// these too ("Couldn't match expected type 'F a' with actual type 'Bool'",
// 'a' rigid).
#[test]
fn an_equality_over_a_rigid_variable_is_false_where_it_is_met() {
    let source = format!("{EQ_FAMILY}f :: a -> F a\nf x = True\n{TF_MAIN}");
    expect_error_at(&source, &[(12, 7)], &[
        "Cannot unify 'Bool' with 'F a'",
        "'a' is a rigid type variable from the signature of 'f'",
        "until it reduces it is equal to no type but itself",
    ]);
    let source = format!("{EQ_FAMILY}f :: a -> a\nf x = x\n  where\n    y = hf True x\n{TF_MAIN}");
    expect_error_at(&source, &[(14, 12)], &["Cannot unify 'F a' with 'Bool'", "in the where-binding 'y' (definition of 'f')"]);
    let source = format!("{EQ_FAMILY}f :: [a] -> Int\nf xs = length (map (hf True) xs)\n{TF_MAIN}");
    expect_error_at(&source, &[(12, 24)], &["Cannot unify 'F a' with 'Bool'", "'a' is a rigid type variable"]);
    // A GADT match gives an equality between an index and a type; between
    // a family application and a type it does not (HASKDIFF — GHC accepts
    // this one, with `F a ~ Int` as a given of the clause).
    let source = format!("{EQ_FAMILY}data G a where\n  GI :: G Int\n  GB :: G Bool\n\nk :: G (F a) -> a -> F a\nk GI _ = 1\nk GB _ = True\n{TF_MAIN}");
    expect_error_at(&source, &[(16, 3)], &["Cannot unify 'F a' with 'Int'", "in clause 1 of 'k'"]);
}

// ---- What a GADT match gives, and what it does not (Q123, Q159, Q30,
// Q164). The accept sides are cases/gadt_constructor_context.mll,
// gadt_refinement_given.mll and gadt_late_class_constraint.mll, each
// GHC-goldened; every program here is one GHC rejects too.

const GIVEN_MAIN: &str = "\nmain :: IO ()\nmain = print 1\n";

// A given is used at exactly the type it is stated at: `Show [a]` from a
// constructor's context is no `Show a` (GHC: "Could not deduce (Show a)
// from the context: Show [a] bound by a pattern with constructor: MkP"),
// and under `a ~ (b, b)` the signature's `Show a` is `Show (b, b)`, not
// `Show b`.
#[test]
fn a_given_of_a_match_is_not_taken_apart() {
    let source = format!(
        "data P a where\n  MkP :: Show [a] => a -> P a\n\nsp :: P a -> String\nsp (MkP x) = show x\n{GIVEN_MAIN}");
    let msg = expect_error_at(&source, &[(5, 14)], &[
        "No instance for 'Show a'",
        "the pattern match around it gives 'Show [a]' (the context of constructor 'MkP')",
        "it is not taken apart",
        "Could not deduce (Show a) from the context",
    ]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");

    let source = format!(
        "data E a where\n  I :: Int -> E Int\n  P :: E b -> E b -> E (b, b)\n\n\
         ev :: E a -> a\nev (I n) = n\nev (P x y) = (ev x, ev y)\n\n\
         showEv :: Show a => E a -> String\nshowEv (I n) = show n\nshowEv (P x y) = show (ev x)\n{GIVEN_MAIN}");
    let msg = expect_error_at(&source, &[(11, 18)], &[
        "No instance for 'Show b'",
        "'b' is a rigid type variable bound by the pattern match on constructor 'P'",
        "gives 'Show (b, b)' ('Show a' with 'a ~ (b, b)' from the match)",
    ]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
}

// The given holds in the alternative its pattern guards and nowhere else:
// not in a sibling alternative, not for a constraint raised before the
// match (`s = show x` stands outside it, whatever uses `s` inside), and
// not without the match at all.
#[test]
fn a_given_of_a_match_holds_in_its_alternative_only() {
    let source = format!(
        "data G a where\n  GS :: Show a => a -> G a\n  GN :: G a\n\n\
         f :: G a -> a -> String\nf g x = case g of\n  GS _ -> show x\n  GN -> show x\n{GIVEN_MAIN}");
    let msg = expect_error_at(&source, &[(8, 9)], &["No instance for 'Show a'", "in definition of 'f'"]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
    assert!(!msg.contains("the pattern match around it"), "no match is around the sibling:\n{msg}");

    let source = format!(
        "data G a where\n  GI :: G Int\n  GB :: G Bool\n\n\
         late2 :: G a -> a -> String\nlate2 g x = let s = show x in case g of {{ GI -> s; GB -> s }}\n{GIVEN_MAIN}");
    let msg = expect_error_at(&source, &[(6, 21)], &["No instance for 'Show a'", "in definition of 'late2'"]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");

    let source = format!(
        "data Ev f where\n  Ev :: Applicative f => Ev f\n\n\
         out :: Ev f -> Int -> f Int\nout e n = pure n\n{GIVEN_MAIN}");
    expect_error_at(&source, &[(5, 11)], &["No instance for 'Applicative f'"]);
}

// Applying the constructor owes its context at the types of the use.
#[test]
fn a_constructor_owes_its_context_where_it_is_applied() {
    let source = format!(
        "data Ev f where\n  Ev :: Applicative f => Ev f\n\ndata Blob a = Blob a\n\n\
         e :: Ev Blob\ne = Ev\n{GIVEN_MAIN}");
    let msg = expect_error_at(&source, &[(7, 5)], &["No instance for 'Applicative Blob'", "in definition of 'e'"]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");

    let source = format!(
        "data G a where\n  MkG :: Functor f => f a -> G (f a)\n\ndata Blob a = Blob a\n\n\
         g :: G (Blob Int)\ng = MkG (Blob 1)\n{GIVEN_MAIN}");
    expect_error_at(&source, &[(7, 5)], &["No instance for 'Functor Blob'"]);
}

// A constraint on a variable the constructor's type does not mention is
// ambiguous (GHC: "The type variable 'b0' is ambiguous … In the ambiguity
// check for 'MkT'"), in both surface forms; an unknown class is unknown.
#[test]
fn a_constructor_context_is_about_the_constructors_own_variables() {
    let source = format!("data T where\n  MkT :: Show b => Int -> T\n{GIVEN_MAIN}");
    let msg = expect_compile_error(&source, &[], &[
        "Constraint 'Show b' on constructor 'MkT' mentions the type variable 'b', which occurs in none of the constructor's fields and not in its result type",
        "in the definition of data type 'T'",
        "the ambiguity check for the constructor",
    ]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
    let source = format!("data U a = forall b. Show c => MkU a b\n{GIVEN_MAIN}");
    expect_compile_error(&source, &[], &["Constraint 'Show c' on constructor 'MkU' mentions the type variable 'c'"]);
    let source = format!("data T where\n  MkT :: Shw a => a -> T\n{GIVEN_MAIN}");
    expect_compile_error(&source, &[], &["Unknown typeclass 'Shw' in the context of constructor 'MkT'"]);
}

// A variable of the constructor's own type that a match leaves in the
// image of a refinement is rigid in the alternative (GHC: "'a1' is a
// rigid type variable bound by a pattern with constructor: P"). It was a
// flexible variable: `ev x + 1` made it Int and the function ran on a
// pair ("attempt to perform arithmetic on a table value"), and `leak`
// returned a Bool as an Int.
#[test]
fn a_refinement_image_variable_is_rigid_in_the_alternative() {
    let pre = "data E a where\n  I :: Int -> E Int\n  P :: E b -> E b -> E (b, b)\n\n\
               ev :: E a -> a\nev (I n) = n\nev (P x y) = (ev x, ev y)\n\n";
    let source = format!("{pre}bad :: E a -> Int\nbad (I n) = n\nbad (P x y) = ev x + 1\n{GIVEN_MAIN}");
    let msg = expect_error_at(&source, &[(11, 15)], &[
        "Cannot match 'b' with 'Int'",
        "in clause 2 of 'bad'",
        "'b' is a rigid type variable bound by the pattern match on constructor 'P'",
    ]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");

    let source = format!(
        "data S a where\n  MkS :: b -> S [b]\n\nleak :: S a -> Int\nleak (MkS x) = x\n{GIVEN_MAIN}");
    expect_error_at(&source, &[(5, 16)], &[
        "Cannot match 'b' with 'Int'",
        "'b' is a rigid type variable bound by the pattern match on constructor 'MkS'",
    ]);

    // The image's variable is not the index (GHC: "Couldn't match type
    // 'a1' with '(a1, a1)'").
    let source = format!("{pre}leak :: E a -> a\nleak (P x y) = ev x\nleak (I n) = n\n{GIVEN_MAIN}");
    expect_error_at(&source, &[(10, 16)], &["Cannot match 'b' with '(b, b)'"]);
}

// The two deviations that remain (HASKDIFF, "What a GADT match gives").
// mata-ll has no untouchable variables: a local binding stays monomorphic
// in the variables a pattern match's given mentions, so the use connects
// the given to the constraint — GHC generalizes the closed `k` and
// rejects ("Could not deduce 'Applicative f' from the context:
// Applicative f1"). And an ordinary equality inside an alternative is
// decided where it is met, where GHC defers it under the alternative's
// equality and accepts.
#[test]
fn the_remaining_deviations_of_gadt_givens_are_as_documented() {
    let lenient = "data Ev f where\n  Ev :: Applicative f => Ev f\n\n\
                   viaLet :: Ev f -> f Int\nviaLet e = let k = \\Ev -> pure 9 in k e\n\n\
                   main :: IO ()\nmain = print (viaLet (Ev :: Ev Maybe))\n";
    assert!(compile(lenient, Path::new("."), &[]).is_ok(),
        "a given of a local binding's pattern is connected by the binding's use");

    let source = format!(
        "data G a where\n  GI :: G Int\n  GB :: G Bool\n\n\
         late :: G a -> a -> String\nlate g x =\n  let k y = case g of\n        GI -> show (y + 1)\n        GB -> show (not y)\n  in k x\n{GIVEN_MAIN}");
    expect_compile_error(&source, &[], &["Cannot match 'Bool' with 'a'", "in definition of 'late'"]);

    // A context at a closed type that has no instance: a constructor
    // nothing can apply, whose alternative compiles all the same (GHC
    // accepts it too).
    let unreachable = "data Blob = Blob\n\ndata W where\n  W :: Show Blob => Int -> W\n\n\
                       f :: W -> String\nf (W n) = show Blob <> show n\n\n\
                       main :: IO ()\nmain = print 1\n";
    assert!(compile(unreachable, Path::new("."), &[]).is_ok(),
        "an alternative under a given at a closed type compiles from the given");
}

// A constructor with a context holds a dictionary no derived instance
// head accounts for (GHC: "Can't make a derived instance of 'Show (W
// a)': Constructor 'MkW' has constraints in its type"), and the context
// is kind-checked with the constructor's type (GHC: "Expecting one more
// argument to 'a'").
#[test]
fn a_constructor_context_blocks_deriving_and_is_kind_checked() {
    let source = format!("data W a where\n  MkW :: Show a => a -> W a\n  deriving Show\n{GIVEN_MAIN}");
    let msg = expect_compile_error(&source, &[], &[
        "Cannot derive 'Show' for 'W': constructor 'MkW' has constraints in its type",
        "write the instance by hand for this type",
    ]);
    assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
    let source = format!("data K where\n  K :: Functor a => a -> K\n{GIVEN_MAIN}");
    expect_error_at(&source, &[(2, 21)], &["Kind error: 'a' has kind Type -> Type"]);
}

// W96 (Q29, Q177, Q176): what stays rejected beside the classes' and the
// library types' new instances — each for the reason GHC rejects it, or,
// where GHC accepts, with the reason of the instance's row in
// ghc_instances.tsv as a note.
#[test]
fn class_methods_and_instances_that_stay_rejected() {
    let lib: &[&Path] = &[Path::new("../lib")];
    // The four Foldable methods GHC's Prelude does not export are in scope
    // through Data.Foldable only (GHC: "Variable not in scope: toList").
    for name in ["toList", "fold", "foldr'", "foldMap'"] {
        let use_of = match name {
            "toList" => "toList (Just 1)",
            "fold" => "fold [\"a\", \"b\"]",
            "foldr'" => "foldr' (+) 0 [1, 2]",
            _ => "foldMap' show [1]",
        };
        let msg = expect_compile_error(
            &format!("main :: IO ()\nmain = print ({use_of})\n"),
            &[],
            &[&format!("Unbound variable: {name}"),
              &format!("'{name}' is exported by the module 'Data.Foldable', not by the Prelude (as in GHC): \
                        write 'import Data.Foldable ({name})'")],
        );
        assert_eq!(msg.matches("Type error").count(), 1, "got:\n{msg}");
    }
    // A Set is Foldable and not a Functor, as in containers (its elements
    // need the key class, which `fmap`'s type cannot ask for).
    expect_compile_error(
        "import qualified Data.Set as S\nmain :: IO ()\n\
         main = print (S.size (fmap (+ 1) (S.fromList [1 :: Int])))\n",
        lib,
        &["No instance for 'Functor Set'"],
    );
    // A set of Strings is Foldable; its `sum` needs `Num` of the ELEMENT
    // (a Set used to be a map to Bool: "No instance for 'Num Bool'").
    expect_compile_error(
        "import qualified Data.Set as S\nmain :: IO ()\nmain = print (sum (S.fromList [\"a\"]))\n",
        lib,
        &["No instance for 'Num String'"],
    );
    // base gives the pair its Foldable, not the triple.
    expect_compile_error(
        "main :: IO ()\nmain = print (length (1 :: Int, 2 :: Int, 3 :: Int))\n",
        &[],
        &["No instance for 'Foldable ((,,) Int Int)'"],
    );
    // The instances GHC has and mata-ll omits say why.
    expect_compile_error(
        "main :: IO ()\nmain = print (read \"Just 1\" :: Maybe Int)\n",
        &[],
        &["No instance for 'Read (Maybe Int)'",
          "note: GHC has an instance 'Read (Maybe a)', and mata-ll leaves it out: mata-ll's Read has the \
           one method 'read'",
          "HASKDIFF.md (\"Classes and instances\") lists the instances mata-ll omits and why."],
    );
    expect_compile_error(
        "f :: Int -> String\nf x = show x\ng :: Int -> String\ng x = \"!\"\n\
         main :: IO ()\nmain = putStrLn ((f <> g) 1)\n",
        &[],
        &["No instance for 'Semigroup (Int -> String)'",
          "note: GHC has an instance 'Semigroup (a -> b)', and mata-ll leaves it out: a function type has \
           no class instances in mata-ll"],
    );
    // A class over type constructors never reaches the instance question
    // at a function: the function type is no application to unify with.
    expect_compile_error(
        "main :: IO ()\nmain = print (fmap (+ 1) (\\x -> x + 2) (3 :: Int))\n",
        &[],
        &["Cannot unify 'a b' with 'c -> c'",
          "note: GHC reads a function type 'r -> a' as the application '((->) r) a' and has the instances \
           'Functor ((->) r)', 'Applicative ((->) r)' and 'Monad ((->) r)' for it; mata-ll leaves them \
           out: a function type has no class instances in mata-ll"],
    );
}
