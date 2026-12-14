/// Source location
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

impl Span {
    pub fn new(line: usize, col: usize) -> Self {
        Span { line, col }
    }
}

impl std::fmt::Display for Span {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.line, self.col)
    }
}

/// A module-header export list (`module M (f, T(..), module X) where`):
/// its items in the order written, each with the position it stands at —
/// import resolution checks every one against the module's scope and
/// reports at the item (`modules::ModuleLoader::export_surface`).
#[derive(Debug, Clone)]
pub struct ModuleExports {
    pub items: Vec<ExportItem>,
}

/// One item of an export list (Haskell 2010 §5.2).
#[derive(Debug, Clone)]
pub enum ExportItem {
    /// An entity: a value, or a type or class with or without members.
    Entity(ListItem),
    /// `module X`: every entity an import of this module brings into
    /// scope both unqualified and under the qualifier `X` — or, `X`
    /// naming the module itself, every declaration of its own.
    Module { name: String, span: Span },
}

impl ExportItem {
    /// The item as its author wrote it (`T(A, B)`, `module X`).
    pub fn written(&self) -> String {
        match self {
            ExportItem::Entity(item) => item.written(),
            ExportItem::Module { name, .. } => format!("module {name}"),
        }
    }

    pub fn span(&self) -> Span {
        match self {
            ExportItem::Entity(item) => item.span,
            ExportItem::Module { span, .. } => *span,
        }
    }
}

/// One entity item of an export list or of an import list (Haskell 2010
/// §5.2, §5.3): `f`, `(+++)`, `T`, `T(..)`, `T(A, fld)`, `C(m)`. Which
/// namespace the name is looked up in is decided by its spelling, as in
/// Haskell: a capitalized name or an operator that begins with a colon
/// names a type or class (`ItemKind::Type`), anything else a value.
#[derive(Debug, Clone)]
pub struct ListItem {
    /// The qualifier of a qualified name in an export list (`X` of
    /// `X.f`); an import list's names are never qualified.
    pub qualifier: Option<String>,
    pub name: String,
    pub kind: ItemKind,
    /// Where the item begins.
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemKind {
    /// A function, a record field or a class method named by itself.
    Value,
    /// A type or class, with the part in parentheses.
    Type(Members),
}

/// The parenthesized part of a type or class item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Members {
    /// `T`: the type or class alone.
    None,
    /// `T(..)`: with every constructor and field (every method) in scope.
    All,
    /// `T(A, (:+:), fld)`: with the ones listed.
    Listed(Vec<String>),
}

impl ListItem {
    /// The item as its author wrote it: an operator in parentheses, the
    /// qualifier in front, the members behind.
    pub fn written(&self) -> String {
        let name = match &self.qualifier {
            Some(q) => written_name(&format!("{q}.{}", self.name), &self.name),
            None => written_name(&self.name, &self.name),
        };
        match &self.kind {
            ItemKind::Value | ItemKind::Type(Members::None) => name,
            ItemKind::Type(Members::All) => format!("{name}(..)"),
            ItemKind::Type(Members::Listed(subs)) => {
                let subs: Vec<String> = subs.iter().map(|s| written_name(s, s)).collect();
                format!("{name}({})", subs.join(", "))
            }
        }
    }

    /// The name with its qualifier, as a reference would spell it.
    pub fn qualified_name(&self) -> String {
        match &self.qualifier {
            Some(q) => format!("{q}.{}", self.name),
            None => self.name.clone(),
        }
    }
}

/// `full` as a list item spells it: in parentheses when `bare` (the name
/// without its qualifier) is an operator.
pub fn written_name(full: &str, bare: &str) -> String {
    if bare.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') {
        full.to_string()
    } else {
        format!("({full})")
    }
}

/// The by-products of import resolution (modules.rs). After resolution
/// every reference in the declaration list is spelled as the CANONICAL
/// name of the one declaration it denotes in the scope of the module that
/// wrote it, so the type checker can keep working over one flat list.
#[derive(Debug, Clone, Default)]
pub struct Resolution {
    /// References that denote NO declaration in their module's scope (a
    /// name an import list leaves out, a name two imports both provide, a
    /// qualified name its alias does not offer). Each was rewritten to a
    /// placeholder spelling no source name can have — so it can neither
    /// be captured by a local binder nor fall through to another module's
    /// declaration of the same spelling — and this table maps the
    /// placeholder to the error the type checker reports where the
    /// reference is used (that is where the statement's location is
    /// known).
    pub scope_errors: std::collections::HashMap<String, ScopeError>,
    /// Canonical name -> the name as its module declares it, for every
    /// declaration whose canonical name differs from its source spelling
    /// (`Data.Map.insert` -> `insert`). Diagnostics, Lua export keys and
    /// runtime-visible type names use the source spelling.
    pub source_names: std::collections::HashMap<String, String>,
    /// Canonical name -> the spelling diagnostics show: the source
    /// spelling, except for a type whose source spelling another type in
    /// the program shares (two modules' `Config`), which keeps its
    /// module-qualified form so a message can tell the two apart. Every
    /// `scope_errors` placeholder is in here too, mapped to the name the
    /// user wrote: a placeholder type name is reported once and then
    /// flows on into follow-up messages like any unknown type.
    pub display_names: std::collections::HashMap<String, String>,
}

/// Why a reference denotes nothing in its module's scope.
#[derive(Debug, Clone)]
pub enum ScopeError {
    /// No declaration of this name is in scope. Reported exactly like a
    /// name the program does not define at all.
    Unbound(String),
    /// A type name with no declaration in scope.
    UnknownType(String),
    /// A class name with no declaration in scope.
    UnknownClass(String),
    /// A data constructor with no declaration in scope.
    UnboundConstructor(String),
    /// Anything that needs its own explanation: `message`, then `notes`
    /// rendered as `note:` lines. `name` is the reference as written.
    Explained { name: String, message: String, notes: Vec<String> },
}

impl ScopeError {
    /// The reference as the user wrote it.
    pub fn written(&self) -> &str {
        match self {
            ScopeError::Unbound(name)
            | ScopeError::UnknownType(name)
            | ScopeError::UnknownClass(name)
            | ScopeError::UnboundConstructor(name)
            | ScopeError::Explained { name, .. } => name,
        }
    }
}

/// A Prelude entity the compiler refers to on its own account: the names
/// its desugarings are written with. A list comprehension becomes a
/// `concatMap` chain, an arithmetic sequence a call of an `enumFrom…`
/// method, a failed match a call of `error`, a comma in a guard `&&`, a
/// `do` block a `>>=` chain. Such a reference is not one the program
/// wrote, so nothing the program declares may change what it denotes —
/// not a top-level definition, not an import, not an `import Prelude
/// hiding (…)`, not a local binder of the same spelling (in GHC the
/// desugarer refers to these entities directly, past every scope).
///
/// Two rules, both enforced by import resolution (`modules::Rename`), keep
/// that true in a pipeline that otherwise resolves names by spelling:
///
///   * BEFORE resolution a compiler-written reference carries the reserved
///     spelling `reference()`, which no source name can have. Resolution
///     binds it to the Prelude entity's canonical name — its bare name —
///     without consulting the module's scope.
///   * Resolution gives every LOCAL binder spelled like one of these
///     entities the reserved spelling `local_binder()`, with all its uses.
///     After resolution the bare name of a wired-in entity is therefore
///     never a local variable, and a stage that runs later (`desugar.rs`,
///     the type checker, code generation) may write `name()` directly.
///
/// This enum is the list: a desugaring that needs a further Prelude
/// entity adds a variant here and gets both rules with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WiredIn {
    /// A list-comprehension generator.
    ConcatMap,
    /// `[a ..]`
    EnumFrom,
    /// `[a, b ..]`
    EnumFromThen,
    /// `[a .. z]`
    EnumFromTo,
    /// `[a, b .. z]`
    EnumFromThenTo,
    /// The fall-through of a partial match or guard chain.
    Error,
    /// The comma between boolean guard qualifiers.
    And,
    /// The statement sequencing of a `do` block.
    Bind,
    /// The fall-through of a failable pattern bind in a `do` block: the
    /// block's monad decides what a mismatch means (`MonadFail`).
    Fail,
    /// The evaluation a strict binding (`let !x = e`) asks for.
    Seq,
}

/// What a `case` raises for a value none of its alternatives takes: GHC's
/// text for the construct, without the source span GHC puts in front (the
/// convention of every match failure here — a path in a runtime string
/// would make the emitted Lua depend on where the source file lies). One
/// spelling for the three places that write the failing alternative: the
/// checker's lowering of a case it could not prove total and of a case
/// without alternatives, the parser's fall-through lowering of guarded
/// alternatives, and the derived methods of a type without constructors.
pub const CASE_FAILURE: &str = "Non-exhaustive patterns in case";

/// What a lambda raises for an argument its pattern does not match (GHC's
/// text, as `CASE_FAILURE`).
pub const LAMBDA_FAILURE: &str = "Non-exhaustive patterns in lambda";

/// What a function raises for arguments none of its equations accepts —
/// no pattern matches, or the guards of the ones that match all fail —
/// and a guarded value binding none of whose guards holds: GHC's text for
/// all of these (`f.hs:3:1-8: Non-exhaustive patterns in function f`)
/// without the source span, as `CASE_FAILURE`. `name` is the function as
/// the program names it: `f`, a local `go`, the method `k` of an
/// instance, an operator bare (`+++`). THE spelling of every emitter: the
/// code generator's match fall-off (top-level and local functions alike),
/// its guarded value bindings, and the parser's lowering of equations
/// whose guards fall through to a later one. (A top-level function once
/// raised a bare "Non-exhaustive patterns", a local one "… in go", a
/// guarded value "Non-exhaustive guards in 'v'", Q124.)
pub fn function_failure(name: &str) -> String {
    format!("Non-exhaustive patterns in function {name}")
}

