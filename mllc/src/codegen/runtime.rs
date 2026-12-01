//! The runtime prelude and its on-demand selection.
//!
//! `PRELUDE` assembles runtime.lua and runtime_integer.lua (spliced in at a
//! marker) into one byte-identical text stream. `ondemand_prelude` emits only the prelude
//! definitions reachable from the generated body: the roots are the prelude
//! identifiers appearing in the body, closed transitively over inter-chunk
//! references. References are read from chunk CODE text — every identifier
//! outside a `--` line comment, strings included — so the emitted set only
//! ever OVER-approximates a real dependency (a name in a string can be a
//! `_G` lookup or an error message; a name in a comment cannot be a use,
//! and once selected a dead helper for every IO program), and
//! completeness of the emitted set is a consequence of the closure
//! (asserted, see `ondemand_prelude`).
//! The whole prelude is never emitted: it declares more top-level locals
//! than Lua's 200-per-function limit, so as a "safety net" it would have
//! been an unloadable chunk, not a larger file.

/// One top-level runtime-prelude definition: the names it introduces and its
/// full source text (including any leading comment and multi-line body).
struct PChunk {
    provides: Vec<String>,
    text: String,
}

/// Emit only the runtime-prelude definitions reachable from `body`.
///
/// Roots are the prelude identifiers that appear in the generated program;
/// the reachable set is the transitive closure over inter-chunk references.
/// References are read from chunk code text (`code_idents`: comments
/// stripped, strings kept), so the closure only ever *over*-approximates — it
/// never drops a real dependency.
/// Completeness (every prelude name referenced by the body or by an emitted
/// chunk is defined in the emitted set) follows from the closure — the same
/// chunk texts feed both — and is asserted below. An earlier version fell
/// back to the WHOLE prelude when the check failed; that text declares more
/// top-level locals than Lua's 200-per-function limit, so the fallback would
/// have been an unloadable chunk, not a safety net (see `prelude_*` tests).
pub(super) fn ondemand_prelude(body: &str) -> Result<String, String> {
    let index = &*CHUNK_INDEX;
    let chunks = &index.chunks;
    let all_names = &index.all_names;
    let providers = &index.providers;

    // Roots: prelude names referenced by the generated body.
    let mut needed: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut work: Vec<&str> = Vec::new();
    // (The function a match-failure text names is no reference: without
    // this, a program's own `drop` or an instance's `show` with a partial
    // match would pull in the runtime's function of that name.)
    let scanned = without_failure_names(body);
    for tok in idents(&scanned) {
        if let Some(name) = all_names.get(tok) && needed.insert(*name) {
            work.push(name);
        }
    }
    // Transitive closure over the references inside each providing chunk.
    while let Some(name) = work.pop() {
        if let Some(idxs) = providers.get(name) {
            for &i in idxs {
                for dep in code_idents(&chunks[i].text) {
                    if let Some(dep) = all_names.get(dep) && needed.insert(*dep) {
                        work.push(dep);
                    }
                }
            }
        }
    }

    // Assemble the reachable chunks in their original order.
    let mut out = String::from("-- MLL Runtime (on-demand subset)\n");
    let mut provided: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for c in chunks {
        if c.provides.iter().any(|n| needed.contains(n.as_str())) {
            out.push_str(&c.text);
            for n in &c.provides {
                provided.insert(n.as_str());
            }
        }
    }

    // Every prelude name referenced by the body or by an emitted chunk is
    // defined in the emitted set — by construction of the closure above.
    // Checked in RELEASE builds too (this used to be a debug_assert): the
    // whole-prelude fallback was removed (it exceeds Lua's 200-local limit
    // and would not load), so an under-approximating closure in a release
    // compiler had NO net under it — the user got `attempt to call a nil
    // value` at runtime with nothing naming the cause. A compile-time
    // internal error is strictly better, and the extra scan is one linear
    // pass over text this function just built (the F11 promotion pattern).
    let missing: Vec<&str> = idents(&scanned).chain(code_idents(&out))
        .filter(|t| all_names.contains(t) && !provided.contains(t))
        .collect();
    if !missing.is_empty() {
        let mut names: Vec<&str> = missing;
        names.sort_unstable();
        names.dedup();
        return Err(format!(
            "internal compiler error: the runtime tree-shaker's reachability \
             closure left referenced prelude definition(s) unprovided: {} — \
             the emitted file would fail at runtime with 'attempt to call a \
             nil value'; this is a compiler bug in ondemand_prelude's \
             closure, not a problem with your program",
            names.join(", "),
        ));
    }
    Ok(out)
}

