//! The export audit: a library module that carries a GHC module's name
//! exports what that GHC module exports, for everything mata-ll can
//! express.
//!
//! The table is the compiler's (`mllc/src/ghc_exports.tsv`, generated from
//! the installed GHC; its header names the versions and the columns): one
//! row per entity GHC's module exports, marked `present`,
//! `present:<deviation>` or `omitted:<reason>`. The tests below hold the
//! library to it in both directions, per module:
//!
//!   * every `present` entity is imported from the module by name, and
//!     every value among them is used at its type — GHC's type as ghci
//!     prints it, or, for a `present:<deviation>` row, the documented
//!     mata-ll type — so removing an export or narrowing a type fails
//!     here;
//!   * every `omitted` entity is in fact absent, and the import that asks
//!     for it is answered with the reason the table gives — so an entity
//!     that gains an implementation must be moved to `present`, and the
//!     note the compiler prints is the one the table records;
//!   * the module's export list names nothing GHC's module does not
//!     export — a mata-ll extra under a GHC module name is a deviation
//!     and belongs in a mata-ll-named module.

use super::*;
use mllc::ghc_exports::{library_export_names, reason_text, rows, Kind, Row, Status};

fn module_rows(module: &str) -> Vec<Row> {
    let rs: Vec<Row> = rows().into_iter().filter(|r| r.module == module).collect();
    assert!(!rs.is_empty(), "the table has no rows for {module}");
    rs
}

/// A name as an import list or an expression writes it: an operator in
/// parentheses.
fn written(name: &str) -> String {
    if name.starts_with(|c: char| c.is_alphabetic() || c == '_') {
        name.to_string()
    } else {
        format!("({name})")
    }
}

/// The import-list item that names the row's entity.
fn import_item(r: &Row) -> String {
    match r.kind {
        Kind::Constructor => format!("{}({})", r.parent, written(r.name)),
        _ => written(r.name),
    }
}

/// The row's entity, qualified with the alias `Q`, as an expression.
fn qualified(name: &str) -> String {
    if name.starts_with(|c: char| c.is_alphabetic() || c == '_') {
        format!("Q.{name}")
    } else {
        format!("(Q.{name})")
    }
}

/// The type the row's value is checked at: the documented mata-ll type of
/// a deviating row, GHC's type otherwise — read, as the table's header
/// says, with `[Char]` as `String` and, in the two containers modules,
/// with containers' `Ord` as `Hashable`.
fn checked_type(r: &Row) -> String {
    if let Status::Deviates(_) = r.status {
        assert!(!r.mll_type.is_empty(),
            "{}.{} is marked as deviating but the table gives no mata-ll type", r.module, r.name);
        return r.mll_type.to_string();
    }
    assert!(r.mll_type.is_empty(),
        "{}.{} carries a mata-ll type but is not marked as deviating", r.module, r.name);
    let ty = r.ghc_type.replace("[Char]", "String");
    if r.module == "Data.Map" || r.module == "Data.Set" {
        ty.replace("Ord ", "Hashable ")
    } else {
        ty
    }
}

/// The types a module's signatures mention that its qualified import does
/// not bring into scope unqualified.
fn type_imports(module: &str) -> &'static str {
    match module {
        "Data.Map" => "import Data.Map (Map)\nimport Data.Set (Set)\n",
        "Data.Set" => "import Data.Set (Set, Intersection)\n",
        _ => "",
    }
}

/// Every `present` entity of `module` is exported, and every value among
/// them has the type the table gives it.
fn check_present(module: &str) {
    let present: Vec<Row> = module_rows(module).into_iter()
        .filter(|r| !matches!(r.status, Status::Omitted(_)))
        .collect();
    let items: Vec<String> = present.iter().map(import_item).collect();
    let mut source = format!(
        "import Prelude\nimport qualified {module} as Q\n    ( {}\n    )\n{}\n",
        items.join("\n    , "), type_imports(module));
    for (i, r) in present.iter().enumerate() {
        if matches!(r.kind, Kind::Value | Kind::Method) {
            source.push_str(&format!("p{i} :: {}\np{i} = {}\n\n", checked_type(r), qualified(r.name)));
        }
    }
    source.push_str("main :: IO ()\nmain = pure ()\n");
    if let Err(e) = compile(&source, Path::new("."), &[Path::new("../lib")]) {
        panic!("{module}: an entity the table marks present is missing or has another type.\n{e}\n\
                --- the probe program ---\n{source}");
    }
}

