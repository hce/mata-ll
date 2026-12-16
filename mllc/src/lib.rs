//! mllc — the mata-ll compiler as a library: Haskell-style source in, one
//! self-contained Lua file out. The CLI (`mata-ll`), the REPL and the test
//! harness are all front-ends over [`compile`] / [`compile_with_options`].
//!
//! # The embedding contract
//!
//! Two facts bind every embedder; both are easy to miss and both bite on
//! legal inputs:
//!
//! 1. **Run `compile` on the calibrated stack.** Call it through
//!    [`with_compiler_stack`] (or on your own thread of
//!    [`COMPILER_STACK_SIZE`]). The compiler walks nested syntax with
//!    native recursion and its depth limit ([`MAX_NESTING_DEPTH`]) is
//!    calibrated against that stack — on a default thread, programs the
//!    limit admits overflow instead of getting the clean "nested too
//!    deeply" diagnostic. In a debug build even a ~30-level operator
//!    spine (an 8-line example) exceeds a default 2 MB thread.
//!
//! 2. **Compilation is whole-program.** One root module per `compile`
//!    call: its imports are resolved from the search path, every module's
//!    references are bound in that module's own scope, and the modules
//!    are merged into one declaration list; then the whole program is
//!    typechecked, monomorphized and emitted as ONE self-contained Lua
//!    file — runtime included, no external requires. There is no separate
//!    compilation and no linking: a library module compiled alone
//!    produces an empty shell (and a warning), and changing any imported
//!    module means recompiling the program that imports it.
//!
//! The result surface is [`CompileResult`]: the Lua text plus offsets,
//! export names, and non-fatal [`CompileResult::warnings`] a front-end
//! should display.

pub mod ast;
pub mod audit;
pub mod boundary;
pub mod codegen;
pub mod dce;
pub mod demand;
pub mod desugar;
pub mod embed;
pub mod fixity;
pub mod fold;
pub mod ghc_exports;
pub mod intrinsics;
pub mod lexer;
pub mod modules;
pub mod mono;
pub mod newtype_erase;
pub mod strict_fields;
pub mod parser;
pub mod split;
mod stdlib;
pub mod tir;
pub mod typechecker;
pub mod types;
pub mod verify;

use std::path::Path;

pub use embed::EmbedMode;

/// Stack size (bytes) for the thread that runs `compile`. Sized together with
/// [`MAX_NESTING_DEPTH`]: the compiler walks nested syntax with native
/// recursion, and every pass must be able to reach the depth limit — and
/// report a clean "nested too deeply" diagnostic — without exhausting the
/// stack. The heaviest frames are the typechecker's expression inference on
/// an operator spine (`1+1+1+…`); a debug build burns roughly 70 KB of stack
/// per inference level, so an 8-line program like examples/primes_check.mll
/// (a ~28-level spine) already exceeds a default 2 MB thread. The
/// reservation is virtual memory on a single thread, so a generous size
/// costs nothing until pages are actually touched.
/// Empirically (debug build, arm64 macOS, 2026-07-28, guard lifted): a
/// `+`-spine of 8,000 terms (~3 inference levels per term) still compiles
/// on this stack and overflow occurs before 10,000 terms, while
/// MAX_NESTING_DEPTH = 6,000 admits spines only up to ~2,000 terms — at
/// least a 4x margin.
/// Every front-end that calls `compile` (the mll CLI, the REPL, the test
/// harness) must run it on a thread of this size.
pub const COMPILER_STACK_SIZE: usize = 2 * 1024 * 1024 * 1024; // 2 GiB

/// Maximum syntactic/structural nesting depth accepted by the compiler's
/// recursive passes (parser productions, `ast_type_to_ty`, expression
/// inference, codegen's `gen_expr`). Deeper input gets a clean
/// "nested too deeply" diagnostic instead of a native stack overflow
/// (SIGABRT). Sized together with [`COMPILER_STACK_SIZE`] — see there for the
/// measurements — and far above real code: a 1000-element list literal
/// desugars to a cons chain of ~1,000 levels of inference recursion and
/// still compiles with 6x headroom.
pub const MAX_NESTING_DEPTH: usize = 6000;

/// Run `f` on a thread with the compiler's calibrated stack
/// ([`COMPILER_STACK_SIZE`]) and hand its value back; a panic in `f`
/// resumes on the caller. Scoped, so `f` may borrow from the enclosing
/// frame. This is THE way to call `compile`/`compile_with_options` from a
/// front-end — the depth limit assumes the calibrated stack, and a default
/// thread overflows on inputs the limit admits. (The one caller that
/// cannot use it is a long-running worker that must be watched WHILE it
/// runs, e.g. the parser fuzzer's watchdog — that shape keeps its own
/// spawn with the same stack size.)
pub fn with_compiler_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        match std::thread::Builder::new()
            .stack_size(COMPILER_STACK_SIZE)
            .spawn_scoped(s, f)
            .expect("failed to spawn compiler thread")
            .join()
        {
            Ok(v) => v,
            Err(e) => std::panic::resume_unwind(e),
        }
    })
}

/// The full git commit hash the compiler was built from, "unknown" when
/// git or the checkout was unavailable at build time (a crates.io tarball
/// build). The same value codegen stamps into every compiled module as
/// `__MLLC_COMMIT`; front-ends display it instead of capturing their own.
pub const GIT_COMMIT: &str = env!("MLLC_GIT_COMMIT");

/// Result of compilation
pub struct CompileResult {
    pub lua_code: String,
    /// Byte offset into `lua_code` where the compiled module body begins.
    /// Everything before it is boilerplate every program shares: the
    /// embedded-source block (when enabled) and the on-demand runtime
    /// prelude. Everything from it on derives from the compiled module.
    /// Computed by codegen at the point the final text is assembled — slice
    /// with these offsets instead of scanning `lua_code` for landmarks.
    pub user_code_start: usize,
    /// Byte offset into `lua_code` of the entry-point section (the code that
    /// runs `main` when the file is executed standalone; the export table
    /// follows it). `None` when the module has no `main`. The user-authored
    /// code thus spans `user_code_start..entry_point_start` (or to the end).
    pub entry_point_start: Option<usize>,
    pub has_main: bool,
    pub exports: Vec<String>,
    /// Non-fatal diagnostics about the compiled result. Frontends should
    /// surface these to the user (the `mll` CLI prints them to stderr).
    /// Currently emitted: the module compiled to Lua with no runnable or
    /// callable code because it has neither `main` nor any `export`
    /// declaration (see `no_host_surface_warning`).
    pub warnings: Vec<types::Diagnostic>,
}

