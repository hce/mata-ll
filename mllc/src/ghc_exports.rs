//! What GHC's modules export, and what mata-ll's modules of the same name
//! do with each entity.
//!
//! A library module that carries the name of a GHC module (`Prelude`,
//! `Data.List`, `Data.Map`, ...) exports what that GHC module exports, for
//! everything mata-ll's type system and data representation can express.
//! The table behind that sentence is `ghc_exports.tsv`: one row per entity
//! GHC exports, generated from the installed GHC (its header names the
//! versions), each marked `present` or `omitted:<reason>` — the reason
//! being a property of the language (no `Char`, a class or type that does
//! not exist), never "not written yet".
//!
//! The table has two readers. Import resolution (`modules.rs`) uses it to
//! say WHY an import names nothing: `import Data.List (inits1)` is an
//! error either way, but for a name GHC's module does export the user is
//! owed the reason it is missing here. The audit test
//! (`mll-tests/tests/run_mll/ghc_exports.rs`) reads the same rows through
//! [`rows`], compiles an import of every `present` entity and a use of it
//! at its type, and checks that every `omitted` one is absent — so the
//! table cannot drift from the library in either direction, and the note
//! the compiler prints cannot drift from what the test pins.

//!
//! Two more tables stand beside it, written by the same generator
//! (`mll-tests/regenerate-ghc-tables.py`) and held by the same audit:
//! `ghc_classes.tsv` — the methods, superclasses and minimal complete
//! definition of every class mata-ll has under a GHC class's name — and
//! `ghc_instances.tsv` — the instances GHC gives the classes and types
//! mata-ll has. A class the library defines under a GHC class's name has
//! GHC's method set, defaults and minimal definition, and a type it
//! defines under a GHC type's name has GHC's instances, for everything
//! mata-ll can express; each row says `present`, or why not. The compiler
//! reads the instance table for the note of a "No instance" error at an
//! instance GHC has and mata-ll omits ([`instance_omission_note`]).

use crate::ast::ExportItem;

const TABLE: &str = include_str!("ghc_exports.tsv");
const CLASSES: &str = include_str!("ghc_classes.tsv");
const INSTANCES: &str = include_str!("ghc_instances.tsv");

/// The namespace an export occupies, as the table's `kind` column has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Value,
    Method,
    Type,
    Class,
    Constructor,
}