/// The prelude's chunks with their name index, computed once per process:
/// the chunk list, every provided name, and name → providing chunks (a name
/// may be forward-declared then assigned, so more than one chunk can provide
/// it; include them all). Deterministic and read-only, so sharing it across
/// compiles is safe; it was once re-split from the prelude text on every
/// compile — including every test-harness compile.
struct ChunkIndex {
    chunks: Vec<PChunk>,
    all_names: std::collections::HashSet<&'static str>,
    providers: std::collections::HashMap<&'static str, Vec<usize>>,
}

static CHUNK_INDEX: std::sync::LazyLock<ChunkIndex> = std::sync::LazyLock::new(|| {
    let chunks = parse_prelude_chunks();
    // The name keys borrow for as long as the index lives (the process):
    // leaked once, so the borrows are 'static.
    let mut all_names = std::collections::HashSet::new();
    let mut providers: std::collections::HashMap<&'static str, Vec<usize>> =
        std::collections::HashMap::new();
    for (i, c) in chunks.iter().enumerate() {
        for n in &c.provides {
            let n: &'static str = Box::leak(n.clone().into_boxed_str());
            all_names.insert(n);
            providers.entry(n).or_default().push(i);
        }
    }
    ChunkIndex { chunks, all_names, providers }
});

/// Does the prelude chunk bind `lua_name` at its top level? Read off the
/// chunk index, so it is the same set of names the on-demand selection
/// resolves body references against.
pub(super) fn binds_name(lua_name: &str) -> bool {
    CHUNK_INDEX.all_names.contains(lua_name)
}

/// Every name the prelude chunk binds at its top level.
pub(crate) fn bound_names() -> impl Iterator<Item = &'static str> {
    CHUNK_INDEX.all_names.iter().copied()
}

/// The prelude's own spelling of `name` when the chunk binds it and the
/// name starts with a letter — the runtime entities a mata-ll name can
/// denote by its own spelling (`map`, `show`, `eq_Int`); the helpers under
/// `__` are the emitter's.
pub(super) fn plain_runtime_name(name: &str) -> Option<&'static str> {
    name.starts_with(|c: char| c.is_ascii_alphabetic())
        .then(|| CHUNK_INDEX.all_names.get(name).copied())
        .flatten()
}

/// Every name `plain_runtime_name` answers for.
pub(super) fn plain_runtime_names() -> impl Iterator<Item = &'static str> {
    bound_names().filter(|n| n.starts_with(|c: char| c.is_ascii_alphabetic()))
}

/// Split the prelude into top-level definition chunks. A chunk starts at a
/// column-0 `local function`, `local …`, or `IDENT = …` line and runs until the
/// next such line; everything else (bodies, `end`, `if/else`, leading comments)
/// stays with its definition.
fn parse_prelude_chunks() -> Vec<PChunk> {
    let mut chunks: Vec<PChunk> = Vec::new();
    let mut cur: Option<PChunk> = None;
    let mut pending = String::new(); // comments/blanks awaiting the next def
    for line in PRELUDE.lines() {
        if is_def_start(line) {
            if let Some(c) = cur.take() {
                chunks.push(c);
            }
            let mut text = std::mem::take(&mut pending);
            text.push_str(line);
            text.push('\n');
            cur = Some(PChunk { provides: provided_names(line), text });
        } else {
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with("--") {
                // Buffer: attaches to the next definition (or flushed into the
                // current body if a continuation line comes first).
                pending.push_str(line);
                pending.push('\n');
            } else if let Some(c) = cur.as_mut() {
                c.text.push_str(&pending);
                pending.clear();
                c.text.push_str(line);
                c.text.push('\n');
            } else {
                pending.push_str(line);
                pending.push('\n');
            }
        }
    }
    if let Some(mut c) = cur {
        c.text.push_str(&pending);
        chunks.push(c);
    }
    chunks
}

