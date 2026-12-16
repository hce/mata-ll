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

//!
//! The class audit and the instance audit (the second half of this file)
//! do the same for `ghc_classes.tsv` and `ghc_instances.tsv`: a class the
//! library defines under a GHC class's name has GHC's methods,
//! superclasses and minimal complete definition, and a type it defines
//! under a GHC type's name has the instances GHC gives it — each row
//! `present`, or omitted for a stated reason, and checked either way.

use super::*;
use mllc::ghc_exports::{
    class_rows, instance_omission_note, instance_rows, library_class, library_export_names,
    method_home, reason_text, rows, ClassRow, ClassRowKind, InstanceRow, Kind, Row, Status,
};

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

/// A program that imports a library module gets no warning about the
/// module's own text. (An export list that named `(<$)` beside
/// `Functor(..)` began to warn in every importer when `<$` became a
/// method of the class: an entity can move under a `C(..)` item, and the
/// list must lose its own mention then.)
#[test]
fn a_library_module_compiles_without_warnings() {
    with_compiler_stack(|| {
        for module in ["Data.List", "Data.Maybe", "Data.Foldable", "Data.Traversable",
                       "Control.Monad", "Data.IORef", "Data.Map", "Data.Set"] {
            let source = format!("import qualified {module} as Q\n\nmain :: IO ()\nmain = pure ()\n");
            match compile(&source, Path::new("."), &[Path::new("../lib")]) {
                Ok(r) => {
                    let ws: Vec<String> = r.warnings.iter().map(|w| format!("{w}")).collect();
                    assert!(ws.is_empty(), "importing {module} warns: {ws:#?}");
                }
                Err(e) => panic!("importing {module} fails:\n{e}"),
            }
        }
    });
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

// ---------------------------------------------------------------------------
// The class audit (ghc_classes.tsv)
// ---------------------------------------------------------------------------

/// The classes of the table, in file order.
fn table_classes() -> Vec<&'static str> {
    class_rows().into_iter()
        .filter(|r| r.kind == ClassRowKind::Class)
        .map(|r| r.class)
        .collect()
}

fn rows_of(class: &str) -> Vec<ClassRow> {
    class_rows().into_iter().filter(|r| r.class == class).collect()
}

fn class_row(class: &str) -> ClassRow {
    rows_of(class).into_iter().find(|r| r.kind == ClassRowKind::Class)
        .unwrap_or_else(|| panic!("the table has no class row for {class}"))
}

/// The methods mata-ll's class has according to the table, with the type
/// of each: GHC's methods that are not omitted (at the mata-ll type where
/// the row deviates), then mata-ll's own.
fn table_methods(class: &str) -> Vec<(&'static str, &'static str)> {
    rows_of(class).into_iter()
        .filter_map(|r| match (r.kind, &r.status) {
            (ClassRowKind::Method, Status::Present) => Some((r.name, r.ghc)),
            (ClassRowKind::Method, Status::Deviates(_)) | (ClassRowKind::Extra, Status::Extra(_)) => {
                assert!(!r.mll.is_empty(), "{class}.{}: the row gives no mata-ll type", r.name);
                Some((r.name, r.mll))
            }
            (ClassRowKind::Method, Status::Omitted(_)) => None,
            (ClassRowKind::Class | ClassRowKind::Super, _) => None,
            (kind, status) => panic!("{class}.{}: a {kind:?} row cannot be {status:?}", r.name),
        })
        .collect()
}

/// Is the class's variable applied to an argument in its methods' types
/// (`f a`, `t (f a)`) — a class over type constructors?
fn over_constructors(class: &str) -> bool {
    let var = class_row(class).name;
    table_methods(class).iter().any(|(_, ty)| {
        ty.match_indices(var).any(|(i, _)| {
            let before = ty[..i].chars().next_back();
            let after: Vec<char> = ty[i + var.len()..].chars().take(2).collect();
            !before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '\'')
                && after.first() == Some(&' ')
                && after.get(1).is_some_and(|c| c.is_alphabetic() || *c == '(' || *c == '[')
        })
    })
}