/// Options controlling the emitted Lua.
#[derive(Debug, Default, Clone)]
pub struct CompileOptions {
    /// Embed the original source text into the emitted Lua so the .lua file
    /// can later be recompiled without the .mll (see `embed::extract_source`).
    /// `None` embeds nothing.
    pub embed_source: Option<EmbedMode>,
    /// Display name of the file being compiled (e.g. `foo.mll`). When set,
    /// diagnostics that point into the user's own file render the location as
    /// `at foo.mll:1:1` — used where the distinction from Prelude-internal
    /// line numbers matters. `None` keeps the bare `at line:col` rendering.
    pub source_name: Option<String>,
    /// Comma-separated Lua-AST optimization passes to skip — the same
    /// vocabulary as the `MLL_OPT_DISABLE` environment variable (see
    /// codegen/opt.rs). `None` (the default) reads the environment variable;
    /// an explicit value makes THIS compile's pass set independent of
    /// process-global state, which is what lets the test suite pin
    /// unoptimized emission (e.g. the raw tail-call depth case) without
    /// racing concurrently compiling tests.
    pub disable_opt_passes: Option<String>,
}

/// Compile error. Parse and type errors carry structured [`types::Diagnostic`]s
/// (message, source span, enclosing definition, notes); the Display impl
/// renders them exactly as before.
#[derive(Debug)]
pub enum CompileError {
    Lex(types::Diagnostic),
    Parse(Vec<types::Diagnostic>),
    Import(Vec<types::Diagnostic>),
    /// Items of a module's export list that name nothing in the module's
    /// scope: defects of that module, each at its item in that module's
    /// file — whether the module is the entry module or an imported one.
    Export(Vec<types::Diagnostic>),
    Type(Vec<types::Diagnostic>),
    /// A post-monomorphization invariant was violated — a compiler bug, not the
    /// user's. Failing here beats emitting known-wrong Lua.
    Internal(Vec<String>),
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompileError::Lex(e) => write!(f, "Lexer error: {}", e),
            CompileError::Parse(errors) => {
                for (i, e) in errors.iter().enumerate() {
                    if i > 0 { writeln!(f)?; }
                    write!(f, "Parse error: {}", e)?;
                }
                Ok(())
            }
            CompileError::Import(errors) => {
                for (i, e) in errors.iter().enumerate() {
                    if i > 0 { writeln!(f)?; }
                    write!(f, "Import error: {}", e)?;
                }
                Ok(())
            }
            CompileError::Export(errors) => {
                for (i, e) in errors.iter().enumerate() {
                    if i > 0 { writeln!(f)?; }
                    write!(f, "Export error: {}", e)?;
                }
                Ok(())
            }
            CompileError::Type(errors) => {
                for e in errors {
                    writeln!(f, "Type error: {}", e)?;
                }
                Ok(())
            }
            CompileError::Internal(errors) => {
                for e in errors {
                    writeln!(f, "Internal compiler error: {}", ast::shown(e))?;
                }
                Ok(())
            }
        }
    }
}

/// Parse and return the prelude declarations, their infix expressions
/// grouped under the Prelude's own fixities (the Prelude is not a module
/// import resolution rewrites; see `modules::group_baseline`).
fn parse_prelude(
    claimed: &std::collections::HashSet<String>,
) -> Result<Vec<ast::Decl>, CompileError> {
    let tokens = lexer::lex(stdlib::PRELUDE).map_err(|d| CompileError::Lex(*d))?;
    let module = parser::parse(tokens).map_err(CompileError::Parse)?;
    modules::group_baseline(&module.decls, claimed).map_err(CompileError::Parse)
}

/// What the implicit Prelude provides to every module's scope: the names
/// its source declares plus the builtin environment of a fresh `checker`.
/// Import resolution needs the scope by name — to keep an own declaration
/// of the entry module apart from a Prelude name it shares, to decide what
/// an explicit `import Prelude` form leaves visible, and to check
/// unqualified imports against `shapes`.
fn prelude_scope(
    prelude_decls: &[ast::Decl],
    shapes: std::collections::HashMap<String, String>,
    checker: &typechecker::Checker,
) -> modules::PreludeScope {
    let (values, types, constructors) = checker.builtin_names();
    let (builtin_classes, builtin_con_types) = checker.builtin_members();
    let mut scope = modules::PreludeScope {
        values: values.into_iter().collect(),
        types: types.into_iter().collect(),
        classes: std::collections::HashSet::new(),
        fields: std::collections::HashSet::new(),
        constructors: constructors.into_iter().collect(),
        parents: builtin_con_types.into_iter().collect(),
        shapes,
        claimed: checker.claimed_names().clone(),
        homed: std::collections::HashMap::new(),
    };
    for (class, methods) in builtin_classes {
        for m in methods {
            // A method GHC's Prelude does not export is at home in the
            // module GHC exports it from (`ghc_exports::method_home`).
            if let Some(home) = ghc_exports::method_home(&class, &m) {
                scope.homed.insert(m.clone(), home.to_string());
            }
            scope.parents.insert(m, class.clone());
        }
        scope.types.insert(class.clone());
        scope.classes.insert(class);
    }
    for d in prelude_decls {
        match d {
            ast::Decl::FunDef { name, .. }
            | ast::Decl::TypeSig { name, .. }
            | ast::Decl::ExportSig { name, .. } => {
                scope.values.insert(name.clone());
            }
            ast::Decl::DataDef { name, constructors, .. } => {
                scope.types.insert(name.clone());
                for c in constructors {
                    scope.constructors.insert(c.name.clone());
                    scope.parents.insert(c.name.clone(), name.clone());
                    if let ast::ConstructorFields::Named(fields) = &c.fields {
                        for f in fields {
                            scope.values.insert(f.name.clone());
                            scope.fields.insert(f.name.clone());
                            scope.parents.insert(f.name.clone(), name.clone());
                        }
                    }
                }
            }
            ast::Decl::NewtypeDef { name, con_name, field, .. } => {
                scope.types.insert(name.clone());
                for n in con_name.iter().chain(field.iter()) {
                    scope.parents.insert(n.clone(), name.clone());
                }
                scope.constructors.extend(con_name.iter().cloned());
                scope.values.extend(field.iter().cloned());
                scope.fields.extend(field.iter().cloned());
            }
            ast::Decl::TypeAlias { name, .. } | ast::Decl::TypeFamily { name, .. } => {
                scope.types.insert(name.clone());
            }
            ast::Decl::ClassDecl { name, methods, .. } => {
                scope.types.insert(name.clone());
                scope.classes.insert(name.clone());
                for m in methods {
                    scope.values.insert(m.name.clone());
                    scope.parents.insert(m.name.clone(), name.clone());
                }
            }
            ast::Decl::InstanceDecl { .. }
            | ast::Decl::Import { .. }
            | ast::Decl::FixityDecl { .. } => {}
        }
    }
    scope
}