/// What a component of `C {}` raises when it is used, `C` a constructor
/// declared without field names: GHC's text (`f.hs:3:9-15: Missing field
/// in record construction `, then the field's name — none here) without
/// the source span, as `CASE_FAILURE`.
pub const MISSING_FIELD_FAILURE: &str = "Missing field in record construction";

/// What a pattern binding with guards raises when none of them holds
/// (`(a, b) | c = e`; GHC's text, without the span).
pub const GUARDED_BINDING_FAILURE: &str = "Non-exhaustive guards in pattern binding";

/// What a `WiredIn::reference` spelling starts with. `<` and the space
/// are in no source name.
const WIRED_IN_REFERENCE_PREFIX: &str = "<wired-in ";

/// What a respelled local binder starts with (`local_binder`). The lexer
/// refuses every source identifier that begins with `__`.
const RESPELLED_LOCAL_PREFIX: &str = "__local_";

/// The spelling import resolution gives a local binder the source calls
/// `name`, when `name` is a spelling the compiler has claimed for an
/// entity of its own: a wired-in Prelude entity (`WiredIn`), a function of
/// the runtime library, or the implementation of a builtin instance. The
/// type checker and everything after it resolve names by spelling, and a
/// local wins over a top-level name; with the binder respelled, a claimed
/// spelling denotes the compiler's entity in every scope.
pub fn local_binder(name: &str) -> String {
    format!("{RESPELLED_LOCAL_PREFIX}{name}")
}

/// Is `name` a `local_binder` spelling (a binder of the program's,
/// respelled — not one the compiler made up)?
pub fn is_local_binder(name: &str) -> bool {
    name.starts_with(RESPELLED_LOCAL_PREFIX)
}

/// The spellings the parser and import resolution write where the source
/// has a name of its own, as (prefix, closing character): a respelled
/// local binder, a wired-in reference, a field selection. A diagnostic
/// shows each as the source name inside it (`types::DisplayNames`).
pub const WRITTEN_FOR_A_SOURCE_NAME: &[(&str, Option<char>)] = &[
    (RESPELLED_LOCAL_PREFIX, None),
    (WIRED_IN_REFERENCE_PREFIX, Some('>')),
    (FIELD_SELECTION_PREFIX, Some('>')),
];

/// The separator inside the name of a definition the compiler generates
/// for one particular program: the method of an instance (`show·Color`),
/// a specialization (`count·IntTInt`), a structural instance for a list,
/// tuple or Maybe type (`eq·LInt`), a dictionary-passing form
/// (`show·Color·dictform`). The lexer accepts the character in no
/// identifier and no operator, and import resolution builds canonical
/// names from source tokens and dots only, so a generated name is one no
/// declaration, binder or reference of a program can be spelled as: the
/// type checker's and the monomorphizer's name tables, which are keyed by
/// spelling, cannot confuse the two. (The names of the runtime library —
/// `show_Int`, `eq_Int`, … — are fixed spellings without the separator;
/// import resolution keeps the program's own names off those, see
/// `modules::PreludeScope::claimed`.)
///
/// A generated name never reaches the emitted Lua as an identifier
/// (top-level definitions are `__mll_fn` slots); where one is shown to a
/// person — a diagnostic's context, a runtime error message — it goes
/// through `shown`, which writes the separator as the underscore these
/// names have always been displayed with.
pub const MINT: char = '\u{b7}';

/// The generated name of `stem` at `of`: `minted("show", "Color")`.
pub fn minted(stem: &str, of: &str) -> String {
    format!("{stem}{MINT}{of}")
}

/// `minted`'s inverse, the one reading of a generated name: the stem — the
/// source name the definition was generated from — and what it was minted
/// at. `show·Color` reads `("show", Some("Color"))`; a name minted more
/// than once splits at its FIRST separator, so `foldl'·[]·IntTInt` reads
/// `("foldl'", Some("[]·IntTInt"))` — the method, then everything it was
/// minted at; a name without a separator is a source name, `(name, None)`.
/// A pass that keys behaviour on a Prelude function's identity reads the
/// stem through this instead of keeping a copy of a generated spelling:
/// those spellings are the checker's and the monomorphizer's to change,
/// and a hand-copied one goes silently stale (the list-pipeline fusion's
/// `foldl'` consumer was dead for two months on one, Q44).
pub fn minted_parts(name: &str) -> (&str, Option<&str>) {
    match name.split_once(MINT) {
        Some((stem, of)) => (stem, Some(of)),
        None => (name, None),
    }
}

/// A name as a message shows it: a generated name with `_` for its
/// separators, any other name unchanged.
pub fn shown(name: &str) -> std::borrow::Cow<'_, str> {
    if name.contains(MINT) {
        std::borrow::Cow::Owned(name.replace(MINT, "_"))
    } else {
        std::borrow::Cow::Borrowed(name)
    }
}

impl WiredIn {
    pub const ALL: [WiredIn; 10] = [
        WiredIn::ConcatMap,
        WiredIn::EnumFrom,
        WiredIn::EnumFromThen,
        WiredIn::EnumFromTo,
        WiredIn::EnumFromThenTo,
        WiredIn::Error,
        WiredIn::And,
        WiredIn::Bind,
        WiredIn::Fail,
        WiredIn::Seq,
    ];

    /// The entity's canonical name: the name the Prelude declares it under.
    pub const fn name(self) -> &'static str {
        match self {
            WiredIn::ConcatMap => "concatMap",
            WiredIn::EnumFrom => "enumFrom",
            WiredIn::EnumFromThen => "enumFromThen",
            WiredIn::EnumFromTo => "enumFromTo",
            WiredIn::EnumFromThenTo => "enumFromThenTo",
            WiredIn::Error => "error",
            WiredIn::And => "&&",
            WiredIn::Bind => ">>=",
            WiredIn::Fail => "fail",
            WiredIn::Seq => "seq",
        }
    }

    /// The entity a source spelling coincides with, if any.
    pub fn named(name: &str) -> Option<WiredIn> {
        WiredIn::ALL.into_iter().find(|w| w.name() == name)
    }

    /// The spelling of a compiler-written reference in a module that
    /// import resolution has not rewritten yet (everything the parser
    /// builds).
    pub fn reference(self) -> String {
        format!("{WIRED_IN_REFERENCE_PREFIX}{}>", self.name())
    }

    /// `reference()` as a variable expression.
    pub fn var(self) -> Expr {
        Expr::Var(self.reference())
    }

    /// The entity a `reference()` spelling stands for.
    pub fn of_reference(spelling: &str) -> Option<WiredIn> {
        let name = spelling.strip_prefix(WIRED_IN_REFERENCE_PREFIX)?.strip_suffix('>')?;
        WiredIn::named(name)
    }

    /// The spelling import resolution gives a local binder the source
    /// names like this entity.
    pub fn local_binder(self) -> String {
        local_binder(self.name())
    }
}

/// What a record field selection's label spelling starts with
/// (`field_selection`). `<` and the space are in no source name.
const FIELD_SELECTION_PREFIX: &str = "<field ";

/// The reference the parser writes for the label of a record field
/// selection — `r.label`, `(.label)` (OverloadedRecordDot) — which it
/// otherwise builds as the application `label r`. A selection names a
/// FIELD: import resolution binds the label to a record field in scope,
/// unqualified or through an alias (GHC solves `HasField` for any field in
/// scope), and no local binder of the label's spelling captures it
/// (`modules::Rename::v`). A label that names no field is resolved like an
/// ordinary reference. No stage after resolution sees this spelling.
pub fn field_selection(label: &str) -> String {
    format!("{FIELD_SELECTION_PREFIX}{label}>")
}

/// The label a `field_selection` spelling stands for.
pub fn of_field_selection(spelling: &str) -> Option<&str> {
    spelling.strip_prefix(FIELD_SELECTION_PREFIX)?.strip_suffix('>')
}

/// An mll module corresponds to a single .mll file.
#[derive(Debug, Clone)]
pub struct Module {
    pub decls: Vec<Decl>,
    /// The header's module name (`module Data.Tree where` -> "Data.Tree").
    /// None for a file without a module header. Consulted to recognize the
    /// self re-export (`module M (module M, ...) where`).
    pub name: Option<String>,
    /// Module export list. None = export everything, Some = only these names.
    pub exports: Option<ModuleExports>,
    /// What import resolution leaves for the type checker besides the
    /// declarations themselves (see `Resolution`). Empty on a freshly
    /// parsed module.
    pub resolution: Resolution,
    /// Provenance of `decls` after import resolution: ordered
    /// (module_key, decl_count) spans covering the whole list, one span
    /// per source module. resolve_imports uses them to merge each
    /// transitive module's declarations exactly ONCE into a parent — a
    /// diamond `Root -> {B, C} -> D` used to receive D twice, so any
    /// instance in D spuriously tripped the duplicate-instance check and
    /// every shared function was checked and generated per import edge.
    /// Empty on a freshly parsed (unresolved) module.
    pub origin_spans: Vec<(String, usize)>,
}

