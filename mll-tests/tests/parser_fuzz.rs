//! Bounded parser fuzzing for the Pratt loop, fixity handling, layout, and
//! the nesting-depth guard.
//!
//! The generator produces random-but-structured .mll snippets: operator
//! chains over randomly declared fixities (infixl/infixr/infix at random
//! precedences, symbolic and backtick operators), sections, prefix minus,
//! lambdas/let/case/do, list and tuple nests, layout continuation lines,
//! and dedicated probes hugging `mllc::MAX_NESTING_DEPTH` from both sides.
//! A second generator (`block_inputs`) writes one block-structured program
//! twice — laid out, and with its blocks in explicit braces — and requires
//! the two to parse to the same tree.
//! The property under test: `mllc::compile` either accepts or rejects with
//! a Diagnostic — it never panics, never aborts (stack overflow), and never
//! hangs (a watchdog enforces a per-input timeout). A sampled input that
//! compiles is additionally EXECUTED under mlua: the emitted Lua may raise
//! mata-ll's own error() paths, but never a Lua-level type crash
//! ("attempt to …") — that would be emitted-code corruption. The
//! TYPE-CORRECT counterpart — every program compiles and its output is
//! byte-compared against a reference evaluator — is backend_fuzz.rs.
//!
//! Everything is deterministic and offline. Each input is derived from
//! (BATCH_SEED, index) through SplitMix64, so any failure reproduces by
//! seed alone; the watchdog/panic paths print the seed, index, and the
//! offending source.

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