/// Compile mll source code to Lua with default options.
///
/// `source`: the .mll source code
/// `source_dir`: directory of the source file (for import resolution)
/// `lib_paths`: additional search paths for library modules
pub fn compile(source: &str, source_dir: &Path, lib_paths: &[&Path]) -> Result<CompileResult, CompileError> {
    compile_with_options(source, source_dir, lib_paths, &CompileOptions::default())
}

/// Compile mll source code to Lua. See [`compile`]; `options` additionally
/// controls output features such as source embedding.
pub fn compile_with_options(
    source: &str,
    source_dir: &Path,
    lib_paths: &[&Path],
    options: &CompileOptions,
) -> Result<CompileResult, CompileError> {
    compile_impl(source, source_dir, lib_paths, options, false, false)
}

/// Test-suite twin of [`compile`]: additionally runs the emitted-Lua stamp
/// refutation after the optimization passes (see `verify::check_stamps`) and
/// fails with `CompileError::Internal` on any violation. The test harnesses
/// compile through this so every corpus program exercises the check;
/// production callers use [`compile`] / [`compile_with_options`] and never
/// pay for it.
pub fn compile_with_stamp_refutation(
    source: &str,
    source_dir: &Path,
    lib_paths: &[&Path],
) -> Result<CompileResult, CompileError> {
    compile_impl(source, source_dir, lib_paths, &CompileOptions::default(), true, false)
}

/// Test-suite twin of [`compile`] for WHNF claim refutation: the emitted Lua
/// wraps every codegen site that ACTS on a `*_is_whnf` /
/// `pure_value_bare_is_safe` claim in a runtime checker, and `__force` is
/// rebound to a twin that rejects a thunk body returning a raw thunk (the
/// one-level force invariant — see runtime.lua's `__force_checked`). The
/// claims are hand-kept mirrors of the emission arms; RUNNING this output
/// over the corpus refutes an aggressive drift at the exact site that made
/// the claim, where production output would miscompile silently.
///
/// Unlike [`compile_with_stamp_refutation`], the output is NOT
/// byte-identical to production output — run it as a second pass alongside
/// the production-output run, never instead of it.
pub fn compile_with_whnf_refutation(
    source: &str,
    source_dir: &Path,
    lib_paths: &[&Path],
) -> Result<CompileResult, CompileError> {
    compile_impl(source, source_dir, lib_paths, &CompileOptions::default(), false, true)
}

/// `compile_stages`, with every diagnostic it hands out — the errors of a
/// failed compile, the warnings of a successful one — passed through the
/// audit (audit.rs): the one door all diagnostics leave by.
fn compile_impl(
    source: &str,
    source_dir: &Path,
    lib_paths: &[&Path],
    options: &CompileOptions,
    stamp_check: bool,
    whnf_assert: bool,
) -> Result<CompileResult, CompileError> {
    let mut stage = "lexer";
    let result = compile_stages(source, source_dir, lib_paths, options, stamp_check, whnf_assert, &mut stage);
    match &result {
        Ok(compiled) => {
            for w in &compiled.warnings {
                audit::check("warning", "warning", w);
            }
        }
        // The lexer quotes the file's own characters (see audit.rs).
        Err(CompileError::Lex(d)) => audit::log(stage, "error", d.span.is_some(), &d.without_excerpt()),
        Err(CompileError::Parse(diags))
        | Err(CompileError::Type(diags))
        | Err(CompileError::Import(diags))
        | Err(CompileError::Export(diags)) => {
            for d in diags {
                audit::check(stage, "error", d);
            }
        }
        // A compiler bug's own report: internal names are what it is about.
        Err(CompileError::Internal(_)) => {}
    }
    result
}

