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

use crate::ast::ExportItem;

const TABLE: &str = include_str!("ghc_exports.tsv");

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
            let status = match f[4].split_once(':') {
                None if f[4] == "present" => Status::Present,
                Some(("present", why)) => Status::Deviates(why),
                Some(("omitted", reason)) => Status::Omitted(reason),
                _ => panic!("ghc_exports.tsv: unknown status '{}'", f[4]),
            };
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
