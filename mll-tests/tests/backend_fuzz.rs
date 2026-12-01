//! Backend fuzzing with TYPE-CORRECT programs — the "open infra work" the
//! parser fuzzer's header used to name. Where parser_fuzz throws mostly
//! ill-typed text at the front end (1 in ~25 inputs reaches the pipeline),
//! every program here compiles by construction, so every input exercises
//! the typechecker, mono, demand analysis, codegen, and the optimizer.
//!
//! The oracle is a strict Rust reference evaluator over the generator's own
//! typed AST. The generated fragment is TOTAL — exhaustive cases only,
//! `div`/`mod` divisors are positive literals, `head`/`maximum`/`minimum`
//! only ever see a syntactic cons — so strict evaluation computes the same
//! values lazy GHC semantics would, and the expected stdout is
//! byte-comparable. `show` rendering follows GHC's showsPrec (negative and
//! constructor arguments parenthesized at precedence 11), which mata-ll's
//! show is byte-oracled against. What a total fragment cannot see — a
//! skipped force, a missed bottom — is covered by compiling every second
//! program through compile_with_whnf_refutation: the WHNF claim checkers
//! (see runtime.lua) then run over machine-generated shapes no hand-written
//! corpus carries.
//!
//! The generator leans into the shapes that historically broke: point-free
//! definitions, definitions with fewer patterns than arrows (eta padding),
//! builtins and the polymorphic scaffold used at function-typed
//! instantiations (arity widening), first-class ($) and (.), higher-order
//! prelude generics, and nested constructor patterns. The grown fragment
//! adds the A14-A20 surface: String (opaque, `<>`/`show`/`mconcat`, GHC
//! escape rendering), arbitrary-precision Integer (multi-limb literals,
//! floor div/mod, kept inside an i128 headroom budget so the reference
//! stays exact), Ordering, structural Eq/Ord operators and
//! sort/elem/max/min/compare at every fun-free type, HashMap operations
//! through both the scalar and the encoded-structural key paths (iteration
//! is Ord-sorted, so it is deterministic; maps are first-class values —
//! let-bound bases derived from and read again AFTER later inserts and
//! deletes, so held old versions and forked futures are probed, not just
//! inline build-observe chains), generated top-level helpers
//! (guard chains, where-binds, eta-padded definitions, and a polymorphic
//! where-bind instantiated at several types — the A19 generalization), and
//! do-blocks with `let` statements and pattern binds through `return`.
//! `Number` (GHC's Double) joins with the shapes that leaked Lua's integer
//! subtype into it: integer-syntax literals (small, `-0`, 2^53+1, 2^62,
//! 3037000500 — whose square passes 2^63), `fromIntegral` of an Int, `/`,
//! `^`, products of big literals, `negate`/`abs`/`signum`, `sum`, Number
//! map keys read back through hmKeys/hmToList, and GHC's `show` layout for
//! doubles. `fromIntegral` of an Integer — a multi-limb value as often as
//! not — is oracled against Rust's correctly rounded `i128 as f64`, the
//! same nearest-even conversion as GHC's integerToDouble, so the runtime's
//! Integer -> double path (which once rounded twice past 2^72) has a
//! standing probe beside the hand corpus. The fragment never reaches an infinity or a NaN: every Number
//! production bounds its magnitude (products and powers take literal
//! operands, division takes a nonzero literal divisor), so IEEE arithmetic
//! in the strict reference is bit-identical to the host's — the one
//! exception is the operand of a rounding to Int, which may be a literal
//! past 2^63 or the quotient `1 / 0`, `(-1) / 0`, `0 / 0`: the rounding
//! consumes it (GHC's value modulo 2^64, 0 for a non-finite operand —
//! N12), so no Number arithmetic or `show` ever sees it. The Enum
//! ranges at Int and Integer (`take k [a .. c]`, `take k [a, b .. c]`, a
//! third of them with a zero step) are oracled against base's own
//! `eftInt`/`efdtInt`/`enumDeltaToInteger`, so the direction rule
//! (upward iff `b >= a`) has a standing probe beside the hand corpus; a
//! third of the Int ranges put operands within three of maxBound/minBound
//! (N11), so the equality exit at a bound and the `y - delta` guard
//! (including a wrapping delta) are probed too.
//! At Int, `negate`/`abs`/`signum`, `div`/`mod` by a negative literal and
//! `truncate`/`ceiling`/`floor`/`round` of a Number literal are the shapes
//! that compute a -0.0 Int on a doubles-only host (N9); the batch itself
//! runs in-process under mlua's Lua 5.4, whose Int is the integer subtype,
//! so here they oracle the wrapping negate, the floor division's sign rule
//! and GHC's half-to-even `round` — the sign-of-zero half is pinned by the
//! corpus case `int_sign_of_zero` under lua-compat.sh on LuaJIT.
//! `read (show e) :: T` at every scalar type (Int, Integer, Number, Bool,
//! String — negative numbers, exponent-form doubles, escaped strings) is
//! the identity on the reference side and runs mata-ll's `show` and its
//! Text.Read.Lex reader on the other, so the two grammars are held
//! together on machine-generated values.
//!
//! `sort` and `sortBy` are oracled against a port of base 4.22's own
//! algorithm (GHC 9.14.1's `Data.OldList.sortBy`: run detection, the
//! `reduce_once` grouping, the three- and four-way merges), not against a
//! library sort: a mergesort's permutation is independent of the algorithm
//! only for a total order, and the probe's comparators are not one — a
//! flipped `compare`, `if a < b then GT else LT`, `if a == b then GT else
//! compare a b`, the constants `\_ _ -> GT`/`LT`/`EQ` over generated lists
//! at every showable type, and `sort`/`sortBy compare` over `Number`
//! lists carrying `0 / 0`. The NaN never leaves the sort: the list is a
//! literal built for the probe and the sorted result is printed, so the
//! no-NaN budget of every other Number production stands (GHC's `compare`
//! at Double says GT of a NaN, `>` says False, and `show` prints `NaN`;
//! the reference does the same). The max/min probe is built the same
//! way: `maximum`/`minimum` over a literal `Number` list and `max`/`min`
//! of two atoms, with `0 / 0`, `0.0` and `-0.0` among the atoms, printed
//! directly — oracled against GHC's definitions spelled out (`max x y =
//! if x <= y then y else x`, `maximum = foldl1' max`), where a NaN fails
//! the `<=` and the tie side decides which zero comes back.
//!
//! `scanl`/`scanl1` (the running fold, at the element types whose growth
//! the fold's own budget already bounds: Int wraps, Number multiplies by
//! literals only, String appends), `intersperse` and `span`/`break` (at a
//! `([t], [t])` pair type, under a pinned predicate) are oracled on their
//! VALUES over the fragment's finite lists — their laziness on partial
//! and infinite lists is the corpus case `list_definitions_laziness`'s
//! job, since the strict reference cannot see a demand.
//!
//! Everything is deterministic and offline: each program derives from
//! (BATCH_SEED, index) through SplitMix64, so any failure reproduces by
//! seed alone, and the failure message carries the source and both outputs.

use std::path::Path;
use std::rc::Rc;

/// SplitMix64 — same tiny deterministic RNG as parser_fuzz.rs.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, num: u64, den: u64) -> bool {
        self.next() % den < num
    }
}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Ty {
    Int,
    Integer,
    /// `Number` — GHC's Double. An IEEE double on every host, never Lua's
    /// integer subtype (the invariant this vocabulary probes).
    Number,
    Bool,
    Str,
    Ordering,
    List(Box<Ty>),
    Pair(Box<Ty>, Box<Ty>),
    Maybe(Box<Ty>),
    Fun(Box<Ty>, Box<Ty>),
    /// `HashMap k v` — a first-class map VALUE (not just the inline
    /// composites): let-bound, passed, and read at several derivation
    /// depths, so generated programs hold OLD versions of a map across
    /// later inserts/deletes and read them back. Never produced by
    /// `gen_ty` (maps have no Show/Eq/Ord in the fragment); only the hm
    /// sites construct it.
    Hm(Box<Ty>, Box<Ty>),
}

impl Ty {
    fn list(t: Ty) -> Ty {
        Ty::List(Box::new(t))
    }
    fn hm(k: Ty, v: Ty) -> Ty {
        Ty::Hm(Box::new(k), Box::new(v))
    }
    fn pair(a: Ty, b: Ty) -> Ty {
        Ty::Pair(Box::new(a), Box::new(b))
    }
    fn fun(a: Ty, b: Ty) -> Ty {
        Ty::Fun(Box::new(a), Box::new(b))
    }
    /// Rendered .mll type (fully parenthesized where nesting could bind).
    fn render(&self) -> String {
        match self {
            Ty::Int => "Int".into(),
            Ty::Integer => "Integer".into(),
            Ty::Number => "Number".into(),
            Ty::Bool => "Bool".into(),
            Ty::Str => "String".into(),
            Ty::Ordering => "Ordering".into(),
            Ty::List(t) => format!("[{}]", t.render()),
            Ty::Pair(a, b) => format!("({}, {})", a.render(), b.render()),
            Ty::Maybe(t) => format!("(Maybe {})", t.render()),
            Ty::Fun(a, b) => format!("({} -> {})", a.render(), b.render()),
            Ty::Hm(k, v) => format!("(HashMap {} {})", k.render(), v.render()),
        }
    }
    /// Is a value of this type printable (has a derived Show the reference
    /// renderer also implements)? Functions are not. Every fun-free type
    /// in the fragment is also Eq/Ord-comparable (structurally where not
    /// scalar), so this doubles as the comparability gate.
    fn showable(&self) -> bool {
        match self {
            Ty::Int | Ty::Integer | Ty::Number | Ty::Bool | Ty::Str | Ty::Ordering => true,
            Ty::List(t) | Ty::Maybe(t) => t.showable(),
            Ty::Pair(a, b) => a.showable() && b.showable(),
            Ty::Fun(..) | Ty::Hm(..) => false,
        }
    }
    /// May this type key a HashMap? Scalars Int/Bool/String take the
    /// direct table-index path, Number the same store under the Number
    /// flavor (keys come back as doubles); list/pair/Maybe composites take
    /// the A17 encoded-entry path. Integer has no Hashable instance (a limb
    /// table is not a scalar — the typechecker rejects it), and Ordering none.
    fn keyable(&self) -> bool {
        match self {
            Ty::Int | Ty::Number | Ty::Bool | Ty::Str => true,
            Ty::List(t) | Ty::Maybe(t) => t.keyable(),
            Ty::Pair(a, b) => a.keyable() && b.keyable(),
            Ty::Integer | Ty::Ordering | Ty::Fun(..) | Ty::Hm(..) => false,
        }
    }
}

/// A random type for a value position. `depth` bounds nesting; function
/// types appear only where `fun_ok` (printed positions exclude them).
fn gen_ty(r: &mut Rng, depth: usize, fun_ok: bool) -> Ty {
    if depth == 0 {
        return match r.below(14) {
            0..=3 => Ty::Int,
            4 | 5 => Ty::Bool,
            6 | 7 => Ty::Str,
            8 | 9 => Ty::Integer,
            10 => Ty::Ordering,
            11 | 12 => Ty::Number,
            _ => Ty::Int,
        };
    }
    match r.below(if fun_ok { 13 } else { 11 }) {
        0 | 1 => Ty::Int,
        2 => Ty::Integer,
        3 => Ty::Bool,
        4 => Ty::Str,
        5 => Ty::Ordering,
        6 => Ty::Number,
        7 | 8 => Ty::list(gen_ty(r, depth - 1, false)),
        9 => Ty::pair(gen_ty(r, depth - 1, false), gen_ty(r, depth - 1, false)),
        10 => Ty::Maybe(Box::new(gen_ty(r, depth - 1, false))),
        _ => Ty::fun(gen_ty(r, depth - 1, false), gen_ty(r, depth - 1, fun_ok)),
    }
}

/// A random STRUCTURAL HashMap key type: a list, pair or Maybe of key
/// types — the shapes the encoded store serves, whose encoding forces the
/// key's components (the versioned-key probe leans on these).
fn gen_structural_key_ty(r: &mut Rng) -> Ty {
    match r.below(3) {
        0 => Ty::list(gen_key_ty(r, 1)),
        1 => Ty::pair(gen_key_ty(r, 1), gen_key_ty(r, 1)),
        _ => Ty::Maybe(Box::new(gen_key_ty(r, 1))),
    }
}