/// The compiler's stages, in order. `stage` names the one at work — the
/// emitter of whatever diagnostics the compile ends with, for the audit's
/// census.
#[allow(clippy::too_many_arguments)]
fn compile_stages(
    source: &str,
    source_dir: &Path,
    lib_paths: &[&Path],
    options: &CompileOptions,
    stamp_check: bool,
    whnf_assert: bool,
    stage: &mut &'static str,
) -> Result<CompileResult, CompileError> {
    // Lex
    // A lexer or parser error is in the entry file: it names the file
    // and shows the line, like every later diagnostic (`in_root`).
    let root_name = options.source_name.as_deref();
    let (tokens, pragmas) = lexer::lex_with_pragmas(source)
        .map_err(|d| CompileError::Lex(in_root(vec![*d], source, root_name).remove(0)))?;

    // Parse. Infix expressions come back as flat chains; import resolution
    // groups them, once each operator is bound to the entity it denotes.
    *stage = "parser";
    let parsed = parser::parse(tokens)
        .map_err(|diags| CompileError::Parse(in_root(diags, source, root_name)))?;

    let mut loader = modules::ModuleLoader::new(source_dir);
    for path in lib_paths {
        loader.add_search_path(path.to_path_buf());
    }

    // The checker is created here, ahead of type checking, because its
    // fresh builtin environment is half of what the Prelude provides — and
    // import resolution binds every module's references against the whole
    // Prelude scope — and because it knows the spellings the compiler has
    // claimed, which no binder of the Prelude source or of a module keeps.
    let mut checker = typechecker::Checker::new();
    // Parse the prelude up-front: its signature shapes are the baseline against
    // which unqualified imports are checked for incompatible-type collisions.
    let prelude_decls = parse_prelude(checker.claimed_names())?;
    let mut prelude_shapes = modules::signature_shapes(&prelude_decls);
    // The builtin classes' methods are Prelude names too (defined in Rust,
    // so absent from the source shapes); an import redefining one of them
    // (a `Number`-only `abs`) must be reported, not silently win.
    for m in typechecker::builtin_method_names() {
        prelude_shapes.entry(m).or_insert_with(|| "<builtin class method>".to_string());
    }
    let prelude = prelude_scope(&prelude_decls, prelude_shapes, &checker);
    loader.set_prelude(prelude.clone());
    *stage = "import resolution";
    let module = match loader.resolve_imports(&parsed) {
        Ok(module) => module,
        // An import error stands at the import that failed, in the entry
        // file unless resolution named an imported one; a syntax error
        // only resolution can see (an infix chain without a grouping) is
        // the entry file's.
        Err(modules::ResolveError::Import(mut diags)) => {
            for d in &mut diags {
                if d.file.is_none() {
                    d.file = options.source_name.clone();
                }
            }
            attach_excerpts(&mut diags, source, root_name, &loader);
            return Err(CompileError::Import(diags));
        }
        // An export-list error stands at the item, in the file of the
        // module whose list it is.
        Err(modules::ResolveError::Export(mut diags)) => {
            for d in &mut diags {
                if d.file.is_none() {
                    d.file = options.source_name.clone();
                }
            }
            attach_excerpts(&mut diags, source, root_name, &loader);
            return Err(CompileError::Export(diags));
        }
        Err(modules::ResolveError::Syntax(diags)) =>
            return Err(CompileError::Parse(in_root(diags, source, root_name))),
    };
    // Non-fatal resolution diagnostics (an import alias shadowed by a data
    // constructor) — carried into CompileResult.warnings below.
    let mut import_warnings = loader.take_warnings();
    // A positioned one names its file and shows its line, like an error.
    for w in &mut import_warnings {
        if w.span.is_some() && w.file.is_none() {
            w.file = options.source_name.clone();
        }
    }
    attach_excerpts(&mut import_warnings, source, root_name, &loader);
    // How diagnostics spell the canonical names resolution gave the
    // imported modules' declarations (see types::DisplayNames).
    let display_names = types::DisplayNames::new(module.resolution.display_names.clone());

    // The module-header export list (`module M (foo, Bar(..)) where`), kept
    // from the parsed source before the merge below discards it. It controls
    // which of this module's names other .mll modules may import (enforced in
    // modules.rs / the typechecker) and nothing else — in particular it does
    // NOT export anything to the Lua host; that is exclusively the `export`
    // keyword's job. It is retained here only to diagnose the classic mixup:
    // a library written with a header export list and compiled standalone,
    // which yields no host-callable code at all (see the warning below).
    let header_exports = parsed.exports.clone();

    // Count own (non-import) declarations from the parsed source before
    // import resolution merges everything together.
    let own_count = parsed.decls.iter()
        .filter(|d| !matches!(d, ast::Decl::Import { .. }))
        .count();
    let prelude_count = prelude_decls.len();
    // Captured before the Prelude merge below discards it: provenance of the
    // resolved decl list, for per-declaration file attribution (`decl_files`).
    let origin_spans = module.origin_spans.clone();
    let mut module = ast::Module {
        decls: prelude_decls.into_iter()
            .chain(module.decls)
            .collect(),
        name: None,
        exports: None,
        resolution: module.resolution,
        origin_spans: Vec::new(),
    };
    let local_start = module.decls.len() - own_count;

    // Per-declaration file attribution for diagnostics, parallel to the
    // merged decl list: None for the Prelude region (baseline errors are
    // replaced with a diagnosis anyway), each imported declaration's
    // resolved path (spans index that file's text), and the root file's
    // display name (`CompileOptions::source_name`) for the user's own
    // region. `origin_spans` records (module_key, decl_count) runs in decl
    // order, ending with the root's own region. Should the spans ever
    // under-cover the import region, the whole region is left unattributed
    // (`None`, the historical rendering) rather than shifted onto the wrong
    // file. Misattribution is the one failure mode this construction must
    // not have.
    let decl_files: Vec<Option<String>> = {
        let import_region = module.decls.len() - prelude_count - own_count;
        let import_spans = &origin_spans[..origin_spans.len().saturating_sub(1)];
        let spans_cover: usize = import_spans.iter().map(|(_, c)| c).sum();
        let mut v: Vec<Option<String>> = vec![None; prelude_count];
        if spans_cover == import_region {
            for (key, count) in import_spans {
                let name = loader.module_source(key).map(|(n, _)| n.to_string());
                v.extend(std::iter::repeat_n(name, *count));
            }
        } else {
            v.extend(std::iter::repeat_n(None::<String>, import_region));
        }
        v.extend(std::iter::repeat_n(options.source_name.clone(), own_count));
        debug_assert_eq!(v.len(), module.decls.len(),
            "decl_files must cover the merged decl list exactly");
        v
    };

    // Desugar do-notation to >>= chains
    desugar::desugar_module(&mut module, &decl_files);

    checker.set_decl_files(decl_files);

    // The user's own top-level value definitions that reuse a name the
    // baseline already provides (a Prelude definition or a compiler builtin).
    // Import resolution gives such a definition its own canonical name, so
    // it never replaces the Prelude's: the user's references mean the
    // user's definition, the Prelude's own code keeps meaning the Prelude's
    // (benign shadowing: `head` at a narrower type, a monomorphic
    // `replicate` for FFI export). GHC would call a bare use of such a name
    // ambiguous unless the module hides the Prelude's; mata-ll lets the
    // user's definition win, except in two cases, where the entry module
    // must say so with an explicit `hiding`:
    //
    //   1. the Prelude's own implementation uses the name (`error`, `show`,
    //      `foldl`, …);
    //   2. the name has a Prelude source definition and the user's definition
    //      has the same type shape (or no signature): a duplicate of the same
    //      function at the same type.
    //
    // A name the module explicitly keeps out of its Prelude import
    // (`import Prelude hiding (lookup)`) is no redefinition at all — that
    // program is plain Haskell — and is not rejected. A record field and a
    // class method are top-level value definitions like a function, under
    // the same two rules.
    let own_decls: Vec<ast::Decl> = parsed.decls.iter()
        .filter(|d| !matches!(d, ast::Decl::Import { .. }))
        .cloned()
        .collect();
    let redefined: Vec<BaselineRedefinition> = collect_baseline_redefinitions(
        &module.decls[..prelude_count],
        &own_decls,
        &checker,
    )
        .into_iter()
        .filter(|r| modules::prelude_name_visible(&parsed, &prelude, &r.name))
        .collect();
    // Every CompileError::Type below goes out through this: source-line
    // excerpts attached centrally (see attach_excerpts), never at the
    // construction sites.
    let enrich_with = |mut diags: Vec<types::Diagnostic>,
                       loader: &modules::ModuleLoader,
                       names: &types::DisplayNames| {
        attach_excerpts(&mut diags, source, options.source_name.as_deref(), loader);
        for d in &mut diags {
            d.names = Some(names.clone());
        }
        diags
    };
    let enrich = |diags: Vec<types::Diagnostic>, loader: &modules::ModuleLoader| {
        enrich_with(diags, loader, &display_names)
    };

    *stage = "Prelude redefinition";
    let early: Vec<types::Diagnostic> = redefined.iter()
        .filter(|r| r.load_bearing || r.duplicate)
        .map(|r| redefinition_diagnostic(r, options.source_name.as_deref()))
        .collect();
    if !early.is_empty() {
        return Err(CompileError::Type(enrich(early, &loader)));
    }

    // Type check
    *stage = "typechecker";
    checker.set_prelude_decl_count(prelude_count);
    let tir_module = checker.check_module_with_local_start(&mut module, local_start);
    // From here on a diagnostic may name a definition the checker
    // generated (the method of an instance): the names table grows by the
    // checker's own (see types::DisplayNames).
    let display_names = display_names.clone().with_generated(checker.generated_names.clone());
    let enrich = |diags: Vec<types::Diagnostic>, loader: &modules::ModuleLoader| {
        enrich_with(diags, loader, &display_names)
    };

    if !checker.errors.is_empty() {
        let errors = std::mem::take(&mut checker.errors);
        // Safety net: an error inside the Prelude's own declarations can only
        // mean the user's program interfered with the Prelude — by itself it
        // always compiles. When the user redefined baseline names, report
        // those redefinitions at the user's definition sites and drop the
        // misleading Prelude-internal errors they caused.
        if errors.iter().any(|e| e.baseline) && !redefined.is_empty() {
            let mut diags: Vec<types::Diagnostic> = redefined.iter()
                .map(|r| redefinition_diagnostic(r, options.source_name.as_deref()))
                .collect();
            diags.extend(errors.into_iter().filter(|e| !e.baseline));
            return Err(CompileError::Type(enrich(diags, &loader)));
        }
        return Err(CompileError::Type(enrich(errors, &loader)));
    }

    // The TIR pipeline, in dependency order:
    //   mono      — resolves every class-polymorphic call to a specialization
    //               (everything below assumes concrete types);
    //   verify    — the invariant check on mono's OUTPUT, before any pass
    //               rewrites it (a violation is a compiler bug, not input);
    //   fold      — needs mono's concrete method names (`eq_Int`, …) to
    //               recognise foldable operations;
    //   split     — measures the FOLDED tree (folding shrinks chains it would
    //               otherwise split) and must precede codegen, which emits
    //               each body as one nested Lua expression;
    //   dce       — after split so its reachability walk sees the final
    //               call graph (split introduces no calls; the order is a
    //               convention, not a dependency);
    //   stamps    — refutes codegen's annotations over exactly the module
    //               codegen will see, so it runs last before generation.
    *stage = "monomorphizer";
    let mut mono_pass = mono::Monomorphizer::new(&checker);
    let mono_module = mono_pass.run(tir_module);
    let spec_sites = std::mem::take(&mut mono_pass.spec_sites);

    if !mono_pass.errors.is_empty() {
        let mut errors = std::mem::take(&mut mono_pass.errors);
        // Attribute each error to its enclosing function's file where the
        // checker recorded one (mono's own spans carry no file — see
        // Checker::fn_files); the excerpt pass then finds the right text.
        // Mono's context is its own fixed "definition of '<name>'" shape.
        for e in &mut errors {
            if e.file.is_none()
                && let Some(name) = e.context.as_deref()
                    .and_then(|c| c.strip_prefix("definition of '"))
                    .and_then(|c| c.strip_suffix('\''))
                && let Some(f) = checker.fn_files.get(name) {
                    e.file = Some(f.clone());
                }
        }
        return Err(CompileError::Type(enrich(errors, &loader)));
    }

    // Invariant check: every type-directed `show` must have resolved to a
    // specialized implementation at concrete structured types. A violation means
    // the compiler would emit known-wrong output, so fail loudly instead.
    *stage = "monomorphizer (deferred)";
    let violations = verify::check(&mono_module);
    if !violations.is_empty() {
        return Err(CompileError::Internal(violations));
    }

    // Constant folding
    let mono_module = fold::fold_module(mono_module);

    // Newtype constructor erasure: a saturated `N e` IS `e` (see
    // newtype_erase.rs) — after folding (which recognizes mono's shapes)
    // and before split/dce/codegen, so every later pass weighs the
    // expression actually computed.
    let mono_module = newtype_erase::erase(mono_module);

    // Bound emitted-expression nesting depth: pull deep pure sub-expressions
    // into `let` bindings so the generated Lua stays within Lua's own parser
    // recursion limit (a long chain would otherwise produce Lua that Lua
    // refuses to load with a "C stack overflow"). See split.rs.
    let mono_module = split::split_module(mono_module);

    // Dead-code elimination: drop functions (auto-prelude, unused specializations
    // and instance methods) not reachable from main/exports.
    let mono_module = dce::eliminate(mono_module);

    // Backend-limitation diagnoses deferred to reachability (G7): a
    // first-class polymorphic use of a dict-passing function cannot be
    // compiled — but only where it is EMITTED. The generic original that
    // holds such a use is usually dead once every real use specialized
    // (`pick True h = h; pick False _ = gg`, used only at Int — GHC-legal),
    // so the error is reported only if its function survived DCE.
    let deferred: Vec<types::Diagnostic> = mono_pass.deferred_errors
        .drain(..)
        .filter(|(fn_name, _)| {
            mono_module.functions.iter()
                .chain(&mono_module.instance_fns)
                .any(|f| f.name == *fn_name)
        })
        .map(|(fn_name, mut d)| {
            // The deferral key IS the enclosing function — attribute its
            // file (see Checker::fn_files) so the diagnostic renders
            // `at file:line:col` and the excerpt pass finds its text.
            if d.file.is_none()
                && let Some(f) = checker.fn_files.get(&fn_name) {
                    d.file = Some(f.clone());
                }
            d
        })
        .collect();
    if !deferred.is_empty() {
        return Err(CompileError::Type(enrich(deferred, &loader)));
    }

    // Every use of a polymorphic FFI import, at the types monomorphization
    // gave it (see typechecker::check_boundary_uses): a call that
    // instantiates an import's type variable at a type with no FFI form is
    // rejected here — over the functions that survived DCE, so a generic
    // original every use of which was specialized is not reported.
    *stage = "FFI use check";
    let boundary_faults = typechecker::check_boundary_uses(&mono_module, &checker.fn_files, &spec_sites);
    if !boundary_faults.is_empty() {
        return Err(CompileError::Type(enrich(boundary_faults, &loader)));
    }

    // A module with neither `main` nor any `export` declaration compiles to a
    // Lua file with no entry point and an empty (or absent) return table:
    // dead-code elimination — whose only roots are `main` and the exports —
    // just removed every definition. Emitting that shell silently is never
    // what the author meant, so say so. A module-header export list does not
    // prevent this: it only scopes .mll-level imports (see `header_exports`
    // above), which is precisely the mixup the warning's notes explain.
    let mut warnings = import_warnings;
    // The root file's `{-# … #-}` pragmas, as "ignored pragma" warnings
    // (imported modules' pragmas come through `import_warnings` — see
    // ModuleLoader::load_module).
    warnings.extend(pragmas.iter().map(|p| pragma_warning(p, options.source_name.as_deref())));
    // Typechecker warnings (e.g. literal patterns without a catch-all) —
    // recorded during the successful check above; Prelude-internal ones
    // were never recorded (see Checker::push_warning_span).
    for w in &mut checker.warnings {
        w.names = Some(display_names.clone());
    }
    warnings.append(&mut checker.warnings);
    if !mono_module.has_main && mono_module.exports.is_empty() {
        warnings.push(no_host_surface_warning(header_exports.as_ref()));
    }

    // Test-build stamp refutation (see verify::check_stamps): a violation is
    // a compiler bug, reported like the monomorphization invariant above.
    if stamp_check {
        let violations = verify::check_stamps(&mono_module);
        if !violations.is_empty() {
            return Err(CompileError::Internal(violations));
        }
    }

    // Generate Lua. The only error codegen can produce is its depth-guard
    // backstop (see CodeGen::gen_expr) — a user-input limit, reported like
    // the equivalent parser/typechecker diagnostics.
    *stage = "codegen";
    let embed = options.embed_source.map(|mode| (mode, source));
    let generated = codegen::generate(
        &mono_module,
        embed,
        options.disable_opt_passes.as_deref(),
        whnf_assert,
    )
    .map_err(|msg| {
        CompileError::Type(vec![types::Diagnostic::new(
            types::DiagnosticKind::Other(msg),
        )])
    })?;

    Ok(CompileResult {
        lua_code: generated.code,
        user_code_start: generated.user_code_start,
        entry_point_start: generated.entry_point_start,
        has_main: mono_module.has_main,
        exports: mono_module.exports,
        warnings,
    })
}