/// Is `line` the start of a top-level prelude definition (column 0)?
fn is_def_start(line: &str) -> bool {
    if line.starts_with([' ', '\t']) {
        return false;
    }
    if line.starts_with("local ") {
        return true;
    }
    // Assignment `IDENT = …` to a forward-declared local (the FFI-boundary
    // functions, declared together for mutual recursion), but not `==`.
    let name_len = line.bytes().take_while(|&b| b == b'_' || b.is_ascii_alphanumeric()).count();
    if name_len == 0 || line.as_bytes()[0].is_ascii_digit() {
        return false;
    }
    let after = line[name_len..].trim_start();
    after.starts_with('=') && !after.starts_with("==")
}

/// The names a definition line introduces.
fn provided_names(line: &str) -> Vec<String> {
    let l = line.trim();
    if let Some(rest) = l.strip_prefix("local function ") {
        return vec![rest.chars().take_while(|c| *c == '_' || c.is_ascii_alphanumeric()).collect()];
    }
    if let Some(rest) = l.strip_prefix("local ") {
        // `local A`, `local A = …`, a forward decl `local A, B, C`, or a
        // `local A; do … end` block. Take the declaration up to `=`/`;`, then
        // the leading identifier of each comma-separated name.
        let decl = rest.split(['=', ';']).next().unwrap_or("");
        return decl.split(',')
            .map(|s| s.trim().chars().take_while(|c| *c == '_' || c.is_ascii_alphanumeric()).collect::<String>())
            .filter(|s| is_ident(s))
            .collect();
    }
    // Assignment `IDENT = …` to a forward-declared local.
    let name: String = l.chars().take_while(|c| *c == '_' || c.is_ascii_alphanumeric()).collect();
    if is_ident(&name) { vec![name] } else { vec![] }
}

fn is_ident(s: &str) -> bool {
    let mut cs = s.chars();
    matches!(cs.next(), Some(c) if c == '_' || c.is_ascii_alphabetic())
        && cs.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// `idents` over the CODE of a prelude chunk: each line up to its `--` line
/// comment (the runtime uses no block comments and no `--` inside a string
/// literal, which `prelude_has_no_dash_dash_in_strings` pins). A name that
/// occurs only in a comment is documentation, not a dependency.
fn code_idents(s: &str) -> impl Iterator<Item = &str> {
    s.lines().flat_map(|line| {
        let code = match line.find("--") {
            Some(i) => &line[..i],
            None => line,
        };
        idents(code)
    })
}

/// Every maximal `[A-Za-z0-9_]` run in `s` (a superset of the Lua identifiers).
/// `body` with the function names of its match-failure texts blanked
/// (`ast::function_failure`: the text up to the closing quote of the
/// string literal it stands in).
fn without_failure_names(body: &str) -> std::borrow::Cow<'_, str> {
    let marker = crate::ast::function_failure("");
    if !body.contains(marker.as_str()) {
        return std::borrow::Cow::Borrowed(body);
    }
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(at) = rest.find(marker.as_str()) {
        let after = at + marker.len();
        out.push_str(&rest[..after]);
        let name_len = rest[after..].find(['"', '\n']).unwrap_or(rest.len() - after);
        rest = &rest[after + name_len..];
    }
    out.push_str(rest);
    std::borrow::Cow::Owned(out)
}

fn idents(s: &str) -> impl Iterator<Item = &str> {
    let b = s.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < b.len() && !(b[i] == b'_' || b[i].is_ascii_alphanumeric()) {
            i += 1;
        }
        if i >= b.len() {
            return None;
        }
        let start = i;
        while i < b.len() && (b[i] == b'_' || b[i].is_ascii_alphanumeric()) {
            i += 1;
        }
        Some(&s[start..i])
    })
}

/// The evaluation/FFI/IO substrate, with a `--#include runtime_integer.lua`
/// marker line where the Integer library belongs.
const RUNTIME: &str = include_str!("runtime.lua");
/// The arbitrary-precision Integer library: a file header, a `--#begin`
/// separator, then the library text spliced verbatim into the prelude.
const RUNTIME_INTEGER: &str = include_str!("runtime_integer.lua");
/// Marker line in runtime.lua replaced by the Integer library text.
const INTEGER_MARKER: &str = "--#include runtime_integer.lua\n";
/// Separator in runtime_integer.lua between its file header and the payload.
const INTEGER_BEGIN: &str = "--#begin\n";