/// Top-level declarations.
#[derive(Debug, Clone)]
pub enum Decl {
    /// Type signature: `add :: Int -> Int -> Int`
    TypeSig {
        name: String,
        ty: Type,
        /// Where the declaration's head stands (see `Decl::span`).
        span: Span,
    },
    /// Function definition: `add a b = a + b`
    FunDef {
        name: String,
        clauses: Vec<Clause>,
    },
    /// Data type: `data Tree a = Branch (Tree a) (Tree a) | Leaf a`
    DataDef {
        name: String,
        type_vars: Vec<String>,
        constructors: Vec<Constructor>,
        deriving: Vec<String>,
        /// Where the declaration's head stands (see `Decl::span`).
        span: Span,
    },
    /// Newtype: `newtype A = Int`
    NewtypeDef {
        name: String,
        type_vars: Vec<String>,
        /// The constructor name when the source settles it — the type's own
        /// name (`newtype W = W …`) or the record form's constructor. `None`
        /// for `newtype N = <type>`, where the typechecker decides between
        /// the mata-ll shorthand (a known wrapped type: `newtype Age = Int`)
        /// and the Haskell form with a free constructor name
        /// (`newtype Rad = MkRad Double` — `MkRad` is no type, so it is the
        /// constructor); the parser cannot know the type names.
        con_name: Option<String>,
        /// The record-form selector (`newtype Age = Age { unAge :: Int }`):
        /// an identity accessor is generated for it.
        field: Option<String>,
        inner: Type,
        deriving: Vec<String>,
        /// Where the declaration's head stands (see `Decl::span`).
        span: Span,
    },
    /// Typeclass declaration: `class Eq a => Ord a where compare :: a -> a -> Int`
    ClassDecl {
        name: String,
        type_var: String,
        superclasses: Vec<String>,
        methods: Vec<ClassMethod>,
        /// Where the declaration's head stands (see `Decl::span`).
        span: Span,
    },
    /// Typeclass instance: `instance Show Int where show x = ...`
    InstanceDecl {
        class_name: String,
        target_type: Type,
        /// Instance context: `instance (Show a, Eq a) => C (T a)` carries
        /// [Show a, Eq a]. The context is what lets a method body use those
        /// class methods on the instance's type variables, and what a use of
        /// the instance at a concrete type must satisfy.
        context: Vec<Constraint>,
        methods: Vec<InstanceMethod>,
        /// Where the declaration's head stands (see `Decl::span`).
        span: Span,
    },
    /// Export declaration: `export add :: Int -> Int -> Int`
    ExportSig {
        name: String,
        ty: Type,
        /// Where the declaration's head stands (see `Decl::span`).
        span: Span,
    },
    /// Type family: `type family Element container where Element [a] = a`
    TypeFamily {
        name: String,
        /// The header parameter names (`container`). Not matched against — the
        /// equations do the matching — but their COUNT fixes the family's
        /// arity/kind even when it has zero equations (an initially-empty
        /// family the compiler later extends, like `Rep`).
        params: Vec<String>,
        equations: Vec<TypeFamilyEq>,
        /// Where the declaration's head stands (see `Decl::span`).
        span: Span,
    },
    /// Import: `import Data.Tree (depth, Tree(..))`
    Import {
        module_path: Vec<String>,
        /// `import qualified`: the import brings nothing into scope
        /// unqualified.
        qualified: bool,
        /// `as X`: what the import admits is in scope as `X.name`.
        alias: Option<String>,
        items: ImportItems,
        /// Where the declaration's head stands (see `Decl::span`).
        span: Span,
    },
    /// Type alias: `type String = [Char]`
    TypeAlias {
        name: String,
        params: Vec<String>,
        ty: Type,
        /// Where the declaration's head stands (see `Decl::span`).
        span: Span,
    },
    /// Fixity declaration: `infixl 6 +` or `infixr 5 :`, one node per
    /// operator of a comma list. `span` is the operator's position in the
    /// declaration.
    FixityDecl {
        assoc: Assoc,
        prec: u8,
        op: String,
        span: Span,
    },
}