/// The warning for a compilation root that offers the outside world nothing:
/// no `main` to run and no `export` to call. When the module has a header
/// export list (`module M (foo) where`), the notes additionally explain that
/// the list governs .mll import visibility only — the GHC habit it mimics
/// does not carry over to exporting for the Lua host.
fn no_host_surface_warning(header_exports: Option<&ast::ModuleExports>) -> types::Diagnostic {
    let mut d = types::Diagnostic::new(types::DiagnosticKind::Other(
        "this module defines no `main` and no `export`, so the compiled Lua file \
         contains no runnable or callable code"
            .to_string(),
    ));
    d.notes.push(
        "the compiler keeps only code reachable from `main` or from an `export` \
         declaration; with neither present, every definition was removed as dead code."
            .to_string(),
    );
    // A value-level (lowercase) name from the header list makes the guidance
    // concrete; type/constructor entries (`Bar(..)`) are import-visibility
    // items with no value to export, so they can't serve as the example.
    let example = header_exports.and_then(|ex| {
        ex.items.iter().find_map(|item| match item {
            ast::ExportItem::Entity(ast::ListItem { name, qualifier: None, kind: ast::ItemKind::Value, .. })
                if name.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c == '_') => Some(name),
            _ => None,
        })
    });
    if let Some(ex) = header_exports {
        let entries: Vec<String> = ex.items.iter().map(|item| item.written()).collect();
        d.notes.push(format!(
            "the export list in the `module … ({}) where` header only controls which \
             names other mata-ll modules may import — unlike in GHC, it does not export \
             anything to the Lua host.",
            entries.join(", "),
        ));
    }
    if let Some(name) = example {
        d.notes.push(format!(
            "to make `{name}` callable from Lua (via `require`), declare it with the \
             `export` keyword: `export {name} :: <its type>`. To make this file a \
             runnable program instead, define `main :: IO ()`.",
        ));
    } else {
        d.notes.push(
            "define `main :: IO ()` to make this a runnable program, or declare \
             `export <name> :: <type>` to expose a function to the Lua host."
                .to_string(),
        );
    }
    d
}