/// The class and every superclass it has in the table, transitively.
fn with_superclasses(class: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    let mut todo: Vec<&'static str> = vec![table_classes().into_iter().find(|c| *c == class).unwrap()];
    while let Some(c) = todo.pop() {
        if out.contains(&c) {
            continue;
        }
        out.push(c);
        for r in rows_of(c) {
            if r.kind == ClassRowKind::Super {
                todo.push(r.name);
            }
        }
    }
    out
}

/// The minimal complete definition mata-ll's class has according to its
/// class row: GHC's, or the documented one of a deviating row.
fn table_minimal(class: &str) -> Vec<Vec<String>> {
    let row = class_row(class);
    minimal_groups(match &row.status {
        Status::Present => row.ghc,
        Status::Deviates(_) => row.mll,
        other => panic!("{class}: a class row cannot be {other:?}"),
    })
}

/// An instance declaration of `class` at the probe type that defines
/// exactly `defined`, each as `undefined`.
fn instance_decl(class: &str, defined: &[&str]) -> String {
    if defined.is_empty() {
        return format!("instance {class} T\n\n");
    }
    let mut decl = format!("instance {class} T where\n");
    for m in defined {
        decl.push_str(&format!("    {} = undefined\n", written(m)));
    }
    decl.push('\n');
    decl
}

/// A program that declares a fresh type of the class's kind, a complete
/// instance of every superclass (the first alternative of each part of
/// its minimal definition), and an instance of `class` that defines
/// exactly `defined`. That instance may be incomplete: GHC accepts it
/// with a warning, and so does mata-ll (where no default of the class
/// calls a method the instance lacks and the class cannot supply).
fn instance_probe(class: &str, defined: &[&str]) -> String {
    let mut source = String::from(if over_constructors(class) { "data T a = T a\n\n" } else { "data T = T\n\n" });
    for c in with_superclasses(class) {
        if c == class {
            continue;
        }
        let minimal = table_minimal(c);
        let firsts: Vec<&str> = minimal.iter().map(|g| g[0].as_str()).collect();
        source.push_str(&instance_decl(c, &firsts));
    }
    source.push_str(&instance_decl(class, defined));
    source.push_str("main :: IO ()\nmain = pure ()\n");
    source
}

/// The warnings of a compile that must succeed, rendered.
fn warnings_of(source: &str, what: &str) -> Vec<String> {
    match compile(source, Path::new("."), &[Path::new("../lib")]) {
        Ok(r) => r.warnings.iter().map(|w| format!("{w}")).collect(),
        Err(e) => panic!("{what}: the probe does not compile.\n{e}\n--- the probe program ---\n{source}"),
    }
}

/// A minimal complete definition (`pure, (<*> | liftA2)`: `,` is and, `|`
/// is or; `()` requires nothing) as its groups of alternatives.
fn minimal_groups(formula: &str) -> Vec<Vec<String>> {
    if formula == "()" {
        return Vec::new();
    }
    formula.split(',')
        .map(|group| {
            group.trim().trim_start_matches('(').trim_end_matches(')')
                .split('|')
                .map(|m| m.trim().to_string())
                .collect()
        })
        .collect()
}

/// The compiler's class has exactly the methods and superclasses the
/// table gives it: GHC's, minus those omitted for a stated reason, plus
/// mata-ll's own, which the table lists.
#[test]
fn a_class_has_the_methods_and_superclasses_the_table_gives_it() {
    for class in table_classes() {
        let (methods, supers) = library_class(class)
            .unwrap_or_else(|| panic!("the table has the class {class}, the library has not"));
        let mut have: Vec<&str> = methods.iter().map(String::as_str)
            // Hashable's evidence methods are the compiler's own namespace.
            .filter(|m| !m.starts_with("__"))
            .collect();
        let mut want: Vec<&str> = table_methods(class).into_iter().map(|(m, _)| m).collect();
        have.sort();
        want.sort();
        assert_eq!(have, want,
            "{class}: the methods of mata-ll's class (left) are not those the table gives it \
             (right) — a method GHC has and mata-ll lacks must be added or marked omitted with \
             its reason, one only mata-ll has needs an `extra` row");
        let mut have: Vec<&str> = supers.iter().map(String::as_str).collect();
        let mut want: Vec<&str> = rows_of(class).into_iter()
            .filter(|r| r.kind == ClassRowKind::Super && matches!(r.status, Status::Present))
            .map(|r| r.name)
            .collect();
        have.sort();
        want.sort();
        assert_eq!(have, want, "{class}: superclasses of mata-ll's class (left) and of GHC's (right)");
    }
}