/// What mata-ll's module does with an entity GHC's module exports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Exported, at GHC's type.
    Present,
    /// Exported at `Row::mll_type`, which is not GHC's; the string names
    /// the deviation as HASKDIFF documents it.
    Deviates(&'static str),
    /// Not exported; the string is the reason class (`no-char`,
    /// `no-class:Floating`, ...).
    Omitted(&'static str),
    /// (Class table only.) A method mata-ll's class has and GHC's has
    /// not; the string names why, as HASKDIFF documents it.
    Extra(&'static str),
}

fn parse_status(table: &str, text: &'static str) -> Status {
    match text.split_once(':') {
        None if text == "present" => Status::Present,
        Some(("present", why)) => Status::Deviates(why),
        Some(("omitted", reason)) => Status::Omitted(reason),
        Some(("extra", why)) => Status::Extra(why),
        _ => panic!("{table}: unknown status '{text}'"),
    }
}

fn table_lines(table: &'static str) -> impl Iterator<Item = &'static str> {
    table.lines().filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// One entity of one GHC module.
#[derive(Debug, Clone)]
pub struct Row {
    pub module: &'static str,
    pub kind: Kind,
    pub name: &'static str,
    /// The class of a method, the type of a constructor; empty otherwise.
    pub parent: &'static str,
    pub status: Status,
    /// GHC's type, as ghci prints it (empty for types, classes and
    /// constructors).
    pub ghc_type: &'static str,
    /// The type mata-ll gives the entity where it is not GHC's.
    pub mll_type: &'static str,
}

/// Every row of the table, in file order.
pub fn rows() -> Vec<Row> {
    TABLE.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&'static str> = l.split('\t').collect();
            assert!(f.len() == 7, "ghc_exports.tsv: a row has {} columns, not 7: {l}", f.len());
            let kind = match f[1] {
                "value" => Kind::Value,
                "method" => Kind::Method,
                "type" => Kind::Type,
                "class" => Kind::Class,
                "con" => Kind::Constructor,
                other => panic!("ghc_exports.tsv: unknown kind '{other}'"),
            };
            let status = parse_status("ghc_exports.tsv", f[4]);
            Row { module: f[0], kind, name: f[2], parent: f[3], status, ghc_type: f[5], mll_type: f[6] }
        })
        .collect()
}

/// The sentence for a reason class: why mata-ll cannot have the entity.
pub fn reason_text(reason: &str) -> String {
    match reason.split_once(':') {
        Some(("no-class", class)) => format!(
            "it needs the class '{class}', and mata-ll has no such class"),
        Some(("no-type", ty)) => format!(
            "it needs the type '{ty}', and mata-ll has no such type"),
        _ => match reason {
            "no-char" => "mata-ll has no Char type, and its String is the opaque Lua string, \
                          not a list of characters".to_string(),
            "io" => "GHC's file and stream functions work on Handles with lazy input and \
                     raise IOError, none of which mata-ll has (the LIO module is the host's \
                     file and stream interface)".to_string(),
            "host" => "the Lua host offers nothing to build it on".to_string(),
            "tree" => "it exposes the balanced tree containers is built on, and mata-ll's \
                       map is a Lua table".to_string(),
            "key" => "its result holds keys of a type that is not Hashable, which a \
                      mata-ll map or set cannot hold".to_string(),
            "function" => "a function type has no class instances in mata-ll: a compiled \
                           function has a fixed number of parameters, and a method that \
                           returns a function by its instance would hide that number from \
                           its caller".to_string(),
            "read" => "mata-ll's Read has the one method 'read' (GHC's 'readsPrec' consumes \
                       a String character by character, and a String is not a list of \
                       characters), so the reader of a compound type cannot be built from \
                       its components' readers".to_string(),
            other => panic!("ghc_exports.tsv: reason class '{other}' has no text"),
        },
    }
}

/// The note for an import item `name` of module `module` that names
/// nothing: `Some` when GHC's module of that name exports the entity and
/// mata-ll's leaves it out, with the reason.
pub fn omission_note(module: &str, name: &str) -> Option<String> {
    rows().into_iter()
        .find(|r| r.module == module && r.name == name && matches!(r.status, Status::Omitted(_)))
        .map(|r| {
            let Status::Omitted(reason) = r.status else { unreachable!() };
            format!(
                "GHC's '{module}' exports '{name}', and mata-ll's '{module}' leaves it out: \
                 {}. HASKDIFF.md (\"The GHC-named library modules\") lists what each \
                 module omits and why.",
                reason_text(reason))
        })
}

/// What a row of the class table is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassRowKind {
    /// The class itself: `name` is its type variable, `ghc` GHC's minimal
    /// complete definition, `mll` the one here where it differs.
    Class,
    /// A superclass of GHC's class (`name`).
    Super,
    /// A method of GHC's class: `ghc` is its type, `mll` the type here
    /// where it differs.
    Method,
    /// A method only mata-ll's class has: `mll` is its type.
    Extra,
}

/// One row of `ghc_classes.tsv`.
#[derive(Debug, Clone)]
pub struct ClassRow {
    pub class: &'static str,
    pub kind: ClassRowKind,
    pub name: &'static str,
    pub status: Status,
    pub ghc: &'static str,
    pub mll: &'static str,
}

/// Every row of the class table, in file order.
pub fn class_rows() -> Vec<ClassRow> {
    table_lines(CLASSES)
        .map(|l| {
            let f: Vec<&'static str> = l.split('\t').collect();
            assert!(f.len() == 6, "ghc_classes.tsv: a row has {} columns, not 6: {l}", f.len());
            let kind = match f[1] {
                "class" => ClassRowKind::Class,
                "super" => ClassRowKind::Super,
                "method" => ClassRowKind::Method,
                "extra" => ClassRowKind::Extra,
                other => panic!("ghc_classes.tsv: unknown kind '{other}'"),
            };
            ClassRow {
                class: f[0], kind, name: f[2],
                status: parse_status("ghc_classes.tsv", f[3]), ghc: f[4], mll: f[5],
            }
        })
        .collect()
}

/// One row of `ghc_instances.tsv`: `instance context => class head`.
#[derive(Debug, Clone)]
pub struct InstanceRow {
    pub class: &'static str,
    /// The instance head as GHC prints it (`(,) a`, `Either a`, `a -> b`).
    pub head: &'static str,
    /// GHC's instance context, comma-separated; empty for none.
    pub context: &'static str,
    pub status: Status,
    /// The context mata-ll's instance has where it is not GHC's.
    pub mll_context: &'static str,
}

/// Every row of the instance table, in file order.
pub fn instance_rows() -> Vec<InstanceRow> {
    table_lines(INSTANCES)
        .map(|l| {
            let f: Vec<&'static str> = l.split('\t').collect();
            assert!(f.len() == 5, "ghc_instances.tsv: a row has {} columns, not 5: {l}", f.len());
            InstanceRow {
                class: f[0], head: f[1], context: f[2],
                status: parse_status("ghc_instances.tsv", f[3]), mll_context: f[4],
            }
        })
        .collect()
}

/// The note for a "No instance for `class` at a type of this head" error,
/// when GHC has such an instance and mata-ll omits it: `head` is the
/// type's head as the table spells it (`->` for a function type).
pub fn instance_omission_note(class: &str, head: &str) -> Option<String> {
    instance_rows().into_iter()
        .find(|r| r.class == class
            && matches!(r.status, Status::Omitted(_))
            && (if head == "->" {
                r.head.contains("->")
            } else if head.starts_with('(') || head.starts_with('[') {
                // A tuple (by its size) or the list type, as the table
                // spells the head: `(a, b)`, `[a]`.
                r.head == head
            } else {
                r.head.split(' ').next() == Some(head)
            }))
        .map(|r| {
            let Status::Omitted(reason) = r.status else { unreachable!() };
            let shown = if r.head.contains(' ') { format!("({})", r.head) } else { r.head.to_string() };
            format!(
                "GHC has an instance '{} {shown}', and mata-ll leaves it out: {}. HASKDIFF.md \
                 (\"Classes and instances\") lists the instances mata-ll omits and why.",
                r.class, reason_text(reason))
        })
}

/// What the compiler's own registry says about the class `class`: its
/// methods in declaration order and its superclasses. A builtin class is
/// read from a fresh checker, a class the Prelude declares in source from
/// the parsed Prelude. `None` for a name that is no class of the Prelude.
pub fn library_class(class: &str) -> Option<(Vec<String>, Vec<String>)> {
    let checker = crate::typechecker::Checker::new();
    if let Some(info) = checker.class_info(class) {
        return Some((
            info.methods.iter().map(|(m, _)| m.clone()).collect(),
            info.superclasses.clone(),
        ));
    }
    let tokens = crate::lexer::lex(crate::stdlib::PRELUDE).ok()?;
    let parsed = crate::parser::parse(tokens).ok()?;
    parsed.decls.iter().find_map(|d| match d {
        crate::ast::Decl::ClassDecl { name, superclasses, methods, .. } if name == class => Some((
            methods.iter().map(|m| m.name.clone()).collect(),
            superclasses.clone(),
        )),
        _ => None,
    })
}

/// The library module a method of a GHC-named class is at home in, when
/// GHC's Prelude does not export it: the first module of the table that
/// exports `method` as a member of `class` while the table's Prelude rows
/// do not (`toList`, `fold`, `foldMap'`, `foldr'` of `Foldable`, at home in
/// Data.Foldable). `None` for a method GHC's Prelude exports, and for one
/// no GHC module of the table has — a method of mata-ll's own.
pub fn method_home(class: &str, method: &str) -> Option<&'static str> {
    static HOMES: std::sync::OnceLock<Vec<(&'static str, &'static str, &'static str)>> =
        std::sync::OnceLock::new();
    let homes = HOMES.get_or_init(|| {
        let rows = rows();
        let in_prelude: std::collections::HashSet<(&str, &str)> = rows.iter()
            .filter(|r| r.module == "Prelude" && r.kind == Kind::Method)
            .map(|r| (r.parent, r.name))
            .collect();
        let mut homes: Vec<(&'static str, &'static str, &'static str)> = Vec::new();
        for r in &rows {
            if r.kind == Kind::Method
                && r.module != "Prelude"
                && matches!(r.status, Status::Present | Status::Deviates(_))
                && !in_prelude.contains(&(r.parent, r.name))
                && !homes.iter().any(|(c, m, _)| *c == r.parent && *m == r.name)
            {
                homes.push((r.parent, r.name, r.module));
            }
        }
        homes
    });
    homes.iter().find(|(c, m, _)| *c == class && *m == method).map(|(_, _, home)| *home)
}

/// The names the header export list of the bundled library module
/// `module` mentions (an entity's own name; `module X` entries are not
/// names). `None` for a module that is not bundled or has no export list.
pub fn library_export_names(module: &str) -> Option<Vec<String>> {
    let source = crate::stdlib::embedded_module(module)?;
    let tokens = crate::lexer::lex(source).ok()?;
    let parsed = crate::parser::parse(tokens).ok()?;
    let exports = parsed.exports?;
    Some(exports.items.iter()
        .filter_map(|item| match item {
            ExportItem::Entity(e) => Some(e.name.clone()),
            ExportItem::Module { .. } => None,
        })
        .collect())
}