/// One user top-level value definition that reuses a baseline-provided name
/// (a Prelude definition or a compiler builtin). See `compile_impl` for the
/// rejection rules built on the two flags.
struct BaselineRedefinition {
    name: String,
    /// Where the user defined it: the first clause of their `FunDef`
    /// (`None` for a signature with no accompanying definition).
    span: Option<ast::Span>,
    /// The Prelude's own implementation references this name from another
    /// definition. The entry module may give such a name a meaning of its
    /// own only with an explicit `import Prelude hiding`.
    load_bearing: bool,
    /// The name has a Prelude source definition and the user's definition has
    /// the same type shape (or no signature): a duplicate of the same
    /// function at the same type rather than an overload at a different one.
    duplicate: bool,
    /// The user's definition is a record field or a class method: `field`
    /// or `method`, the keyword of the declaration it belongs to, and that
    /// type's or class's name (`field`, `data`, `R`).
    member_of: Option<(&'static str, &'static str, String)>,
}

/// Scan the user's own top-level declarations for value names the baseline
/// (`prelude_decls` + the builtin environment of a fresh `checker`) already
/// provides. Each redefined name is reported once, in source order.
fn collect_baseline_redefinitions(
    prelude_decls: &[ast::Decl],
    own_decls: &[ast::Decl],
    checker: &typechecker::Checker,
) -> Vec<BaselineRedefinition> {
    use std::collections::{HashMap, HashSet};

    // What the Prelude provides, and which of it has a source FunDef.
    let mut prelude_named: HashSet<&str> = HashSet::new();
    let mut prelude_defs: HashSet<&str> = HashSet::new();
    for d in prelude_decls {
        match d {
            ast::Decl::FunDef { name, .. } => {
                prelude_named.insert(name);
                prelude_defs.insert(name);
            }
            ast::Decl::TypeSig { name, .. } | ast::Decl::ExportSig { name, .. } => {
                prelude_named.insert(name);
            }
            _ => {}
        }
    }
    let prelude_used = modules::body_references(prelude_decls);
    let prelude_shapes = modules::signature_shapes(prelude_decls);
    let own_shapes = modules::signature_shapes(own_decls);

    let mut seen: HashSet<&str> = HashSet::new();
    let mut spans: HashMap<&str, ast::Span> = HashMap::new();
    let mut order: Vec<&str> = Vec::new();
    for d in own_decls {
        match d {
            ast::Decl::FunDef { name, clauses } => {
                if seen.insert(name) {
                    order.push(name);
                }
                if let Some(c) = clauses.first() {
                    spans.entry(name).or_insert(c.span);
                }
            }
            ast::Decl::TypeSig { name, .. } | ast::Decl::ExportSig { name, .. }
                if seen.insert(name) => {
                    order.push(name);
                }
            _ => {}
        }
    }

    let mut out: Vec<BaselineRedefinition> = order.into_iter()
        .filter(|name| prelude_named.contains(*name) || checker.is_builtin(name))
        .map(|name| BaselineRedefinition {
            name: name.to_string(),
            span: spans.get(name).copied(),
            load_bearing: prelude_used.contains(name),
            duplicate: prelude_defs.contains(name)
                && match (own_shapes.get(name), prelude_shapes.get(name)) {
                    (Some(user), Some(prelude)) => user == prelude,
                    // No user signature: the definition inherits the
                    // Prelude's, so it duplicates it at the same type.
                    (None, _) => true,
                    (Some(_), None) => false,
                },
            member_of: None,
        })
        .collect();

    // Record fields (the record-form newtype selector too) and class
    // methods: each is a top-level value of that name. Reported once per
    // name, in source order, after the functions.
    let mut member_seen: HashSet<&str> = HashSet::new();
    for d in own_decls {
        let (what, owner, names): ((&'static str, &'static str), &String, Vec<&str>) = match d {
            ast::Decl::DataDef { name, constructors, .. } => (
                ("field", "data"),
                name,
                constructors.iter()
                    .flat_map(|c| match &c.fields {
                        ast::ConstructorFields::Named(fs) => fs.iter().map(|f| f.name.as_str()).collect(),
                        ast::ConstructorFields::Positional(_) => Vec::new(),
                    })
                    .collect(),
            ),
            ast::Decl::NewtypeDef { name, field: Some(f), .. } =>
                (("field", "newtype"), name, vec![f.as_str()]),
            ast::Decl::ClassDecl { name, methods, .. } => (
                ("method", "class"),
                name,
                methods.iter().map(|m| m.name.as_str()).collect(),
            ),
            _ => continue,
        };
        for n in names {
            if (prelude_named.contains(n) || checker.is_builtin(n))
                && !seen.contains(n)
                && member_seen.insert(n)
            {
                out.push(BaselineRedefinition {
                    name: n.to_string(),
                    span: None,
                    load_bearing: prelude_used.contains(n),
                    duplicate: false,
                    member_of: Some((what.0, what.1, owner.clone())),
                });
            }
        }
    }
    out
}