/// An instance may define every method the table marks present (Q29: a
/// name GHC makes a method and mata-ll kept as a function was "not a
/// method" in an instance), and a method the table marks omitted is not
/// one.
#[test]
fn an_instance_may_define_every_present_method() {
    with_compiler_stack(|| {
        for class in table_classes() {
            let minimal = table_minimal(class);
            for (method, _) in table_methods(class) {
                // The method, beside the minimal definition (an instance
                // that gives less is the business of the next test).
                let mut defined: Vec<&str> = minimal.iter().map(|g| g[0].as_str()).collect();
                if !defined.contains(&method) {
                    defined.push(method);
                }
                let source = instance_probe(class, &defined);
                if let Err(e) = compile(&source, Path::new("."), &[Path::new("../lib")]) {
                    panic!("{class}: an instance cannot define '{method}'.\n{e}\n\
                            --- the probe program ---\n{source}");
                }
            }
            for r in rows_of(class) {
                if r.kind == ClassRowKind::Method && let Status::Omitted(reason) = &r.status {
                    assert!(!reason_text(reason).is_empty());
                    let source = instance_probe(class, &[r.name]);
                    expect_compile_error(&source, &[Path::new("../lib")],
                        &[&format!("'{}' is not a method of class '{class}'", r.name)]);
                }
            }
        }
    });
}

/// Every present method has the type the table gives it: GHC's, or the
/// documented mata-ll type of a deviating row.
#[test]
fn a_method_has_the_type_the_table_gives_it() {
    with_compiler_stack(|| {
        for class in table_classes() {
            let var = class_row(class).name;
            let mut source = String::from("import Prelude\nimport qualified Prelude as Q\n");
            let mut homes: Vec<&str> = Vec::new();
            let mut body = String::new();
            for (i, (method, ty)) in table_methods(class).into_iter().enumerate() {
                let alias = match method_home(class, method) {
                    Some(home) => {
                        if !homes.contains(&home) {
                            homes.push(home);
                        }
                        format!("H{}", homes.iter().position(|h| *h == home).unwrap())
                    }
                    None => "Q".to_string(),
                };
                let name = if method.starts_with(|c: char| c.is_alphabetic() || c == '_') {
                    format!("{alias}.{method}")
                } else {
                    format!("({alias}.{method})")
                };
                // The method's own context joins the class's.
                let full = match ty.split_once(" => ") {
                    Some((own, rest)) => {
                        let own = own.trim_start_matches('(').trim_end_matches(')');
                        format!("({class} {var}, {own}) => {rest}")
                    }
                    None => format!("{class} {var} => {ty}"),
                };
                let full = full.replace("[Char]", "String");
                body.push_str(&format!("p{i} :: {full}\np{i} = {name}\n\n"));
            }
            for (i, home) in homes.iter().enumerate() {
                source.push_str(&format!("import qualified {home} as H{i}\n"));
            }
            source.push('\n');
            source.push_str(&body);
            source.push_str("main :: IO ()\nmain = pure ()\n");
            if let Err(e) = compile(&source, Path::new("."), &[Path::new("../lib")]) {
                panic!("{class}: a method the table marks present is missing or has another type.\n{e}\n\
                        --- the probe program ---\n{source}");
            }
        }
    });
}