/// Every `omitted` entity of `module` is absent, and the import that asks
/// for it is told the table's reason.
fn check_omitted(module: &str) {
    let omitted: Vec<Row> = module_rows(module).into_iter()
        .filter(|r| matches!(r.status, Status::Omitted(_)))
        .collect();
    if omitted.is_empty() {
        return;
    }
    let items: Vec<String> = omitted.iter().map(import_item).collect();
    let source = format!(
        "import Prelude\nimport qualified {module} as Q\n    ( {}\n    )\n\nmain :: IO ()\nmain = pure ()\n",
        items.join("\n    , "));
    let message = match compile(&source, Path::new("."), &[Path::new("../lib")]) {
        Err(e) => format!("{e}"),
        Ok(_) => panic!("{module}: every entity the table marks omitted is exported: {items:?}"),
    };
    for r in &omitted {
        let Status::Omitted(reason) = &r.status else { unreachable!() };
        let error = format!("module '{module}' does not export '{}'", written(r.name));
        assert!(message.contains(&error),
            "{module}: the table marks '{}' omitted, but the module exports it — mark it present \
             (and give it GHC's type). Got:\n{message}", r.name);
        let note = format!(
            "GHC's '{module}' exports '{}', and mata-ll's '{module}' leaves it out: {}",
            r.name, reason_text(reason));
        assert!(message.contains(&note),
            "{module}: the import of the omitted '{}' is not told its reason ({note:?}). Got:\n{message}",
            r.name);
    }
    assert_eq!(message.matches("does not export").count(), omitted.len(),
        "{module}: one error per omitted entity. Got:\n{message}");
}

/// The module's export list names only what GHC's module exports.
fn check_no_extras(module: &str) {
    let exported = library_export_names(module)
        .unwrap_or_else(|| panic!("{module} is not a bundled module with an export list"));
    let table = module_rows(module);
    for name in &exported {
        assert!(
            table.iter().any(|r| r.name == name && !matches!(r.status, Status::Omitted(_))),
            "{module} exports '{name}', which GHC's {module} does not export (or the table marks \
             omitted): a mata-ll name under a GHC module name is a deviation — move it to a \
             mata-ll-named module, or correct the table");
    }
}

macro_rules! export_audit {
    ($($test:ident => $module:literal),* $(,)?) => {
        $(
            mod $test {
                use super::*;

                #[test]
                fn present_entities_are_exported_at_their_types() {
                    with_compiler_stack(|| check_present($module));
                }

                #[test]
                fn omitted_entities_are_absent_and_explained() {
                    with_compiler_stack(|| check_omitted($module));
                }
            }
        )*
    };
}

export_audit! {
    prelude => "Prelude",
    data_list => "Data.List",
    data_maybe => "Data.Maybe",
    data_foldable => "Data.Foldable",
    data_traversable => "Data.Traversable",
    control_monad => "Control.Monad",
    data_ioref => "Data.IORef",
    data_map => "Data.Map",
    data_set => "Data.Set",
}

/// The Prelude has no export list (everything it declares is in scope
/// everywhere), so the check applies to the eight modules that have one.
#[test]
fn a_ghc_named_module_exports_nothing_ghc_does_not() {
    for module in ["Data.List", "Data.Maybe", "Data.Foldable", "Data.Traversable",
                   "Control.Monad", "Data.IORef", "Data.Map", "Data.Set"] {
        check_no_extras(module);
    }
}

/// The table covers the nine modules and nothing is marked without a
/// reason the compiler can word.
#[test]
fn the_table_is_well_formed() {
    let all = rows();
    for module in ["Prelude", "Data.List", "Data.Maybe", "Data.Foldable", "Data.Traversable",
                   "Control.Monad", "Data.IORef", "Data.Map", "Data.Set"] {
        assert!(all.iter().any(|r| r.module == module), "no rows for {module}");
    }
    for r in &all {
        if let Status::Omitted(reason) = &r.status {
            assert!(!reason_text(reason).is_empty());
        }
    }
}

/// An import of a name GHC's module exports and mata-ll's omits says why;
/// a name neither has gets no such note.
#[test]
fn an_import_of_an_omitted_ghc_export_says_why() {
    let reject = |source: &str, needles: &[&str]| -> String {
        expect_compile_error(
            &format!("{source}\n\nmain :: IO ()\nmain = pure ()\n"), &[Path::new("../lib")], needles)
    };
    reject("import Data.List (inits1)", &[
        "module 'Data.List' does not export 'inits1'", "at 1:19",
        "note: GHC's 'Data.List' exports 'inits1', and mata-ll's 'Data.List' leaves it out: it needs \
         the type 'NonEmpty', and mata-ll has no such type.",
    ]);
    reject("import Prelude (IO, sin)", &[
        "module 'Prelude' does not export 'sin'",
        "GHC's 'Prelude' exports 'sin', and mata-ll's 'Prelude' leaves it out: it needs the class \
         'Floating', and mata-ll has no such class.",
    ]);
    reject("import Prelude (IO, putChar)", &[
        "mata-ll has no Char type, and its String is the opaque Lua string, not a list of characters",
    ]);
    reject("import Control.Monad (mzero)", &["it needs the class 'MonadPlus'"]);
    reject("import qualified Data.Map as M (splitRoot)", &["it exposes the balanced tree containers is built on"]);
    reject("import Data.IORef (mkWeakIORef)", &["the Lua host offers nothing to build it on"]);
    let plain = reject("import Data.List (nothere)", &["module 'Data.List' does not export 'nothere'"]);
    assert!(!plain.contains("GHC's 'Data.List' exports"), "{plain}");
    // A `hiding` list that names an omitted entity hides nothing: the
    // usual warning, not an error.
    let hidden = compile(
        "import Data.List hiding (inits1)\n\nmain :: IO ()\nmain = pure ()\n",
        Path::new("."), &[Path::new("../lib")]);
    assert!(hidden.is_ok(), "hiding a name the module lacks is a warning");
}