/// The full runtime prelude: runtime.lua with the Integer library spliced in
/// at its marker. The assembled text is byte-identical to the historical
/// single-file runtime.lua, so chunk boundaries, tree-shaking, and emitted
/// programs are exactly what they were before the split.
static PRELUDE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let (before, after) = RUNTIME
        .split_once(INTEGER_MARKER)
        .expect("runtime.lua: missing `--#include runtime_integer.lua` marker line");
    let (_header, integer) = RUNTIME_INTEGER
        .split_once(INTEGER_BEGIN)
        .expect("runtime_integer.lua: missing `--#begin` separator line");
    let mut s = String::with_capacity(before.len() + integer.len() + after.len());
    s.push_str(before);
    s.push_str(integer);
    s.push_str(after);
    s
});

/// The Lua parameter count of every top-level `local function NAME(…)` in the
/// prelude, READ OFF the runtime text rather than restated here — a
/// hand-kept copy would be one more twin to keep in step with runtime.lua.
///
/// Call sites consult it through `CodeGen::known_callee_arity`: a runtime
/// prelude function has no mata-ll body, so its parameter list — not the
/// arrow count of the type at a use site — is what fixes its arity under the
/// N-ary convention. `head xs 3` (at `a := Int -> Int`) must call `head(xs)`
/// and apply the result, because `head` takes exactly one parameter and Lua
/// discards the rest.
///
/// Variadic definitions are deliberately absent: `__mll_seq(a, b, ...)`,
/// `engage(f, ...)` and the first-class `($)`/`(.)` values forward their
/// extra arguments themselves, so their call sites must keep passing
/// everything in one flat call.
static PRELUDE_ARITY: std::sync::LazyLock<std::collections::HashMap<&'static str, usize>> =
    std::sync::LazyLock::new(|| {
        let mut m = std::collections::HashMap::new();
        for line in PRELUDE.lines() {
            let Some(rest) = line.strip_prefix("local function ") else { continue };
            let Some((name, params)) = rest.split_once('(') else { continue };
            let Some((params, _)) = params.split_once(')') else { continue };
            if !is_ident(name) {
                continue;
            }
            let params = params.trim();
            if params.contains("...") {
                continue;
            }
            let arity = if params.is_empty() {
                0
            } else {
                params.split(',').count()
            };
            // A later definition of the same name is the one user code
            // reaches, exactly as Lua's scoping resolves it.
            m.insert(name, arity);
        }
        m
    });

/// The Lua parameter count of runtime prelude function `lua_name` (a
/// `sanitize_name` output: `not_`, `error_`, …), or `None` when the prelude
/// has no such fixed-arity definition. See [`PRELUDE_ARITY`].
pub(super) fn prelude_arity(lua_name: &str) -> Option<usize> {
    if let Some(k) = lua_name.strip_prefix("__mll_bs[").and_then(|r| r.strip_suffix(']')) {
        return k.parse::<usize>().ok().and_then(|k| BS_ARITY.get(&k).copied());
    }
    PRELUDE_ARITY.get(lua_name).copied()
}

/// The Lua parameter count of every entry of the prelude's `__mll_bs`
/// table (the ByteString primitives, reached as `__mll_bs[k]`), read off
/// the entry lines: each entry opens with `function(…)` and carries its
/// `-- [k]` marker on that line. Same role as [`PRELUDE_ARITY`] — the
/// entries are runtime definitions whose parameter list, not the use-site
/// type, fixes their arity (`bsFoldl` at a function accumulator is applied
/// to one argument more than it takes).
static BS_ARITY: std::sync::LazyLock<std::collections::HashMap<usize, usize>> =
    std::sync::LazyLock::new(|| {
        let mut m = std::collections::HashMap::new();
        for line in PRELUDE.lines() {
            let Some(rest) = line.trim_start().strip_prefix("function(") else { continue };
            let Some((params, tail)) = rest.split_once(')') else { continue };
            let Some((_, tag)) = tail.split_once("-- [") else { continue };
            let Some((k, _)) = tag.split_once(']') else { continue };
            let Ok(k) = k.parse::<usize>() else { continue };
            let params = params.trim();
            if params.contains("...") {
                continue;
            }
            let arity = if params.is_empty() { 0 } else { params.split(',').count() };
            m.insert(k, arity);
        }
        m
    });

