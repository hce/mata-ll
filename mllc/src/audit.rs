//! The audit of diagnostics: what a debug build of the compiler checks
//! about every diagnostic a compile hands out, error or warning.
//!
//! A diagnostic speaks the program's language. The passes work with names
//! of their own — canonical `Module.name` spellings, the generated
//! definitions of instances and specializations, the generated types of a
//! derived representation (`Checker::register_meta_type`), numbered type
//! variables, the binders the parser writes for a pattern binding or a
//! guard's fall-through — and `types::DisplayNames::spell` gives each of
//! those that stands for a source name its source spelling. What has no source
//! spelling must be described in words where the diagnostic is built.
//! Nothing but a check over real diagnostics keeps that true as emitters
//! are added, so `compile_impl` runs every diagnostic of every compile of
//! a debug build through `generated_names` and panics on a finding: the
//! whole test suite — expected-error tests, the corpus, both fuzzers — is
//! the check's input. A lexer error is exempt: the lexer runs before any
//! name is made and quotes the characters of the file (`'__x'` in "is
//! reserved", `'·'` in "Unexpected character").
//!
//! `MLL_DIAGNOSTIC_LOG=<file>` additionally appends every diagnostic to a
//! file, tagged with the stage that emitted it and whether it carries a
//! position: the census the position rule is counted with (COMPILER.md,
//! "Diagnostics").

use crate::types::Diagnostic;

/// The marks of a name the compiler made, as they would show in a
/// rendered diagnostic: the separator of a generated definition
/// (`ast::MINT`), the mark of a numbered type variable
/// (`types::VAR_MARK`), the reserved `__` namespace every compiler-written
/// binder lives in (the lexer refuses a source identifier that begins
/// with it), and the bracketed spellings of the parser's and import
/// resolution's references (`<wired-in …>`, `<field …>`, `<scope error
/// …>`). Returns the offending words; empty for a clean text.
pub fn generated_names(rendered: &str) -> Vec<String> {
    let mut found = Vec::new();
    let chars: Vec<char> = rendered.chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '\''
        || c == crate::ast::MINT || c == crate::types::VAR_MARK;
    let word_at = |i: usize| -> String {
        let mut a = i;
        while a > 0 && is_word(chars[a - 1]) { a -= 1; }
        let mut b = i;
        while b < chars.len() && is_word(chars[b]) { b += 1; }
        chars[a..b].iter().collect::<String>().trim_matches('\'').to_string()
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == crate::ast::MINT || c == crate::types::VAR_MARK {
            found.push(word_at(i));
            while i < chars.len() && is_word(chars[i]) { i += 1; }
            continue;
        }
        if c == '_'
            && chars.get(i + 1) == Some(&'_')
            && chars.get(i + 2).is_some_and(|n| n.is_ascii_alphabetic())
            && !(i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_'))
        {
            found.push(word_at(i));
            while i < chars.len() && is_word(chars[i]) { i += 1; }
            continue;
        }
        if c == '<' {
            let rest: String = chars[i..chars.len().min(i + 16)].iter().collect();
            if ["<wired-in ", "<field ", "<scope error "].iter().any(|p| rest.starts_with(p)) {
                let end = chars[i..].iter().position(|&c| c == '>').map_or(chars.len(), |n| i + n + 1);
                found.push(chars[i..end].iter().collect());
                i = end;
                continue;
            }
        }
        i += 1;
    }
    found
}

/// The audit of one diagnostic `stage` emitted (see the module comment).
/// The source excerpt is the program's own text and is not read.
pub(crate) fn check(stage: &str, kind: &str, diag: &Diagnostic) {
    let text = diag.without_excerpt();
    log(stage, kind, diag.span.is_some(), &text);
    if cfg!(debug_assertions) {
        let found = generated_names(&text);
        assert!(
            found.is_empty(),
            "a diagnostic shows a name the compiler made ({}) — respell it \
             (types::DisplayNames) or describe it in words where the diagnostic is built:\n{}",
            found.join(", "), text,
        );
    }
}

/// One line of the census plus the diagnostic's text.
pub(crate) fn log(stage: &str, kind: &str, positioned: bool, text: &str) {
    use std::io::Write;
    let Some(path) = std::env::var_os("MLL_DIAGNOSTIC_LOG") else { return };
    let record = format!("@@ {kind} {stage} positioned={positioned}\n{text}\n");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(record.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::generated_names;

    #[test]
    fn the_marks_of_generated_names_are_found_and_source_text_is_not() {
        assert!(generated_names("Cannot unify 'Int' with 'a'\n  at 3:7, in definition of 'show_Int'").is_empty());
        assert!(generated_names("a < b, x__y and a_b__c are source spellings").is_empty());
        assert_eq!(generated_names("in definition of '__pat_1'"), vec!["__pat_1"]);
        assert_eq!(
            generated_names(&format!("in definition of '{}'", crate::ast::minted("show", "Color"))),
            vec![crate::ast::minted("show", "Color")]);
        assert_eq!(
            generated_names(&format!("No instance for 'Show {}'", crate::types::TyVar::numbered("a", 7246))),
            vec![crate::types::TyVar::numbered("a", 7246).name]);
        // A generated TYPE name inside a printed type — the metadata
        // markers of a derived representation — as minted and as the
        // respelling leaves one it has no entry for (the stem).
        assert_eq!(
            generated_names("Cannot unify 'Rep a' with 'D1 __Meta_D (C1 __Meta_C U1)'"),
            vec!["__Meta_D", "__Meta_C"]);
        assert_eq!(
            generated_names(&format!("No instance for 'Datatype {}'", crate::ast::minted("__Meta_D", "P"))),
            vec![crate::ast::minted("__Meta_D", "P")]);
        assert!(generated_names("Cannot unify 'Rep a' with 'D1 (MetaData \"P\") (C1 (MetaCons \"P\") U1)'").is_empty());
        assert_eq!(generated_names("Unbound variable: <wired-in error>"), vec!["<wired-in error>"]);
        assert_eq!(generated_names("Cannot unify 'Int' with '<scope error 3>'"), vec!["<scope error 3>"]);
    }
}