/// The minimal complete definition is the one the class row states —
/// GHC's, or the documented one where a method GHC offers does not exist:
/// an instance that gives one alternative of every group is complete (no
/// missing-method warning: every other method has its default), and one
/// that leaves a group out is warned about at the declaration, as under
/// GHC's -Wmissing-methods — or, where a default of the class calls the
/// one method of the group, rejected for that method (the default is
/// checked at the instance; HASKDIFF).
#[test]
fn a_class_has_the_minimal_definition_the_table_gives_it() {
    // The missing-method warnings of the probed instance itself (the
    // empty superclass instances of the probe have their own).
    let missing_at = |class: &str, ws: &[String]| -> Vec<String> {
        let head = format!("instance '{class} T'");
        ws.iter()
            .filter(|w| w.contains(&head)
                && (w.contains(" gives no ") || w.contains(" gives neither ") || w.contains(" gives none of ")))
            .cloned()
            .collect()
    };
    with_compiler_stack(|| {
        for class in table_classes() {
            let missing = |ws: &[String]| missing_at(class, ws);
            let groups = table_minimal(class);
            let formula = format!("{groups:?}");
            let firsts: Vec<&str> = groups.iter().map(|g| g[0].as_str()).collect();
            for (gi, group) in groups.iter().enumerate() {
                // Each alternative of this group, with the first of the others.
                for alt in group {
                    let mut defined = firsts.clone();
                    defined[gi] = alt.as_str();
                    let source = instance_probe(class, &defined);
                    let ws = missing(&warnings_of(&source, class));
                    assert!(ws.is_empty(),
                        "{class}: an instance that defines {defined:?} gives the minimal definition \
                         '{formula}', but is warned about: {ws:?}\n--- the probe program ---\n{source}");
                }
                // The group left out.
                let defined: Vec<&str> = firsts.iter().enumerate()
                    .filter(|(i, _)| *i != gi)
                    .map(|(_, m)| *m)
                    .collect();
                let source = instance_probe(class, &defined);
                match compile(&source, Path::new("."), &[Path::new("../lib")]) {
                    Ok(r) => {
                        let ws: Vec<String> = r.warnings.iter().map(|w| format!("{w}")).collect();
                        let ws = missing(&ws);
                        assert!(ws.iter().any(|w| group.iter().all(|m| w.contains(&format!("'{m}'")))),
                            "{class}: an instance without any of {group:?} is not warned about (got {ws:?})\n\
                             --- the probe program ---\n{source}");
                    }
                    Err(e) => {
                        let msg = format!("{e}");
                        assert!(group.len() == 1
                                && msg.contains(&format!("No instance for '{}' on type 'T'", group[0])),
                            "{class}: an instance without {group:?} is rejected, but not for the missing \
                             method:\n{msg}\n--- the probe program ---\n{source}");
                    }
                }
            }
            if groups.is_empty() {
                let source = instance_probe(class, &[]);
                let ws = missing(&warnings_of(&source, class));
                assert!(ws.is_empty(), "{class}: nothing is required, but: {ws:?}");
            }
        }
    });
}

// ---------------------------------------------------------------------------
// The instance audit (ghc_instances.tsv)
// ---------------------------------------------------------------------------

/// The probe for one instance row: a function whose signature has the
/// row's context — GHC's, or the documented mata-ll context of a
/// deviating row — and whose body needs the instance, by handing a value
/// of the head's type to a function constrained by the class.
fn instance_probe_fn(i: usize, r: &InstanceRow) -> String {
    let context = match &r.status {
        Status::Deviates(_) => {
            assert!(!r.mll_context.is_empty(),
                "{} {}: marked as deviating, but the table gives no mata-ll context", r.class, r.head);
            r.mll_context
        }
        _ => {
            assert!(r.mll_context.is_empty(),
                "{} {}: carries a mata-ll context but is not marked as deviating", r.class, r.head);
            r.context
        }
    };
    let context = if context.is_empty() { String::new() } else { format!("({context}) => ") };
    // The head as a type: itself for a class over types, applied to a
    // fresh type `z` for a class over constructors (`(,) a` gives `((,)
    // a) z`, the list constructor `[z]`, the function constructor `(->)
    // r` the function type `r -> z`).
    let ty = if !over_constructors(r.class) {
        r.head.to_string()
    } else if r.head == "[]" {
        "[z]".to_string()
    } else if let Some(arg) = r.head.strip_prefix("(->) ") {
        format!("{arg} -> z")
    } else if r.head.contains(' ') {
        format!("({}) z", r.head)
    } else {
        format!("{} z", r.head)
    };
    format!("i{i} :: {context}({ty}) -> ()\ni{i} x = need{} x\n\n", r.class)
}