/// Every prelude name bound to a plain Lua function value at the chunk's
/// top level, READ OFF the runtime text like [`PRELUDE_ARITY`] — the
/// `local function NAME(…)` definitions plus the `NAME = function(…)`
/// assignments that fill a forward-declared local (the Integer core uses
/// that form for its mutual recursion, so those names are absent from
/// PRELUDE_ARITY's stricter scan).
///
/// The runtime chunk has fully run before any compiled code executes, so a
/// reference to one of these names is a Lua function — not a thunk, not
/// nil — and the Var emission arms skip the defensive `__force` on it
/// (under `__assert_whnf` in refutation mode, which checks the claim at
/// every read). Variadic definitions are fine here: the claim is about the
/// VALUE of the name, not its arity.
static RUNTIME_FN_NAMES: std::sync::LazyLock<std::collections::HashSet<&'static str>> =
    std::sync::LazyLock::new(|| {
        let mut s = std::collections::HashSet::new();
        for line in PRELUDE.lines() {
            if let Some(rest) = line.strip_prefix("local function ") {
                let Some((name, _)) = rest.split_once('(') else { continue };
                if is_ident(name) {
                    s.insert(name);
                }
            } else if let Some((name, rest)) = line.split_once(" = function") {
                // Column-0 assignment form: `NAME = function(…)`. A name
                // with a space, dot, or `local` prefix fails is_ident, so
                // indented or field assignments never match.
                if rest.starts_with('(') && is_ident(name) {
                    s.insert(name);
                }
            }
        }
        s
    });

/// True when `lua_name` is bound to a plain Lua function value by the
/// runtime prelude chunk. See [`RUNTIME_FN_NAMES`].
pub(super) fn runtime_fn_name(lua_name: &str) -> bool {
    RUNTIME_FN_NAMES.contains(lua_name)
}

/// Every name the prelude chunk binds at its top level, READ OFF the
/// runtime text: `local function NAME`, every name of a column-0 `local
/// a, b, c` (with or without an initializer), and the column-0 `NAME =
/// function` assignments. Broader than [`RUNTIME_FN_NAMES`] (tables,
/// metatables, thunks and scalars count too); it answers only "is there a
/// binding of this name", which is what the mirror-table check needs —
/// every compiler table that names a runtime helper (the strictness rows,
/// the renames, the known-name seeds) must name one that exists.
#[cfg(test)]
static RUNTIME_TOP_NAMES: std::sync::LazyLock<std::collections::HashSet<&'static str>> =
    std::sync::LazyLock::new(|| {
        let mut s: std::collections::HashSet<&'static str> = RUNTIME_FN_NAMES.iter().copied().collect();
        for line in PRELUDE.lines() {
            let Some(rest) = line.strip_prefix("local ") else { continue };
            if rest.starts_with("function ") {
                continue;
            }
            // `local a, b = …`, `local a`, `local a; do … end`.
            let names = rest.split_once('=').map_or(rest, |(n, _)| n);
            let names = names.split_once(';').map_or(names, |(n, _)| n);
            for name in names.split(',') {
                let name = name.trim();
                if is_ident(name) {
                    s.insert(name);
                }
            }
        }
        s
    });

/// The number of entries of the prelude's `__mll_bs` table (the ByteString
/// primitives, reached as `__mll_bs[k]`), read off the `-- [k]` entry
/// markers the table carries.
#[cfg(test)]
static BS_ENTRY_COUNT: std::sync::LazyLock<usize> = std::sync::LazyLock::new(|| {
    PRELUDE
        .lines()
        .filter_map(|line| {
            let (_, tag) = line.split_once("-- [")?;
            let (k, _) = tag.split_once(']')?;
            k.parse::<usize>().ok()
        })
        .max()
        .unwrap_or(0)
});