/// The "ignored pragma" warning for one `{-# … #-}` the lexer consumed
/// (see `lexer::Pragma`). Until 2026-08 a pragma was silently swallowed as
/// a block comment (`{-#` opens `{-`, `#-}` closes it), so pasted GHC code
/// compiled as if the pragma were absent with nothing saying so — this
/// keeps that behavior but says so. LANGUAGE pragmas get the note that
/// explains why ignoring them is usually right; every other pragma
/// (INLINE, OPTIONS_GHC, …) gets the generic note.
pub(crate) fn pragma_warning(p: &lexer::Pragma, file: Option<&str>) -> types::Diagnostic {
    let mut d = types::Diagnostic::new(types::DiagnosticKind::Other(format!(
        "ignored pragma `{{-# {} #-}}`", p.text
    )));
    d.span = Some(ast::Span::new(p.line, p.col));
    d.file = file.map(str::to_string);
    d.notes.push(if p.text.trim_start().starts_with("LANGUAGE") {
        "mata-ll has no language extensions: the GHC features it supports \
         (GADTs, type families, linear types, …) are always on, and the \
         rest are unsupported. The program is compiled as if the pragma \
         were absent — which is the right meaning when the extension names \
         an always-on feature, and a later type or parse error when it \
         names an unsupported one."
            .to_string()
    } else {
        "mata-ll honors no compiler pragmas (INLINE, OPTIONS_GHC, RULES, \
         …); the program is compiled as if the pragma were absent."
            .to_string()
    });
    d
}

/// Fill `Diagnostic::excerpt` for every diagnostic whose span identifies a
/// source line (see the field's doc in types.rs — this pass is the only
/// writer, so no error-construction site carries source text around):
///
///   * `file: Some(f)` — the text is looked up by display name among the
///     loader's retained module sources, or is the root source when `f` is
///     the root's display name;
///   * `file: None`, not `baseline` — the span indexes the root source (the
///     historical convention for the user's own file when no `source_name`
///     was provided);
///   * `baseline` — skipped: the span indexes the embedded Prelude, and
///     baseline errors are replaced with an interference diagnosis anyway.
///
/// Tabs are replaced with single spaces so the rendered caret column aligns
/// with the printed line.
fn attach_excerpts(
    diags: &mut [types::Diagnostic],
    root_source: &str,
    root_name: Option<&str>,
    loader: &modules::ModuleLoader,
) {
    let by_display: std::collections::HashMap<&str, &str> = loader.loaded_sources().collect();
    for d in diags {
        if d.excerpt.is_some() || d.baseline {
            continue;
        }
        let Some(span) = d.span else { continue };
        let text = match d.file.as_deref() {
            None => Some(root_source),
            Some(f) if Some(f) == root_name => Some(root_source),
            Some(f) => by_display.get(f).copied(),
        };
        let Some(text) = text else { continue };
        if let Some(line) = text.lines().nth(span.line.saturating_sub(1)) {
            d.excerpt = Some(line.replace('\t', " "));
        }
    }
}

/// Diagnostics of the entry file from the stages before any module is
/// loaded (the lexer, the parser, the syntax errors of import
/// resolution): each names the file, when the compile was given its name,
/// and shows the line its position is in.
fn in_root(
    mut diags: Vec<types::Diagnostic>,
    root_source: &str,
    root_name: Option<&str>,
) -> Vec<types::Diagnostic> {
    for d in &mut diags {
        let in_root_file = d.file.is_none() || d.file.as_deref() == root_name;
        if d.file.is_none() {
            d.file = root_name.map(str::to_string);
        }
        if in_root_file
            && d.excerpt.is_none()
            && let Some(span) = d.span
            && let Some(line) = root_source.lines().nth(span.line.saturating_sub(1))
        {
            d.excerpt = Some(line.replace('\t', " "));
        }
    }
    diags
}

/// The clear, user-located error for a rejected baseline redefinition.
fn redefinition_diagnostic(
    r: &BaselineRedefinition,
    source_name: Option<&str>,
) -> types::Diagnostic {
    let mut d = types::Diagnostic::new(types::DiagnosticKind::Other(format!(
        "'{}' is already provided by the Prelude and cannot be redefined",
        r.name
    )));
    d.span = r.span;
    d.file = source_name.map(str::to_string);
    let what = match &r.member_of {
        Some((what, keyword, owner)) => {
            d.context = Some(format!("{keyword} {owner}"));
            let kind = if *what == "field" { "a record field" } else { "a class method" };
            d.notes.push(format!(
                "{kind} is a top-level value of its module, so the {what} '{}' of \
                 '{owner}' is a definition of '{}'.",
                r.name, r.name
            ));
            *what
        }
        None => "function",
    };
    d.notes.push(format!(
        "the Prelude's names (error, map, head, …) are in scope in every module. GHC \
         accepts such a definition but reports each bare use of the name as \
         ambiguous unless the module hides the Prelude's — rename your {what}, or \
         hide the Prelude's with 'import Prelude hiding ({})'.",
        r.name
    ));
    if r.load_bearing {
        d.notes.push(format!(
            "the Prelude's own functions use '{}'; mata-ll does not let a definition \
             take over such a name without the explicit 'hiding'.",
            r.name
        ));
    } else if r.duplicate {
        d.notes.push(format!(
            "your definition has the same type as the Prelude's '{}', so nothing but \
             an explicit 'hiding' tells a reader which of the two a use means.",
            r.name
        ));
    }
    d
}