/// One `need<Class>` function per class of the table: `C a => a -> ()`,
/// or `C f => f a -> ()` for a class over constructors.
fn need_functions() -> String {
    let mut out = String::new();
    for class in table_classes() {
        let ty = if over_constructors(class) { "f a" } else { "a" };
        let var = if over_constructors(class) { "f" } else { "a" };
        out.push_str(&format!("need{class} :: {class} {var} => {ty} -> ()\nneed{class} _ = ()\n\n"));
    }
    out
}

const INSTANCE_PROBE_IMPORTS: &str =
    "import Data.IORef (IORef)\nimport Data.Map (Map)\nimport Data.Set (Set, Intersection)\n\n";

/// Every instance the table marks present resolves, under exactly the
/// context the row states.
#[test]
fn present_instances_resolve_under_their_contexts() {
    let mut source = String::from(INSTANCE_PROBE_IMPORTS);
    source.push_str(&need_functions());
    for (i, r) in instance_rows().iter().enumerate() {
        if !matches!(r.status, Status::Omitted(_)) {
            source.push_str(&instance_probe_fn(i, r));
        }
    }
    source.push_str("main :: IO ()\nmain = pure ()\n");
    with_compiler_stack(|| {
        if let Err(e) = compile(&source, Path::new("."), &[Path::new("../lib")]) {
            panic!("an instance the table marks present is missing, or needs more than its row's \
                    context.\n{e}\n--- the probe program ---\n{source}");
        }
    });
}

/// Every instance the table marks omitted is in fact absent — so one that
/// gains an implementation must be moved to `present` — and its reason is
/// one the compiler can word.
#[test]
fn omitted_instances_are_absent_and_explained() {
    with_compiler_stack(|| {
        for (i, r) in instance_rows().iter().enumerate() {
            let Status::Omitted(reason) = &r.status else { continue };
            assert!(!reason_text(reason).is_empty());
            let mut source = String::from(INSTANCE_PROBE_IMPORTS);
            source.push_str(&need_functions());
            source.push_str(&instance_probe_fn(i, r));
            source.push_str("main :: IO ()\nmain = pure ()\n");
            match compile(&source, Path::new("."), &[Path::new("../lib")]) {
                Ok(_) => panic!("the table marks '{} {}' omitted, but the instance resolves: mark it \
                                 present.\n--- the probe program ---\n{source}", r.class, r.head),
                Err(e) => {
                    let msg = format!("{e}");
                    assert!(msg.contains("No instance for") || msg.contains("Cannot unify"),
                        "'{} {}': rejected, but not for want of the instance:\n{msg}", r.class, r.head);
                }
            }
        }
    });
}

/// The two tables are well formed: every status of a row has the columns
/// it needs, and a program that needs an omitted instance is told why.
#[test]
fn the_class_and_instance_tables_are_well_formed() {
    assert!(table_classes().len() >= 18, "the class table lost classes: {:?}", table_classes());
    for r in class_rows() {
        match (&r.kind, &r.status) {
            (ClassRowKind::Extra, Status::Extra(_)) => {}
            (ClassRowKind::Extra, other) | (_, other @ Status::Extra(_)) =>
                panic!("{}.{}: an extra row is exactly a row whose status is extra, not {other:?}", r.class, r.name),
            _ => {}
        }
    }
    let note = instance_omission_note("Functor", "->").expect("the function Functor is omitted");
    assert!(note.contains("GHC has an instance 'Functor ((->) r)'"), "{note}");
    assert!(instance_omission_note("Functor", "Maybe").is_none());
    assert!(instance_omission_note("Read", "Maybe").is_some());
}