/// A random HashMap KEY type (see Ty::keyable).
fn gen_key_ty(r: &mut Rng, depth: usize) -> Ty {
    if depth == 0 || r.chance(1, 2) {
        return match r.below(5) {
            0 | 1 => Ty::Int,
            2 => Ty::Bool,
            3 => Ty::Number,
            _ => Ty::Str,
        };
    }
    match r.below(3) {
        0 => Ty::list(gen_key_ty(r, depth - 1)),
        1 => Ty::pair(gen_key_ty(r, depth - 1), gen_key_ty(r, depth - 1)),
        _ => Ty::Maybe(Box::new(gen_key_ty(r, depth - 1))),
    }
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Bin {
    Add,
    Sub,
    Mul,
    /// `/` — Number only, with a nonzero LITERAL divisor (no infinity, no
    /// NaN in the fragment).
    Div,
    Eq,
    Ne,
    Lt,
    Le,
    And,
    Or,
}

/// Prelude / scaffold functions the generator may call. Each entry is a
/// distinct backend path; the polymorphic ones are instantiated at concrete
/// types when selected, so the program stays annotated and well-typed.
#[derive(Clone, Debug, PartialEq)]
enum P {
    Map,
    Filter,
    Foldr,
    Foldl,
    Take,
    Drop,
    Reverse,
    Length,
    Sum,  // sum :: [Int] -> Int instantiation
    SumI, // sum :: [Integer] -> Integer (separate so eval stays typed)
    Null,
    ZipWith,
    /// `scanl f z xs` / `scanl1 f xs`: the running left fold, seed first.
    Scanl,
    Scanl1,
    /// `intersperse sep xs` (Data.List; the scaffold imports it).
    Intersperse,
    /// `span p xs` / `break p xs`: the longest prefix deciding `p` one
    /// way, paired with the rest of the list.
    Span,
    Break,
    Fst,
    Snd,
    Head, // only ever applied to a syntactic cons (nonempty evidence)
    Seq,
    Id,
    Const,
    Flip,
    Twice,     // scaffold: fuzzTwice f x = f (f x)
    CompApp,   // ((f . g) x) — the composition emission
    DollarApp, // (f $ x)
    // --- structural Eq/Ord surface (A16) ---
    Sort,
    /// `sortBy` under a generated comparator, lawful or not (see the
    /// module header); only ever saturated, from the sort probe.
    SortBy,
    Elem,
    MaxP,
    MinP,
    Cmp,
    Maximum, // only ever applied to a syntactic cons
    Minimum, // likewise
    // --- String (opaque; <>/show/mconcat) ---
    ShowP,
    Append, // (<>) — rendered infix
    Mconcat,
    // --- Integer ---
    ToInteger,
    NegateI,
    AbsI,
    Even,
    Odd,
    // --- Int: the shapes that compute a -0.0 Int on a doubles-only host
    // (negate of a zero, the sign-dependent `signum`/`abs`, and the
    // Number -> Int roundings of a small negative; the floor division of
    // zero by a negative literal lives in DivMod) ---
    NegateInt,
    AbsInt,
    SignumInt,
    Truncate, // truncate/ceiling/floor/round :: Number -> Int, LITERAL operand
    Ceiling,
    Floor,
    Round,
    // --- Number (GHC's Double) ---
    SumN,          // sum :: [Number] -> Number
    NegateN,
    AbsN,
    SignumN,
    FromIntegralN, // fromIntegral :: Int -> Number (always pinned)
    FromIntegralIN, // fromIntegral :: Integer -> Number (always pinned)
    PowN,          // (x ^ n) — rendered infix; literal base, exponent 0..3
    // --- HashMap (A17/A20); maps are first-class Ty::Hm values (never in
    // a printed position — the map value needs no Show), observed through
    // the Ord-sorted iteration ops and lookup/member/size ---
    HmToList,
    HmKeys,
    HmValues,
    HmSize,
    HmLookup,
    HmMember,
    HmDelete,
    HmInsert,
    HmFromList,
    HmEmpty,
    /// `(++)` — rendered infix; list concatenation (Semigroup `<>` is
    /// String-only in mata-ll, the documented deviation).
    AppendList,
}

#[derive(Clone, Debug)]
enum Expr {
    IntLit(i64),
    IntegerLit(i128),
    /// A Number literal: its source spelling (integer syntax — `9007199254740993`,
    /// `-0` — or decimal/exponent syntax) and the double it denotes (GHC's
    /// `fromInteger`/`fromRational` at Double: the nearest double, so the
    /// spelling and the value can differ past 2^53).
    NumLit { text: &'static str, value: f64 },
    BoolLit(bool),
    StrLit(String),
    OrdLit(std::cmp::Ordering),
    Var(String),
    Not(Box<Expr>),
    Bin(Bin, Box<Expr>, Box<Expr>),
    /// `div`/`mod` with a NONZERO LITERAL divisor (totality): positive at
    /// Integer, either sign at Int, never -1 (GHC raises an overflow
    /// exception for `minBound `div` (-1)` where Lua's `//` wraps). Works
    /// at Int and Integer; the evaluator dispatches on the operand value.
    DivMod(bool, Box<Expr>, i64),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    ListLit(Vec<Expr>),
    Cons(Box<Expr>, Box<Expr>),
    MkPair(Box<Expr>, Box<Expr>),
    Nothing,
    Just(Box<Expr>),
    Lam(Vec<String>, Box<Expr>),
    App(Box<Expr>, Vec<Expr>),
    Let(String, Box<Expr>, Box<Expr>),
    CaseList {
        scrut: Box<Expr>,
        nil_arm: Box<Expr>,
        hd: String,
        tl: String,
        cons_arm: Box<Expr>,
    },
    CaseMaybe {
        scrut: Box<Expr>,
        nothing_arm: Box<Expr>,
        var: String,
        just_arm: Box<Expr>,
    },
    CasePair {
        scrut: Box<Expr>,
        a: String,
        b: String,
        arm: Box<Expr>,
    },
    Call(P, Vec<Expr>),
    /// `take K [a .. c]` / `take K [a, b .. c]` at Int or Integer — the
    /// Enum range methods, under a literal take budget because the stepped
    /// form is infinite at a zero step. The probe is GHC.Enum's direction
    /// rule (the walk is upward iff `b >= a`, so a zero step walks upward:
    /// infinitely many `a` when `a <= c`, `[]` otherwise) and the limit
    /// shapes below, between and beyond the first pair. The operands are
    /// atoms, and in a third of the Int ranges some lie within three of
    /// maxBound/minBound (N11): base's `eftInt` stops on equality before
    /// the increment and `efdtInt` against `y - delta`, so a range that
    /// reaches a bound ends there, and a stepped range whose delta wraps
    /// (`[minBound, maxBound .. maxBound]`) is whatever that wrapping
    /// arithmetic yields — the reference computes it the same way.
    Range { from: Box<Expr>, then: Option<Box<Expr>>, to: Box<Expr>, budget: usize },
    /// A bare reference to a prelude/scaffold function used first-class
    /// (`map`, `const`, `($)`, …) — the arity-widening and adapters path.
    FunRef(P),
    /// `(e :: T)` — pins a type the surrounding text does not determine.
    /// Generated in every DEAD or non-flowing position (`length []`, a
    /// lambda handed to an applier, `seq`'s first operand, a discarded
    /// `const` argument, a case scrutinee, `show`'s and `compare`'s
    /// operands, the key side of hmValues): without the pin such programs
    /// are genuinely ambiguous and both mata-ll and GHC reject them
    /// (found by batch index 1264, the first generator bug the compiler
    /// caught rather than the other way around).
    Annot(Box<Expr>, Ty),
    /// `(read (show e) :: T)` at a scalar `T`: the round trip through
    /// mata-ll's `show` and `read`, which GHC's Read laws make the identity
    /// — so the reference evaluates `e` alone, and the generated side has
    /// to lex what its own `show` printed (a negative number, an
    /// exponent-form double, a string with escapes).
    ReadShow(Box<Expr>, Ty),
}

fn b(e: Expr) -> Box<Expr> {
    Box::new(e)
}

// ---------------------------------------------------------------------------
// Rendering (fully parenthesized: the printed program parses exactly as the
// AST is shaped, so the reference evaluator and the compiled program agree
// by construction; the paren flood is itself an optimizer stressor)
// ---------------------------------------------------------------------------

fn ord_name(o: std::cmp::Ordering) -> &'static str {
    match o {
        std::cmp::Ordering::Less => "LT",
        std::cmp::Ordering::Equal => "EQ",
        std::cmp::Ordering::Greater => "GT",
    }
}

/// The escaping shared by the .mll string literal and GHC's `show` for the
/// characters the generator (and `show` itself) can produce: printable
/// ASCII plus `\n`/`\t`. The full GHC table (control names, `\&`
/// disambiguation) is byte-oracled by the hand corpus; the fragment stays
/// inside the subset where literal syntax and show output coincide.
fn escape_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn render(e: &Expr) -> String {
    match e {
        Expr::IntLit(n) => {
            if *n < 0 {
                format!("({})", n)
            } else {
                n.to_string()
            }
        }
        Expr::IntegerLit(n) => {
            if *n < 0 {
                format!("({})", n)
            } else {
                n.to_string()
            }
        }
        Expr::NumLit { text, .. } => {
            if text.starts_with('-') {
                format!("({})", text)
            } else {
                text.to_string()
            }
        }
        Expr::BoolLit(v) => if *v { "True" } else { "False" }.into(),
        Expr::StrLit(s) => escape_str(s),
        Expr::OrdLit(o) => ord_name(*o).into(),
        Expr::Var(v) => v.clone(),
        Expr::Not(x) => format!("(not {})", render(x)),
        Expr::Bin(op, l, r) => {
            let o = match op {
                Bin::Add => "+",
                Bin::Sub => "-",
                Bin::Mul => "*",
                Bin::Div => "/",
                Bin::Eq => "==",
                Bin::Ne => "/=",
                Bin::Lt => "<",
                Bin::Le => "<=",
                Bin::And => "&&",
                Bin::Or => "||",
            };
            format!("({} {} {})", render(l), o, render(r))
        }
        Expr::DivMod(is_div, l, d) => format!(
            "({} `{}` {})",
            render(l),
            if *is_div { "div" } else { "mod" },
            if *d < 0 { format!("({})", d) } else { d.to_string() }
        ),
        Expr::If(c, t, f) => format!(
            "(if {} then {} else {})",
            render(c),
            render(t),
            render(f)
        ),
        Expr::ListLit(xs) => format!(
            "[{}]",
            xs.iter().map(render).collect::<Vec<_>>().join(", ")
        ),
        Expr::Cons(h, t) => format!("({} : {})", render(h), render(t)),
        Expr::MkPair(a, x) => format!("({}, {})", render(a), render(x)),
        Expr::Nothing => "Nothing".into(),
        Expr::Just(x) => format!("(Just {})", render(x)),
        Expr::Lam(ps, body) => format!("(\\{} -> {})", ps.join(" "), render(body)),
        Expr::App(f, args) => {
            let mut s = format!("({}", render(f));
            for a in args {
                s.push(' ');
                s.push_str(&render(a));
            }
            s.push(')');
            s
        }
        Expr::Let(v, rhs, body) => {
            format!("(let {} = {} in {})", v, render(rhs), render(body))
        }
        Expr::CaseList { scrut, nil_arm, hd, tl, cons_arm } => format!(
            "(case {} of {{ [] -> {}; ({} : {}) -> {} }})",
            render(scrut),
            render(nil_arm),
            hd,
            tl,
            render(cons_arm)
        ),
        Expr::CaseMaybe { scrut, nothing_arm, var, just_arm } => format!(
            "(case {} of {{ Nothing -> {}; Just {} -> {} }})",
            render(scrut),
            render(nothing_arm),
            var,
            render(just_arm)
        ),
        Expr::CasePair { scrut, a, b: bv, arm } => format!(
            "(case {} of {{ ({}, {}) -> {} }})",
            render(scrut),
            a,
            bv,
            render(arm)
        ),
        Expr::Range { from, then, to, budget } => match then {
            Some(t) => format!("(take {} [{}, {} .. {}])", budget, render(from), render(t), render(to)),
            None => format!("(take {} [{} .. {}])", budget, render(from), render(to)),
        },
        Expr::Call(p, args) => {
            let rendered: Vec<String> = args.iter().map(render).collect();
            match p {
                P::CompApp => format!("(({} . {}) {})", rendered[0], rendered[1], rendered[2]),
                P::DollarApp => format!("({} $ {})", rendered[0], rendered[1]),
                P::AppendList => {
                    format!("({} ++ {})", rendered[0], rendered[1])
                }
                P::Seq => format!("(seq {} {})", rendered[0], rendered[1]),
                P::Append => format!("({} <> {})", rendered[0], rendered[1]),
                P::PowN => format!("({} ^ {})", rendered[0], rendered[1]),
                _ => {
                    let mut s = format!("({}", p_name(p));
                    for a in &rendered {
                        s.push(' ');
                        s.push_str(a);
                    }
                    s.push(')');
                    s
                }
            }
        }
        Expr::FunRef(p) => p_name(p).into(),
        Expr::Annot(e, ty) => format!("({} :: {})", render(e), ty.render()),
        Expr::ReadShow(e, ty) => format!("(read (show {}) :: {})", render(e), ty.render()),
    }
}

fn p_name(p: &P) -> &'static str {
    match p {
        P::Map => "map",
        P::Filter => "filter",
        P::Foldr => "foldr",
        P::Foldl => "foldl",
        P::Take => "take",
        P::Drop => "drop",
        P::Reverse => "reverse",
        P::Length => "length",
        P::Sum | P::SumI => "sum",
        P::Null => "null",
        P::ZipWith => "zipWith",
        P::Scanl => "scanl",
        P::Scanl1 => "scanl1",
        P::Intersperse => "intersperse",
        P::Span => "span",
        P::Break => "break",
        P::Fst => "fst",
        P::Snd => "snd",
        P::Head => "head",
        P::Seq => "seq",
        P::Id => "id",
        P::Const => "const",
        P::Flip => "flip",
        P::Twice => "fuzzTwice",
        P::CompApp => ".",
        P::DollarApp => "$",
        P::Sort => "sort",
        P::SortBy => "sortBy",
        P::Elem => "elem",
        P::MaxP => "max",
        P::MinP => "min",
        P::Cmp => "compare",
        P::Maximum => "maximum",
        P::Minimum => "minimum",
        P::ShowP => "show",
        P::Append => "(<>)", // never emitted as a FunRef; Call renders infix
        P::Mconcat => "mconcat",
        P::ToInteger => "toInteger",
        P::NegateI => "negate",
        P::AbsI => "abs",
        P::Even => "even",
        P::Odd => "odd",
        P::NegateInt => "negate",
        P::AbsInt => "abs",
        P::SignumInt => "signum",
        P::Truncate => "truncate",
        P::Ceiling => "ceiling",
        P::Floor => "floor",
        P::Round => "round",
        P::SumN => "sum",
        P::NegateN => "negate",
        P::AbsN => "abs",
        P::SignumN => "signum",
        P::FromIntegralN => "fromIntegral",
        P::FromIntegralIN => "fromIntegral",
        P::PowN => "(^)", // never a FunRef; Call renders infix
        // hm ops are only ever rendered saturated (never as a FunRef)
        P::HmToList => "hmToList",
        P::HmKeys => "hmKeys",
        P::HmValues => "hmValues",
        P::HmSize => "hmSize",
        P::HmLookup => "hmLookup",
        P::HmMember => "hmMember",
        P::HmDelete => "hmDelete",
        P::HmInsert => "hmInsert",
        P::HmFromList => "hmFromList",
        P::HmEmpty => "hmEmpty",
        P::AppendList => "(++)", // never a FunRef; Call renders infix
    }
}

// ---------------------------------------------------------------------------
// Reference evaluator (strict; the fragment is total, so strictness cannot
// change any computed value)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Value {
    Int(i64),
    /// Arbitrary-precision Integer, held in an i128. The GENERATOR keeps
    /// every reachable value far inside i128 (atoms ≤ ~1e24, growth per
    /// production level ≤ ×9), so checked arithmetic never trips; if it
    /// ever does, that is a generator-budget bug and the panic says so.
    Integer(i128),
    /// A Number: IEEE double arithmetic, as the host's. The generator keeps
    /// every reachable magnitude far below the double's range (see the
    /// module header), so no infinity or NaN ever arises.
    Number(f64),
    Bool(bool),
    Str(String),
    Ord3(std::cmp::Ordering),
    List(Vec<Value>),
    Pair(Box<Value>, Box<Value>),
    Maybe(Option<Box<Value>>),
    /// A HashMap value: key/value entries, key-deduplicated, in no
    /// particular order (observation sorts). Never printed or compared —
    /// the fragment gives maps no Show/Eq/Ord.
    Hm(Vec<(Value, Value)>),
    Closure(Vec<String>, Rc<Expr>, Env),
    /// A prelude/scaffold function value, possibly partially applied.
    Builtin(P, Vec<Value>),
}

type Env = Rc<EnvNode>;

#[derive(Debug)]
enum EnvNode {
    Nil,
    Cons(String, Value, Env),
}

fn env_get(env: &Env, name: &str) -> Value {
    let mut cur = env;
    loop {
        match cur.as_ref() {
            EnvNode::Nil => panic!("backend_fuzz evaluator: unbound '{name}'"),
            EnvNode::Cons(n, v, rest) => {
                if n == name {
                    return v.clone();
                }
                cur = rest;
            }
        }
    }
}

fn env_push(env: &Env, name: &str, v: Value) -> Env {
    Rc::new(EnvNode::Cons(name.to_string(), v, env.clone()))
}

fn as_int(v: &Value) -> i64 {
    match v {
        Value::Int(n) => *n,
        _ => panic!("evaluator: expected Int, got {v:?}"),
    }
}
fn as_number(v: &Value) -> f64 {
    match v {
        Value::Number(x) => *x,
        _ => panic!("evaluator: expected Number, got {v:?}"),
    }
}
fn as_bool(v: &Value) -> bool {
    match v {
        Value::Bool(x) => *x,
        _ => panic!("evaluator: expected Bool, got {v:?}"),
    }
}
fn as_str(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        _ => panic!("evaluator: expected String, got {v:?}"),
    }
}
fn as_list(v: &Value) -> Vec<Value> {
    match v {
        Value::List(xs) => xs.clone(),
        _ => panic!("evaluator: expected list, got {v:?}"),
    }
}

/// GHC's derived/structural `compare` over the fragment's values: numeric
/// order for Int/Integer/Number (IEEE order; -0.0 and 0.0 compare EQ; a
/// NaN — which only the sort probe's lists carry — compares GT to
/// everything, itself included, as GHC's `compare` at Double does: `<`,
/// then `==`, else GT; so `<`, `<=`, `==` and `/=` derived from it answer
/// False, False, False, True on a NaN, GHC's answers), False < True, byte
/// order for String (ASCII, so Char order and Lua's C-locale order
/// agree), LT < EQ < GT, lexicographic lists and pairs, Nothing < Just.
fn ghc_cmp(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Integer(x), Value::Integer(y)) => x.cmp(y),
        (Value::Number(x), Value::Number(y)) => {
            if x < y {
                Less
            } else if x == y {
                Equal
            } else {
                Greater
            }
        }
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Str(x), Value::Str(y)) => x.as_bytes().cmp(y.as_bytes()),
        (Value::Ord3(x), Value::Ord3(y)) => x.cmp(y),
        (Value::List(xs), Value::List(ys)) => {
            for (x, y) in xs.iter().zip(ys.iter()) {
                let c = ghc_cmp(x, y);
                if c != Equal {
                    return c;
                }
            }
            xs.len().cmp(&ys.len())
        }
        (Value::Pair(a1, b1), Value::Pair(a2, b2)) => {
            let c = ghc_cmp(a1, a2);
            if c != Equal { c } else { ghc_cmp(b1, b2) }
        }
        (Value::Maybe(x), Value::Maybe(y)) => match (x, y) {
            (None, None) => Equal,
            (None, Some(_)) => Less,
            (Some(_), None) => Greater,
            (Some(p), Some(q)) => ghc_cmp(p, q),
        },
        _ => panic!("evaluator: compare across shapes: {a:?} vs {b:?}"),
    }
}

/// GHC's `fromInteger (n :: Integer) :: Int` for the integer-valued double
/// `x` a rounding produced: 0 for NaN and the infinities (their
/// decodeFloat mantissa times 2^972 is a multiple of 2^64), the exact
/// value modulo 2^64 otherwise. Below 2^63 the `as` conversion is exact
/// (x is integral); from 2^63 up the double is read bit-wise as m * 2^e
/// with m < 2^53 and e >= 11, and the low 64 bits of that product are `m
/// << e` (nothing survives a shift of 64 or more) — a route independent
/// of the runtime's fmod-based wrap, so the two can disagree.
/// GHC's `(>)`: at Double the IEEE comparison, False when either side is
/// a NaN — where `compare` says GT. `sort` is `actualSort (>)` in base, so
/// this and not `ghc_cmp == Greater` is `sort`'s predicate; the two agree
/// everywhere but on a NaN.
fn ghc_gt(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x > y,
        _ => ghc_cmp(a, b) == std::cmp::Ordering::Greater,
    }
}

/// GHC's `(<=)`: at Double the IEEE comparison, False when either side is
/// a NaN and True of `0.0 <= -0.0`. It is the predicate inside the Ord
/// defaults `max x y = if x <= y then y else x` and `min x y = if x <= y
/// then x else y`, which `maximum`/`minimum` fold with as `max acc x`, so
/// the references below spell those definitions with it rather than
/// picking a side by `ghc_cmp`: on a NaN `compare` says GT where `<=`
/// says False, and the two selections differ.
fn ghc_le(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x <= y,
        _ => ghc_cmp(a, b) != std::cmp::Ordering::Greater,
    }
}