impl Decl {
    /// Where the declaration stands in its file: the position a
    /// diagnostic about the declaration as a whole is reported at, and the
    /// fallback for one about a part of it that carries no position of its
    /// own. It is the token a reader looks for — the name a signature, a
    /// `data`, `newtype`, `type`, `type family` or `class` declaration
    /// introduces, the class name of an instance head (GHC's position for
    /// a missing method), the module name of an import — and, for a
    /// definition, the head of its first equation.
    pub fn span(&self) -> Option<Span> {
        match self {
            Decl::TypeSig { span, .. }
            | Decl::DataDef { span, .. }
            | Decl::NewtypeDef { span, .. }
            | Decl::ClassDecl { span, .. }
            | Decl::InstanceDecl { span, .. }
            | Decl::ExportSig { span, .. }
            | Decl::TypeFamily { span, .. }
            | Decl::Import { span, .. }
            | Decl::TypeAlias { span, .. }
            | Decl::FixityDecl { span, .. } => Some(*span),
            Decl::FunDef { clauses, .. } => clauses.first().map(|c| c.span),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assoc {
    Left,
    Right,
    None,
}

/// The item list of an import declaration (Haskell 2010 §5.3): none
/// (everything the module exports), the items it names, or everything but
/// the items it names. Whether the admitted names come into scope bare,
/// under an alias, or both is the declaration's `qualified` and `alias`.
#[derive(Debug, Clone)]
pub enum ImportItems {
    All,
    Specific(Vec<ListItem>),
    Hiding(Vec<ListItem>),
}

/// A single clause of a function definition (pattern matching).
///
/// A clause has EITHER a plain body (`f x = e`, `guards` empty, `body`
/// `Some`) OR a guard chain (`f x | c = e | ...`, `guards` non-empty,
/// `body` `None`) — never both. `Option` makes the exclusion structural;
/// this used to be an `Expr::Var("undefined")` sentinel every downstream
/// pass had to silently know about.
#[derive(Debug, Clone)]
pub struct Clause {
    pub patterns: Vec<Pattern>,
    pub guards: Vec<Guard>,
    pub body: Option<Expr>,
    pub where_binds: Vec<LocalDef>,
    pub span: Span,
    /// A guard chain that uses BINDING qualifiers (Haskell 2010 §3.13
    /// pattern guards / `let` qualifiers), held raw between parsing this
    /// clause and the parser's own whole-group desugar (fall-through needs
    /// the following clauses, which are not parsed yet when the clause is
    /// built). `parse` lowers every one to plain cases/lets before it
    /// returns — no clause LEAVES the parser with this set, so every later
    /// stage may (and does) ignore it. An all-boolean chain never lands
    /// here; it folds to `guards` exactly as before.
    pub raw_guards: Option<Vec<RawGuard>>,
    /// The infix-constructor operands of this equation's infix head that
    /// module resolution still has to check against the fixity of the
    /// operator being defined (see [`HeadOperand`]). Empty for every
    /// equation whose head is prefix, or infix over operands that are
    /// atoms, applications or parenthesised.
    pub operand_cons: Vec<HeadOperand>,
}

/// A constructor operator of an operand of an infix definition head that
/// is an UNPARENTHESISED infix-constructor pattern (one entry per operator
/// of the operand's chain): the `x : xs` of
/// `x : xs +++ ys = …`. Haskell 2010 §4.4.3 writes the head `pat varop
/// pat`, and which of the head's operators is the `varop` at its root is
/// a question of fixity: GHC reads the head as one infix expression and
/// accepts the definition only where the constructor operator binds
/// tighter than the operator being defined (`checkPrecMatch`) — under
/// `infixl 4 +++` the head above is `(x : xs) +++ ys`, under the default
/// `infixl 9` it is the "Precedence parsing error" `x : (xs +++ ys)`. The
/// parser reads the operands as patterns and records each such operand
/// here; module resolution, where the defined operator's fixity is known
/// (it may be declared after the definition, or belong to a class of
/// another module), runs the check (`Rename::check_head_operands`).
#[derive(Debug, Clone)]
pub struct HeadOperand {
    /// A constructor operator of the operand's chain, as written.
    pub con: String,
    /// Where that operator stands.
    pub span: Span,
    /// Is this the RIGHT operand of the head (else the left)?
    pub right: bool,
}

#[derive(Debug, Clone)]
pub struct Guard {
    pub condition: Expr,
    pub body: Expr,
}

/// One `| q1, q2, … = body` guard as parsed, qualifiers unfolded — only
/// used when a chain contains a binding qualifier (see `Clause::raw_guards`).
#[derive(Debug, Clone)]
pub struct RawGuard {
    pub quals: Vec<GuardQual>,
    pub body: Expr,
}

/// One guard qualifier of Haskell 2010 §3.13 — the same triple the
/// list-comprehension qualifiers form. `Bool` tests, `Pat` matches a
/// pattern against an expression (binding its variables for the rest of
/// the guard and its body) and falls through when the match fails, `Let`
/// binds names for the rest of the guard and its body.
#[derive(Debug, Clone)]
pub enum GuardQual {
    Bool(Expr),
    Pat(Pattern, Expr),
    Let(Vec<LocalDef>),
}

#[derive(Debug, Clone)]
pub struct LocalDef {
    pub name: String,
    /// The equation's parameter patterns — empty for a value binding. A
    /// local FUNCTION is one or more adjacent LocalDefs of one name, one
    /// per equation, in `let`, do-`let` and `where` groups alike (the
    /// parser's `close_local_group` builds every group this way); the
    /// typechecker types the equations at one shared type and codegen
    /// compiles the run as one clause matrix.
    pub patterns: Vec<Pattern>,
    pub body: Expr,
    /// The binding's declared type, when its `where`/`let` group carries a
    /// signature line for it (`h :: Bool -> String`). A multi-equation
    /// local function has the signature on every one of its LocalDefs.
    /// The signature's type variables are the binding's own (`where h ::
    /// a -> a` under `f :: a -> String` names a NEW `a`), except those
    /// the enclosing signature binds with a written `forall`, which scope
    /// over the body (`Checker::scoped_tyvars`).
    pub sig: Option<Type>,
    /// The binding's declared fixity, when its `where`/`let` group carries
    /// a fixity declaration for it (`infixl 6 <+>`; Haskell 2010 §4.4.2: a
    /// fixity declaration belongs to the declaration group that binds the
    /// operator, and governs its uses in that group's scope). Read by
    /// module resolution, which groups every infix chain in the binding's
    /// scope by it (`modules::Scope`); nothing later looks at it. A
    /// multi-equation local function has it on every one of its LocalDefs.
    pub fixity: Option<(Assoc, u8)>,
    /// As `Clause::operand_cons`, for a local equation with an infix head.
    pub operand_cons: Vec<HeadOperand>,
    /// The binding is STRICT — written with a bang, `let !x = e` (GHC's
    /// BangPatterns): its value is evaluated to weak head normal form when
    /// the scope of its group is entered, before the group's body (for a
    /// `where` group: before the guards). The flag is read where a group
    /// meets its scope and by nothing else: `Expr::let_in` wraps the body
    /// in a `seq` per strict binding, which is GHC's own translation
    /// (`let !x = e in b` is `let x = e in x \`seq\` b`), and the parser
    /// does the same for the guards of an equation with a `where` group.
    /// No stage after `desugar.rs` reads it.
    pub strict: bool,
    /// Where the binding's equation begins in the source (for a pattern
    /// binding, where the pattern does): the position of a type error
    /// that is about the binding as a whole — its definition against its
    /// uses or its signature — and the fallback for one inside it that no
    /// expression or pattern locates. `None` for a binding the compiler
    /// wrote (a join point, a lazy pattern's selector, a section's shared
    /// operand).
    pub span: Option<Span>,
    /// Where the signature line `sig` came from stands.
    pub sig_span: Option<Span>,
    /// The binding was written in the `let` statement of a do block
    /// (set by `desugar.rs`, which turns the statement into a `let`
    /// expression over the rest of the block). Read for the context line
    /// of a diagnostic alone, which names a binding by the kind of group
    /// the program wrote it in.
    pub in_do: bool,
}

/// The name prefix of the definition the parser writes for a TOP-LEVEL
/// pattern binding (`(a, b) = e`: `Parser::top_pattern_binding` binds
/// the matched tuple under it and each variable as a selection). In the
/// reserved `__` namespace; the checker reads the prefix to say "the
/// pattern binding at …" where a diagnostic would name the definition.
pub const PATTERN_BINDING_PREFIX: &str = "__pat_";

/// The name prefix of a pattern-guard JOIN POINT: the lazily `let`-bound
/// "rest of the alternatives" the parser's guard lowering jumps to on a
/// failed qualifier or a fall-through (`Parser::pg_join`). It lives in the
/// compiler's reserved `__` namespace (the lexer rejects such names in
/// source), so the prefix identifies the binding unambiguously. The
/// typechecker needs to: a join point stands in RESULT position by
/// construction, so it is checked against the enclosing expected type
/// rather than inferred (`check_expr_typed`) — which is what carries a
/// GADT refinement across the join.
pub const JOIN_POINT_PREFIX: &str = "__pgj_";

/// The name prefixes of the two other binders the guard lowering writes
/// (`Parser::pg_fresh_name`): the parameters that stand for a clause
/// group's argument patterns once its guards fall through to a later
/// equation (`collapse_match_rows`), and the variable a case's scrutinee
/// is bound to for the alternatives a guard falls through to. The
/// linearity checker tracks such a binder like any other and names it in
/// words (`usage::shown_binder`).
pub const GUARD_ARGUMENT_PREFIX: &str = "__pga_";
pub const GUARD_SCRUTINEE_PREFIX: &str = "__pgs_";

/// The name prefix of the variable the parser puts where a lazy pattern
/// `~p` stood (`Parser::take_lazy_patterns`); the variables of `p` are
/// selectors over it. In the compiler's reserved `__` namespace, so the
/// prefix identifies such a variable: the linearity checker reads it to
/// say that a lazy pattern cannot match a `%1` argument, in those words.
pub const LAZY_PATTERN_PREFIX: &str = "__pglz_";

impl Expr {
    /// `let binds in body` for a binding group as the program wrote it:
    /// the strict bindings of the group (`LocalDef::strict`, `let !x = e`)
    /// are evaluated, in source order, before the body —
    /// `let x = e in x \`seq\` body`, GHC's translation of a banged
    /// binding. The bindings stay ordinary lazy bindings of one recursive
    /// group, so a strict binding may refer to any other; what the bang
    /// adds is the demand. `seq` is the spelling of the Prelude's `seq`
    /// at the caller's stage (`WiredIn::Seq`: `reference()` in the parser,
    /// `name()` after import resolution). The flags are cleared: a group
    /// meets its scope once.
    pub fn let_in(mut binds: Vec<LocalDef>, body: Expr, seq: &str) -> Expr {
        let body = Expr::force_strict(&mut binds, body, seq);
        Expr::Let { binds, body: Box::new(body) }
    }

    /// `body` behind the evaluation of every strict binding of `binds`
    /// (see `let_in`), clearing the flags.
    pub fn force_strict(binds: &mut [LocalDef], body: Expr, seq: &str) -> Expr {
        let mut forced = body;
        for ld in binds.iter_mut().rev() {
            if std::mem::take(&mut ld.strict) {
                forced = Expr::App(
                    Box::new(Expr::App(
                        Box::new(Expr::Var(seq.to_string())),
                        Box::new(Expr::Var(ld.name.clone())),
                    )),
                    Box::new(forced),
                );
            }
        }
        forced
    }
}

impl LocalDef {
    /// A binding as an equation alone gives it: no signature, no fixity
    /// declaration, nothing left to check about its head.
    pub fn new(name: String, patterns: Vec<Pattern>, body: Expr) -> Self {
        LocalDef {
            name,
            patterns,
            body,
            sig: None,
            fixity: None,
            operand_cons: Vec::new(),
            strict: false,
            span: None,
            sig_span: None,
            in_do: false,
        }
    }

    /// Is this binding a pattern-guard join point (see `JOIN_POINT_PREFIX`)?
    pub fn is_join_point(&self) -> bool {
        self.patterns.is_empty() && self.sig.is_none() && self.name.starts_with(JOIN_POINT_PREFIX)
    }
}

/// A method signature (and optional default implementation) in a class declaration
#[derive(Debug, Clone)]
pub struct ClassMethod {
    pub name: String,
    pub ty: Type,
    pub default_clauses: Option<Vec<Clause>>,
    /// Where the method's signature stands in the class declaration.
    pub span: Option<Span>,
}

/// A method implementation in an instance declaration
#[derive(Debug, Clone)]
pub struct InstanceMethod {
    pub name: String,
    pub clauses: Vec<Clause>,
}

/// Patterns for pattern matching.
#[derive(Debug, Clone)]
pub enum Pattern {
    /// Variable binding: `x`
    Var(String),
    /// Wildcard: `_`
    Wildcard,
    /// Constructor pattern: `Just x`, `Branch l r`
    Constructor {
        name: String,
        args: Vec<Pattern>,
    },
    /// Record pattern: `C { f = p, g = q }`, `C {}` (Haskell 2010 §3.17.1
    /// `apat → qcon { fpat1 , … , fpatk }`, `k ≥ 0`) — the constructor and
    /// the field patterns as written: label and pattern, in source order (a
    /// pun `C { f }` is `f = f`). §3.17.2 defines it by the positional
    /// pattern it stands for: each named field's pattern at the field's
    /// position in `C`, a wildcard at every other. Which position that is
    /// depends on the declaration of `C`, so the node lives until the type
    /// checker has registered the program's types and then becomes that
    /// `Constructor` pattern (`Checker::lower_record_patterns`): nothing
    /// that matches, analyses or compiles a pattern sees a record form.
    Record {
        name: String,
        fields: Vec<(String, Pattern)>,
    },
    /// Literal pattern: `0`, `"hello"`
    LitPat(Literal),
    /// Parenthesized pattern
    Paren(Box<Pattern>),
    /// Tuple pattern: `(x, y, z)`
    Tuple(Vec<Pattern>),
    /// As-pattern: `xs@(x : rest)` — binds `xs` to the whole value while
    /// also matching the inner pattern against it.
    As(String, Box<Pattern>),
    /// Bang pattern: `!p` — matching evaluates the value to weak head
    /// normal form first and then matches `p` against it (GHC's
    /// BangPatterns, on in its default language GHC2021). `!x` and `!_`
    /// therefore force where `x` and `_` do not; on a pattern that
    /// inspects its value anyway (`!(Just y)`) the bang changes nothing.
    Bang(Box<Pattern>),
    /// Lazy pattern: `~p` (Haskell 2010 §3.17.2 — matching always
    /// succeeds, and `p` is matched when one of its variables is first
    /// demanded). `text` is `p` as written, for the message of a match
    /// that fails then. Exists only inside the parser: every construct
    /// that binds a pattern replaces the node by a fresh variable and
    /// binds the variables of `p` to selectors over it, the lowering a
    /// pattern binding has (`Parser::take_lazy_patterns`). No stage after
    /// the parser sees one.
    Lazy { inner: Box<Pattern>, text: String },
    /// An infix pattern as the source wrote it: `p (conop p)*` with at
    /// least one constructor operator (`x : xs`, `a :+: b :*: c`, ``l `Node`
    /// r``) — operands and operators in order, NOT yet grouped. Haskell 2010 §3.17.1 gives a pattern the
    /// same infix grammar as an expression (`lpat qconop pat`, resolved by
    /// fixity, §10.6), and how `a :+ b : rest` nests depends on the fixity
    /// of the constructor each operator denotes — which, as for
    /// `Expr::OpChain`, only module resolution knows. Resolution groups
    /// every chain into `Constructor` nodes (`fixity::group`, the grouping
    /// expression chains go through); no chain reaches the type checker.
    OpChain(Box<PatChain>),
    /// The pattern's source position — its first token —, by the rule and
    /// with the transparency of `Expr::Spanned` (see there). The parser
    /// marks every pattern that can REFUSE a type: a constructor, literal,
    /// tuple, list or record pattern and an infix chain (`Pattern::at`). A
    /// variable and a wildcard match at every type, so no type error can
    /// originate at one, and they are never marked: the many places that
    /// ask "is this pattern a plain variable?" (a `do` bind, a lambda
    /// parameter, a binding's head) read the node itself. `(p)`, `x@p`
    /// and `!p` are located by the `p` inside them, which is what GHC
    /// names ("In the pattern: Just q" for `\(Just q) -> …`). The marker
    /// is gone from the typed tree (`Checker::check_pattern`).
    Spanned(Span, Box<Pattern>),
    /// A variable the parser's match lowering put where the program wrote
    /// patterns. A group of equations or alternatives that the match
    /// compiler cannot hold as rows — from the first one with a pattern
    /// guard on (`Parser::lower_match_rows`) — becomes ONE row over fresh
    /// variables whose right-hand side re-matches each written row in
    /// turn. To everything that matches, types or compiles a pattern this
    /// node IS the variable `binder`: it matches every value and binds
    /// that name. `written` is the column of patterns the rows it stands
    /// for wrote at this position, top to bottom — kept for the one reader
    /// that must judge the match the program wrote and not the one the
    /// parser made of it, the coverage check (`typechecker/coverage.rs`),
    /// which would otherwise see a row of variables and call every such
    /// match complete. The walks that rewrite patterns before the checker
    /// reads them (constructor names and infix grouping in module
    /// resolution, record patterns in the checker) rewrite `written` with
    /// the rest; its variables are bound by the re-match in the row's
    /// right-hand side and are no binders here.
    Lowered { binder: String, written: Vec<Pattern> },
}

/// The body of `Pattern::OpChain`, shaped like `OpChain`. An operand
/// carries no prefix minus: a negative literal (`lpat → - (integer |
/// float)`) is a literal pattern, whatever stands next to it — GHC resolves
/// the fixity of a pattern's constructor operators only, so `n :+ -1` is a
/// pattern under any fixity of `:+`, where the expression `n :+ -1` is a
/// precedence error.
#[derive(Debug, Clone)]
pub struct PatChain {
    pub first: Pattern,
    pub rest: Vec<(ChainOp, Pattern)>,
    /// Where each operand begins, `first` and then the right operands in
    /// order (`rest.len() + 1` entries). The pattern a group of operands
    /// becomes begins where its leftmost operand does, and that operand
    /// may be a variable, which carries no position of its own
    /// (`Pattern::Spanned`).
    pub starts: Vec<Span>,
}

impl Clause {
    /// Call `f` on every pattern of this equation: its parameters and the
    /// patterns inside its guards, body and `where` group.
    pub fn for_each_pattern_mut(&mut self, f: &mut impl FnMut(&mut Pattern)) {
        let expr = |e: &mut Expr, f: &mut dyn FnMut(&mut Pattern)| {
            let owned = std::mem::replace(e, Expr::Lit(Literal::Unit));
            *e = owned.map_patterns(&mut |p| f(p));
        };
        self.patterns.iter_mut().for_each(&mut *f);
        for g in &mut self.guards {
            expr(&mut g.condition, f);
            expr(&mut g.body, f);
        }
        if let Some(body) = &mut self.body {
            expr(body, f);
        }
        for ld in &mut self.where_binds {
            ld.patterns.iter_mut().for_each(&mut *f);
            expr(&mut ld.body, f);
        }
    }
}

impl Module {
    /// Call `f` on every pattern of the program: THE enumeration of where
    /// a pattern can stand after parsing — the equations of functions,
    /// instance methods and class default methods, and everything
    /// `Clause::for_each_pattern_mut` finds inside them.
    pub fn for_each_pattern_mut(&mut self, f: &mut impl FnMut(&mut Pattern)) {
        for decl in &mut self.decls {
            match decl {
                Decl::FunDef { clauses, .. } => {
                    for c in clauses {
                        c.for_each_pattern_mut(f);
                    }
                }
                Decl::InstanceDecl { methods, .. } => {
                    for m in methods {
                        for c in &mut m.clauses {
                            c.for_each_pattern_mut(f);
                        }
                    }
                }
                Decl::ClassDecl { methods, .. } => {
                    for m in methods {
                        for c in m.default_clauses.iter_mut().flatten() {
                            c.for_each_pattern_mut(f);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

impl Pattern {
    /// Call `f` on every variable this pattern binds, in source order — THE
    /// enumeration of a surface pattern's binders (the parser's pattern-binding
    /// selectors and the module resolver's scope tracking both need it; each
    /// once carried its own walk).
    pub fn for_each_var(&self, f: &mut impl FnMut(&str)) {
        match self {
            Pattern::Var(n) | Pattern::Lowered { binder: n, .. } => f(n),
            Pattern::Wildcard | Pattern::LitPat(_) => {}
            Pattern::Constructor { args, .. } => {
                for a in args {
                    a.for_each_var(f);
                }
            }
            Pattern::Record { fields, .. } => {
                for (_, p) in fields {
                    p.for_each_var(f);
                }
            }
            Pattern::Paren(inner)
            | Pattern::Bang(inner)
            | Pattern::Lazy { inner, .. }
            | Pattern::Spanned(_, inner) => inner.for_each_var(f),
            Pattern::Tuple(elems) => {
                for e in elems {
                    e.for_each_var(f);
                }
            }
            Pattern::As(n, inner) => {
                f(n);
                inner.for_each_var(f);
            }
            Pattern::OpChain(chain) => {
                chain.first.for_each_var(f);
                for (_, operand) in &chain.rest {
                    operand.for_each_var(f);
                }
            }
        }
    }

    /// This pattern marked with the position of its first token — unless
    /// it is one of the forms that carry none (see `Pattern::Spanned`): a
    /// variable or wildcard, or a form located by the pattern inside it.
    pub fn at(self, span: Span) -> Pattern {
        match self {
            Pattern::Var(_)
            | Pattern::Wildcard
            | Pattern::Paren(_)
            | Pattern::As(..)
            | Pattern::Bang(_)
            | Pattern::Lazy { .. }
            | Pattern::Lowered { .. }
            | Pattern::Spanned(..) => self,
            Pattern::Constructor { .. }
            | Pattern::Record { .. }
            | Pattern::LitPat(_)
            | Pattern::Tuple(_)
            | Pattern::OpChain(_) => Pattern::Spanned(span, Box::new(self)),
        }
    }

    /// The pattern under any position markers: THE accessor for a reader
    /// that asks what shape a pattern has.
    pub fn unspanned(&self) -> &Pattern {
        let mut p = self;
        while let Pattern::Spanned(_, inner) = p {
            p = inner;
        }
        p
    }

    /// `unspanned`, by value.
    pub fn into_unspanned(self) -> Pattern {
        let mut p = self;
        while let Pattern::Spanned(_, inner) = p {
            p = *inner;
        }
        p
    }

    /// Where this pattern begins, when it says: its own marker, or that of
    /// the pattern a `(…)`, `x@…` or `!…` holds (the position GHC reports
    /// for those forms).
    pub fn start(&self) -> Option<Span> {
        match self {
            Pattern::Spanned(span, _) => Some(*span),
            Pattern::Paren(inner) | Pattern::As(_, inner) | Pattern::Bang(inner) => inner.start(),
            _ => None,
        }
    }

    /// The variables this pattern binds, in source order.
    pub fn var_names(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.for_each_var(&mut |v| out.push(v.to_string()));
        out
    }
}

/// An operator occurrence in an infix chain or a section: the name as
/// written (a symbolic operator, or the function name of a backtick
/// operator) and where it stands.
#[derive(Debug, Clone)]
pub struct ChainOp {
    pub name: String,
    pub span: Span,
}

/// One operand of an infix chain: an application-level expression,
/// optionally under a prefix minus (`neg` is the position of the `-`).
#[derive(Debug, Clone)]
pub struct ChainOperand {
    pub neg: Option<Span>,
    pub expr: Expr,
}

/// The body of `Expr::OpChain`: `[-] e (op [-] e)*` in source order. A
/// chain has at least one operator or a prefix minus; a lone operand is
/// never wrapped.
#[derive(Debug, Clone)]
pub struct OpChain {
    pub first: ChainOperand,
    pub rest: Vec<(ChainOp, ChainOperand)>,
}

/// Which side of a section's operator the written operand stands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionSide {
    /// `(e op)`: the operand is the operator's left argument.
    Left,
    /// `(op e)`: the operand is the operator's right argument.
    Right,
}

/// Expressions.
#[derive(Debug, Clone)]
pub enum Expr {
    /// Variable reference
    Var(String),
    /// Constructor reference
    Con(String),
    /// Literal value
    Lit(Literal),
    /// Function application: `f x`
    App(Box<Expr>, Box<Expr>),
    /// Lambda: `\x -> e`
    Lambda {
        params: Vec<String>,
        body: Box<Expr>,
    },
    /// Infix operator application: `a + b`. `op_at` is where the operator
    /// stands in the source — an operator is a name, not a node, so its
    /// position cannot be a `Spanned` marker; the type checker reports
    /// what arises from the operator itself there (GHC: "No instance for
    /// 'Num Bool' arising from a use of '+'", at the `+`). `None` for an
    /// operator the compiler wrote (the `>>=` of a `do` block, the `&&`
    /// between guard qualifiers).
    InfixApp {
        op: String,
        op_at: Option<Span>,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// Prefix negation: `-x`
    Negate(Box<Expr>),
    /// An infix expression as the source wrote it: operands and operators
    /// in order, NOT yet grouped. The parser cannot group it — how
    /// `a + b * c` nests depends on the fixity of the entities `+` and `*`
    /// denote, and a name is bound to its entity only by module resolution
    /// (a local binder, the module's own operator, an imported one and the
    /// Prelude's can share a spelling). Resolution groups every chain into
    /// `InfixApp` / `Negate` nodes (`fixity::group`, driven by
    /// `modules::Rename`); no chain reaches the type checker.
    OpChain(Box<OpChain>),
    /// An operator section as written: `(op e)` or `(e op)`, the operand
    /// still ungrouped. Resolution checks the operand against the section
    /// operator's fixity and rewrites the section to the lambda it stands
    /// for (`\x -> x op e` / `\x -> e op x`); like `OpChain`, it never
    /// reaches the type checker.
    Section {
        op: ChainOp,
        side: SectionSide,
        operand: Box<Expr>,
    },
    /// If-then-else
    If {
        cond: Box<Expr>,
        then_branch: Box<Expr>,
        else_branch: Box<Expr>,
    },
    /// Case expression
    Case {
        scrutinee: Box<Expr>,
        branches: Vec<CaseBranch>,
    },
    /// Let-in expression
    Let {
        binds: Vec<LocalDef>,
        body: Box<Expr>,
    },
    /// Do-notation block
    Do(Vec<DoStmt>),
    /// Type ascription: expr :: Type
    Ascription(Box<Expr>, Type),
    /// Record construction with named fields: Person { perName = "Alice", perAge = 30 }
    RecordCon {
        constructor: String,
        fields: Vec<(String, Expr)>,
    },
    /// Record update: expr { field = newVal, ... }
    RecordUpdate {
        expr: Box<Expr>,
        updates: Vec<(String, Expr)>,
    },
    /// Parenthesized expression
    Paren(Box<Expr>),
    /// Operator as function: `(+)`
    OpFunc(String),
    /// Tuple expression: `(1, "hello", True)`
    Tuple(Vec<Expr>),
    /// The expression's source position: the line and column of its first
    /// token. A transparent marker — it carries no meaning, every pass
    /// treats `Spanned(_, e)` exactly as `e`, and the type checker erases
    /// it when it builds the typed tree, so nothing after the checker (and
    /// no generated code) can depend on it.
    ///
    /// THE POSITION INVARIANT. Every expression the program wrote can say
    /// where it begins (`Expr::start`), and so can every pattern that can
    /// refuse a type (`Pattern::Spanned`):
    ///
    ///   * the parser marks every ATOM — a name, a literal, a parenthesised,
    ///     bracketed or record form — and every form that begins with a
    ///     keyword (`\`, `if`, `case`, `let`, `do`), a field selection and
    ///     a record update (`Parser::parse_expr_atom_dotted`, the one place);
    ///   * a compound expression begins where its first token does, which
    ///     is the marker of its leftmost atom: `start` descends through
    ///     applications, infix applications, chains and ascriptions, so
    ///     those nodes need no marker of their own, and neither does what
    ///     fixity grouping builds from a chain;
    ///   * a prefix minus is marked at its `-` when the chain is grouped
    ///     (`fixity::Chain::negate`), an operator's own position is
    ///     `InfixApp::op_at` (the marker on the head of the application a
    ///     constructor or local operator becomes, `fixity::Op::apply`);
    ///   * a node a lowering SYNTHESISES either wraps source expressions and
    ///     patterns, which keep their markers, or stands for a construct
    ///     that has none of its own (a join point, a match-failure `error`
    ///     call) and is located by what encloses it.
    ///
    /// The type checker reports an error at the innermost expression or
    /// pattern whose check failed (`Checker::error_span`), so a diagnostic
    /// names the offending argument, guard, pattern or statement — GHC's
    /// position — instead of the head of the enclosing equation.
    ///
    /// A reader that asks for an expression's SHAPE looks under the marker
    /// with `Expr::unspanned` (the one accessor); a rewriter gets it
    /// through `map_subexprs` like any other node.
    Spanned(Span, Box<Expr>),
}

impl Expr {
    /// Peel any `Spanned` markers to reach the underlying expression: THE
    /// accessor for a structural inspection that must see the real node
    /// shape.
    pub fn unspanned(&self) -> &Expr {
        let mut e = self;
        while let Expr::Spanned(_, inner) = e {
            e = inner;
        }
        e
    }

    /// `unspanned`, by value.
    pub fn into_unspanned(self) -> Expr {
        let mut e = self;
        while let Expr::Spanned(_, inner) = e {
            e = *inner;
        }
        e
    }

    /// This expression marked as beginning at `span` (see `Spanned`).
    pub fn at(self, span: Span) -> Expr {
        Expr::Spanned(span, Box::new(self))
    }

    /// Where this expression begins — the position of its first token —
    /// when the source says: its own marker, or the start of the
    /// sub-expression its first token belongs to. `None` for a node the
    /// compiler wrote around nothing of the program's.
    pub fn start(&self) -> Option<Span> {
        let mut e = self;
        loop {
            match e {
                Expr::Spanned(span, _) => return Some(*span),
                Expr::App(first, _)
                | Expr::InfixApp { lhs: first, .. }
                | Expr::Ascription(first, _)
                | Expr::RecordUpdate { expr: first, .. } => e = first,
                Expr::OpChain(chain) => match chain.first.neg {
                    Some(minus) => return Some(minus),
                    None => e = &chain.first.expr,
                },
                _ => return None,
            }
        }
    }

    /// Rebuild this node with `f` applied to each DIRECT sub-expression.
    ///
    /// This is the one place that knows where an `Expr`'s child expressions
    /// live — including the ones tucked inside case branches, guards,
    /// let/do `LocalDef` bodies, do-statements, and record fields. Walkers
    /// call this instead of re-encoding that structure, so a new variant only
    /// needs a match arm here (and in `for_each_subexpr`), not in every pass.
    ///
    /// Deliberately NOT recursive: `f` receives each child once and decides
    /// whether to recurse (typically by calling itself through this helper).
    /// That keeps pass-specific concerns — scope tracking, pre- vs post-order
    /// — in the pass, not here.
    ///
    /// Types are not visited (`Ascription` keeps its type untouched); a pass
    /// that rewrites types must handle that variant itself.
    pub fn map_subexprs(self, f: &mut impl FnMut(Expr) -> Expr) -> Expr {
        match self {
            // Leaves: names and literals carry no sub-expressions.
            Expr::Var(_) | Expr::Con(_) | Expr::Lit(_) | Expr::OpFunc(_) => self,
            Expr::App(func, arg) => Expr::App(Box::new(f(*func)), Box::new(f(*arg))),
            Expr::Lambda { params, body } => Expr::Lambda {
                params,
                body: Box::new(f(*body)),
            },
            Expr::InfixApp { op, op_at, lhs, rhs } => Expr::InfixApp {
                op,
                op_at,
                lhs: Box::new(f(*lhs)),
                rhs: Box::new(f(*rhs)),
            },
            Expr::Negate(x) => Expr::Negate(Box::new(f(*x))),
            Expr::OpChain(chain) => {
                let OpChain { first, rest } = *chain;
                let mut operand = |o: ChainOperand| ChainOperand { neg: o.neg, expr: f(o.expr) };
                let first = operand(first);
                let rest = rest.into_iter().map(|(op, o)| (op, operand(o))).collect();
                Expr::OpChain(Box::new(OpChain { first, rest }))
            }
            Expr::Section { op, side, operand } => Expr::Section {
                op,
                side,
                operand: Box::new(f(*operand)),
            },
            Expr::If { cond, then_branch, else_branch } => Expr::If {
                cond: Box::new(f(*cond)),
                then_branch: Box::new(f(*then_branch)),
                else_branch: Box::new(f(*else_branch)),
            },
            Expr::Case { scrutinee, branches } => Expr::Case {
                scrutinee: Box::new(f(*scrutinee)),
                branches: branches.into_iter().map(|br| CaseBranch {
                    pattern: br.pattern,
                    guards: br.guards.into_iter().map(|g| Guard {
                        condition: f(g.condition),
                        body: f(g.body),
                    }).collect(),
                    body: br.body.map(&mut *f),
                }).collect(),
            },
            Expr::Let { binds, body } => Expr::Let {
                binds: binds.into_iter().map(|ld| LocalDef {
                    name: ld.name,
                    patterns: ld.patterns,
                    body: f(ld.body),
                    sig: ld.sig,
                    fixity: ld.fixity,
                    operand_cons: ld.operand_cons,
                    strict: ld.strict,
                    span: ld.span,
                    sig_span: ld.sig_span,
                    in_do: ld.in_do,
                }).collect(),
                body: Box::new(f(*body)),
            },
            Expr::Do(stmts) => Expr::Do(stmts.into_iter().map(|s| match s {
                DoStmt::Bind { name, expr } => DoStmt::Bind { name, expr: f(expr) },
                DoStmt::Expr(e) => DoStmt::Expr(f(e)),
                DoStmt::DoLet { binds } => DoStmt::DoLet {
                    binds: binds.into_iter().map(|ld| LocalDef {
                        name: ld.name,
                        patterns: ld.patterns,
                        body: f(ld.body),
                        sig: ld.sig,
                        fixity: ld.fixity,
                        operand_cons: ld.operand_cons,
                        strict: ld.strict,
                        span: ld.span,
                        sig_span: ld.sig_span,
                        in_do: ld.in_do,
                    }).collect(),
                },
                DoStmt::PatternBind { pattern, expr, span, end } =>
                    DoStmt::PatternBind { pattern, expr: f(expr), span, end },
            }).collect()),
            Expr::Ascription(x, t) => Expr::Ascription(Box::new(f(*x)), t),
            Expr::RecordCon { constructor, fields } => Expr::RecordCon {
                constructor,
                fields: fields.into_iter().map(|(n, e)| (n, f(e))).collect(),
            },
            Expr::RecordUpdate { expr, updates } => Expr::RecordUpdate {
                expr: Box::new(f(*expr)),
                updates: updates.into_iter().map(|(n, e)| (n, f(e))).collect(),
            },
            Expr::Paren(x) => Expr::Paren(Box::new(f(*x))),
            Expr::Tuple(xs) => Expr::Tuple(xs.into_iter().map(|x| f(x)).collect()),
            Expr::Spanned(sp, inner) => Expr::Spanned(sp, Box::new(f(*inner))),
        }
    }

    /// Where an error about this expression's TYPE is reported: where it
    /// begins, except that parentheses are never what is wrong — the
    /// expression inside them is (GHC names `n`, not `(n)`, in `not (n)`).
    pub fn fault(&self) -> Option<Span> {
        let mut e = self;
        while let Expr::Paren(inner) = e.unspanned() {
            e = inner;
        }
        e.start()
    }

    /// Call `f` on every pattern of this expression tree, the nested
    /// expressions' included: case alternatives, the parameters of local
    /// equations, pattern binds of a `do` block. (A lambda's parameters are
    /// variables; the parser writes a lambda over patterns as a `case`.)
    /// `f` receives each pattern once, whole.
    pub fn map_patterns(mut self, f: &mut impl FnMut(&mut Pattern)) -> Expr {
        let local_defs = |binds: &mut Vec<LocalDef>, f: &mut dyn FnMut(&mut Pattern)| {
            for ld in binds {
                ld.patterns.iter_mut().for_each(&mut *f);
            }
        };
        match &mut self {
            Expr::Case { branches, .. } => {
                for br in branches {
                    f(&mut br.pattern);
                }
            }
            Expr::Let { binds, .. } => local_defs(binds, f),
            Expr::Do(stmts) => {
                for s in stmts {
                    match s {
                        DoStmt::PatternBind { pattern, .. } => f(pattern),
                        DoStmt::DoLet { binds } => local_defs(binds, f),
                        DoStmt::Bind { .. } | DoStmt::Expr(_) => {}
                    }
                }
            }
            _ => {}
        }
        self.map_subexprs(&mut |e| e.map_patterns(f))
    }

    /// Call `f` on each DIRECT sub-expression, by reference. The read-only
    /// twin of `map_subexprs` — same child set, same non-recursive contract —
    /// for collector passes that build up state instead of rewriting.
    pub fn for_each_subexpr(&self, f: &mut impl FnMut(&Expr)) {
        match self {
            Expr::Var(_) | Expr::Con(_) | Expr::Lit(_) | Expr::OpFunc(_) => {}
            Expr::App(func, arg) => { f(func); f(arg); }
            Expr::Lambda { body, .. } => f(body),
            Expr::InfixApp { lhs, rhs, .. } => { f(lhs); f(rhs); }
            Expr::Negate(x) => f(x),
            Expr::OpChain(chain) => {
                f(&chain.first.expr);
                for (_, o) in &chain.rest { f(&o.expr); }
            }
            Expr::Section { operand, .. } => f(operand),
            Expr::If { cond, then_branch, else_branch } => {
                f(cond);
                f(then_branch);
                f(else_branch);
            }
            Expr::Case { scrutinee, branches } => {
                f(scrutinee);
                for br in branches {
                    for g in &br.guards {
                        f(&g.condition);
                        f(&g.body);
                    }
                    if let Some(b) = &br.body { f(b); }
                }
            }
            Expr::Let { binds, body } => {
                for ld in binds { f(&ld.body); }
                f(body);
            }
            Expr::Do(stmts) => {
                for s in stmts {
                    match s {
                        DoStmt::Bind { expr, .. }
                        | DoStmt::Expr(expr)
                        | DoStmt::PatternBind { expr, .. } => f(expr),
                        DoStmt::DoLet { binds } => {
                            for ld in binds { f(&ld.body); }
                        }
                    }
                }
            }
            Expr::Ascription(x, _) => f(x),
            Expr::RecordCon { fields, .. } => {
                for (_, e) in fields { f(e); }
            }
            Expr::RecordUpdate { expr, updates } => {
                f(expr);
                for (_, e) in updates { f(e); }
            }
            Expr::Paren(x) => f(x),
            Expr::Tuple(xs) => {
                for x in xs { f(x); }
            }
            Expr::Spanned(_, inner) => f(inner),
        }
    }
}

/// One branch of a `case`. Same body/guards exclusion as [`Clause`]:
/// exactly one of `body` (`Some`) and `guards` (non-empty) is present.
#[derive(Debug, Clone)]
pub struct CaseBranch {
    pub pattern: Pattern,
    pub guards: Vec<Guard>,
    pub body: Option<Expr>,
}

/// Do-notation statements.
#[derive(Debug, Clone)]
pub enum DoStmt {
    /// `x <- expr`
    Bind { name: String, expr: Expr },
    /// `expr` (bare expression)
    Expr(Expr),
    /// `let x = expr` — a whole binding group. All bindings in the group share
    /// one mutually-recursive scope (Haskell 2010 letrec), so declaration order
    /// within the group is irrelevant.
    DoLet { binds: Vec<LocalDef> },
    /// `(a, b) <- expr` (pattern bind). A `let (a, b) = expr` statement is
    /// NOT a variant of its own: the parser desugars it into `DoLet`
    /// selector bindings, exactly like a let-expression's tuple binding.
    /// `span` is the pattern's first source position and `end` its last
    /// (the last column of its last token, inclusive): together they are
    /// the span GHC names in a `MonadFail` message.
    PatternBind { pattern: Pattern, expr: Expr, span: Span, end: Span },
}

/// Literal values.
#[derive(Debug, Clone)]
pub enum Literal {
    Integer(i64),
    /// An integer literal too large for `i64`, kept as its decimal string. Only
    /// an `Integer` (arbitrary precision); parsed to a bignum at codegen.
    BigInteger(String),
    Number(f64),
    /// A string literal as its decoded BYTE sequence (mata-ll's `String` is
    /// the Lua string — a byte array; see HASKDIFF.md "Strings and
    /// ByteStrings"). ASCII-only string literals constructed inside the
    /// compiler use `b"...".to_vec()` / `.into_bytes()`.
    Str(Vec<u8>),
    Bool(bool),
    Unit,
}

/// A multiplicity annotation as written in a source type: `%1`, `%Many` /
/// `%'Many`, or a named multiplicity VARIABLE (`a %m -> b` — multiplicity
/// polymorphism). The named form carries the source name; the typechecker's
/// `ast_type_to_ty` resolves each distinct name of a signature to one rigid
/// multiplicity variable (`types::Mult::Rigid`).
#[derive(Debug, Clone)]
pub enum MultAnn {
    One,
    Many,
    Var(String),
}

/// Type representation.
#[derive(Debug, Clone)]
pub enum Type {
    /// Named type: `Int`, `String`, `Tree`
    Con(String),
    /// Type variable: `a`, `b`
    Var(String),
    /// Type application: `Maybe String`, `Tree a`
    App(Box<Type>, Box<Type>),
    /// Function type: `a -> b`. The multiplicity is `Many` for a plain `->`,
    /// `One` for a `%1`-annotated arrow (`a %1 -> b`: the function consumes
    /// the argument exactly once — see `types::Mult`), and `Var` for a named
    /// multiplicity variable (`a %m -> b`).
    Arrow(Box<Type>, Box<Type>, MultAnn),
    /// List/Array type: `[a]`
    List(Box<Type>),
    /// IO type: `IO a` (Pure provenance)
    IO(Box<Type>),
    /// Scoped Lua IO: `LuaIO s a`
    ScopedLuaIO { scope_var: String, inner: Box<Type> },
    /// Rank-2 forall: `forall s. ty`
    Forall { var: String, inner: Box<Type> },
    /// Unit type: `()`
    Unit,
    /// Parenthesized type
    Paren(Box<Type>),
    /// FFI pure call: `LuaPure "math.sin" Number` reduces to `Number`
    LuaPure { lua_name: String, result: Box<Type> },
    /// FFI effectful call: `LuaIO "math.random" Number` reduces to `IO Number`
    LuaIO { lua_name: String, result: Box<Type> },
    /// FFI iterator collected into a lazy list. The type argument is always an
    /// explicit list `[E]` naming the RESULT: `LuaIterator "f" [E]` reduces to
    /// `[E]` and the iterator yields one `E` per step, each decoded as the
    /// element type. The parser rejects a bare (non-list) element type.
    LuaIterator { lua_name: String, result: Box<Type> },
    /// Tuple type: `(Int, String, Bool)`
    Tuple(Vec<Type>),
    /// FFI with Lua error convention: `LuaTry "io.open" (Either String FileHandle)`
    /// reduces to `IO (Either String FileHandle)`. The wrapped call uses Lua's
    /// `(val, err)` two-return convention (a nil value is a failure): failure
    /// becomes `Left err`, success becomes `Right val`. The result MUST be
    /// written as `Either String a`.
    LuaTry { lua_name: String, result: Box<Type> },
    /// FFI pure call guarded by `pcall`: `LuaCatch "foo.bar" (Either String T)`
    /// reduces to `Either String T`. A raised Lua `error(...)` becomes `Left msg`,
    /// success becomes `Right T`. The result MUST be written as `Either String a`.
    LuaCatch { lua_name: String, result: Box<Type> },
    /// Effectful counterpart of `LuaCatch`: `LuaIOCatch "foo.bar" (Either String T)`
    /// reduces to `IO (Either String T)`. Same `pcall` error capture, deferred as
    /// an IO action. The result MUST be written as `Either String a`.
    LuaIOCatch { lua_name: String, result: Box<Type> },
    /// Typeclass constraint: `Show a =>`
    Constrained {
        constraints: Vec<Constraint>,
        ty: Box<Type>,
    },
    /// Promoted data constructor (DataKinds): `'Empty`, `'NonEmpty`
    Promoted(String),
    /// A position marker: `Spanned(span, t)` IS `t`, which begins at
    /// `span` in the source — the type-level twin of `Expr::Spanned`. The
    /// parser marks every type atom where atoms are read
    /// (`Parser::parse_type_atom`), so every type of the program can say
    /// where it begins (`Type::start`: a compound type begins where its
    /// leftmost atom does) and a diagnostic about a type inside a
    /// declaration points at that type. Every reader of a type's SHAPE
    /// looks under markers with `Type::unspanned`; the conversion to
    /// `types::Ty` drops them.
    Spanned(Span, Box<Type>),
    /// An infix type as the source wrote it (`f :+: g :*: h`): operands and
    /// type operators in order, not yet grouped. Like `Expr::OpChain`, it
    /// is grouped by module resolution, which knows the type each operator
    /// names in the module's scope (`fixity::group`); no chain reaches
    /// the type checker.
    OpChain {
        first: Box<Type>,
        rest: Vec<(ChainOp, Type)>,
    },
}

/// A type family equation: `Element [a] = a`
impl Type {
    /// Peel any `Spanned` markers to reach the type itself: THE accessor
    /// of every reader that asks what shape a type has.
    pub fn unspanned(&self) -> &Type {
        let mut t = self;
        while let Type::Spanned(_, inner) = t {
            t = inner;
        }
        t
    }

    /// `unspanned`, by value.
    pub fn into_unspanned(self) -> Type {
        let mut t = self;
        while let Type::Spanned(_, inner) = t {
            t = *inner;
        }
        t
    }

    /// The type under its markers AND its parentheses: what a reader that
    /// asks "is this a plain variable / a named constructor / an
    /// application?" of something the source may have parenthesised looks
    /// at.
    pub fn bare(&self) -> &Type {
        let mut t = self;
        while let Type::Spanned(_, inner) | Type::Paren(inner) = t {
            t = inner;
        }
        t
    }

    /// Where the type under this type's parentheses begins (`(Maybe)` is
    /// at its `Maybe`): the position of `bare()`.
    pub fn bare_start(&self) -> Option<Span> {
        let mut t = self;
        let mut at = None;
        loop {
            match t {
                Type::Spanned(span, inner) => {
                    at = Some(*span);
                    t = inner;
                }
                Type::Paren(inner) => t = inner,
                _ => return at.or_else(|| t.start()),
            }
        }
    }

    /// The class context a signature declares, and the type under it: a
    /// signature is `[forall vars.] [context =>] type`, the quantifier and
    /// the context each written or not (and, like any type, in parentheses
    /// or not). THE reader of a signature's context — a function's, a
    /// local binding's, a class method's, a GADT constructor's, an
    /// export's — so a context is found behind a written quantifier
    /// wherever it is found without one (`forall a. Show a => a ->
    /// String`). Only the signature's own prefix is read: a context
    /// further in (a higher-rank argument's) is not the signature's.
    pub fn signature_context(&self) -> (Vec<&Constraint>, &Type) {
        let mut constraints = Vec::new();
        let mut core = self;
        loop {
            match core {
                Type::Forall { inner, .. } | Type::Paren(inner) | Type::Spanned(_, inner) => {
                    core = inner
                }
                Type::Constrained { constraints: cs, ty } => {
                    constraints.extend(cs.iter());
                    core = ty;
                }
                _ => return (constraints, core),
            }
        }
    }

    /// This type marked as beginning at `span` (see `Spanned`).
    pub fn at(self, span: Span) -> Type {
        Type::Spanned(span, Box::new(self))
    }

    /// Where this type begins in the source: its marker, or the start of
    /// its leftmost part. `None` for a type the compiler wrote.
    pub fn start(&self) -> Option<Span> {
        match self {
            Type::Spanned(span, _) => Some(*span),
            Type::App(f, _) => f.start(),
            Type::Arrow(a, _, _) => a.start(),
            Type::OpChain { first, .. } => first.start(),
            Type::Constrained { constraints, ty } =>
                constraints.first().and_then(|c| c.span).or_else(|| ty.start()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TypeFamilyEq {
    /// The argument patterns (e.g., [a], (HashMap k v))
    pub args: Vec<Type>,
    /// The result type
    pub result: Type,
    /// Where the equation begins (the family's name on its left side).
    pub span: Option<Span>,
}

#[derive(Debug, Clone)]
pub struct Constraint {
    pub class_name: String,
    pub type_arg: Type,
    /// Where the constraint stands (its class name). `None` for a
    /// constraint the compiler wrote.
    pub span: Option<Span>,
}

/// Data constructor definition. `external_name` is the optional rename from
/// `Con field-types as "name"` — the per-constructor twin of the field-level
/// `as "key"` rename (see `RecordField`). It sets the constructor's external
/// TAG: the string a derived ToJSON/FromJSON codec writes and reads to tell
/// the constructors of a sum type apart. Nothing else names constructors
/// externally — at the Lua boundary a constructor is a positional integer
/// tag, not a name — so the rename affects only the JSON codec. Show,
/// construction, pattern matching and the runtime tag keep `name`.
///
/// After import resolution `name` is the constructor's canonical name
/// (`A.Node`); the spelling its module wrote, which `show` prints and
/// every external boundary presents, is its `Resolution::source_names`
/// entry. The same holds for a `RecordField`'s `name`.
#[derive(Debug, Clone)]
pub struct Constructor {
    pub name: String,
    pub external_name: Option<String>,
    pub fields: ConstructorFields,
    /// GADT constructor type signature, e.g. `Int -> Expr Int`.
    /// When present, field types and result type are extracted from this
    /// instead of from `fields`.
    pub gadt_type: Option<Type>,
    /// Existential type variables: `data ShowBox = forall a. MkShowBox a (a -> String)`
    /// Here `a` is existential — it appears in field types but not in the data type's parameters.
    pub existential_vars: Vec<String>,
    /// Constraints on existential type variables: `forall a. Show a => MkShowBox a`
    pub existential_constraints: Vec<Constraint>,
    /// Which fields carry a strictness flag (`P !Int Int`, `R { rx ::
    /// !Int }`; Haskell 2010 §4.2.1), parallel to `fields`: a constructor
    /// application evaluates each such field to weak head normal form
    /// before the value exists. Empty for a constructor without strict
    /// fields.
    pub strict: Vec<bool>,
    /// The declaration wrote the constructor between its two fields —
    /// `a :+: b`, ``Int `Tag` String`` (Haskell 2010 §4.2.1 `btype conop
    /// btype`) — instead of in front of them (`(:+:) a b`, `Tag Int
    /// String`). The two forms declare the same constructor; the one thing
    /// that reads the difference is derived `Show` (§11.4: a constructor
    /// DECLARED infix is shown infix).
    pub declared_infix: bool,
    /// The constructor's declared fixity as an operator: what its module's
    /// fixity declaration for the name says, `None` without one (the
    /// constructor is then `infixl 9`, `operator_fixity`). Filled in by
    /// import resolution from the table infix chains are grouped by
    /// (`modules::Rename::constructor`), so a derived `Show` parenthesises
    /// by the fixity expressions and patterns are read with — the defining
    /// module's, wherever the value is shown.
    pub fixity: Option<(Assoc, u8)>,
    /// Where the constructor stands in its declaration. `None` for a
    /// constructor the compiler wrote.
    pub span: Option<Span>,
}

impl Constructor {
    /// The fixity of the constructor used as an operator (Haskell 2010
    /// §4.4.2: `infixl 9` without a declaration).
    pub fn operator_fixity(&self) -> (Assoc, u8) {
        self.fixity.unwrap_or((Assoc::Left, 9))
    }
}

impl Constructor {
    /// Is field `i` (0-based, declaration order) declared strict?
    pub fn field_is_strict(&self, i: usize) -> bool {
        self.strict.get(i).copied().unwrap_or(false)
    }
}

#[derive(Debug, Clone)]
pub enum ConstructorFields {
    /// Positional fields: `Branch (Tree a) (Tree a)`
    Positional(Vec<Type>),
    /// Named fields (record): `Person { name :: String, age :: Number }`
    Named(Vec<RecordField>),
}

/// A named record field. `external_key` is the optional rename from
/// `fieldName as "key" :: T` — one shared external name for the field at
/// every boundary where the record leaves mata-ll: the key in the runtime
/// Lua table of a `deriving (LuaDict)` type AND the JSON object key of a
/// derived ToJSON/FromJSON codec. The Haskell-side accessor, record syntax
/// and pattern matching keep `name`.
#[derive(Debug, Clone)]
pub struct RecordField {
    pub name: String,
    pub external_key: Option<String>,
    pub ty: Type,
}

impl Constructor {
    /// The number of fields as PARSED (positional or named). Empty for a
    /// GADT-syntax constructor, whose fields live in `gadt_type` until the
    /// typechecker registers it — after registration, read
    /// `ConInfo::field_types` (the derives do, via `derived_field_tys`);
    /// before it, or where a GADT constructor is rejected anyway, this is
    /// the surface arity.
    pub fn field_count(&self) -> usize {
        match &self.fields {
            ConstructorFields::Positional(fs) => fs.len(),
            ConstructorFields::Named(fs) => fs.len(),
        }
    }

    /// No parsed fields (see `field_count` for the GADT-syntax caveat).
    pub fn is_nullary(&self) -> bool {
        self.field_count() == 0
    }
}