#[cfg(test)]
mod section_offset_tests {
    use super::*;
    use std::path::Path;

    /// Like every front-end, run `compile` on the compiler's calibrated
    /// stack (see `with_compiler_stack`).
    fn compile_on_stack(source: &str) -> Result<CompileResult, CompileError> {
        with_compiler_stack(|| compile(source, Path::new("."), &[]))
    }

    /// The section offsets published on `CompileResult` are what the REPL's
    /// `/lua` slices with, so they must match the assembled text exactly:
    /// `user_code_start` splits the runtime prelude from the module body,
    /// and `entry_point_start` lands on the entry-point section.
    #[test]
    fn offsets_split_prelude_user_code_and_entry_point() {
        let r = compile_on_stack("main :: IO ()\nmain = putStrLn (show (21 * 2))\n")
            .expect("program should compile");

        // The boundary splits the file cleanly on a line break, with the
        // module body (provenance header first) starting right at it.
        let (prelude, body) = r.lua_code.split_at(r.user_code_start);
        assert!(prelude.ends_with('\n'), "prelude must end on a line break");
        assert!(
            body.starts_with("-- Generated by the mata-ll compiler"),
            "user code must start at the module body, got: {:?}",
            &body[..body.len().min(60)]
        );

        // The entry point sits inside the body, exactly on its first line.
        let entry = r.entry_point_start.expect("program has main");
        assert!(r.user_code_start <= entry && entry <= r.lua_code.len());
        assert!(
            r.lua_code[entry..].starts_with("-- Entry point"),
            "entry offset must land on the entry-point comment, got: {:?}",
            &r.lua_code[entry..(entry + 40).min(r.lua_code.len())]
        );

        // The user span contains the compiled program but no entry point,
        // and the prelude contains neither.
        let user = &r.lua_code[r.user_code_start..entry];
        // putStrLn compiles to a Lua `print` call — the one piece of this
        // program's code that must sit in the user span, not the prelude.
        assert!(user.contains("print("), "user span must hold the compiled main");
        assert!(!user.contains("-- Entry point"));
        assert!(!prelude.contains("-- Entry point"));
    }

    /// A module without `main` (export-only) has no entry-point section,
    /// and the body boundary still holds.
    #[test]
    fn no_main_module_has_no_entry_point_offset() {
        let r = compile_on_stack("export double :: Int -> Int\ndouble x = x + x\n")
            .expect("module should compile");
        assert!(r.entry_point_start.is_none());
        assert!(
            r.lua_code[r.user_code_start..].starts_with("-- Generated by the mata-ll compiler")
        );
    }
}

#[cfg(test)]
mod builtin_instance_tests {
    use super::*;

    /// Every method implementation a BUILTIN instance registers (the
    /// Rust-side registrations in typechecker/prelude.rs) is a definition
    /// the emitted program can reference: a function or FFI import of
    /// Prelude.mll, a name the runtime prelude binds, an operator codegen
    /// gives a value of its own (the native Lua operators, the action
    /// monads' `>>=`/`>>`) — or one of the type-erased sentinel names
    /// verify.rs rejects at compile time (`show_[]`: the typed path builds
    /// the instance per element type and a resolution falling back to the
    /// sentinel is reported as a compiler bug, never emitted). A
    /// dictionary built for a builtin instance stores the implementation
    /// by name (`SpecKind::Dict`), so a name defined nowhere is a nil
    /// field — the IO Monad dictionary's `>>=` was one, and `twice ::
    /// Monad m => …` past the specialization limit died with "attempt to
    /// call a nil value (field '_usr_gt__gt__eq_')" (found while
    /// goldening T1).
    #[test]
    fn every_builtin_instance_method_resolves_to_a_definition() {
        let checker = typechecker::Checker::new();
        let prelude_decls = parse_prelude(checker.claimed_names()).expect("the Prelude parses");
        let prelude_fns: std::collections::HashSet<&str> = prelude_decls.iter()
            .filter_map(|d| match d {
                ast::Decl::FunDef { name, .. } | ast::Decl::TypeSig { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        let runtime: std::collections::HashSet<&str> = codegen::runtime_bound_names().collect();
        let dictionary_value = |name: &str| codegen::is_builtin_op(name) || name == ">>=" || name == ">>";
        let mut missing = Vec::new();
        for ((class, head), inst) in checker.get_instances() {
            for (method, implementation) in &inst.method_fns {
                if prelude_fns.contains(implementation.as_str())
                    || runtime.contains(implementation.as_str())
                    || dictionary_value(implementation)
                    || verify::TYPE_ERASED_METHODS.contains(&implementation.as_str())
                {
                    continue;
                }
                missing.push(format!("{class} {head}: {method} -> {implementation}"));
            }
        }
        missing.sort();
        assert!(missing.is_empty(),
            "builtin instance methods whose implementation is defined nowhere:\n{}",
            missing.join("\n"));
    }
}

#[cfg(test)]
mod wired_in_tests {
    use super::*;

    /// Import resolution binds a compiler-written reference to the bare
    /// name of its entity and relies on that name being the Prelude's:
    /// the entry module's own declaration of a Prelude name gets a
    /// qualified canonical name (`modules::ModuleLoader::canon`), and
    /// that only happens for names the Prelude scope holds. So every
    /// wired-in entity must be a Prelude value, and neither of its
    /// reserved spellings may be something the lexer hands out as a name.
    #[test]
    fn every_wired_in_entity_is_a_prelude_value_with_reserved_spellings() {
        let checker = typechecker::Checker::new();
        let prelude_decls = parse_prelude(checker.claimed_names()).expect("the Prelude parses");
        let scope = prelude_scope(&prelude_decls, std::collections::HashMap::new(), &checker);
        for w in ast::WiredIn::ALL {
            assert!(scope.values.contains(w.name()),
                "the Prelude provides no '{}'", w.name());
            assert_eq!(ast::WiredIn::named(w.name()), Some(w));
            let reference = w.reference();
            assert_eq!(ast::WiredIn::of_reference(&reference), Some(w));
            assert_eq!(ast::WiredIn::of_reference(w.name()), None,
                "a written '{}' is an ordinary reference", w.name());
            for spelling in [reference, w.local_binder()] {
                let as_one_name = lexer::lex(&spelling).ok().is_some_and(|tokens| {
                    tokens.iter().any(|t| matches!(&t.token,
                        lexer::Token::Ident(n) | lexer::Token::Operator(n) if *n == spelling))
                });
                assert!(!as_one_name, "'{spelling}' can be written in source");
            }
        }
    }
}