/// SplitMix64: tiny, deterministic, and good enough for input shaping.
/// No external RNG crate — the suite stays fully offline.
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
    /// Uniform in 0..n (n > 0).
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    /// True with probability num/den.
    fn chance(&mut self, num: u64, den: u64) -> bool {
        self.next() % den < num
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

const SYM_OPS: &[&str] = &["<+>", "<#>", "|||", "***", "+.", "~>", "<~", "=%=", "\\\\", "/\\"];
const BT_OPS: &[&str] = &["foo", "bar", "qux"];
const BUILTIN_OPS: &[&str] = &[
    "+", "-", "*", "/", "==", "/=", "<", ">", "<=", ">=", "&&", "||", "<>",
    "++", "!!", "$", ".", ">>=", ">>", ":", "<$>", "<*>",
];
const VARS: &[&str] = &["x", "y", "z", "acc", "n"];

/// Random-but-structured expression. `depth` bounds recursion so a single
/// input stays small; the deep-nesting probes are generated separately.
fn gen_expr(r: &mut Rng, depth: usize, out: &mut String) {
    if depth == 0 {
        gen_atom(r, out);
        return;
    }
    match r.below(10) {
        // Infix chain: 1-4 operators of random fixity, random operands.
        0..=3 => {
            gen_operand(r, depth - 1, out);
            for _ in 0..(1 + r.below(3)) {
                out.push(' ');
                gen_op(r, out);
                out.push(' ');
                // Occasional layout continuation: newline + deep indent
                // before the next operand (the operator stays on the
                // previous line, a legal continuation shape).
                if r.chance(1, 12) {
                    out.push('\n');
                    out.push_str("        ");
                }
                gen_operand(r, depth - 1, out);
            }
        }
        // Prefix minus over a tight operand.
        4 => {
            out.push_str("- ");
            gen_operand(r, depth - 1, out);
        }
        // Lambda.
        5 => {
            out.push('\\');
            out.push_str(r.pick(VARS));
            out.push_str(" -> ");
            gen_expr(r, depth - 1, out);
        }
        // if/then/else.
        6 => {
            out.push_str("if ");
            gen_expr(r, depth - 1, out);
            out.push_str(" then ");
            gen_expr(r, depth - 1, out);
            out.push_str(" else ");
            gen_expr(r, depth - 1, out);
        }
        // let-in.
        7 => {
            out.push_str("let ");
            out.push_str(r.pick(VARS));
            out.push_str(" = ");
            gen_expr(r, depth - 1, out);
            out.push_str(" in ");
            gen_expr(r, depth - 1, out);
        }
        // Application spine.
        8 => {
            gen_atom(r, out);
            for _ in 0..(1 + r.below(2)) {
                out.push(' ');
                gen_operand(r, 0, out);
            }
        }
        // Case with two alternatives (layout-sensitive). An alternative's
        // right-hand side is a declaration's: sometimes a guard chain,
        // sometimes a `where` block — on the alternative's line, on a
        // deeper line (the alternative's), at the alternatives' column or
        // left of it (the enclosing construct's, or an error) — and
        // sometimes the alternatives share a line behind a `;`.
        _ => {
            out.push_str("case ");
            gen_expr(r, depth - 1, out);
            out.push_str(" of\n        Just ");
            out.push_str(r.pick(VARS));
            gen_alt_rhs(r, depth, out);
            out.push_str(if r.chance(1, 6) { "; " } else { "\n        " });
            out.push_str("Nothing");
            gen_alt_rhs(r, depth, out);
        }
    }
}

/// The right-hand side of a case alternative, from just after its
/// pattern: `-> e` or a guard chain, then perhaps a `where` block at a
/// random indentation.
fn gen_alt_rhs(r: &mut Rng, depth: usize, out: &mut String) {
    if r.chance(1, 4) {
        for _ in 0..(1 + r.below(2)) {
            out.push_str(if r.chance(1, 3) { "\n          | " } else { " | " });
            gen_expr(r, 0, out);
            out.push_str(" -> ");
            gen_expr(r, depth - 1, out);
        }
    } else {
        out.push_str(" -> ");
        gen_expr(r, depth - 1, out);
    }
    if r.chance(1, 4) {
        out.push_str(*r.pick(&[
            " where ",
            "\n          where ",
            "\n            where\n              ",
            "\n        where ",
            "\n      where ",
        ]));
        out.push_str(r.pick(VARS));
        out.push_str(" = ");
        gen_expr(r, 0, out);
        if r.chance(1, 4) {
            out.push_str("; w = ");
            gen_expr(r, 0, out);
        }
    }
}

/// An operand inside an infix chain: an atom, or a parenthesized
/// subexpression (which may itself be a chain).
fn gen_operand(r: &mut Rng, depth: usize, out: &mut String) {
    if depth > 0 && r.chance(2, 5) {
        out.push('(');
        gen_expr(r, depth, out);
        out.push(')');
    } else {
        gen_atom(r, out);
    }
}

fn gen_atom(r: &mut Rng, out: &mut String) {
    match r.below(12) {
        0 => out.push_str(&format!("{}", r.below(1000))),
        1 => out.push_str(&format!("{}.{}", r.below(100), r.below(100))),
        2 => out.push_str("\"s\""),
        3 => out.push_str(r.pick(VARS)),
        4 => out.push_str("True"),
        5 => out.push_str("Nothing"),
        6 => out.push_str("(Just 1)"),
        7 => out.push_str("[1, 2, 3]"),
        8 => out.push_str("(1, \"a\")"),
        9 => out.push_str("[1 .. 9]"),
        10 => out.push_str("()"),
        // Sections: right, left, bare operator, negation-in-parens.
        _ => {
            let mut sec = String::from("(");
            match r.below(4) {
                0 => {
                    gen_op(r, &mut sec);
                    sec.push_str(" 2");
                }
                1 => {
                    sec.push_str("2 ");
                    gen_op(r, &mut sec);
                }
                2 => gen_op(r, &mut sec),
                _ => sec.push_str("- 2"),
            }
            sec.push(')');
            out.push_str(&sec);
        }
    }
}

fn gen_op(r: &mut Rng, out: &mut String) {
    match r.below(10) {
        0..=4 => out.push_str(r.pick(BUILTIN_OPS)),
        5..=7 => out.push_str(r.pick(SYM_OPS)),
        _ => {
            out.push('`');
            out.push_str(r.pick(BT_OPS));
            out.push('`');
        }
    }
}

/// A whole module: random fixity declarations for the custom operators,
/// definitions for them, a couple of value bindings, and a main.
fn gen_module(r: &mut Rng) -> String {
    let mut s = String::new();
    // Random fixities. Redeclaration of the same operator is deliberately
    // possible (duplicate fixity declarations must be rejected cleanly,
    // not crash).
    for op in SYM_OPS {
        if r.chance(2, 3) {
            let kw = *r.pick(&["infixl", "infixr", "infix"]);
            s.push_str(&format!("{} {} {}\n", kw, r.below(10), op));
        }
    }
    for op in BT_OPS {
        if r.chance(1, 3) {
            let kw = *r.pick(&["infixl", "infixr", "infix"]);
            s.push_str(&format!("{} {} `{}`\n", kw, r.below(10), op));
        }
    }
    // Definitions so the operators exist (type errors are fine; panics are
    // not).
    for op in SYM_OPS {
        s.push_str(&format!("({}) :: Int -> Int -> Int\n", op));
        s.push_str(&format!("({}) a b = a + b\n", op));
    }
    for op in BT_OPS {
        s.push_str(&format!("{} :: Int -> Int -> Int\n", op));
        s.push_str(&format!("{} a b = a * b\n", op));
    }
    // A couple of value bindings with generated bodies.
    for (i, v) in ["v1", "v2"].iter().enumerate() {
        if r.chance(1, 2) {
            s.push_str(&format!("{} :: Int\n", v));
        }
        s.push_str(&format!("{} = ", v));
        let mut body = String::new();
        gen_expr(r, 2 + i, &mut body);
        s.push_str(&body);
        s.push('\n');
    }
    // main: sometimes a do block with statements, sometimes a single print.
    s.push_str("main :: IO ()\n");
    if r.chance(1, 2) {
        s.push_str("main = do\n");
        for _ in 0..(1 + r.below(3)) {
            s.push_str("    ");
            if r.chance(1, 4) {
                s.push_str("let lv = ");
            } else if r.chance(1, 4) {
                s.push_str("bv <- return ");
            } else {
                s.push_str("print ");
            }
            let mut body = String::new();
            gen_expr(r, 2, &mut body);
            s.push_str(&body);
            s.push('\n');
        }
        s.push_str("    return ()\n");
    } else {
        s.push_str("main = print (");
        let mut body = String::new();
        gen_expr(r, 3, &mut body);
        s.push_str(&body);
        s.push_str(")\n");
    }
    s
}

/// Deep-nesting probes hugging MAX_NESTING_DEPTH from both sides, plus
/// long-but-flat shapes that must stay iterative. Accept or clean reject;
/// never a native stack overflow (which would abort the process, not fail
/// the test gracefully — that is the point of the depth guard).
fn gen_deep(r: &mut Rng) -> String {
    let limit = mllc::MAX_NESTING_DEPTH;
    let d = limit - 60 + r.below(120); // straddles the limit
    match r.below(5) {
        // Parenthesis nest.
        0 => format!(
            "main :: IO ()\nmain = print {}1{}\n",
            "(".repeat(d),
            ")".repeat(d)
        ),
        // List nest.
        1 => format!(
            "main :: IO ()\nmain = print {}{}\n",
            "[".repeat(d),
            "]".repeat(d)
        ),
        // Lambda nest.
        2 => format!(
            "main :: IO ()\nmain = print (({}1{}) 0)\n",
            "\\x -> ".repeat(d),
            " "
        ),
        // Long flat infix chain (right-spine handling must be iterative).
        3 => {
            let n = 3 * limit;
            let op = *r.pick(&["+", "<>", ":", "$"]);
            let mut s = String::from("main :: IO ()\nmain = print (0");
            for _ in 0..n {
                s.push(' ');
                s.push_str(op);
                s.push_str(" 0");
            }
            s.push_str(")\n");
            s
        }
        // Long do block.
        _ => {
            let mut s = String::from("main :: IO ()\nmain = do\n");
            for i in 0..(limit / 2) {
                s.push_str(&format!("    let v{i} = {i}\n"));
            }
            s.push_str("    return ()\n");
            s
        }
    }
}

fn input_for(seed: u64, index: u64) -> String {
    let mut r = Rng::new(seed ^ index.wrapping_mul(0x0DD5_53CC_75CB_1093));
    // Every 97th input is a deep-nesting probe (they are much slower).
    if index % 97 == 96 {
        gen_deep(&mut r)
    } else {
        gen_module(&mut r)
    }
}

/// Deterministic seed for the whole suite. Bump only deliberately: it
/// re-rolls every generated input.
const BATCH_SEED: u64 = 0x6D6C_6C5F_6675_7A7A; // "mll_fuzz"

/// Per-input wall-clock budget. Debug-mode compiles of the deep probes run
/// well under a second; anything past this is a hang or a runaway.
const PER_INPUT_TIMEOUT: Duration = Duration::from_secs(30);

/// Run `count` fuzz inputs on a compiler-calibrated stack with a per-input
/// watchdog. Any panic in `mllc::compile` fails the test; a hang trips the
/// timeout with the input's seed and source in the message.
fn fuzz_run(count: u64) {
    let (tx, rx) = mpsc::channel::<u64>();
    let worker = std::thread::Builder::new()
        .stack_size(mllc::COMPILER_STACK_SIZE)
        .spawn(move || {
            for i in 0..count {
                let src = input_for(BATCH_SEED, i);
                // Accept or reject — both fine. Panics/aborts are the bug.
                // The parser (lex + parse, own-module fixity scan included)
                // is the fuzz target and runs on EVERY input; the full
                // pipeline is sampled every 25th input — each debug-mode
                // compile re-elaborates the whole Prelude (~150 ms), which
                // would otherwise be nearly all of the batch's runtime.
                if let Ok(tokens) = mllc::lexer::lex(&src) {
                    let _ = mllc::parser::parse(tokens);
                }
                // Deep probes are excluded from pipeline sampling: they
                // target the parser's depth guard (covered by the parse
                // above); pushing a several-thousand-statement do block
                // through the typechecker gates this suite on backend
                // compile-time instead (generalize recomputes the
                // environment's free variables per do-let binding — O(n^2),
                // ~30 s in debug at 3000 lets; measured and reported, not a
                // parser property).
                if i % 25 == 0 && i % 97 != 96 {
                    // A sampled input that COMPILES also runs (F22): the
                    // emitted Lua may raise mata-ll's own error() paths
                    // (Non-exhaustive, divide by zero, user `error` — a
                    // random program earns those), but a Lua-LEVEL crash
                    // ("attempt to index/call/perform arithmetic on …")
                    // is emitted-code corruption, the runtime-side bug
                    // class nothing else fuzzes. The per-input watchdog
                    // covers a looping program like a hanging compile.
                    if let Ok(r) = mllc::compile(&src, Path::new("."), &[]) {
                        let lua = mlua::Lua::new();
                        if let Err(e) = lua.load(&r.lua_code).set_name("fuzz").exec() {
                            let msg = format!("{e}");
                            assert!(
                                !msg.contains("attempt to "),
                                "emitted Lua crashed at the Lua level on input {i} \
                                 (seed {BATCH_SEED:#x}):\n{msg}\nsource:\n{src}"
                            );
                        }
                    }
                }
                tx.send(i).expect("watchdog alive");
            }
        })
        .expect("spawn fuzz worker");

    let mut done = 0u64;
    while done < count {
        match rx.recv_timeout(PER_INPUT_TIMEOUT) {
            Ok(i) => done = i + 1,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                panic!(
                    "parser fuzz: input {done} (seed {BATCH_SEED:#x}) exceeded \
                     {PER_INPUT_TIMEOUT:?} — likely hang. Source:\n{}",
                    input_for(BATCH_SEED, done)
                );
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    // A worker panic (from a compile panic) resurfaces here.
    if let Err(e) = worker.join() {
        eprintln!(
            "parser fuzz: compiler panicked on input {done} \
             (seed {BATCH_SEED:#x}). Source:\n{}",
            input_for(BATCH_SEED, done)
        );
        std::panic::resume_unwind(e);
    }
    assert_eq!(done, count, "worker exited early without a panic");
}

// ---------------------------------------------------------------------------
// Layout equivalence: one program, laid out and in explicit braces.
//
// Haskell 2010 §10.3 DEFINES the layout rule as the insertion of `{`, `;`
// and `}`, so a block written with those tokens is the same block. The
// generator below builds a block-structured program as a tree and renders
// it twice: once laid out (every block by indentation), once with each
// block written either way at random — explicit braces on one line or
// spread over lines at arbitrary columns (column 1 included), with empty
// items (`{ ; a;; b; }`), explicit blocks inside laid-out ones and laid-out
// blocks inside braces, and sometimes the module's own body in braces. The
// property: both renderings parse, and to the same tree (positions aside).
// ---------------------------------------------------------------------------

/// The bindings of a `let` or `where` group: name and right-hand side.
type Binds = Vec<(String, Blk)>;

/// A case alternative: pattern, body, `where` bindings.
type Alt = (String, Blk, Binds);

/// A block-structured expression.
enum Blk {
    Atom(String),
    Do(Vec<Stmt>),
    /// Scrutinee, then the alternatives.
    Case(Box<Blk>, Vec<Alt>),
    Let(Binds, Box<Blk>),
    If(Box<Blk>, Box<Blk>, Box<Blk>),
    App(String, Box<Blk>),
}

enum Stmt {
    Expr(Blk),
    Bind(String, Blk),
    Let(Binds),
}

fn gen_blk(r: &mut Rng, depth: usize) -> Blk {
    if depth == 0 {
        return Blk::Atom(match r.below(5) {
            0 => format!("{}", r.below(100)),
            1 => r.pick(VARS).to_string(),
            2 => "(Just 1)".to_string(),
            3 => "(x + 1)".to_string(),
            _ => "[1, 2]".to_string(),
        });
    }
    match r.below(6) {
        0 => Blk::Do(gen_stmts(r, depth - 1)),
        1 => {
            let scrutinee = gen_blk(r, 0);
            let mut alts = Vec::new();
            for pat in ["Just n", "Nothing"].iter().take(1 + r.below(2)) {
                let wheres = if r.chance(1, 3) { gen_binds(r, depth - 1) } else { Vec::new() };
                alts.push((pat.to_string(), gen_blk(r, depth - 1), wheres));
            }
            Blk::Case(Box::new(scrutinee), alts)
        }
        2 => {
            // Sometimes no binding at all: `let {} in e` / `let in e`.
            let binds = if r.chance(1, 8) { Vec::new() } else { gen_binds(r, depth - 1) };
            Blk::Let(binds, Box::new(gen_blk(r, depth - 1)))
        }
        3 => Blk::If(
            Box::new(gen_blk(r, 0)),
            Box::new(gen_blk(r, depth - 1)),
            Box::new(gen_blk(r, depth - 1)),
        ),
        4 => Blk::App("f".to_string(), Box::new(gen_blk(r, depth - 1))),
        _ => gen_blk(r, 0),
    }
}

fn gen_binds(r: &mut Rng, depth: usize) -> Binds {
    (0..1 + r.below(3)).map(|i| (format!("b{i}"), gen_blk(r, depth))).collect()
}

fn gen_stmts(r: &mut Rng, depth: usize) -> Vec<Stmt> {
    let mut stmts = Vec::new();
    for i in 0..r.below(3) {
        stmts.push(match r.below(3) {
            0 => Stmt::Bind(format!("s{i}"), gen_blk(r, depth)),
            1 => Stmt::Let(if r.chance(1, 8) { Vec::new() } else { gen_binds(r, depth) }),
            _ => Stmt::Expr(gen_blk(r, depth)),
        });
    }
    stmts.push(Stmt::Expr(gen_blk(r, depth)));
    stmts
}

/// The renderer of one of the two forms. `style` is `None` for the
/// laid-out form and the source of the per-block choices for the other.
struct Render {
    style: Option<Rng>,
    out: String,
}

/// Where a rendering stands: in a laid-out block whose items start at the
/// given column (a continuation line has to be indented past it), or
/// inside braces, where a line may start anywhere.
#[derive(Clone, Copy)]
enum Ctx {
    Layout(usize),
    Braces,
}

impl Render {
    /// Does the next block get braces?
    fn explicit(&mut self) -> bool {
        self.style.as_mut().is_some_and(|r| r.chance(2, 3))
    }

    /// The white space before a token inside braces: a space, or a line
    /// break and any indentation at all.
    fn free_space(&mut self) {
        let r = self.style.as_mut().expect("braces are written by the styled form only");
        if r.chance(1, 3) {
            let indent = r.below(12);
            self.out.push('\n');
            self.out.push_str(&" ".repeat(indent));
        } else {
            self.out.push(' ');
        }
    }

    /// A separator inside braces, sometimes doubled (an empty item), after
    /// an item that ended as `tail` says.
    fn semicolon(&mut self, tail: Option<usize>) {
        self.before_closer(tail);
        self.out.push(';');
        if self.style.as_mut().is_some_and(|r| r.chance(1, 8)) {
            self.out.push(';');
        }
    }

    /// The white space before the `;` or `}` that follows an item inside
    /// braces. An item that ended in a laid-out block of its own (`tail`:
    /// the column of that block's items) is closed by a line indented less
    /// than those items, so the token starts one; after any other item it
    /// stands anywhere.
    fn before_closer(&mut self, tail: Option<usize>) {
        match tail {
            Some(col) => {
                let indent = self.style.as_mut().map_or(0, |r| r.below(col));
                self.out.push('\n');
                self.out.push_str(&" ".repeat(indent));
            }
            None => self.free_space(),
        }
    }

    /// One block: `open` already written, the items written by `item`,
    /// which says whether an item ended in a laid-out block of its own and
    /// at which column (`tail`). Returns the same for this block: the
    /// column of its items when it is laid out.
    fn block<T>(
        &mut self,
        ctx: Ctx,
        items: &[T],
        mut item: impl FnMut(&mut Self, Ctx, &T) -> Option<usize>,
    ) -> Option<usize> {
        // An empty block inside braces has to be written `{}`: laid out,
        // the token after the keyword — the enclosing block's `;` or `}` —
        // would open it.
        let forced = items.is_empty() && matches!(ctx, Ctx::Braces);
        if self.explicit() || forced {
            self.out.push_str(" {");
            if self.style.as_mut().is_some_and(|r| r.chance(1, 8)) {
                self.out.push_str(" ;");
            }
            let mut tail: Option<usize> = None;
            for (i, it) in items.iter().enumerate() {
                if i > 0 {
                    self.semicolon(tail);
                }
                self.free_space();
                tail = item(self, Ctx::Braces, it);
            }
            if !items.is_empty() && self.style.as_mut().is_some_and(|r| r.chance(1, 8)) {
                self.semicolon(tail);
                tail = None;
            }
            self.before_closer(tail);
            self.out.push('}');
            return None;
        }
        // Laid out: the items on lines of their own, past the enclosing
        // block's column (inside braces: past column 1, at least).
        let col = match ctx {
            Ctx::Layout(c) => c + 2,
            Ctx::Braces => 2 + self.style.as_mut().map_or(0, |r| r.below(6)),
        };
        for it in items {
            self.out.push('\n');
            self.out.push_str(&" ".repeat(col));
            item(self, Ctx::Layout(col), it);
        }
        // (Without items, what follows is a keyword — a `let`'s `in` — or
        // the enclosing laid-out block's next line, which leave it empty.)
        Some(col)
    }

    fn binds(&mut self, ctx: Ctx, binds: &[(String, Blk)]) -> Option<usize> {
        self.block(ctx, binds, |p, ctx, (name, body)| {
            p.out.push_str(name);
            p.out.push_str(" = ");
            p.blk(ctx, body);
            None
        })
    }

    /// An expression. Every block inside it stands in parentheses, so its
    /// laid-out form is closed by the `)` (the parse-error rule).
    fn blk(&mut self, ctx: Ctx, b: &Blk) {
        match b {
            Blk::Atom(a) => self.out.push_str(a),
            Blk::Do(stmts) => {
                self.out.push_str("(do");
                self.stmts(ctx, stmts);
                self.out.push(')');
            }
            Blk::Case(scrutinee, alts) => {
                self.out.push_str("(case ");
                self.blk(ctx, scrutinee);
                self.out.push_str(" of");
                self.block(ctx, alts, |p, ctx, (pat, body, wheres)| {
                    p.out.push_str(pat);
                    p.out.push_str(" -> ");
                    p.blk(ctx, body);
                    if wheres.is_empty() {
                        return None;
                    }
                    p.out.push_str(" where");
                    p.binds(ctx, wheres)
                });
                self.out.push(')');
            }
            Blk::Let(binds, body) => {
                self.out.push_str("(let");
                self.binds(ctx, binds);
                self.out.push_str(" in ");
                self.blk(ctx, body);
                self.out.push(')');
            }
            Blk::If(c, t, e) => {
                self.out.push_str("(if ");
                self.blk(ctx, c);
                self.out.push_str(" then ");
                self.blk(ctx, t);
                self.out.push_str(" else ");
                self.blk(ctx, e);
                self.out.push(')');
            }
            Blk::App(f, arg) => {
                self.out.push_str(f);
                self.out.push(' ');
                self.blk(ctx, arg);
            }
        }
    }

    fn stmts(&mut self, ctx: Ctx, stmts: &[Stmt]) -> Option<usize> {
        self.block(ctx, stmts, |p, ctx, stmt| match stmt {
            Stmt::Expr(e) => {
                p.blk(ctx, e);
                None
            }
            Stmt::Bind(name, e) => {
                p.out.push_str(name);
                p.out.push_str(" <- ");
                p.blk(ctx, e);
                None
            }
            Stmt::Let(binds) => {
                p.out.push_str("let");
                p.binds(ctx, binds)
            }
        })
    }
}

/// One top-level definition: its body, its `where` bindings.
struct Def {
    name: String,
    body: Blk,
    wheres: Binds,
}

/// The program of `defs` and a `main` of `stmts`, rendered by `style`
/// (`None`: laid out).
fn render_blocks(defs: &[Def], stmts: &[Stmt], style: Option<Rng>) -> String {
    let mut p = Render { style, out: String::new() };
    // The module's own body is a block too.
    let module_braces = p.style.as_mut().is_some_and(|r| r.chance(1, 4));
    p.out.push_str("module Main where");
    let ctx = if module_braces { Ctx::Braces } else { Ctx::Layout(0) };
    if module_braces {
        p.out.push_str(" {");
    }
    let mut tail: Option<usize> = None;
    let mut first = true;
    let mut start = |p: &mut Render, tail: Option<usize>| {
        if module_braces {
            if !first {
                p.semicolon(tail);
            }
            p.free_space();
        } else {
            p.out.push('\n');
        }
        first = false;
    };
    for def in defs {
        start(&mut p, tail);
        p.out.push_str(&def.name);
        p.out.push_str(" x = ");
        p.blk(ctx, &def.body);
        tail = None;
        if !def.wheres.is_empty() {
            if module_braces {
                p.out.push_str(" where");
            } else {
                p.out.push_str("\n where");
            }
            // The bindings of a laid-out `where` stand past the `where`
            // line's own indentation.
            let where_ctx = if module_braces { ctx } else { Ctx::Layout(1) };
            tail = p.binds(where_ctx, &def.wheres);
        }
    }
    start(&mut p, tail);
    p.out.push_str("main = do");
    let tail = p.stmts(ctx, stmts);
    if module_braces {
        p.before_closer(tail);
        p.out.push('}');
    }
    p.out.push('\n');
    p.out
}

/// The two renderings of block program `index`.
fn block_inputs(seed: u64, index: u64) -> (String, String) {
    let mut r = Rng::new(seed ^ index.wrapping_mul(0x51AF_D7ED_558C_CD25));
    let mut defs: Vec<Def> = Vec::new();
    for i in 0..r.below(3) {
        let depth = 1 + r.below(3);
        let body = gen_blk(&mut r, depth);
        let wheres = if r.chance(1, 2) { gen_binds(&mut r, 1) } else { Vec::new() };
        defs.push(Def { name: format!("d{i}"), body, wheres });
    }
    let depth = 1 + r.below(3);
    let stmts = gen_stmts(&mut r, depth);
    let style = Rng::new(r.next());
    (render_blocks(&defs, &stmts, None), render_blocks(&defs, &stmts, Some(style)))
}

/// The parse tree of `src` as text, with every source position taken out
/// — the two renderings of one program differ in nothing else.
fn tree_without_positions(src: &str) -> Result<String, String> {
    let tokens = mllc::lexer::lex(src).map_err(|e| format!("{e}"))?;
    let module = mllc::parser::parse(tokens)
        .map_err(|es| es.iter().map(|e| format!("{e}")).collect::<Vec<_>>().join("\n"))?;
    let text = format!("{module:?}");
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find("Span { line: ") {
        out.push_str(&rest[..at]);
        out.push_str("Span");
        let end = rest[at..].find('}').expect("a position's closing brace");
        rest = &rest[at + end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Check `count` block programs: both renderings parse, to one tree.
fn layout_equivalence_run(count: u64) {
    let worker = std::thread::Builder::new()
        .stack_size(mllc::COMPILER_STACK_SIZE)
        .spawn(move || {
            let mut braces = 0u64;
            for i in 0..count {
                let (laid_out, styled) = block_inputs(BATCH_SEED, i);
                if styled.contains('{') {
                    braces += 1;
                }
                let report = |what: &str, detail: &str| -> ! {
                    panic!(
                        "layout equivalence: input {i} (seed {BATCH_SEED:#x}): {what}\n{detail}\n\
                         --- laid out:\n{laid_out}\n--- with braces:\n{styled}"
                    )
                };
                let a = tree_without_positions(&laid_out)
                    .unwrap_or_else(|e| report("the laid-out form does not parse", &e));
                let b = tree_without_positions(&styled)
                    .unwrap_or_else(|e| report("the form with braces does not parse", &e));
                if a != b {
                    report("the two forms parse to different trees", "");
                }
            }
            // The generator is the point: most inputs must exercise braces.
            assert!(braces * 2 > count, "only {braces} of {count} inputs had an explicit block");
        })
        .expect("spawn layout-equivalence worker");
    if let Err(e) = worker.join() {
        std::panic::resume_unwind(e);
    }
}

/// Always-run smoke batch: enough to catch gross regressions in the Pratt
/// loop or the depth guard on every `cargo test`.
#[test]
fn parser_fuzz_smoke() {
    fuzz_run(2_000);
    layout_equivalence_run(2_000);
}

/// The substantial batch. Ignored by default (minutes of debug-mode work);
/// run explicitly with:
///     cargo test -p mll-tests --test parser_fuzz -- --ignored
#[test]
#[ignore = "long fuzz batch; run with --ignored"]
fn parser_fuzz_batch() {
    fuzz_run(100_000);
    layout_equivalence_run(100_000);
}