/// base 4.22's `actualSort` (GHC.Internal.Data.OldList in GHC 9.14.1)
/// over a "greater than" predicate — the algorithm itself, clause for
/// clause, not a library sort: for a predicate that is no strict weak
/// order (a NaN under `compare`, `\\_ _ -> GT`) different mergesorts yield
/// different permutations, and this probe pins GHC's. Runs are cut as
/// base's `sequences`/`descending`/`ascending` cut them (a trailing empty
/// run included), the lists of up to four elements take base's direct
/// merges, the merge passes group as `reduce_once` groups them, and the
/// fused `merge3`/`merge4` families are ported literally, because they
/// are NOT the compositions `merge (merge a b) c` and `merge (merge a b)
/// (merge c d)` they were derived from once the predicate is no total
/// order: when one of the first two runs is exhausted, `merge4Y` hands
/// the pending element of the OTHER pair to `merge3Y`, which falls to
/// `merge3 as cs ds` — the remaining three runs merge as `(as `merge` cs)
/// `merge` ds`, a different association from the composition's. The
/// batch found exactly that on `sortBy (flip compare)` over a NaN-bearing
/// list before this port was literal.
fn ghc_sort_gt(gt: &mut dyn FnMut(&Value, &Value) -> bool, ns: Vec<Value>) -> Vec<Value> {
    /// The merge family as a state machine: each state is one of base's
    /// functions with its arguments (runs as slices, pending elements by
    /// reference), each `x : f …` is a push and a state change, each
    /// plain call a state change, so the port is the clause list itself
    /// and no recursion depth is spent on output length.
    enum St<'a> {
        Merge(&'a [Value], &'a [Value]),
        Merge3(&'a [Value], &'a [Value], &'a [Value]),
        Merge3X(&'a Value, &'a [Value], &'a [Value], &'a [Value]),
        Merge3Y(&'a [Value], &'a Value, &'a [Value], &'a [Value]),
        Merge4(&'a [Value], &'a [Value], &'a [Value], &'a [Value]),
        Merge4X(&'a Value, &'a [Value], &'a [Value], &'a [Value], &'a [Value]),
        Merge4Y(&'a [Value], &'a [Value], &'a Value, &'a [Value], &'a [Value]),
        Merge4XY(&'a Value, &'a [Value], &'a [Value], &'a Value, &'a [Value], &'a [Value]),
    }
    fn run(gt: &mut dyn FnMut(&Value, &Value) -> bool, mut st: St<'_>) -> Vec<Value> {
        let mut out = Vec::new();
        loop {
            st = match st {
                St::Merge(l, r) => match (l.split_first(), r.split_first()) {
                    (Some((a, l2)), Some((b, r2))) => {
                        if gt(a, b) {
                            out.push(b.clone());
                            St::Merge(l, r2)
                        } else {
                            out.push(a.clone());
                            St::Merge(l2, r)
                        }
                    }
                    (None, _) => {
                        out.extend(r.iter().cloned());
                        return out;
                    }
                    (_, None) => {
                        out.extend(l.iter().cloned());
                        return out;
                    }
                },
                St::Merge3(l, r, cs) => match (l.split_first(), r.split_first()) {
                    (Some((a, l2)), Some((b, r2))) => {
                        if gt(a, b) {
                            St::Merge3X(b, l, r2, cs)
                        } else {
                            St::Merge3X(a, l2, r, cs)
                        }
                    }
                    (None, _) => St::Merge(r, cs),
                    (_, None) => St::Merge(l, cs),
                },
                St::Merge3X(x, l, r, cs) => match cs.split_first() {
                    Some((c, cs2)) => {
                        if gt(x, c) {
                            out.push(c.clone());
                            St::Merge3X(x, l, r, cs2)
                        } else {
                            out.push(x.clone());
                            St::Merge3(l, r, cs)
                        }
                    }
                    None => {
                        out.push(x.clone());
                        St::Merge(l, r)
                    }
                },
                St::Merge3Y(l, y, r, cs) => match l.split_first() {
                    Some((a, l2)) => {
                        if gt(a, y) {
                            out.push(y.clone());
                            St::Merge3(l, r, cs)
                        } else {
                            out.push(a.clone());
                            St::Merge3Y(l2, y, r, cs)
                        }
                    }
                    None => {
                        out.push(y.clone());
                        St::Merge(r, cs)
                    }
                },
                St::Merge4(l, r, cs, ds) => match (l.split_first(), r.split_first()) {
                    (Some((a, l2)), Some((b, r2))) => {
                        if gt(a, b) {
                            St::Merge4X(b, l, r2, cs, ds)
                        } else {
                            St::Merge4X(a, l2, r, cs, ds)
                        }
                    }
                    (None, _) => St::Merge3(r, cs, ds),
                    (_, None) => St::Merge3(l, cs, ds),
                },
                St::Merge4X(x, l, r, cs, ds) => match (cs.split_first(), ds.split_first()) {
                    (Some((c, cs2)), Some((d, ds2))) => {
                        if gt(c, d) {
                            St::Merge4XY(x, l, r, d, cs, ds2)
                        } else {
                            St::Merge4XY(x, l, r, c, cs2, ds)
                        }
                    }
                    (None, _) => St::Merge3X(x, l, r, ds),
                    (_, None) => St::Merge3X(x, l, r, cs),
                },
                // base tries `merge4Y as [] …` before `merge4Y [] bs …`.
                St::Merge4Y(l, r, y, cs, ds) => match (l.split_first(), r.split_first()) {
                    (Some((a, l2)), Some((b, r2))) => {
                        if gt(a, b) {
                            St::Merge4XY(b, l, r2, y, cs, ds)
                        } else {
                            St::Merge4XY(a, l2, r, y, cs, ds)
                        }
                    }
                    (_, None) => St::Merge3Y(l, y, cs, ds),
                    (None, _) => St::Merge3Y(r, y, cs, ds),
                },
                St::Merge4XY(x, l, r, y, cs, ds) => {
                    if gt(x, y) {
                        out.push(y.clone());
                        St::Merge4X(x, l, r, cs, ds)
                    } else {
                        out.push(x.clone());
                        St::Merge4Y(l, r, y, cs, ds)
                    }
                }
            };
        }
    }
    fn merge(gt: &mut dyn FnMut(&Value, &Value) -> bool, l: &[Value], r: &[Value]) -> Vec<Value> {
        run(gt, St::Merge(l, r))
    }
    fn merge3(gt: &mut dyn FnMut(&Value, &Value) -> bool, a: &[Value], b: &[Value], c: &[Value]) -> Vec<Value> {
        run(gt, St::Merge3(a, b, c))
    }
    fn merge4(
        gt: &mut dyn FnMut(&Value, &Value) -> bool,
        a: &[Value],
        b: &[Value],
        c: &[Value],
        d: &[Value],
    ) -> Vec<Value> {
        run(gt, St::Merge4(a, b, c, d))
    }
    fn sequences(gt: &mut dyn FnMut(&Value, &Value) -> bool, xs: &[Value]) -> Vec<Vec<Value>> {
        let mut runs = Vec::new();
        let mut i = 0;
        loop {
            if xs.len() - i < 2 {
                // `sequences xs = [xs]` — the one- or zero-element rest,
                // so a list ending on a run boundary ends with `[]`.
                runs.push(xs[i..].to_vec());
                return runs;
            }
            let descending = gt(&xs[i], &xs[i + 1]);
            let mut acc = vec![xs[i].clone()];
            let mut cur = i + 1;
            i += 2;
            // `descending a as (b:bs) | a `gt` b` extends while the head
            // is greater than the next; `ascending` while it is not.
            while i < xs.len() && gt(&xs[cur], &xs[i]) == descending {
                acc.push(xs[cur].clone());
                cur = i;
                i += 1;
            }
            acc.push(xs[cur].clone());
            if descending {
                acc.reverse();
            }
            runs.push(acc);
        }
    }
    fn reduce_once(gt: &mut dyn FnMut(&Value, &Value) -> bool, xs: Vec<Vec<Value>>) -> Vec<Vec<Value>> {
        match xs.len() {
            0 | 1 => xs,
            2 => vec![merge(gt, &xs[0], &xs[1])],
            3 => vec![merge3(gt, &xs[0], &xs[1], &xs[2])],
            5 => vec![merge(gt, &xs[0], &xs[1]), merge3(gt, &xs[2], &xs[3], &xs[4])],
            6 => vec![merge3(gt, &xs[0], &xs[1], &xs[2]), merge3(gt, &xs[3], &xs[4], &xs[5])],
            _ => {
                let x = merge4(gt, &xs[0], &xs[1], &xs[2], &xs[3]);
                let mut out = vec![x];
                out.extend(reduce_once(gt, xs[4..].to_vec()));
                out
            }
        }
    }
    match ns.len() {
        0 | 1 => ns,
        2 => merge(gt, &ns[0..1], &ns[1..2]),
        3 => merge3(gt, &ns[0..1], &ns[1..2], &ns[2..3]),
        4 => merge4(gt, &ns[0..1], &ns[1..2], &ns[2..3], &ns[3..4]),
        _ => {
            let mut runs = sequences(gt, &ns);
            while runs.len() != 1 {
                runs = reduce_once(gt, runs);
            }
            runs.pop().unwrap()
        }
    }
}

fn double_to_int_ghc(x: f64) -> i64 {
    if !x.is_finite() {
        return 0;
    }
    if x.abs() < 9223372036854775808.0 {
        return x as i64;
    }
    let bits = x.to_bits();
    let e = ((bits >> 52) & 0x7ff) as i64 - 1075;
    let m = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
    let low = (if e >= 64 { 0u64 } else { m << e }) as i64;
    if x < 0.0 { low.wrapping_neg() } else { low }
}

/// GHC's `div` at Int: the quotient rounded toward negative infinity.
/// Rust's `/` truncates toward zero; the quotient is one less when the
/// division is inexact and the operands' signs differ.
fn floor_div(n: i64, d: i64) -> i64 {
    let q = n / d;
    if n % d != 0 && ((n < 0) != (d < 0)) { q - 1 } else { q }
}

/// Numeric ops dispatch on the value: Int is the host machine integer
/// (wrapping, like the Lua 5.4 emission), Integer is exact (checked —
/// the generator's budget keeps it in range; see Value::Integer), Number
/// is IEEE double arithmetic (`/` only here).
fn num_bin(op: Bin, l: &Value, r: &Value) -> Value {
    match (l, r) {
        (Value::Int(a), Value::Int(b)) => Value::Int(match op {
            Bin::Add => a.wrapping_add(*b),
            Bin::Sub => a.wrapping_sub(*b),
            Bin::Mul => a.wrapping_mul(*b),
            _ => unreachable!(),
        }),
        (Value::Number(a), Value::Number(b)) => Value::Number(match op {
            Bin::Add => a + b,
            Bin::Sub => a - b,
            Bin::Mul => a * b,
            Bin::Div => a / b,
            _ => unreachable!(),
        }),
        (Value::Integer(a), Value::Integer(b)) => Value::Integer(
            match op {
                Bin::Add => a.checked_add(*b),
                Bin::Sub => a.checked_sub(*b),
                Bin::Mul => a.checked_mul(*b),
                _ => unreachable!(),
            }
            .expect("backend_fuzz: Integer magnitude budget exceeded (generator bug)"),
        ),
        _ => panic!("evaluator: mixed numeric operands {l:?} / {r:?}"),
    }
}

/// Apply a function VALUE to one argument (currying).
fn apply(f: Value, arg: Value) -> Value {
    match f {
        Value::Closure(params, body, env) => {
            let (first, rest) = params.split_first().expect("closure with no params");
            let env2 = env_push(&env, first, arg);
            if rest.is_empty() {
                eval(&body, &env2)
            } else {
                Value::Closure(rest.to_vec(), body, env2)
            }
        }
        Value::Builtin(p, mut got) => {
            got.push(arg);
            if got.len() == p_arity(&p) {
                call_builtin(&p, got)
            } else {
                Value::Builtin(p, got)
            }
        }
        other => panic!("evaluator: applied a non-function {other:?}"),
    }
}

/// Value arity of each prelude/scaffold function (Haskell arrow count of the
/// shallowest saturating call the evaluator implements).
fn p_arity(p: &P) -> usize {
    match p {
        P::SortBy => 2,
        P::Reverse
        | P::Length
        | P::Sum
        | P::SumI
        | P::Null
        | P::Fst
        | P::Snd
        | P::Head
        | P::Id
        | P::Sort
        | P::Maximum
        | P::Minimum
        | P::ShowP
        | P::Mconcat
        | P::ToInteger
        | P::NegateI
        | P::AbsI
        | P::Even
        | P::Odd
        | P::NegateInt
        | P::AbsInt
        | P::SignumInt
        | P::Truncate
        | P::Ceiling
        | P::Floor
        | P::Round
        | P::SumN
        | P::NegateN
        | P::AbsN
        | P::SignumN
        | P::FromIntegralN
        | P::FromIntegralIN
        | P::HmToList
        | P::HmKeys
        | P::HmValues
        | P::HmSize
        | P::HmFromList => 1,
        P::HmEmpty => 0,
        P::Map
        | P::Filter
        | P::Take
        | P::Drop
        | P::Seq
        | P::Const
        | P::DollarApp
        | P::Elem
        | P::MaxP
        | P::MinP
        | P::Cmp
        | P::Append
        | P::HmLookup
        | P::HmMember
        | P::HmDelete
        | P::PowN
        | P::Scanl1
        | P::Intersperse
        | P::Span
        | P::Break
        | P::AppendList => 2,
        P::Foldr | P::Foldl | P::ZipWith | P::Scanl | P::Flip | P::Twice | P::CompApp | P::HmInsert => 3,
    }
}

fn as_hm(v: &Value) -> Vec<(Value, Value)> {
    match v {
        Value::Hm(m) => m.clone(),
        other => panic!("hm op on a non-map value: {other:?}"),
    }
}

/// hmFromList semantics: entries fold left-to-right through insert, so a
/// LATER duplicate key wins (probed against the real runtime).
fn build_hm(entries: &Value) -> Vec<(Value, Value)> {
    let mut m: Vec<(Value, Value)> = Vec::new();
    for e in as_list(entries) {
        let (k, v) = match e {
            Value::Pair(k, v) => (*k, *v),
            other => panic!("hm entry is not a pair: {other:?}"),
        };
        hm_insert(&mut m, k, v);
    }
    m
}

/// Data.Map's `insert`: an entry whose key compares EQ is replaced — KEY
/// and value both (GHC stores the new key's spelling; observable only for
/// a key type whose equal values differ, which in this fragment is the
/// Number zero inside a structural key: the encoded store replaces the
/// stored key too). A scalar Number key is never generated as a negative
/// zero (see `hm_key_expr`): there mata-ll's table-indexed store keeps the
/// one spelling Lua normalizes to, the pinned `negative_zero_keys`
/// divergence.
fn hm_insert(m: &mut Vec<(Value, Value)>, k: Value, v: Value) {
    if let Some(slot) = m
        .iter_mut()
        .find(|(ek, _)| ghc_cmp(ek, &k) == std::cmp::Ordering::Equal)
    {
        *slot = (k, v);
    } else {
        m.push((k, v));
    }
}

/// hm iteration order: A16 structural compare on the keys = Ord order.
fn hm_sorted(mut m: Vec<(Value, Value)>) -> Vec<(Value, Value)> {
    m.sort_by(|(a, _), (b, _)| ghc_cmp(a, b));
    m
}

fn pairs_to_list(m: Vec<(Value, Value)>) -> Value {
    Value::List(m.into_iter().map(|(k, v)| Value::Pair(b2(k), b2(v))).collect())
}

fn call_builtin(p: &P, mut args: Vec<Value>) -> Value {
    match p {
        P::Id => args.pop().unwrap(),
        P::Const => args.swap_remove(0),
        P::Seq => args.pop().unwrap(),
        P::Fst => match args.pop().unwrap() {
            Value::Pair(a, _) => *a,
            v => panic!("fst on {v:?}"),
        },
        P::Snd => match args.pop().unwrap() {
            Value::Pair(_, b2) => *b2,
            v => panic!("snd on {v:?}"),
        },
        P::Head => {
            let xs = as_list(&args[0]);
            xs.into_iter().next().expect("head: generator guarantees nonempty")
        }
        P::Length => Value::Int(as_list(&args[0]).len() as i64),
        P::Null => Value::Bool(as_list(&args[0]).is_empty()),
        P::Reverse => {
            let mut xs = as_list(&args[0]);
            xs.reverse();
            Value::List(xs)
        }
        P::Sum => Value::Int(
            as_list(&args[0]).iter().fold(0i64, |a, v| a.wrapping_add(as_int(v))),
        ),
        P::SumI => Value::Integer(as_list(&args[0]).iter().fold(0i128, |a, v| match v {
            Value::Integer(n) => a
                .checked_add(*n)
                .expect("backend_fuzz: Integer sum budget exceeded (generator bug)"),
            v => panic!("sum at Integer over {v:?}"),
        })),
        P::Take => {
            let n = as_int(&args[0]).max(0) as usize;
            let xs = as_list(&args[1]);
            Value::List(xs.into_iter().take(n).collect())
        }
        P::Drop => {
            let n = as_int(&args[0]).max(0) as usize;
            let xs = as_list(&args[1]);
            Value::List(xs.into_iter().skip(n).collect())
        }
        P::Map => {
            let xs = as_list(&args[1]);
            let f = args.swap_remove(0);
            Value::List(xs.into_iter().map(|x| apply(f.clone(), x)).collect())
        }
        P::Filter => {
            let xs = as_list(&args[1]);
            let f = args.swap_remove(0);
            Value::List(
                xs.into_iter()
                    .filter(|x| as_bool(&apply(f.clone(), x.clone())))
                    .collect(),
            )
        }
        P::Foldr => {
            let xs = as_list(&args[2]);
            let z = args.swap_remove(1);
            let f = args.swap_remove(0);
            xs.into_iter()
                .rev()
                .fold(z, |acc, x| apply(apply(f.clone(), x), acc))
        }
        P::Foldl => {
            let xs = as_list(&args[2]);
            let z = args.swap_remove(1);
            let f = args.swap_remove(0);
            xs.into_iter()
                .fold(z, |acc, x| apply(apply(f.clone(), acc), x))
        }
        P::ZipWith => {
            let ys = as_list(&args[2]);
            let xs = as_list(&args[1]);
            let f = args.swap_remove(0);
            Value::List(
                xs.into_iter()
                    .zip(ys)
                    .map(|(x, y)| apply(apply(f.clone(), x), y))
                    .collect(),
            )
        }
        // GHC's scanl: the seed is the first element, then one running
        // accumulator per list element (`scanl f z xs` has length xs + 1);
        // scanl1 starts from the list's own head and is empty on [].
        P::Scanl => {
            let xs = as_list(&args[2]);
            let z = args.swap_remove(1);
            let f = args.swap_remove(0);
            let mut out = vec![z.clone()];
            let mut acc = z;
            for x in xs {
                acc = apply(apply(f.clone(), acc), x);
                out.push(acc.clone());
            }
            Value::List(out)
        }
        P::Scanl1 => {
            let xs = as_list(&args[1]);
            let f = args.swap_remove(0);
            let mut it = xs.into_iter();
            let Some(first) = it.next() else {
                return Value::List(Vec::new());
            };
            let mut out = vec![first.clone()];
            let mut acc = first;
            for x in it {
                acc = apply(apply(f.clone(), acc), x);
                out.push(acc.clone());
            }
            Value::List(out)
        }
        P::Intersperse => {
            let xs = as_list(&args[1]);
            let sep = args.swap_remove(0);
            let mut out = Vec::with_capacity(xs.len() * 2);
            for (i, x) in xs.into_iter().enumerate() {
                if i > 0 {
                    out.push(sep.clone());
                }
                out.push(x);
            }
            Value::List(out)
        }
        // span keeps the longest prefix on which `p` holds, break the
        // longest on which it fails; the rest of the list is the second
        // component either way.
        P::Span | P::Break => {
            let keep = *p == P::Span;
            let mut xs = as_list(&args[1]);
            let f = args.swap_remove(0);
            let cut = xs
                .iter()
                .position(|x| as_bool(&apply(f.clone(), x.clone())) != keep)
                .unwrap_or(xs.len());
            let rest = xs.split_off(cut);
            Value::Pair(b2(Value::List(xs)), b2(Value::List(rest)))
        }
        P::Flip => {
            let a = args.swap_remove(2);
            let bv = args.swap_remove(1);
            let f = args.swap_remove(0);
            apply(apply(f, a), bv)
        }
        P::Twice => {
            let x = args.swap_remove(1);
            let f = args.swap_remove(0);
            apply(f.clone(), apply(f, x))
        }
        P::CompApp => {
            let x = args.swap_remove(2);
            let g = args.swap_remove(1);
            let f = args.swap_remove(0);
            apply(f, apply(g, x))
        }
        P::DollarApp => {
            let x = args.swap_remove(1);
            let f = args.swap_remove(0);
            apply(f, x)
        }
        P::Sort => {
            // base: `sort = actualSort (>)`
            let xs = as_list(&args[0]);
            Value::List(ghc_sort_gt(&mut ghc_gt, xs))
        }
        P::SortBy => {
            // base: `sortBy cmp = actualSort (\x y -> cmp x y == GT)`
            let xs = as_list(&args[1]);
            let cmp = args[0].clone();
            let mut gt = |a: &Value, b: &Value| {
                matches!(
                    apply(apply(cmp.clone(), a.clone()), b.clone()),
                    Value::Ord3(std::cmp::Ordering::Greater)
                )
            };
            Value::List(ghc_sort_gt(&mut gt, xs))
        }
        P::Elem => {
            let xs = as_list(&args[1]);
            let x = &args[0];
            Value::Bool(xs.iter().any(|e| ghc_cmp(e, x) == std::cmp::Ordering::Equal))
        }
        // GHC: max x y = if x <= y then y else x; min x y = if x <= y
        // then x else y — the tie goes to max's SECOND and min's FIRST
        // argument, and a NaN operand (the max/min probe's) fails the
        // `<=`, so `max 1.0 nan` is 1.0 and `max nan 1.0` is nan.
        P::MaxP => {
            let y = args.pop().unwrap();
            let x = args.pop().unwrap();
            if ghc_le(&x, &y) { y } else { x }
        }
        P::MinP => {
            let y = args.pop().unwrap();
            let x = args.pop().unwrap();
            if ghc_le(&x, &y) { x } else { y }
        }
        P::Cmp => Value::Ord3(ghc_cmp(&args[0], &args[1])),
        // GHC: maximum = foldl1' max, minimum = foldl1' min — the strict
        // left fold's argument order `max acc x`, so equal maxima yield
        // the LAST element and equal minima the FIRST, and a NaN decides
        // by its position: `maximum [nan, 1.0]` is nan, `maximum [1.0,
        // nan]` is 1.0.
        P::Maximum => {
            let xs = as_list(&args[0]);
            xs.into_iter()
                .reduce(|acc, x| if ghc_le(&acc, &x) { x } else { acc })
                .expect("maximum: generator guarantees nonempty")
        }
        P::Minimum => {
            let xs = as_list(&args[0]);
            xs.into_iter()
                .reduce(|acc, x| if ghc_le(&acc, &x) { acc } else { x })
                .expect("minimum: generator guarantees nonempty")
        }
        P::ShowP => Value::Str(show_val(&args[0])),
        P::Append => {
            let y = as_str(&args[1]);
            Value::Str(as_str(&args[0]) + &y)
        }
        P::AppendList => {
            let mut xs = as_list(&args[0]);
            xs.extend(as_list(&args[1]));
            Value::List(xs)
        }
        P::Mconcat => Value::Str(
            as_list(&args[0]).iter().map(as_str).collect::<Vec<_>>().concat(),
        ),
        P::ToInteger => Value::Integer(as_int(&args[0]) as i128),
        // --- Int: GHC's Num/RealFrac at Int. negate and abs wrap at
        // minBound like the host's integer arithmetic; signum is -1/0/1.
        // The roundings take a literal operand and are GHC's `fromInteger
        // . floor`: the exact integer modulo 2^64, 0 for a non-finite
        // operand (`double_to_int_ghc`); `round` is GHC's half-to-even.
        // On a doubles-only host each of these can compute the -0.0 Int
        // (`negate 0`, `truncate (-0.5)`), which must show as the
        // reference's `0`.
        P::NegateInt => Value::Int(as_int(&args[0]).wrapping_neg()),
        P::AbsInt => Value::Int(as_int(&args[0]).wrapping_abs()),
        P::SignumInt => Value::Int(as_int(&args[0]).signum()),
        P::Truncate => Value::Int(double_to_int_ghc(as_number(&args[0]).trunc())),
        P::Ceiling => Value::Int(double_to_int_ghc(as_number(&args[0]).ceil())),
        P::Floor => Value::Int(double_to_int_ghc(as_number(&args[0]).floor())),
        P::Round => Value::Int(double_to_int_ghc(as_number(&args[0]).round_ties_even())),
        P::NegateI => match &args[0] {
            Value::Integer(n) => Value::Integer(-n),
            v => panic!("negate at Integer on {v:?}"),
        },
        P::AbsI => match &args[0] {
            Value::Integer(n) => Value::Integer(n.abs()),
            v => panic!("abs at Integer on {v:?}"),
        },
        // --- Number: GHC's Num/Fractional at Double ---
        P::SumN => Value::Number(
            // GHC's list `sum` is a strict left fold from 0 (base 4.16+);
            // mata-ll's `sum`/the fused loop add in the same order, so the
            // rounding sequence is identical.
            as_list(&args[0]).iter().fold(0.0f64, |a, v| a + as_number(v)),
        ),
        P::NegateN => Value::Number(-as_number(&args[0])),
        P::AbsN => Value::Number(as_number(&args[0]).abs()),
        // GHC.Float: signum x | x > 0 = 1 | x < 0 = -1 | otherwise = x — so
        // signum (-0.0) is -0.0 (Rust's f64::signum would say -1.0).
        P::SignumN => {
            let x = as_number(&args[0]);
            Value::Number(if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { x })
        }
        // int2Double: round to nearest, as the host's integer->float
        // conversion and Rust's `as` do.
        P::FromIntegralN => Value::Number(as_int(&args[0]) as f64),
        // integerToDouble: the nearest double to the exact Integer, ties to
        // even — Rust's `as` from an integer to f64 is that same rounding.
        // The generator's Integer budget keeps the magnitude below 2^127,
        // so the result is finite.
        P::FromIntegralIN => match &args[0] {
            Value::Integer(n) => Value::Number(*n as f64),
            v => panic!("fromIntegral at Integer -> Number on {v:?}"),
        },
        // GHC.Real's (^) by repeated squaring (powImpl/powImplAcc). The
        // multiplication order matters for a double: mata-ll's `powAcc`
        // multiplies the same pairs (commuted), so the products agree
        // bit for bit.
        P::PowN => {
            let x = as_number(&args[0]);
            let n = as_int(&args[1]);
            Value::Number(ghc_pow(x, n))
        }
        P::Even | P::Odd => {
            let even = match &args[0] {
                Value::Int(n) => n % 2 == 0,
                Value::Integer(n) => n % 2 == 0,
                v => panic!("even/odd on {v:?}"),
            };
            Value::Bool(if matches!(p, P::Even) { even } else { !even })
        }
        P::HmToList => pairs_to_list(hm_sorted(as_hm(&args[0]))),
        P::HmKeys => Value::List(
            hm_sorted(as_hm(&args[0])).into_iter().map(|(k, _)| k).collect(),
        ),
        P::HmValues => Value::List(
            hm_sorted(as_hm(&args[0])).into_iter().map(|(_, v)| v).collect(),
        ),
        P::HmSize => Value::Int(as_hm(&args[0]).len() as i64),
        P::HmLookup => {
            let m = as_hm(&args[1]);
            let hit = m
                .into_iter()
                .find(|(k, _)| ghc_cmp(k, &args[0]) == std::cmp::Ordering::Equal);
            Value::Maybe(hit.map(|(_, v)| b2(v)))
        }
        P::HmMember => {
            let m = as_hm(&args[1]);
            Value::Bool(
                m.iter().any(|(k, _)| ghc_cmp(k, &args[0]) == std::cmp::Ordering::Equal),
            )
        }
        P::HmDelete => {
            let mut m = as_hm(&args[1]);
            m.retain(|(k, _)| ghc_cmp(k, &args[0]) != std::cmp::Ordering::Equal);
            Value::Hm(m)
        }
        P::HmInsert => {
            let m = args.pop().unwrap();
            let v = args.pop().unwrap();
            let k = args.pop().unwrap();
            let mut m = as_hm(&m);
            hm_insert(&mut m, k, v);
            Value::Hm(m)
        }
        P::HmFromList => Value::Hm(build_hm(&args[0])),
        P::HmEmpty => Value::Hm(Vec::new()),
    }
}

fn eval(e: &Expr, env: &Env) -> Value {
    match e {
        Expr::IntLit(n) => Value::Int(*n),
        Expr::IntegerLit(n) => Value::Integer(*n),
        Expr::NumLit { value, .. } => Value::Number(*value),
        Expr::BoolLit(v) => Value::Bool(*v),
        Expr::StrLit(s) => Value::Str(s.clone()),
        Expr::OrdLit(o) => Value::Ord3(*o),
        Expr::Var(v) => env_get(env, v),
        Expr::Not(x) => Value::Bool(!as_bool(&eval(x, env))),
        Expr::Bin(op, l, r) => {
            let lv = eval(l, env);
            let rv = eval(r, env);
            match op {
                Bin::Add | Bin::Sub | Bin::Mul | Bin::Div => num_bin(*op, &lv, &rv),
                Bin::Eq => Value::Bool(ghc_cmp(&lv, &rv) == std::cmp::Ordering::Equal),
                Bin::Ne => Value::Bool(ghc_cmp(&lv, &rv) != std::cmp::Ordering::Equal),
                Bin::Lt => Value::Bool(ghc_cmp(&lv, &rv) == std::cmp::Ordering::Less),
                Bin::Le => Value::Bool(ghc_cmp(&lv, &rv) != std::cmp::Ordering::Greater),
                Bin::And => Value::Bool(as_bool(&lv) && as_bool(&rv)),
                Bin::Or => Value::Bool(as_bool(&lv) || as_bool(&rv)),
            }
        }
        Expr::DivMod(is_div, l, d) => match eval(l, env) {
            // Haskell's `div`/`mod`: floor division, the remainder taking
            // the divisor's sign (Euclid's `div_euclid` agrees only for a
            // positive divisor). |d| >= 2, so the truncating quotient
            // cannot overflow.
            Value::Int(n) => {
                Value::Int(if *is_div { floor_div(n, *d) } else { n - floor_div(n, *d) * *d })
            }
            Value::Integer(n) => {
                let d = *d as i128;
                let q = {
                    let q = n / d;
                    if n % d != 0 && ((n < 0) != (d < 0)) { q - 1 } else { q }
                };
                Value::Integer(if *is_div { q } else { n - q * d })
            }
            v => panic!("div/mod on {v:?}"),
        },
        Expr::If(c, t, f) => {
            if as_bool(&eval(c, env)) {
                eval(t, env)
            } else {
                eval(f, env)
            }
        }
        Expr::ListLit(xs) => Value::List(xs.iter().map(|x| eval(x, env)).collect()),
        Expr::Cons(h, t) => {
            let hv = eval(h, env);
            let mut tv = as_list(&eval(t, env));
            tv.insert(0, hv);
            Value::List(tv)
        }
        Expr::MkPair(a, x) => Value::Pair(b2(eval(a, env)), b2(eval(x, env))),
        Expr::Nothing => Value::Maybe(None),
        Expr::Just(x) => Value::Maybe(Some(b2(eval(x, env)))),
        Expr::Lam(ps, body) => {
            Value::Closure(ps.clone(), Rc::new((**body).clone()), env.clone())
        }
        Expr::App(f, args) => {
            let mut v = eval(f, env);
            for a in args {
                v = apply(v, eval(a, env));
            }
            v
        }
        Expr::Let(name, rhs, body) => {
            let rv = eval(rhs, env);
            eval(body, &env_push(env, name, rv))
        }
        Expr::CaseList { scrut, nil_arm, hd, tl, cons_arm } => {
            let xs = as_list(&eval(scrut, env));
            match xs.split_first() {
                None => eval(nil_arm, env),
                Some((h, t)) => {
                    let env2 = env_push(env, hd, h.clone());
                    let env2 = env_push(&env2, tl, Value::List(t.to_vec()));
                    eval(cons_arm, &env2)
                }
            }
        }
        Expr::CaseMaybe { scrut, nothing_arm, var, just_arm } => {
            match eval(scrut, env) {
                Value::Maybe(None) => eval(nothing_arm, env),
                Value::Maybe(Some(v)) => eval(just_arm, &env_push(env, var, *v)),
                v => panic!("case-maybe on {v:?}"),
            }
        }
        Expr::CasePair { scrut, a, b: bv, arm } => match eval(scrut, env) {
            Value::Pair(x, y) => {
                let env2 = env_push(env, a, *x);
                let env2 = env_push(&env2, bv, *y);
                eval(arm, &env2)
            }
            v => panic!("case-pair on {v:?}"),
        },
        Expr::Call(p, args) => {
            let vals: Vec<Value> = args.iter().map(|a| eval(a, env)).collect();
            call_builtin(p, vals)
        }
        Expr::Range { from, then, to, budget } => {
            let x1 = eval(from, env);
            let x2 = then.as_ref().map(|t| eval(t, env));
            let y = eval(to, env);
            Value::List(ghc_range(&x1, x2.as_ref(), &y, *budget))
        }
        Expr::FunRef(p) => Value::Builtin(p.clone(), Vec::new()),
        Expr::Annot(e, _) => eval(e, env),
        Expr::ReadShow(e, _) => eval(e, env),
    }
}

fn b2(v: Value) -> Box<Value> {
    Box::new(v)
}

/// The first `budget` elements of GHC.Enum's `enumFromTo x1 y` (no `x2`)
/// or `enumFromThenTo x1 x2 y` at Int and Integer, from base's
/// definitions rather than from mata-ll's Prelude: `eftInt` walks up by
/// one while `x <= y`; `efdtInt` takes the upward walk iff `x2 >= x1` (a
/// zero step is upward, so it yields `x1` forever when `x1 <= y` and
/// nothing when `x1 > y`), answers `[x1]` or `[]` outright when the limit
/// falls short of `x2`, and otherwise stops against `y - delta` so the
/// walk never computes an element past the limit; `enumDeltaToInteger`
/// is the plain `x > lim` / `x < lim` walk, with the same `delta >= 0`
/// direction rule.
fn ghc_range(x1: &Value, x2: Option<&Value>, y: &Value, budget: usize) -> Vec<Value> {
    match (x1, x2, y) {
        (Value::Int(x1), None, Value::Int(y)) => {
            let mut out = Vec::new();
            let mut x = *x1;
            while out.len() < budget && x <= *y {
                out.push(Value::Int(x));
                if x == *y {
                    break;
                }
                x += 1;
            }
            out
        }
        (Value::Int(x1), Some(Value::Int(x2)), Value::Int(y)) => {
            efdt_int(*x1, *x2, *y, budget).into_iter().map(Value::Int).collect()
        }
        (Value::Integer(x1), None, Value::Integer(y)) => {
            let mut out = Vec::new();
            let mut x = *x1;
            while out.len() < budget && x <= *y {
                out.push(Value::Integer(x));
                x += 1;
            }
            out
        }
        (Value::Integer(x1), Some(Value::Integer(x2)), Value::Integer(y)) => {
            let delta = x2 - x1;
            let mut out = Vec::new();
            let mut x = *x1;
            while out.len() < budget {
                let past = if delta >= 0 { x > *y } else { x < *y };
                if past {
                    break;
                }
                out.push(Value::Integer(x));
                x = x
                    .checked_add(delta)
                    .expect("backend_fuzz: Integer range budget exceeded (generator bug)");
            }
            out
        }
        _ => panic!("evaluator: range over {x1:?} / {x2:?} / {y:?}"),
    }
}

/// base's `efdtIntUp` / `efdtIntDn`, element for element, cut at `budget`.
fn efdt_int(x1: i64, x2: i64, y: i64, budget: usize) -> Vec<i64> {
    let mut out = Vec::new();
    if x2 >= x1 {
        if y < x2 {
            if y >= x1 {
                out.push(x1);
            }
        } else {
            let delta = x2.wrapping_sub(x1);
            let y2 = y.wrapping_sub(delta);
            out.push(x1);
            let mut x = x2;
            while out.len() < budget {
                out.push(x);
                if x > y2 {
                    break;
                }
                x = x.wrapping_add(delta);
            }
        }
    } else if y > x2 {
        if y <= x1 {
            out.push(x1);
        }
    } else {
        let delta = x2.wrapping_sub(x1);
        let y2 = y.wrapping_sub(delta);
        out.push(x1);
        let mut x = x2;
        while out.len() < budget {
            out.push(x);
            if x < y2 {
                break;
            }
            x = x.wrapping_add(delta);
        }
    }
    out.truncate(budget);
    out
}

/// GHC.Real's `(^)` at Double, exactly: `x ^ 0 = 1`; otherwise powImpl.
fn ghc_pow(x: f64, n: i64) -> f64 {
    assert!(n >= 0, "backend_fuzz: negative exponent (generator bug)");
    if n == 0 {
        return 1.0;
    }
    fn pow_impl(x: f64, y: i64) -> f64 {
        if y % 2 == 0 {
            pow_impl(x * x, y / 2)
        } else if y == 1 {
            x
        } else {
            pow_acc(x * x, y / 2, x)
        }
    }
    fn pow_acc(x: f64, y: i64, z: f64) -> f64 {
        if y % 2 == 0 {
            pow_acc(x * x, y / 2, z)
        } else if y == 1 {
            x * z
        } else {
            pow_acc(x * x, y / 2, x * z)
        }
    }
    pow_impl(x, n)
}

/// GHC's `show` at Double (`showFloat`: `floatToDigits` — the shortest
/// digit string that reads back to the same double, which Rust's `{:e}`
/// also produces — laid out by `formatRealFloat FFGeneric`: fixed notation
/// for 0.1 <= |x| < 10^7, `d.ddde<n>` otherwise, always at least one digit
/// after the point). The sign of a negative zero prints ("-0.0").
fn ghc_show_double(x: f64) -> String {
    if x.is_nan() {
        // The sort probe's lists carry `0 / 0`; an infinity is still a
        // generator-budget bug.
        return "NaN".into();
    }
    assert!(x.is_finite(), "backend_fuzz: an infinite Number (generator budget bug)");
    let sign = if x.is_sign_negative() { "-" } else { "" };
    let mag = x.abs();
    if mag == 0.0 {
        return format!("{sign}0.0");
    }
    // `{:e}` prints `d[.ddd]e<exp>` with the shortest round-trip digits.
    let sci = format!("{mag:e}");
    let (mant, exp) = sci.split_once('e').expect("Rust's {:e} always has an exponent");
    let exp: i32 = exp.parse().expect("integer exponent");
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    // x = 0.d1 d2 ... × 10^e in floatToDigits' convention.
    let e = exp + 1;
    if e < 0 || e > 7 {
        let (head, tail) = digits.split_at(1);
        let frac = if tail.is_empty() { "0" } else { tail };
        return format!("{sign}{head}.{frac}e{}", e - 1);
    }
    if e <= 0 {
        return format!("{sign}0.{}{digits}", "0".repeat((-e) as usize));
    }
    let e = e as usize;
    if digits.len() <= e {
        return format!("{sign}{digits}{}.0", "0".repeat(e - digits.len()));
    }
    let (int_part, frac_part) = digits.split_at(e);
    format!("{sign}{int_part}.{frac_part}")
}

/// GHC `show` (the derived instances' rendering, which mata-ll's show is
/// byte-oracled against). `prec11` renders a constructor ARGUMENT: negative
/// numbers and saturated `Just` get parens, everything else is atomic.
fn show_val(v: &Value) -> String {
    match v {
        Value::Int(n) => n.to_string(),
        Value::Integer(n) => n.to_string(),
        Value::Number(x) => ghc_show_double(*x),
        Value::Bool(x) => if *x { "True" } else { "False" }.into(),
        Value::Str(s) => escape_str(s),
        Value::Ord3(o) => ord_name(*o).into(),
        Value::List(xs) => format!(
            "[{}]",
            xs.iter().map(show_val).collect::<Vec<_>>().join(",")
        ),
        Value::Pair(a, x) => format!("({},{})", show_val(a), show_val(x)),
        Value::Maybe(None) => "Nothing".into(),
        Value::Maybe(Some(x)) => format!("Just {}", show_prec11(x)),
        v => panic!("show of an unshowable value: {v:?}"),
    }
}

fn show_prec11(v: &Value) -> String {
    match v {
        Value::Int(n) if *n < 0 => format!("({})", n),
        Value::Integer(n) if *n < 0 => format!("({})", n),
        // showSignedFloat: parenthesized when x < 0 or isNegativeZero x —
        // never a NaN, whatever its sign bit (`0 / 0` sets it on some
        // hosts).
        Value::Number(x) if !x.is_nan() && x.is_sign_negative() => format!("({})", show_val(v)),
        Value::Maybe(Some(_)) => format!("({})", show_val(v)),
        _ => show_val(v),
    }
}

// ---------------------------------------------------------------------------
// Type-directed generation
// ---------------------------------------------------------------------------

/// A generated top-level helper's callable signature.
#[derive(Clone, Debug)]
struct HelperSig {
    name: String,
    args: Vec<Ty>,
    ret: Ty,
}

impl HelperSig {
    fn full_ty(&self) -> Ty {
        self.args
            .iter()
            .rev()
            .fold(self.ret.clone(), |acc, t| Ty::fun(t.clone(), acc))
    }
}

struct Gen {
    r: Rng,
    /// In-scope variables with their types (lexical; pushed and popped).
    scope: Vec<(String, Ty)>,
    fresh: usize,
    /// Completed generated helpers, callable from later helpers and main.
    helpers: Vec<HelperSig>,
    /// Inside the poly-where helper variant: the name of its `id`-shaped
    /// where-bind, usable at ANY `a -> a` instantiation (the A19
    /// where-generalization surface).
    poly_iden: Option<String>,
}

impl Gen {
    fn fresh_var(&mut self) -> String {
        self.fresh += 1;
        format!("v{}", self.fresh)
    }

    /// `expr`, wrapped in a `(… :: T)` pin — for DEAD and non-flowing
    /// positions, where nothing else in the text determines the type (see
    /// `Expr::Annot`).
    fn pinned(&mut self, ty: &Ty, depth: usize) -> Expr {
        let e = self.expr(ty, depth);
        Expr::Annot(b(e), ty.clone())
    }

    /// A pinned `[(k, v)]` entries expression for a HashMap composite. At
    /// a scalar Number key the entries are an explicit literal list over
    /// `hm_key_expr` (never a negative-zero key); every other key type
    /// takes the general list generator.
    fn hm_entries(&mut self, k: &Ty, v: &Ty, depth: usize) -> Expr {
        let pair = Ty::pair(k.clone(), v.clone());
        if *k == Ty::Number {
            let n = self.r.below(4);
            let entries = (0..n)
                .map(|_| {
                    let key = self.hm_key_expr(k, depth.saturating_sub(1));
                    let val = self.expr(v, depth.saturating_sub(1));
                    Expr::MkPair(b(key), b(val))
                })
                .collect();
            return Expr::Annot(b(Expr::ListLit(entries)), Ty::list(pair));
        }
        self.pinned(&Ty::list(pair), depth)
    }

    /// A key expression for a WRITE (hmInsert, a fromList entry). At the
    /// scalar key type Number it never evaluates to a negative zero —
    /// `abs` of a Number expression, `fromIntegral` of an Int expression,
    /// or a literal that is not `-0` — because GHC's Data.Map stores the
    /// spelling of the key inserted last and mata-ll's table-indexed store
    /// cannot (the pinned `negative_zero_keys` divergence); the reads
    /// (lookup, member, delete) take any key, -0.0 included, since both
    /// sides find the entry by value. Other key types take `expr`.
    fn hm_key_expr(&mut self, k: &Ty, depth: usize) -> Expr {
        if *k != Ty::Number {
            return self.expr(k, depth);
        }
        if depth == 0 {
            return self.number_key_atom();
        }
        match self.r.below(4) {
            0 => Expr::Call(P::AbsN, vec![self.expr(&Ty::Number, depth - 1)]),
            1 => Expr::Annot(
                b(Expr::Call(P::FromIntegralN, vec![self.expr(&Ty::Int, depth - 1)])),
                Ty::Number,
            ),
            _ => self.number_key_atom(),
        }
    }

    /// A Number literal that is not a negative zero (a map-key atom).
    fn number_key_atom(&mut self) -> Expr {
        const KEYS: &[(&str, f64)] = &[
            ("0", 0.0),
            ("1", 1.0),
            ("2", 2.0),
            ("3", 3.0),
            ("7", 7.0),
            ("2.5", 2.5),
            ("0.5", 0.5),
            ("3037000500", 3037000500.0),
            ("4611686018427387904", 4611686018427387904.0),
            ("1000000000000000", 1e15),
        ];
        let (text, value) = KEYS[self.r.below(KEYS.len())];
        Expr::NumLit { text, value }
    }

    /// An expression of type `ty`, at most `depth` productions deep.
    fn expr(&mut self, ty: &Ty, depth: usize) -> Expr {
        // A scoped variable of the right type, sometimes.
        if self.r.chance(1, 4)
            && let Some(v) = self.scoped_var(ty) {
                return v;
            }
        if depth == 0 {
            return self.atom(ty);
        }
        // Type-agnostic wrappers, occasionally.
        match self.r.below(24) {
            0 => {
                let c = self.expr(&Ty::Bool, depth - 1);
                let t = self.expr(ty, depth - 1);
                let f = self.expr(ty, depth - 1);
                return Expr::If(b(c), b(t), b(f));
            }
            1 => {
                let vt = gen_ty(&mut self.r, 1, false);
                let name = self.fresh_var();
                let rhs = self.pinned(&vt, depth - 1);
                self.scope.push((name.clone(), vt));
                let body = self.expr(ty, depth - 1);
                self.scope.pop();
                return Expr::Let(name, b(rhs), b(body));
            }
            2 => {
                // Application of a generated function to a generated
                // argument — including through ($) and (.).
                let at = gen_ty(&mut self.r, 1, false);
                let f = self.pinned(&Ty::fun(at.clone(), ty.clone()), depth - 1);
                let x = self.expr(&at, depth - 1);
                return match self.r.below(3) {
                    0 => Expr::Call(P::DollarApp, vec![f, x]),
                    _ => Expr::App(b(f), vec![x]),
                };
            }
            3 => {
                // (f . g) x — the composition emission with fresh types.
                let mid = gen_ty(&mut self.r, 1, false);
                let at = gen_ty(&mut self.r, 1, false);
                let f = self.pinned(&Ty::fun(mid.clone(), ty.clone()), depth - 1);
                let g = self.pinned(&Ty::fun(at.clone(), mid), depth - 1);
                let x = self.expr(&at, depth - 1);
                return Expr::Call(P::CompApp, vec![f, g, x]);
            }
            4 => {
                let st = gen_ty(&mut self.r, 1, false);
                let scrut = self.pinned(&Ty::Maybe(Box::new(st.clone())), depth - 1);
                let nothing_arm = self.expr(ty, depth - 1);
                let var = self.fresh_var();
                self.scope.push((var.clone(), st));
                let just_arm = self.expr(ty, depth - 1);
                self.scope.pop();
                return Expr::CaseMaybe {
                    scrut: b(scrut),
                    nothing_arm: b(nothing_arm),
                    var,
                    just_arm: b(just_arm),
                };
            }
            5 => {
                let et = gen_ty(&mut self.r, 1, false);
                let scrut = self.pinned(&Ty::list(et.clone()), depth - 1);
                let nil_arm = self.expr(ty, depth - 1);
                let hd = self.fresh_var();
                let tl = self.fresh_var();
                self.scope.push((hd.clone(), et.clone()));
                self.scope.push((tl.clone(), Ty::list(et)));
                let cons_arm = self.expr(ty, depth - 1);
                self.scope.pop();
                self.scope.pop();
                return Expr::CaseList {
                    scrut: b(scrut),
                    nil_arm: b(nil_arm),
                    hd,
                    tl,
                    cons_arm: b(cons_arm),
                };
            }
            6 => {
                let at = gen_ty(&mut self.r, 1, false);
                let bt = gen_ty(&mut self.r, 1, false);
                let scrut = self.pinned(&Ty::pair(at.clone(), bt.clone()), depth - 1);
                let a = self.fresh_var();
                let bv = self.fresh_var();
                self.scope.push((a.clone(), at));
                self.scope.push((bv.clone(), bt));
                let arm = self.expr(ty, depth - 1);
                self.scope.pop();
                self.scope.pop();
                return Expr::CasePair { scrut: b(scrut), a, b: bv, arm: b(arm) };
            }
            7 => {
                // seq: force an arbitrary value, return the payload.
                let at = gen_ty(&mut self.r, 1, false);
                let x = self.pinned(&at, depth - 1);
                let y = self.expr(ty, depth - 1);
                return Expr::Call(P::Seq, vec![x, y]);
            }
            8 | 9 => {
                // The polymorphic scaffold at this type: id / const /
                // flip const / fuzzTwice — arity-widening shapes when `ty`
                // is itself a function type.
                return match self.r.below(4) {
                    0 => Expr::Call(P::Id, vec![self.expr(ty, depth - 1)]),
                    1 => {
                        let jt = gen_ty(&mut self.r, 1, false);
                        let junk = self.pinned(&jt, depth - 1);
                        Expr::Call(P::Const, vec![self.expr(ty, depth - 1), junk])
                    }
                    2 => {
                        let jt = gen_ty(&mut self.r, 1, false);
                        let junk = self.pinned(&jt, depth - 1);
                        // flip const junk keeps = keeps
                        Expr::Call(
                            P::Flip,
                            vec![Expr::FunRef(P::Const), junk, self.expr(ty, depth - 1)],
                        )
                    }
                    _ => {
                        let f = self.pinned(&Ty::fun(ty.clone(), ty.clone()), depth - 1);
                        Expr::Call(P::Twice, vec![f, self.expr(ty, depth - 1)])
                    }
                };
            }
            10 | 11 => {
                // A saturated call of a generated helper whose return type
                // fits (over-applying an eta-padded definition when the
                // helper has fewer patterns than arrows).
                let cands: Vec<HelperSig> = self
                    .helpers
                    .iter()
                    .filter(|h| h.ret == *ty)
                    .cloned()
                    .collect();
                if !cands.is_empty() {
                    let h = &cands[self.r.below(cands.len())];
                    let args: Vec<Expr> =
                        h.args.iter().map(|t| self.expr(t, depth - 1)).collect();
                    return Expr::App(b(Expr::Var(h.name.clone())), args);
                }
            }
            12 => {
                // Ord family at this exact type — the A16 structural
                // compare and the OrdFromCmp max/min derivations.
                if ty.showable() {
                    return match self.r.below(4) {
                        0 => Expr::Call(
                            P::MaxP,
                            vec![self.pinned(ty, depth - 1), self.expr(ty, depth - 1)],
                        ),
                        1 => Expr::Call(
                            P::MinP,
                            vec![self.pinned(ty, depth - 1), self.expr(ty, depth - 1)],
                        ),
                        2 => Expr::Call(
                            P::Maximum,
                            vec![Expr::Cons(
                                b(self.expr(ty, depth - 1)),
                                b(self.expr(&Ty::list(ty.clone()), depth - 1)),
                            )],
                        ),
                        _ => Expr::Call(
                            P::Minimum,
                            vec![Expr::Cons(
                                b(self.expr(ty, depth - 1)),
                                b(self.expr(&Ty::list(ty.clone()), depth - 1)),
                            )],
                        ),
                    };
                }
            }
            _ => {}
        }
        // Type-directed productions.
        match ty {
            Ty::Int => self.int_expr(depth),
            Ty::Integer => self.integer_expr(depth),
            Ty::Number => self.number_expr(depth),
            Ty::Bool => self.bool_expr(depth),
            Ty::Str => self.str_expr(depth),
            Ty::Ordering => self.ordering_expr(depth),
            Ty::List(t) => self.list_expr(t, depth),
            Ty::Pair(a, bt) => self.pair_expr(a, bt, depth),
            Ty::Maybe(t) => self.maybe_expr(t, depth),
            Ty::Fun(a, bt) => self.fun_expr(a, bt, depth),
            Ty::Hm(k, v) => {
                let (k, v) = ((**k).clone(), (**v).clone());
                self.hm_expr(&k, &v, depth)
            }
        }
    }

    /// A map-typed expression: insert/delete chains over let-bound bases,
    /// fromList leaves, annotated hmEmpty. Reaches back into `expr`, so
    /// the generic wrappers (if/let/case arms, scoped-variable reuse, $,
    /// id/const) apply at map type too — a let-bound map read again after
    /// later derivations is exactly the held-old-version shape the
    /// persistent representation must honor.
    fn hm_expr(&mut self, k: &Ty, v: &Ty, depth: usize) -> Expr {
        let mty = Ty::hm(k.clone(), v.clone());
        // A write's key may read a map version in scope (a third of the
        // time one is there): the writes encode the key before they touch
        // the store, and this keeps that order probed too (hm_sibling_key).
        let sibling = if self.r.chance(1, 3) { self.scoped_map(&mty) } else { None };
        match self.r.below(8) {
            0 | 1 => {
                let key = match &sibling {
                    Some(other) => self.hm_sibling_key(k, other),
                    None => self.hm_key_expr(k, depth - 1),
                };
                let val = self.expr(v, depth - 1);
                let m = self.expr(&mty, depth - 1);
                Expr::Call(P::HmInsert, vec![key, val, m])
            }
            2 => {
                let key = match &sibling {
                    Some(other) => self.hm_sibling_key(k, other),
                    None => self.expr(k, depth - 1),
                };
                let m = self.expr(&mty, depth - 1);
                Expr::Call(P::HmDelete, vec![key, m])
            }
            3 => {
                // A map-typed let: the bound base stays in scope for the
                // body's whole derivation, so it can be reused at several
                // depths (scoped_var picks it up inside `expr`).
                let name = self.fresh_var();
                let rhs = self.expr(&mty, depth - 1);
                self.scope.push((name.clone(), mty.clone()));
                let body = self.expr(&mty, depth - 1);
                self.scope.pop();
                Expr::Let(name, b(rhs), b(body))
            }
            4..=6 => Expr::Call(
                P::HmFromList,
                vec![self.hm_entries(k, v, depth - 1)],
            ),
            _ => Expr::Annot(b(Expr::Call(P::HmEmpty, vec![])), mty),
        }
    }

    /// A map variable of type `mty` in scope, if any (the hm sites use it
    /// as the SIBLING version a key reads — see `hm_sibling_key`).
    fn scoped_map(&mut self, mty: &Ty) -> Option<String> {
        let hits: Vec<&(String, Ty)> =
            self.scope.iter().filter(|(_, t)| t == mty).collect();
        if hits.is_empty() {
            return None;
        }
        let i = self.r.below(hits.len());
        Some(hits[i].0.clone())
    }

    /// A key of type `k` whose scalar leaves are all computed from
    /// `hmSize other` — `other` a map variable of the SAME family as the
    /// map the key is used against (H1). Encoding a structural key forces
    /// its components, and this component reads another version, which
    /// reroots the family's shared store in the middle of the read: a
    /// reader that fetched the store before encoding answered for the
    /// wrong version. A scalar key is forced before the call, so the
    /// scalar shapes pin that the read stays right there too. The sizes
    /// are small (0..4), so the keys land among the atoms often enough to
    /// hit.
    fn hm_sibling_key(&mut self, k: &Ty, other: &str) -> Expr {
        let size = Expr::Call(P::HmSize, vec![Expr::Var(other.to_string())]);
        match k {
            Ty::Int => {
                if self.r.chance(1, 2) {
                    size
                } else {
                    Expr::Bin(Bin::Add, b(size), b(Expr::IntLit(self.r.below(3) as i64 - 1)))
                }
            }
            Ty::Number => Expr::Annot(
                b(Expr::Call(P::FromIntegralN, vec![size])),
                Ty::Number,
            ),
            Ty::Str => Expr::Call(P::ShowP, vec![Expr::Annot(b(size), Ty::Int)]),
            Ty::Bool => Expr::Call(P::Even, vec![size]),
            Ty::List(t) => {
                let head = self.hm_sibling_key(t, other);
                if self.r.chance(1, 2) {
                    Expr::ListLit(vec![head])
                } else {
                    Expr::Cons(b(head), b(self.atom(k)))
                }
            }
            Ty::Pair(a, bt) => match self.r.below(3) {
                0 => Expr::MkPair(b(self.hm_sibling_key(a, other)), b(self.atom(bt))),
                1 => Expr::MkPair(b(self.atom(a)), b(self.hm_sibling_key(bt, other))),
                _ => Expr::MkPair(
                    b(self.hm_sibling_key(a, other)),
                    b(self.hm_sibling_key(bt, other)),
                ),
            },
            Ty::Maybe(t) => Expr::Just(b(self.hm_sibling_key(t, other))),
            Ty::Integer | Ty::Ordering | Ty::Fun(..) | Ty::Hm(..) => {
                unreachable!("not a key type: {k:?}")
            }
        }
    }

    /// A literal key for a write in the versioned-key probe: an atom (a
    /// Number scalar through the no-negative-zero atom, as `hm_key_expr`).
    fn hm_literal_key(&mut self, k: &Ty) -> Expr {
        if *k == Ty::Number {
            self.number_key_atom()
        } else {
            self.atom(k)
        }
    }

    /// The MIRROR of a literal key `kw`: the same key value, spelled so
    /// that evaluating it reads `hmSize other` first — every literal leaf
    /// `L` becomes `if hmSize other < 0 then <another atom> else L` (a
    /// size is never negative, so the value is `L`; a leafless `[]` or
    /// `Nothing` is wrapped whole). Used against the version the write of
    /// `kw` did NOT produce, the mirror is exactly the key on which the two
    /// versions differ, so a read that answers for the wrong version is
    /// caught every time, not only when a random key happens to collide.
    fn hm_mirror_key(&mut self, kw: &Expr, k: &Ty, other: &str) -> Expr {
        let wrap = |g: &mut Self, e: Expr, ty: &Ty| {
            let size = Expr::Call(P::HmSize, vec![Expr::Var(other.to_string())]);
            let alt = g.hm_literal_key(ty);
            Expr::If(b(Expr::Bin(Bin::Lt, b(size), b(Expr::IntLit(0)))), b(alt), b(e))
        };
        match (kw, k) {
            (Expr::ListLit(xs), Ty::List(t)) if !xs.is_empty() => Expr::ListLit(
                xs.iter().map(|x| self.hm_mirror_key(x, t, other)).collect(),
            ),
            (Expr::MkPair(a, x), Ty::Pair(ta, tx)) => Expr::MkPair(
                b(self.hm_mirror_key(a, ta, other)),
                b(self.hm_mirror_key(x, tx, other)),
            ),
            (Expr::Just(x), Ty::Maybe(t)) => Expr::Just(b(self.hm_mirror_key(x, t, other))),
            _ => wrap(self, kw.clone(), k),
        }
    }

    /// The versioned-KEY read probe (H1): a base map and one derivation of
    /// it (an insert or a delete of a literal key, so the two are one
    /// version family differing on that key), then `p` (hmLookup or
    /// hmMember) on one of them with a key that reads the OTHER — the key
    /// is encoded while the read runs, and the encoding reroots the
    /// family. Half the time the key is the mirror of the written key
    /// (`hm_mirror_key`: the read is then sensitive to the version it
    /// answers for), else a size-derived key (`hm_sibling_key`). Both
    /// directions: the older version read with a key reading the newer,
    /// and the reverse.
    fn hm_sibling_read(&mut self, p: P, k: &Ty, v: &Ty, depth: usize) -> Expr {
        // Three quarters structural keys: a scalar key is forced before
        // the call, so only a structural key is encoded DURING the read.
        let structural = gen_structural_key_ty(&mut self.r);
        let k = if self.r.chance(3, 4) { &structural } else { k };
        let mty = Ty::hm(k.clone(), v.clone());
        let base = self.fresh_var();
        let base_e = self.expr(&mty, depth - 1);
        self.scope.push((base.clone(), mty.clone()));
        let kw = self.hm_literal_key(k);
        let derived_e = if self.r.chance(1, 2) {
            let val = self.expr(v, depth - 1);
            Expr::Call(P::HmInsert, vec![kw.clone(), val, Expr::Var(base.clone())])
        } else {
            Expr::Call(P::HmDelete, vec![kw.clone(), Expr::Var(base.clone())])
        };
        let derived = self.fresh_var();
        self.scope.push((derived.clone(), mty.clone()));
        let (read, other) = if self.r.chance(1, 2) {
            (base.clone(), derived.clone())
        } else {
            (derived.clone(), base.clone())
        };
        let key = if self.r.chance(1, 2) {
            self.hm_mirror_key(&kw, k, &other)
        } else {
            self.hm_sibling_key(k, &other)
        };
        self.scope.pop();
        self.scope.pop();
        let body = Expr::Call(p, vec![Expr::Annot(b(key), k.clone()), Expr::Var(read)]);
        Expr::Let(base, b(base_e), b(Expr::Let(derived, b(derived_e), b(body))))
    }

    fn scoped_var(&mut self, ty: &Ty) -> Option<Expr> {
        let hits: Vec<&(String, Ty)> =
            self.scope.iter().filter(|(_, t)| t == ty).collect();
        if hits.is_empty() {
            return None;
        }
        let i = self.r.below(hits.len());
        Some(Expr::Var(hits[i].0.clone()))
    }

    /// A depth-0 value of `ty`.
    /// A range operand: an atom, or — when the range is one of the
    /// near-bound Int ranges — half the time an Int within three of
    /// maxBound or minBound, so the three operands land below, at and
    /// (after a wrap) beyond a bound in every combination.
    fn range_operand(&mut self, ty: &Ty, near_bound: bool) -> Expr {
        if near_bound && self.r.chance(1, 2) {
            let k = self.r.below(4) as i64;
            if self.r.chance(1, 2) {
                Expr::IntLit(i64::MAX - k)
            } else {
                Expr::IntLit(i64::MIN + k)
            }
        } else {
            self.atom(ty)
        }
    }

    fn atom(&mut self, ty: &Ty) -> Expr {
        match ty {
            Ty::Int => Expr::IntLit(self.r.below(21) as i64 - 5),
            Ty::Integer => self.integer_atom(),
            Ty::Number => self.number_atom(),
            Ty::Bool => Expr::BoolLit(self.r.chance(1, 2)),
            Ty::Str => self.str_atom(),
            Ty::Ordering => Expr::OrdLit(match self.r.below(3) {
                0 => std::cmp::Ordering::Less,
                1 => std::cmp::Ordering::Equal,
                _ => std::cmp::Ordering::Greater,
            }),
            Ty::List(t) => {
                let n = self.r.below(4);
                let xs = (0..n).map(|_| self.atom(t)).collect();
                Expr::ListLit(xs)
            }
            Ty::Pair(a, bt) => Expr::MkPair(b(self.atom(a)), b(self.atom(bt))),
            Ty::Maybe(t) => {
                if self.r.chance(1, 3) {
                    Expr::Nothing
                } else {
                    Expr::Just(b(self.atom(t)))
                }
            }
            Ty::Hm(k, v) => {
                // hmEmpty (annotated: nothing else pins the key/value
                // types) or a literal fromList.
                if self.r.chance(1, 3) {
                    return Expr::Annot(
                        b(Expr::Call(P::HmEmpty, vec![])),
                        ty.clone(),
                    );
                }
                let pair = Ty::pair((**k).clone(), (**v).clone());
                let n = self.r.below(4);
                let entries = (0..n)
                    .map(|_| {
                        if **k == Ty::Number {
                            // never a negative-zero scalar key (hm_key_expr)
                            Expr::MkPair(b(self.number_key_atom()), b(self.atom(v)))
                        } else {
                            self.atom(&pair)
                        }
                    })
                    .collect();
                Expr::Call(
                    P::HmFromList,
                    vec![Expr::Annot(
                        b(Expr::ListLit(entries)),
                        Ty::list(pair),
                    )],
                )
            }
            Ty::Fun(a, bt) => {
                // Prefer a first-class prelude reference when one fits —
                // `id`, `($)` at matching instantiations — else a lambda.
                if **a == **bt && self.r.chance(1, 3) {
                    return Expr::FunRef(P::Id);
                }
                let p = self.fresh_var();
                self.scope.push((p.clone(), (**a).clone()));
                let body = self.atom(bt);
                self.scope.pop();
                Expr::Lam(vec![p], b(body))
            }
        }
    }

    /// A Number literal. Mostly integer syntax — the spelling whose
    /// lowering at Number used to keep Lua's integer subtype — including
    /// `-0` (a negative zero), 2^53 + 1 (rounds to 2^53), 2^62 (whose
    /// double is twice itself exactly, and whose int64 double wraps) and
    /// 3037000500 (the smallest integer whose square passes 2^63); some
    /// decimal/exponent syntax. Every magnitude stays below 2^63 so the
    /// growth budget (see `number_expr`) holds.
    fn number_atom(&mut self) -> Expr {
        const LITS: &[(&str, f64)] = &[
            ("0", 0.0),
            ("-0", -0.0),
            ("1", 1.0),
            ("2", 2.0),
            ("3", 3.0),
            ("-1", -1.0),
            ("-3", -3.0),
            ("7", 7.0),
            ("10", 10.0),
            ("0.5", 0.5),
            ("2.5", 2.5),
            ("-1.5", -1.5),
            ("-0.5", -0.5),
            ("-0.25", -0.25),
            ("0.1", 0.1),
            ("1e-3", 1e-3),
            ("1.5e3", 1.5e3),
            ("3037000500", 3037000500.0),
            ("9007199254740993", 9007199254740992.0),
            ("4611686018427387904", 4611686018427387904.0),
            ("1000000000000000", 1e15),
            ("12345678", 12345678.0),
        ];
        if self.r.chance(2, 3) {
            // small integer syntax, the common case
            let n = self.r.below(21) as i64 - 5;
            const SMALL: &[&str] = &[
                "-5", "-4", "-3", "-2", "-1", "0", "1", "2", "3", "4", "5", "6", "7",
                "8", "9", "10", "11", "12", "13", "14", "15",
            ];
            return Expr::NumLit { text: SMALL[(n + 5) as usize], value: n as f64 };
        }
        let (text, value) = LITS[self.r.below(LITS.len())];
        Expr::NumLit { text, value }
    }

    /// A Number operand for the roundings to Int only: the magnitudes at
    /// and beyond 2^63 that GHC's `fromInteger . floor` wraps modulo 2^64
    /// (2^63 itself, which is `minBound`; 2^63 +/- one ulp; 1e19 and
    /// 9.3e18, whose wraps are negative; 1e30 and 2.5e30; 1e300, a
    /// multiple of 2^64, so 0), the half-way values just past 2^52 (where
    /// the double's spacing is exactly 1/2, so `round`'s tie rule meets
    /// the last fractions a double can hold), and the three non-finite
    /// quotients `1 / 0`, `(-1) / 0` and `0 / 0`, which round to 0. These
    /// never enter Number arithmetic or a `show` — the rounding consumes
    /// them — so the Number budget below is untouched.
    fn rounding_operand(&mut self) -> Expr {
        const LITS: &[(&str, f64)] = &[
            ("9223372036854775808", 9223372036854775808.0),
            ("-9223372036854775808", -9223372036854775808.0),
            ("9223372036854777856", 9223372036854777856.0),
            ("-9223372036854777856", -9223372036854777856.0),
            ("9223372036854774784", 9223372036854774784.0),
            ("1e19", 1e19),
            ("-1e19", -1e19),
            ("9.3e18", 9.3e18),
            ("1e30", 1e30),
            ("-1e30", -1e30),
            ("2.5e30", 2.5e30),
            ("1e300", 1e300),
            ("-1e300", -1e300),
            ("4503599627370496.5", 4503599627370496.5),
            ("4503599627370497.5", 4503599627370497.5),
            ("-4503599627370496.5", -4503599627370496.5),
            ("-0.49999999999999994", -0.49999999999999994),
        ];
        if self.r.chance(1, 4) {
            let (num, nt) = [("1", 1.0), ("-1", -1.0), ("0", 0.0)][self.r.below(3)];
            return Expr::Bin(
                Bin::Div,
                b(Expr::NumLit { text: num, value: nt }),
                b(Expr::NumLit { text: "0", value: 0.0 }),
            );
        }
        let (text, value) = LITS[self.r.below(LITS.len())];
        Expr::NumLit { text, value }
    }

    /// A Number expression. The magnitude budget: an atom is below 2^63;
    /// `+`/`-` at most double a level's magnitude; `*` takes a small
    /// literal factor (|k| <= 9), or multiplies two literal atoms (below
    /// 2^126); `^` takes a literal base and an exponent up to 3 (below
    /// 2^189); `/` takes a nonzero literal divisor of magnitude >= 1/4;
    /// `sum` adds a short list; `fromIntegral` of an Integer brings in at
    /// most the Integer budget's 2^127. Depth is bounded, so no value
    /// reaches the double's range — no infinity, no NaN, and the IEEE
    /// results in the reference are the host's bit for bit.
    fn number_expr(&mut self, depth: usize) -> Expr {
        match self.r.below(17) {
            0 | 1 | 2 => {
                let op = if self.r.chance(1, 2) { Bin::Add } else { Bin::Sub };
                Expr::Bin(
                    op,
                    b(self.expr(&Ty::Number, depth - 1)),
                    b(self.expr(&Ty::Number, depth - 1)),
                )
            }
            3 | 4 => {
                const FACTORS: &[(&str, f64)] = &[
                    ("-9", -9.0), ("-3", -3.0), ("-1", -1.0), ("0", 0.0), ("2", 2.0),
                    ("3", 3.0), ("9", 9.0), ("0.5", 0.5), ("-2.5", -2.5), ("1.5", 1.5),
                ];
                let (text, value) = FACTORS[self.r.below(FACTORS.len())];
                let lit = Expr::NumLit { text, value };
                let x = self.expr(&Ty::Number, depth - 1);
                if self.r.chance(1, 2) {
                    Expr::Bin(Bin::Mul, b(x), b(lit))
                } else {
                    Expr::Bin(Bin::Mul, b(lit), b(x))
                }
            }
            5 => {
                // product of two literal atoms: the 2^63 wrap probe
                Expr::Bin(Bin::Mul, b(self.number_atom()), b(self.number_atom()))
            }
            6 => {
                const DIVISORS: &[(&str, f64)] = &[
                    ("2", 2.0), ("-2", -2.0), ("0.5", 0.5), ("4", 4.0), ("-0.25", -0.25),
                    ("3", 3.0), ("7", 7.0), ("1000000000000000", 1e15),
                ];
                let (text, value) = DIVISORS[self.r.below(DIVISORS.len())];
                Expr::Bin(
                    Bin::Div,
                    b(self.expr(&Ty::Number, depth - 1)),
                    b(Expr::NumLit { text, value }),
                )
            }
            7 => Expr::Call(
                P::PowN,
                vec![self.number_atom(), Expr::IntLit(self.r.below(4) as i64)],
            ),
            8 => {
                let p = [P::NegateN, P::AbsN, P::SignumN][self.r.below(3)].clone();
                Expr::Call(p, vec![self.expr(&Ty::Number, depth - 1)])
            }
            9 => Expr::Annot(
                b(Expr::Call(P::FromIntegralN, vec![self.expr(&Ty::Int, depth - 1)])),
                Ty::Number,
            ),
            10 => Expr::Call(P::SumN, vec![self.expr(&Ty::list(Ty::Number), depth - 1)]),
            13 => {
                // Integer -> Number: a 20-24 digit literal is 3-4 limbs,
                // and the arithmetic over it grows to 5; the conversion
                // past 2^72 is the one that has to round by hand.
                Expr::Annot(
                    b(Expr::Call(P::FromIntegralIN, vec![self.expr(&Ty::Integer, depth - 1)])),
                    Ty::Number,
                )
            }
            11 => {
                // head with syntactic-cons evidence.
                let h = self.expr(&Ty::Number, depth - 1);
                let t = self.expr(&Ty::list(Ty::Number), depth - 1);
                Expr::Call(P::Head, vec![Expr::Cons(b(h), b(t))])
            }
            12 => {
                let p = if self.r.chance(1, 2) { P::Foldr } else { P::Foldl };
                let f = self.pinned(
                    &Ty::fun(Ty::Number, Ty::fun(Ty::Number, Ty::Number)),
                    depth - 1,
                );
                let z = self.expr(&Ty::Number, depth - 1);
                let xs = self.expr(&Ty::list(Ty::Number), depth - 1);
                Expr::Call(p, vec![f, z, xs])
            }
            16 => self.read_show(&Ty::Number, depth),
            _ => self.atom(&Ty::Number),
        }
    }

    fn integer_atom(&mut self) -> Expr {
        if self.r.chance(1, 3) {
            // A 20-24 digit literal: multi-limb by construction, far past
            // both float precision (2^53) and Int range (2^63), and small
            // enough that the whole-program growth budget (≤ ~×9 per
            // production level) keeps every value inside i128.
            let hi = (self.r.next() % 90_000 + 10_000) as i128; // 5 digits
            let lo = (self.r.next() % 10_000_000_000_000_000_000) as i128; // ≤ 19
            let mag = hi * 10_000_000_000_000_000_000i128 + lo;
            Expr::IntegerLit(if self.r.chance(1, 2) { -mag } else { mag })
        } else {
            Expr::IntegerLit(self.r.below(21) as i128 - 5)
        }
    }

    fn str_atom(&mut self) -> Expr {
        const COMMON: &[u8] = b"abcxyz012 ,;";
        let n = self.r.below(7);
        let mut s = String::new();
        for _ in 0..n {
            if self.r.chance(1, 8) {
                // The characters whose literal syntax and show output are
                // escape sequences.
                s.push(['"', '\\', '\n', '\t'][self.r.below(4)]);
            } else {
                s.push(COMMON[self.r.below(COMMON.len())] as char);
            }
        }
        Expr::StrLit(s)
    }

    fn int_expr(&mut self, depth: usize) -> Expr {
        match self.r.below(16) {
            0 | 1 | 2 => {
                let op = [Bin::Add, Bin::Sub, Bin::Mul][self.r.below(3)];
                Expr::Bin(
                    op,
                    b(self.expr(&Ty::Int, depth - 1)),
                    b(self.expr(&Ty::Int, depth - 1)),
                )
            }
            3 => Expr::DivMod(
                self.r.chance(1, 2),
                b(self.expr(&Ty::Int, depth - 1)),
                1 + self.r.below(9) as i64,
            ),
            4 => {
                let t = gen_ty(&mut self.r, 1, false);
                Expr::Call(P::Length, vec![self.pinned(&Ty::list(t), depth - 1)])
            }
            5 => Expr::Call(P::Sum, vec![self.expr(&Ty::list(Ty::Int), depth - 1)]),
            6 => {
                // head with syntactic-cons evidence.
                let h = self.expr(&Ty::Int, depth - 1);
                let t = self.expr(&Ty::list(Ty::Int), depth - 1);
                Expr::Call(P::Head, vec![Expr::Cons(b(h), b(t))])
            }
            7 => {
                // foldr/foldl over Int.
                let p = if self.r.chance(1, 2) { P::Foldr } else { P::Foldl };
                let f = self.pinned(
                    &Ty::fun(Ty::Int, Ty::fun(Ty::Int, Ty::Int)),
                    depth - 1,
                );
                let z = self.expr(&Ty::Int, depth - 1);
                let xs = self.expr(&Ty::list(Ty::Int), depth - 1);
                Expr::Call(p, vec![f, z, xs])
            }
            8 => {
                let t = gen_ty(&mut self.r, 1, false);
                if self.r.chance(1, 2) {
                    let pt = Ty::pair(Ty::Int, t);
                    Expr::Call(P::Fst, vec![self.pinned(&pt, depth - 1)])
                } else {
                    let pt = Ty::pair(t, Ty::Int);
                    Expr::Call(P::Snd, vec![self.pinned(&pt, depth - 1)])
                }
            }
            9 => {
                // hmSize: neither key nor value flows anywhere — the map
                // expression pins itself. Half the time, sizes of a base
                // AND a derivation of it — the size counter must survive
                // rerooting in both directions.
                let k = gen_key_ty(&mut self.r, 1);
                let v = gen_ty(&mut self.r, 1, false);
                let mty = Ty::hm(k, v);
                if self.r.chance(1, 2) {
                    let name = self.fresh_var();
                    let base = self.expr(&mty, depth - 1);
                    self.scope.push((name.clone(), mty.clone()));
                    let derived = self.expr(&mty, depth - 1);
                    self.scope.pop();
                    let body = Expr::Bin(
                        Bin::Add,
                        b(Expr::Call(P::HmSize, vec![derived])),
                        b(Expr::Call(P::HmSize, vec![Expr::Var(name.clone())])),
                    );
                    return Expr::Let(name, b(base), b(body));
                }
                let m = self.expr(&mty, depth - 1);
                Expr::Call(P::HmSize, vec![m])
            }
            10 => {
                let p = [P::NegateInt, P::AbsInt, P::SignumInt][self.r.below(3)].clone();
                Expr::Call(p, vec![self.expr(&Ty::Int, depth - 1)])
            }
            11 => {
                // A NEGATIVE literal divisor, -2 .. -9: `0 `div` (-5)` is
                // a -0.0 Int on a doubles-only host, and the remainder
                // takes the divisor's sign.
                Expr::DivMod(
                    self.r.chance(1, 2),
                    b(self.expr(&Ty::Int, depth - 1)),
                    -(2 + self.r.below(8) as i64),
                )
            }
            12 => self.read_show(&Ty::Int, depth),
            13 => {
                // Number -> Int on a literal: the atom set has the ties
                // (0.5, 2.5, -1.5, -0.5), the small negatives whose
                // ceiling/truncation/rounding is a zero (-0.5, -0.25, `-0`)
                // and the big integer spellings up to 2^62; a third of the
                // operands come from `rounding_operand` instead — the
                // magnitudes past 2^63 that GHC wraps modulo 2^64 and the
                // non-finite quotients that round to 0 (N12).
                let p = [P::Truncate, P::Ceiling, P::Floor, P::Round][self.r.below(4)].clone();
                let operand = if self.r.chance(1, 3) { self.rounding_operand() } else { self.number_atom() };
                Expr::Call(p, vec![operand])
            }
            _ => self.atom(&Ty::Int),
        }
    }

    fn integer_expr(&mut self, depth: usize) -> Expr {
        match self.r.below(11) {
            0 | 1 => {
                let op = if self.r.chance(1, 2) { Bin::Add } else { Bin::Sub };
                Expr::Bin(
                    op,
                    b(self.expr(&Ty::Integer, depth - 1)),
                    b(self.expr(&Ty::Integer, depth - 1)),
                )
            }
            2 => {
                // Multiplication by a small LITERAL only: exercises the
                // limb-carry path on 20+-digit operands while bounding
                // per-level growth at ×9 (the i128 headroom budget).
                let lit = self.r.below(19) as i128 - 9;
                Expr::Bin(
                    Bin::Mul,
                    b(self.expr(&Ty::Integer, depth - 1)),
                    b(Expr::IntegerLit(lit)),
                )
            }
            3 => Expr::DivMod(
                self.r.chance(1, 2),
                b(self.expr(&Ty::Integer, depth - 1)),
                1 + self.r.below(9) as i64,
            ),
            4 => Expr::Call(P::NegateI, vec![self.expr(&Ty::Integer, depth - 1)]),
            5 => Expr::Call(P::AbsI, vec![self.expr(&Ty::Integer, depth - 1)]),
            6 => Expr::Call(P::ToInteger, vec![self.expr(&Ty::Int, depth - 1)]),
            7 => Expr::Call(
                P::SumI,
                vec![self.expr(&Ty::list(Ty::Integer), depth - 1)],
            ),
            10 => self.read_show(&Ty::Integer, depth),
            _ => self.atom(&Ty::Integer),
        }
    }

    fn bool_expr(&mut self, depth: usize) -> Expr {
        match self.r.below(11) {
            0 | 1 => {
                // Eq/Ord operators at ANY fun-free type — the scalar paths
                // for Int/Integer/Bool/String/Ordering, the A16 structural
                // walkers for containers. The lhs pins the operand type
                // (a Bool result determines nothing).
                let t = gen_ty(&mut self.r, 2, false);
                let op = [Bin::Eq, Bin::Ne, Bin::Lt, Bin::Le][self.r.below(4)];
                Expr::Bin(
                    op,
                    b(self.pinned(&t, depth - 1)),
                    b(self.expr(&t, depth - 1)),
                )
            }
            2 => {
                let op = if self.r.chance(1, 2) { Bin::And } else { Bin::Or };
                Expr::Bin(
                    op,
                    b(self.expr(&Ty::Bool, depth - 1)),
                    b(self.expr(&Ty::Bool, depth - 1)),
                )
            }
            3 => Expr::Not(b(self.expr(&Ty::Bool, depth - 1))),
            4 => {
                let t = gen_ty(&mut self.r, 1, false);
                Expr::Call(P::Null, vec![self.pinned(&Ty::list(t), depth - 1)])
            }
            5 => {
                // elem: structural Eq through the Foldable generic.
                let t = gen_ty(&mut self.r, 1, false);
                let x = self.pinned(&t, depth - 1);
                let xs = self.expr(&Ty::list(t), depth - 1);
                Expr::Call(P::Elem, vec![x, xs])
            }
            6 => {
                // hmMember; half the time the versioned-key probe
                // (hm_sibling_read).
                let k = gen_key_ty(&mut self.r, 1);
                let v = gen_ty(&mut self.r, 1, false);
                if self.r.chance(1, 2) {
                    return self.hm_sibling_read(P::HmMember, &k, &v, depth);
                }
                let key = self.pinned(&k, depth - 1);
                let m = self.expr(&Ty::hm(k, v), depth - 1);
                Expr::Call(P::HmMember, vec![key, m])
            }
            7 => {
                let p = if self.r.chance(1, 2) { P::Even } else { P::Odd };
                let t = if self.r.chance(1, 2) { Ty::Int } else { Ty::Integer };
                Expr::Call(p, vec![self.pinned(&t, depth - 1)])
            }
            10 => self.read_show(&Ty::Bool, depth),
            _ => self.atom(&Ty::Bool),
        }
    }

    fn str_expr(&mut self, depth: usize) -> Expr {
        match self.r.below(9) {
            0 | 1 => Expr::Call(
                P::Append,
                vec![
                    self.expr(&Ty::Str, depth - 1),
                    self.expr(&Ty::Str, depth - 1),
                ],
            ),
            2 | 3 => {
                // show at a random fun-free type (pinned: show's argument
                // type flows nowhere).
                let t = gen_ty(&mut self.r, 2, false);
                Expr::Call(P::ShowP, vec![self.pinned(&t, depth - 1)])
            }
            4 => Expr::Call(
                P::Mconcat,
                vec![self.expr(&Ty::list(Ty::Str), depth - 1)],
            ),
            8 => self.read_show(&Ty::Str, depth),
            _ => self.atom(&Ty::Str),
        }
    }

    /// `(read (show e) :: T)` over a pinned `e` of scalar type `T` (show's
    /// operand flows nowhere, so it carries its own pin).
    fn read_show(&mut self, ty: &Ty, depth: usize) -> Expr {
        let e = self.pinned(ty, depth - 1);
        Expr::ReadShow(b(e), ty.clone())
    }

    fn ordering_expr(&mut self, depth: usize) -> Expr {
        if self.r.chance(2, 3) {
            // compare at a random fun-free type (pinned lhs — an Ordering
            // result determines nothing about the operands).
            let t = gen_ty(&mut self.r, 2, false);
            let lhs = self.pinned(&t, depth - 1);
            let rhs = self.expr(&t, depth - 1);
            Expr::Call(P::Cmp, vec![lhs, rhs])
        } else {
            self.atom(&Ty::Ordering)
        }
    }

    fn list_expr(&mut self, elem: &Ty, depth: usize) -> Expr {
        // The running folds take the element types whose arithmetic the
        // existing folds already run at (Int wraps; a Number lambda body
        // multiplies by literals only; String appends; Bool and Ordering
        // are finite) — never Integer, where one application per element
        // would compound past the i128 headroom budget, as foldl's Int
        // and Number instantiations avoid too.
        let scan_ok = matches!(elem, Ty::Int | Ty::Number | Ty::Bool | Ty::Str | Ty::Ordering);
        match self.r.below(20) {
            0 | 1 => {
                // map with a random source element type.
                let src = gen_ty(&mut self.r, 1, false);
                let f = self.pinned(&Ty::fun(src.clone(), elem.clone()), depth - 1);
                let xs = self.expr(&Ty::list(src), depth - 1);
                Expr::Call(P::Map, vec![f, xs])
            }
            2 => {
                let f = self.pinned(&Ty::fun(elem.clone(), Ty::Bool), depth - 1);
                let xs = self.expr(&Ty::list(elem.clone()), depth - 1);
                Expr::Call(P::Filter, vec![f, xs])
            }
            3 => {
                let p = if self.r.chance(1, 2) { P::Take } else { P::Drop };
                let n = self.expr(&Ty::Int, depth - 1);
                let xs = self.expr(&Ty::list(elem.clone()), depth - 1);
                Expr::Call(p, vec![n, xs])
            }
            4 => Expr::Call(
                P::Reverse,
                vec![self.expr(&Ty::list(elem.clone()), depth - 1)],
            ),
            5 => {
                let a = gen_ty(&mut self.r, 1, false);
                let bt = gen_ty(&mut self.r, 1, false);
                let f = self.pinned(
                    &Ty::fun(a.clone(), Ty::fun(bt.clone(), elem.clone())),
                    depth - 1,
                );
                let xs = self.expr(&Ty::list(a), depth - 1);
                let ys = self.expr(&Ty::list(bt), depth - 1);
                Expr::Call(P::ZipWith, vec![f, xs, ys])
            }
            6 => Expr::Cons(
                b(self.expr(elem, depth - 1)),
                b(self.expr(&Ty::list(elem.clone()), depth - 1)),
            ),
            7 => {
                // sort at the element type (every fun-free type is
                // Ord-comparable; structural for containers).
                Expr::Call(
                    P::Sort,
                    vec![self.expr(&Ty::list(elem.clone()), depth - 1)],
                )
            }
            8 | 9 => {
                // HashMap observers, when the element type fits one:
                // entry pairs come back out of hmToList, keyable elements
                // out of hmKeys, anything out of hmValues.
                if let Ty::Pair(k, v) = elem
                    && k.keyable() {
                        let mty = Ty::hm((**k).clone(), (**v).clone());
                        if self.r.chance(1, 2) {
                            // The versioned probe: bind a base map, derive
                            // two futures from it, and read BOTH toLists
                            // (plus sometimes the base itself) — the
                            // printed result demands old versions after
                            // newer ones exist, in both read orders.
                            let name = self.fresh_var();
                            let base = self.expr(&mty, depth - 1);
                            self.scope.push((name.clone(), mty.clone()));
                            let d1 = self.expr(&mty, depth - 1);
                            let d2 = if self.r.chance(1, 3) {
                                Expr::Var(name.clone())
                            } else {
                                self.expr(&mty, depth - 1)
                            };
                            self.scope.pop();
                            let body = Expr::Call(P::AppendList, vec![
                                Expr::Call(P::HmToList, vec![d1]),
                                Expr::Call(P::HmToList, vec![d2]),
                            ]);
                            return Expr::Let(name, b(base), b(body));
                        }
                        let m = self.expr(&mty, depth - 1);
                        return Expr::Call(P::HmToList, vec![m]);
                    }
                if elem.keyable() && self.r.chance(1, 2) {
                    // hmKeys: the VALUE type flows nowhere in the result —
                    // the map expression's own pins carry it.
                    let v = gen_ty(&mut self.r, 1, false);
                    let m = self.expr(&Ty::hm(elem.clone(), v), depth - 1);
                    return Expr::Call(P::HmKeys, vec![m]);
                }
                // hmValues: the KEY type flows nowhere — pinned likewise.
                let k = gen_key_ty(&mut self.r, 1);
                let m = self.expr(&Ty::hm(k, elem.clone()), depth - 1);
                Expr::Call(P::HmValues, vec![m])
            }
            13 | 14 if matches!(elem, Ty::Int | Ty::Integer) => {
                // A range under a take budget (see Expr::Range). One
                // third of the stepped ranges repeat the start as the
                // second element — the zero step, whose direction is the
                // rule's edge; the small atoms put the limit below,
                // between and beyond the first pair about equally. The
                // budget is never zero, so each range shows at least its
                // first element or its emptiness.
                // A third of the Int ranges put some operands within a
                // few of maxBound/minBound (N11): the `[x .. maxBound]`
                // exit on equality, `efdtInt`'s `y - delta` guard at the
                // top and bottom of the range, the `[x1]`/`[]` short
                // answers, and the wrapping-delta shapes (`[minBound,
                // maxBound .. maxBound]`), all of which the reference
                // computes with base's own wrapping arithmetic.
                let near_bound = *elem == Ty::Int && self.r.chance(1, 3);
                let from = self.range_operand(elem, near_bound);
                let then = match self.r.below(3) {
                    0 => None,
                    1 => Some(b(from.clone())),
                    _ => Some(b(self.range_operand(elem, near_bound))),
                };
                let to = self.range_operand(elem, near_bound);
                let budget = 1 + self.r.below(5);
                Expr::Range { from: b(from), then, to: b(to), budget }
            }
            15 if scan_ok => {
                // scanl: the running fold from a seed at the element type
                // over a source list of any fun-free type.
                let src = gen_ty(&mut self.r, 1, false);
                let f = self.pinned(
                    &Ty::fun(elem.clone(), Ty::fun(src.clone(), elem.clone())),
                    depth - 1,
                );
                let z = self.expr(elem, depth - 1);
                let xs = self.expr(&Ty::list(src), depth - 1);
                Expr::Call(P::Scanl, vec![f, z, xs])
            }
            16 if scan_ok => {
                let f = self.pinned(
                    &Ty::fun(elem.clone(), Ty::fun(elem.clone(), elem.clone())),
                    depth - 1,
                );
                let xs = self.expr(&Ty::list(elem.clone()), depth - 1);
                Expr::Call(P::Scanl1, vec![f, xs])
            }
            17 => {
                let sep = self.expr(elem, depth - 1);
                let xs = self.expr(&Ty::list(elem.clone()), depth - 1);
                Expr::Call(P::Intersperse, vec![sep, xs])
            }
            18 | 19 => {
                // A component of span/break at the element type: the pair
                // type itself (`pair_expr`) arises too rarely from two
                // independently generated types to carry the probe alone.
                let split = self.span_expr(elem, depth);
                let proj = if self.r.chance(1, 2) { P::Fst } else { P::Snd };
                Expr::Call(proj, vec![split])
            }
            _ => {
                let n = self.r.below(4);
                let xs = (0..n).map(|_| self.expr(elem, depth - 1)).collect();
                Expr::ListLit(xs)
            }
        }
    }

    /// `span p xs` or `break p xs` at `([t], [t])`, under a pinned
    /// predicate: the longest prefix deciding `p` one way, paired with the
    /// rest of the list.
    fn span_expr(&mut self, elem: &Ty, depth: usize) -> Expr {
        let p = self.pinned(&Ty::fun(elem.clone(), Ty::Bool), depth - 1);
        let xs = self.expr(&Ty::list(elem.clone()), depth - 1);
        let op = if self.r.chance(1, 2) { P::Span } else { P::Break };
        Expr::Call(op, vec![p, xs])
    }

    /// A pair-typed expression: a literal pair, or at `([t], [t])` one
    /// time in three the whole `span`/`break` pair (printed or
    /// pattern-bound as a pair; the list productions project it).
    fn pair_expr(&mut self, a: &Ty, bt: &Ty, depth: usize) -> Expr {
        if let Ty::List(t) = a
            && a == bt
            && self.r.chance(1, 3)
        {
            return self.span_expr(t, depth);
        }
        Expr::MkPair(b(self.expr(a, depth - 1)), b(self.expr(bt, depth - 1)))
    }

    /// The sort probe (see the module header): `sort` or `sortBy` under a
    /// comparator that may be no total order — `compare`, its flip, `if a
    /// < b then GT else LT` (never EQ, and LT both ways on equals), `if a
    /// == b then GT else compare a b` (GT both ways on equals), and the
    /// constants — over a generated list at a showable element type, or
    /// over a literal `Number` list carrying `0 / 0` among ordinary
    /// atoms, where `sort`'s `>` and `sortBy compare`'s `compare` disagree
    /// on every NaN pair. Returns the expression and its (list) type; the
    /// caller prints it, so the NaN reaches nothing but the sort and show.
    fn sort_probe(&mut self, depth: usize) -> (Expr, Ty) {
        let nan_list = self.r.chance(1, 2);
        let elem = if nan_list {
            Ty::Number
        } else {
            loop {
                let t = gen_ty(&mut self.r, 1, false);
                if t.showable() {
                    break t;
                }
            }
        };
        let xs = if nan_list {
            let n = 2 + self.r.below(12);
            let items = (0..n)
                .map(|_| {
                    if self.r.chance(1, 3) {
                        Expr::NumLit { text: "(0 / 0)", value: f64::NAN }
                    } else {
                        self.number_atom()
                    }
                })
                .collect();
            Expr::ListLit(items)
        } else {
            self.expr(&Ty::list(elem.clone()), depth)
        };
        let ty = Ty::list(elem);
        let pa = self.fresh_var();
        let pb = self.fresh_var();
        let va = || Expr::Var(pa.clone());
        let vb = || Expr::Var(pb.clone());
        let compare = |x: Expr, y: Expr| Expr::App(b(Expr::FunRef(P::Cmp)), vec![x, y]);
        let lam = |body: Expr| Expr::Lam(vec![pa.clone(), pb.clone()], b(body));
        use std::cmp::Ordering::*;
        let cmp = match self.r.below(8) {
            0 => return (Expr::Call(P::Sort, vec![xs]), ty),
            1 => Expr::FunRef(P::Cmp),
            2 => lam(compare(vb(), va())),
            3 => lam(Expr::If(
                b(Expr::Bin(Bin::Lt, b(va()), b(vb()))),
                b(Expr::OrdLit(Greater)),
                b(Expr::OrdLit(Less)),
            )),
            4 => lam(Expr::If(
                b(Expr::Bin(Bin::Eq, b(va()), b(vb()))),
                b(Expr::OrdLit(Greater)),
                b(compare(va(), vb())),
            )),
            5 => lam(Expr::OrdLit(Greater)),
            6 => lam(Expr::OrdLit(Less)),
            _ => lam(Expr::OrdLit(Equal)),
        };
        (Expr::Call(P::SortBy, vec![cmp, xs]), ty)
    }

    /// The max/min probe: `maximum`/`minimum` over a literal `Number`
    /// list, or `max`/`min` of two atoms, where the atoms include `0 / 0`,
    /// `0`, `-0` and `-0.0` beside the ordinary ones — the values on which
    /// GHC's `max`/`min` (`if x <= y then y else x`) differ from a
    /// comparison-by-`compare` or a `>`/`<` test: a NaN is never `<=`
    /// anything, and `0.0 <= -0.0` holds so the fold's argument order
    /// decides the sign of the zero. Returns a `Number` expression the
    /// caller prints, so, as with the sort probe, the NaN reaches nothing
    /// but the selection and `show`.
    fn maxmin_probe(&mut self) -> Expr {
        let atom = |g: &mut Self| match g.r.below(6) {
            0 | 1 => Expr::NumLit { text: "(0 / 0)", value: f64::NAN },
            2 => Expr::NumLit { text: "0.0", value: 0.0 },
            3 => Expr::NumLit { text: "-0.0", value: -0.0 },
            _ => g.number_atom(),
        };
        if self.r.chance(1, 3) {
            let x = atom(self);
            let y = atom(self);
            let p = if self.r.chance(1, 2) { P::MaxP } else { P::MinP };
            return Expr::Call(p, vec![x, y]);
        }
        let n = 1 + self.r.below(6);
        let items = (0..n).map(|_| atom(self)).collect();
        let p = if self.r.chance(1, 2) { P::Maximum } else { P::Minimum };
        Expr::Call(p, vec![Expr::ListLit(items)])
    }

    fn maybe_expr(&mut self, t: &Ty, depth: usize) -> Expr {
        match self.r.below(8) {
            0 => {
                // hmLookup: the key type flows nowhere — the key is
                // pinned, the map expression pins itself. Half the time
                // the versioned-key probe (hm_sibling_read).
                let k = gen_key_ty(&mut self.r, 1);
                if self.r.chance(1, 2) {
                    return self.hm_sibling_read(P::HmLookup, &k, t, depth);
                }
                let key = self.pinned(&k, depth - 1);
                let m = self.expr(&Ty::hm(k, t.clone()), depth - 1);
                Expr::Call(P::HmLookup, vec![key, m])
            }
            1 | 2 => Expr::Nothing,
            _ => Expr::Just(b(self.expr(t, depth - 1))),
        }
    }

    fn fun_expr(&mut self, a: &Ty, ret: &Ty, depth: usize) -> Expr {
        // The poly-where identity, at any a -> a instantiation (A19).
        if let Some(id) = self.poly_iden.clone()
            && a == ret
            && self.r.chance(1, 3)
        {
            return Expr::Var(id);
        }
        // A generated helper used first-class at its exact full type.
        if self.r.chance(1, 4) {
            let want = Ty::fun(a.clone(), ret.clone());
            let cands: Vec<String> = self
                .helpers
                .iter()
                .filter(|h| h.full_ty() == want)
                .map(|h| h.name.clone())
                .collect();
            if !cands.is_empty() {
                return Expr::Var(cands[self.r.below(cands.len())].clone());
            }
        }
        // First-class CONSTRAINED prelude references at matching
        // instantiations — show/compare/max/min/sort/elem force the
        // widened-ref and specialization paths for class methods.
        if self.r.chance(1, 4) {
            if *ret == Ty::Str && a.showable() && self.r.chance(1, 2) {
                return Expr::FunRef(P::ShowP);
            }
            if let Ty::Fun(a2, r2) = ret
                && **a2 == *a
                && a.showable()
            {
                if **r2 == *a {
                    return Expr::FunRef(if self.r.chance(1, 2) {
                        P::MaxP
                    } else {
                        P::MinP
                    });
                }
                if **r2 == Ty::Ordering {
                    return Expr::FunRef(P::Cmp);
                }
            }
            if let Ty::List(t) = a
                && ret == a
                && t.showable()
            {
                return Expr::FunRef(P::Sort);
            }
            if let Ty::List(t) = a
                && **t != Ty::Str // avoid `elem x "..."`-shaped confusion; String is not a list
                && *ret == Ty::Bool
                && t.showable()
            {
                // Partial application of elem — a one-arg section of a
                // two-arrow constrained builtin.
                let x = self.pinned(&t.clone(), depth.saturating_sub(1));
                return Expr::App(b(Expr::FunRef(P::Elem)), vec![x]);
            }
        }
        match self.r.below(8) {
            0 if a == ret => Expr::FunRef(P::Id),
            1 => {
                // const applied once: a -> ret from a ret-value (the
                // partial-application emission; widening when ret is a
                // function type). App (not Call) so the evaluator curries.
                Expr::App(
                    b(Expr::FunRef(P::Const)),
                    vec![self.expr(ret, depth - 1)],
                )
            }
            2 => {
                // (f . g) as a VALUE via composition of generated parts,
                // rendered through a lambda to keep the AST/eval in step.
                let p = self.fresh_var();
                self.scope.push((p.clone(), a.clone()));
                let body = self.expr(ret, depth.saturating_sub(1));
                self.scope.pop();
                Expr::Lam(vec![p], b(body))
            }
            _ => {
                // Multi-parameter lambda when the result is again a
                // function (the flattened N-ary convention path).
                if let Ty::Fun(a2, r2) = ret
                    && self.r.chance(1, 2) {
                        let p1 = self.fresh_var();
                        let p2 = self.fresh_var();
                        self.scope.push((p1.clone(), a.clone()));
                        self.scope.push((p2.clone(), (**a2).clone()));
                        let body = self.expr(r2, depth.saturating_sub(1));
                        self.scope.pop();
                        self.scope.pop();
                        return Expr::Lam(vec![p1, p2], b(body));
                    }
                let p = self.fresh_var();
                self.scope.push((p.clone(), a.clone()));
                let body = self.expr(ret, depth.saturating_sub(1));
                self.scope.pop();
                Expr::Lam(vec![p], b(body))
            }
        }
    }

    // -----------------------------------------------------------------------
    // Generated top-level helpers
    // -----------------------------------------------------------------------

    /// One generated helper: guard chain + where-binds, an eta-padded
    /// definition (fewer patterns than arrows), or the poly-where shape (a
    /// where-bound identity generalized and instantiated at several types —
    /// A19). Returns (source text, desugared lambda for the evaluator) and
    /// registers the signature for later call sites. Guards desugar to an
    /// if-chain and where-binds to lets — exact semantics in a total
    /// fragment, so the reference and the source agree by construction.
    fn gen_helper(&mut self, index: usize) -> (String, Expr) {
        let scope_base = self.scope.len();
        let name = format!("fuzzHelp{index}");
        let out = match self.r.below(3) {
            0 => self.helper_guarded(&name),
            1 => self.helper_eta(&name),
            _ => self.helper_poly_where(&name),
        };
        debug_assert!(
            self.scope.len() == scope_base,
            "helper generation must unwind its scope"
        );
        out
    }

    fn helper_guarded(&mut self, name: &str) -> (String, Expr) {
        let n_args = 1 + self.r.below(3);
        let args: Vec<Ty> = (0..n_args)
            .map(|_| {
                let fun_ok = self.r.chance(1, 4);
                gen_ty(&mut self.r, 1, fun_ok)
            })
            .collect();
        let ret = gen_ty(&mut self.r, 2, false);
        let params: Vec<String> = (0..n_args).map(|_| self.fresh_var()).collect();
        for (p, t) in params.iter().zip(&args) {
            self.scope.push((p.clone(), t.clone()));
        }
        let mut wheres: Vec<(String, Expr)> = Vec::new();
        for _ in 0..self.r.below(3) {
            let wt = gen_ty(&mut self.r, 1, false);
            let rhs = self.pinned(&wt, 2);
            let wname = self.fresh_var();
            self.scope.push((wname.clone(), wt));
            wheres.push((wname, rhs));
        }
        let mut guards: Vec<(Expr, Expr)> = Vec::new();
        for _ in 0..(1 + self.r.below(2)) {
            let g = self.bool_expr(2);
            let arm = self.expr(&ret, 2);
            guards.push((g, arm));
        }
        let last = self.expr(&ret, 2);
        for _ in 0..(n_args + wheres.len()) {
            self.scope.pop();
        }

        let sig_ty: Vec<String> =
            args.iter().map(Ty::render).chain([ret.render()]).collect();
        let mut src = format!(
            "{name} :: {}\n{name} {}\n",
            sig_ty.join(" -> "),
            params.join(" ")
        );
        for (g, arm) in &guards {
            src.push_str(&format!("    | {} = {}\n", render(g), render(arm)));
        }
        src.push_str(&format!("    | otherwise = {}\n", render(&last)));
        if !wheres.is_empty() {
            src.push_str("    where\n");
            for (w, rhs) in &wheres {
                src.push_str(&format!("        {w} = {}\n", render(rhs)));
            }
        }

        let mut body = last;
        for (g, arm) in guards.into_iter().rev() {
            body = Expr::If(b(g), b(arm), b(body));
        }
        for (w, rhs) in wheres.into_iter().rev() {
            body = Expr::Let(w, b(rhs), b(body));
        }
        self.helpers.push(HelperSig { name: name.into(), args, ret });
        (src, Expr::Lam(params, b(body)))
    }

    fn helper_eta(&mut self, name: &str) -> (String, Expr) {
        // Two arrows declared, ONE pattern bound: the body is a
        // function-typed expression and the emission pads the arity.
        let t1 = gen_ty(&mut self.r, 1, false);
        let t2 = gen_ty(&mut self.r, 1, false);
        let ret = gen_ty(&mut self.r, 1, false);
        let p1 = self.fresh_var();
        self.scope.push((p1.clone(), t1.clone()));
        let body = self.expr(&Ty::fun(t2.clone(), ret.clone()), 3);
        self.scope.pop();
        let src = format!(
            "{name} :: {} -> {} -> {}\n{name} {p1} = {}\n",
            t1.render(),
            t2.render(),
            ret.render(),
            render(&body)
        );
        self.helpers.push(HelperSig { name: name.into(), args: vec![t1, t2], ret });
        (src, Expr::Lam(vec![p1], b(body)))
    }

    fn helper_poly_where(&mut self, name: &str) -> (String, Expr) {
        // A where-bound identity with NO signature, used at Bool (the
        // guard), Int (a discarded const argument), the return type, and
        // whatever instantiations the random layer adds through
        // `poly_iden` — compiles only because where-binds generalize.
        let t1 = gen_ty(&mut self.r, 1, false);
        let ret = gen_ty(&mut self.r, 2, false);
        let p1 = self.fresh_var();
        self.fresh += 1;
        let iden = format!("pf{}", self.fresh);
        let xv = self.fresh_var();
        self.scope.push((p1.clone(), t1.clone()));
        self.poly_iden = Some(iden.clone());
        let g = self.bool_expr(2);
        let cond = Expr::App(b(Expr::Var(iden.clone())), vec![g]);
        let keep = self.expr(&ret, 2);
        let junk = self.expr(&Ty::Int, 1);
        let arm1 = Expr::Call(
            P::Const,
            vec![
                Expr::App(b(Expr::Var(iden.clone())), vec![keep]),
                Expr::Annot(
                    b(Expr::App(b(Expr::Var(iden.clone())), vec![junk])),
                    Ty::Int,
                ),
            ],
        );
        let arm2 = self.expr(&ret, 2);
        self.poly_iden = None;
        self.scope.pop();

        let src = format!(
            "{name} :: {} -> {}\n{name} {p1}\n    | {} = {}\n    | otherwise = {}\n    where\n        {iden} {xv} = {xv}\n",
            t1.render(),
            ret.render(),
            render(&cond),
            render(&arm1),
            render(&arm2)
        );
        let body = Expr::Let(
            iden,
            b(Expr::Lam(vec![xv.clone()], b(Expr::Var(xv)))),
            b(Expr::If(b(cond), b(arm1), b(arm2))),
        );
        self.helpers.push(HelperSig { name: name.into(), args: vec![t1], ret });
        (src, Expr::Lam(vec![p1], b(body)))
    }
}

// ---------------------------------------------------------------------------
// Whole programs
// ---------------------------------------------------------------------------

/// The polymorphic scaffold every program carries: hand shapes that force
/// the historically fragile paths (a point-free operator alias, fewer
/// patterns than arrows, a user-defined higher-order combinator) — the
/// random layer instantiates them at whatever types come up.
const SCAFFOLD: &str = "\
import Data.List (intersperse)

fuzzTwice :: (a -> a) -> a -> a
fuzzTwice f x = f (f x)
";

/// One generated program: (source, expected stdout lines).
fn program_for(seed: u64, index: u64) -> (String, Vec<String>) {
    let mut g = Gen {
        r: Rng::new(seed ^ index.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        scope: Vec::new(),
        fresh: 0,
        helpers: Vec::new(),
        poly_iden: None,
    };
    let mut body = String::from(SCAFFOLD);

    // 0-2 generated top-level helpers, callable from everything below
    // (later helpers can call earlier ones).
    let n_help = g.r.below(3);
    let mut env: Env = Rc::new(EnvNode::Nil);
    for i in 0..n_help {
        let (src, lam) = g.gen_helper(i + 1);
        body.push('\n');
        body.push_str(&src);
        let hname = g.helpers.last().unwrap().name.clone();
        let hval = eval(&lam, &env);
        env = env_push(&env, &hname, hval);
    }

    body.push_str("\nmain :: IO ()\nmain = do\n");
    let mut expected = Vec::new();

    // A few interleaved do-statements — lets and pattern binds through
    // `return` (A14) — followed by two guaranteed printing statements.
    let n_mixed = 2 + g.r.below(3);
    for _ in 0..n_mixed {
        match g.r.below(6) {
            0 => {
                let t = gen_ty(&mut g.r, 2, false);
                let e = g.expr(&t, 2);
                let v = eval(&e, &env);
                let name = g.fresh_var();
                body.push_str(&format!(
                    "    let {name} = ({} :: {})\n",
                    render(&e),
                    t.render()
                ));
                env = env_push(&env, &name, v);
                g.scope.push((name, t));
            }
            1 => {
                let t = gen_ty(&mut g.r, 2, false);
                let e = g.expr(&t, 2);
                let v = eval(&e, &env);
                let name = g.fresh_var();
                body.push_str(&format!(
                    "    {name} <- return ({} :: {})\n",
                    render(&e),
                    t.render()
                ));
                env = env_push(&env, &name, v);
                g.scope.push((name, t));
            }
            2 => {
                let ta = gen_ty(&mut g.r, 1, false);
                let tb = gen_ty(&mut g.r, 1, false);
                let e = g.expr(&Ty::pair(ta.clone(), tb.clone()), 2);
                let (va, vb) = match eval(&e, &env) {
                    Value::Pair(a, b) => (*a, *b),
                    v => panic!("pair bind on {v:?}"),
                };
                let na = g.fresh_var();
                let nb = g.fresh_var();
                body.push_str(&format!(
                    "    ({na}, {nb}) <- return ({} :: ({}, {}))\n",
                    render(&e),
                    ta.render(),
                    tb.render()
                ));
                env = env_push(&env, &na, va);
                env = env_push(&env, &nb, vb);
                g.scope.push((na, ta));
                g.scope.push((nb, tb));
            }
            3 => {
                // A refutable `Just` bind that matches by construction —
                // the MonadFail fallback is compiled in but never taken.
                let t = gen_ty(&mut g.r, 1, false);
                let inner = g.expr(&t, 2);
                let v = eval(&inner, &env);
                let name = g.fresh_var();
                body.push_str(&format!(
                    "    Just {name} <- return ((Just {}) :: (Maybe {}))\n",
                    render(&inner),
                    t.render()
                ));
                env = env_push(&env, &name, v);
                g.scope.push((name, t));
            }
            _ => {
                emit_print(&mut g, &mut body, &mut expected, &env);
            }
        }
    }
    emit_print(&mut g, &mut body, &mut expected, &env);
    emit_print(&mut g, &mut body, &mut expected, &env);
    (body, expected)
}

/// One printing statement: `print (e :: T)` at a random fun-free type, or
/// `putStrLn` when the type came up String (the raw-output path, no show).
fn emit_print(g: &mut Gen, body: &mut String, expected: &mut Vec<String>, env: &Env) {
    let depth = 3 + g.r.below(3);
    if g.r.chance(1, 5) {
        let (e, ty) = g.sort_probe(depth);
        let v = eval(&e, env);
        body.push_str(&format!("    print ({} :: {})\n", render(&e), ty.render()));
        expected.push(show_val(&v));
        return;
    }
    if g.r.chance(1, 8) {
        let e = g.maxmin_probe();
        let v = eval(&e, env);
        body.push_str(&format!("    print ({} :: Number)\n", render(&e)));
        expected.push(show_val(&v));
        return;
    }
    let ty = gen_ty(&mut g.r, 2, false);
    let e = g.expr(&ty, depth);
    let v = eval(&e, env);
    if ty == Ty::Str && g.r.chance(1, 2) {
        body.push_str(&format!("    putStrLn ({})\n", render(&e)));
        expected.push(as_str(&v));
    } else {
        body.push_str(&format!("    print ({} :: {})\n", render(&e), ty.render()));
        expected.push(show_val(&v));
    }
}

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// Deterministic seed for the whole suite. Bump only deliberately: it
/// re-rolls every generated program.
const BATCH_SEED: u64 = 0x6261_636B_665A_7A31; // "backfZz1"

/// Compile (alternating the two refutation entries, so both the stamp
/// checks and the WHNF claim checkers sweep generated shapes), run under
/// mlua with `print` captured, and byte-compare against the reference
/// evaluator's expected lines.
fn run_one(seed: u64, index: u64) {
    let (src, expected) = program_for(seed, index);
    let compiled = if index % 2 == 0 {
        mllc::compile_with_stamp_refutation(&src, Path::new("."), &[])
    } else {
        mllc::compile_with_whnf_refutation(&src, Path::new("."), &[])
    };
    let r = match compiled {
        Ok(r) => r,
        Err(e) => panic!(
            "backend fuzz: generated program failed to COMPILE \
             (index {index}, seed {seed:#x}):\n{e}\nsource:\n{src}"
        ),
    };
    let lua = mlua::Lua::new();
    let captured = lua.create_table().unwrap();
    let sink = captured.clone();
    let print_fn = lua
        .create_function(move |_, args: mlua::Variadic<mlua::Value>| -> mlua::Result<()> {
            let parts: Vec<String> = args
                .iter()
                .map(|v| match v {
                    mlua::Value::String(s) => Ok(s.to_str()?.to_string()),
                    other => Ok(format!("{:?}", other)),
                })
                .collect::<mlua::Result<_>>()?;
            let n = sink.raw_len();
            sink.raw_set(n + 1, parts.join("\t"))?;
            Ok(())
        })
        .unwrap();
    lua.globals().set("print", print_fn).unwrap();
    if let Err(e) = lua.load(&r.lua_code).set_name("backend_fuzz").exec() {
        panic!(
            "backend fuzz: generated program CRASHED at runtime \
             (index {index}, seed {seed:#x}):\n{e}\nsource:\n{src}"
        );
    }
    let printed: Vec<String> = captured
        .sequence_values::<String>()
        .collect::<mlua::Result<_>>()
        .unwrap();
    assert_eq!(
        printed, expected,
        "backend fuzz: output (left) diverges from the reference \
         evaluator (right) on index {index} (seed {seed:#x}).\nsource:\n{src}"
    );
}

fn fuzz_run(count: u64) {
    mllc::with_compiler_stack(|| {
        for i in 0..count {
            if std::env::var_os("MLL_FUZZ_TRACE").is_some() {
                // A panic inside program_for (a generator/evaluator bug)
                // carries no index; the trace names the one in flight.
                eprintln!("fuzz index {i}");
            }
            if std::env::var_os("MLL_FUZZ_DUMP").is_some() {
                // The generated source, for eyeballing what the vocabulary
                // produces (`-- --nocapture`).
                eprintln!("---- fuzz program {i} ----\n{}", program_for(BATCH_SEED, i).0);
            }
            run_one(BATCH_SEED, i);
        }
    })
}

/// Always-run smoke batch: every program takes a debug-mode full-pipeline
/// compile, so the count stays modest; the substantial batch is the
/// ignored test below.
#[test]
fn backend_fuzz_smoke() {
    fuzz_run(100);
}

/// The substantial batch. Run explicitly with:
///     cargo test -p mll-tests --test backend_fuzz -- --ignored
#[test]
#[ignore = "long fuzz batch; run with --ignored"]
fn backend_fuzz_batch() {
    fuzz_run(2_000);
}

/// Minimization hook: MLL_REPRO_FILE=<path> cargo test … repro_file -- --ignored
#[test]
#[ignore = "manual minimization hook"]
fn repro_file() {
    let path = std::env::var("MLL_REPRO_FILE").expect("set MLL_REPRO_FILE");
    let src = std::fs::read_to_string(&path).expect("readable repro file");
    // MLL_REPRO_MODE=whnf runs the WHNF-refutation entry (and EXECUTES the
    // output, where its checkers live); default is the stamp entry.
    let whnf = std::env::var("MLL_REPRO_MODE").as_deref() == Ok("whnf");
    mllc::with_compiler_stack(|| {
        let compiled = if whnf {
            mllc::compile_with_whnf_refutation(&src, Path::new("."), &[])
        } else {
            mllc::compile_with_stamp_refutation(&src, Path::new("."), &[])
        };
        match compiled {
            Ok(r) => {
                for w in &r.warnings {
                    println!("REPRO WARNING:\n{w}");
                }
                if std::env::var_os("MLL_REPRO_DUMP").is_some() {
                    println!("EMITTED:\n{}", r.lua_code);
                }
                let lua = mlua::Lua::new();
                lua.globals()
                    .set("print", lua.create_function(|_, args: mlua::Variadic<mlua::Value>| {
                        let parts: Vec<String> = args.iter()
                            .map(|v| match v {
                                mlua::Value::String(s) => s.to_str().map(|s| s.to_string()),
                                other => Ok(format!("{other:?}")),
                            })
                            .collect::<mlua::Result<_>>()?;
                        println!("PRINTED: {}", parts.join("\t"));
                        Ok(())
                    }).unwrap())
                    .unwrap();
                match lua.load(&r.lua_code).set_name("repro").exec() {
                    Ok(()) => println!("REPRO: compiles clean and runs"),
                    Err(e) => println!("REPRO RUNTIME ERROR:\n{e}"),
                }
            }
            Err(e) => println!("REPRO ERROR:\n{e}"),
        }
    });
}