/// Does the prelude bind `lua_name` — a plain name (see
/// [`RUNTIME_TOP_NAMES`]) or a `__mll_bs[k]` entry within the table?
#[cfg(test)]
pub(super) fn prelude_binds(lua_name: &str) -> bool {
    if let Some(k) = lua_name.strip_prefix("__mll_bs[").and_then(|r| r.strip_suffix(']')) {
        return RUNTIME_TOP_NAMES.contains("__mll_bs")
            && k.parse::<usize>().is_ok_and(|k| k >= 1 && k <= *BS_ENTRY_COUNT);
    }
    RUNTIME_TOP_NAMES.contains(lua_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The whole prelude cannot be a fallback: it declares more column-0
    /// locals than Lua allows per function (200), so emitting it would
    /// produce a chunk the host refuses to load ("too many local
    /// variables"). This pins the fact that motivated dropping the fallback;
    /// if the prelude ever shrinks below the limit the assertion says so and
    /// the design note in `ondemand_prelude` can be revisited.
    #[test]
    fn prelude_exceeds_luas_local_limit() {
        let locals: usize = PRELUDE
            .lines()
            .filter(|l| is_def_start(l) && l.starts_with("local "))
            .map(|l| provided_names(l).len())
            .sum();
        assert!(locals > 200, "prelude declares {} top-level locals", locals);
    }

    /// `PRELUDE_ARITY` is read off the runtime text, so this pins the shape
    /// it reads rather than a copy of the data: the value arities call sites
    /// split on, and the variadic definitions it must NOT claim an arity for
    /// (they forward their extra arguments themselves).
    #[test]
    fn prelude_arity_reads_the_runtime_definitions() {
        for (name, arity) in [
            ("head", 1), ("tail", 1), ("map", 2), ("filter", 2),
            ("take", 2), ("drop", 2), ("zipWith", 3), ("foldr", 3),
            ("foldl", 3), ("foldl_prime", 3), ("not_", 1), ("error_", 1), ("show", 1),
        ] {
            assert_eq!(prelude_arity(name), Some(arity), "arity of runtime '{name}'");
        }
        for name in ["__mll_seq", "engage"] {
            assert_eq!(
                prelude_arity(name), None,
                "'{name}' is variadic — it must claim no fixed arity"
            );
        }
        assert_eq!(prelude_arity("no_such_runtime_function"), None);
        // The ByteString table entries, by their `-- [k]` markers: every
        // entry has an arity, and the higher-order ones read right.
        for k in 1..=*BS_ENTRY_COUNT {
            assert!(prelude_arity(&format!("__mll_bs[{k}]")).is_some(), "arity of __mll_bs[{k}]");
        }
        for (k, arity) in [(14, 2), (15, 3), (17, 3), (3, 3)] {
            assert_eq!(prelude_arity(&format!("__mll_bs[{k}]")), Some(arity), "arity of __mll_bs[{k}]");
        }
    }

    /// `code_idents` cuts each line at its first `--`, which is only right
    /// while the runtime keeps `--` out of string literals and uses no
    /// block comments; a name after such a `--` would be dropped from the
    /// dependency scan.
    #[test]
    fn prelude_has_no_dash_dash_in_strings() {
        for (n, line) in PRELUDE.lines().enumerate() {
            // Walk the line as Lua would: a `--` outside a string starts
            // the comment (and must not open a block comment); a `--`
            // inside a string would be cut by code_idents.
            let cs: Vec<char> = line.chars().collect();
            let mut i = 0;
            let mut quote: Option<char> = None;
            while i < cs.len() {
                let c = cs[i];
                match quote {
                    Some(q) => {
                        if c == '\\' { i += 2; continue; }
                        if c == q { quote = None; }
                        else if c == '-' && cs.get(i + 1) == Some(&'-') {
                            panic!("prelude line {}: a `--` inside a string literal: {}", n + 1, line);
                        }
                    }
                    None => {
                        if c == '"' || c == '\'' { quote = Some(c); }
                        else if c == '-' && cs.get(i + 1) == Some(&'-') {
                            assert!(
                                !(cs.get(i + 2) == Some(&'[') && cs.get(i + 3) == Some(&'[')),
                                "prelude line {}: block comments are not scanned", n + 1
                            );
                            break;
                        }
                    }
                }
                i += 1;
            }
        }
    }

    /// Completeness of the on-demand subset for every possible root: each
    /// prelude name, taken alone as the body's only reference, closes to a
    /// set that provides every prelude name its chunks mention (the
    /// completeness check inside `ondemand_prelude` errors otherwise — in
    /// release builds too), and the subset stays within the local limit.
    #[test]
    fn prelude_subset_is_complete_for_every_root() {
        let chunks = parse_prelude_chunks();
        let names: Vec<String> = chunks.iter().flat_map(|c| c.provides.iter().cloned()).collect();
        assert!(!names.is_empty());
        for name in &names {
            let out = ondemand_prelude(name)
                .unwrap_or_else(|e| panic!("root {name}: {e}"));
            assert!(out.starts_with("-- MLL Runtime (on-demand subset)"), "root {}", name);
            let locals: usize = out
                .lines()
                .filter(|l| is_def_start(l) && l.starts_with("local "))
                .map(|l| provided_names(l).len())
                .sum();
            assert!(locals <= 200, "root {} pulls in {} top-level locals", name, locals);
        }
    }
}
