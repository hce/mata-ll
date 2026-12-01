//! Coverage of pattern matches: which values of the scrutinee types does
//! no row of a match take, and how is such a value written.
//!
//! mata-ll REJECTS an incomplete match over an enumerable type where GHC
//! warns (`-Wincomplete-patterns`), so GHC's part of the contract is the
//! set of values a match leaves out and the text that names them. Two
//! procedures share the work, over one reading of patterns
//! (`Matcher::head`) and one table of what a type's values can be
//! (`Matcher::alternatives`):
//!
//! WHETHER a match leaves a value out is decided by the coverage matrix
//! (`Matcher::missing`; Maranget, "Warnings for pattern matching"): column
//! by column, the rows that can still match are specialized by each
//! alternative of the column's type. It answers the three questions the
//! checker asks (`Posture`) and stops at the first value it finds.
//!
//! WHAT a diagnostic lists is computed the way GHC's checker computes it
//! (Graf, Peyton Jones, Scott: "Lower Your Guards", ICFP 2020;
//! `GHC.HsToCore.Pmc`), because which patterns GHC names, and in what
//! order, follows from that method and from no other:
//!
//!   * The values not yet matched are a LIST of refinements (GHC's
//!     `Nablas`). A refinement says of each value in play what is known of
//!     it: the constructor it was matched to and the values of its fields
//!     (`x ~ K y1 … yn`), or the alternatives it was found NOT to be
//!     (`x ≁ K`). It starts as one refinement that knows nothing of the
//!     scrutinees.
//!   * A row is the sequence of the constructor tests its patterns make,
//!     left to right and outside in. Each test splits every refinement
//!     that reaches it: the values that fail it stay uncovered (`x ≁ K`
//!     added), the values that pass go on to the next test (`x ~ K ys`
//!     added), and what passes every test is covered. The values a row
//!     leaves are those failing its first test, then those failing its
//!     second, and so on (`uncovered_by_row`) — the ORDER of the list is
//!     part of the result, because it is the order GHC names the values
//!     in. The next row starts from what the row before left.
//!   * A refinement is dropped the moment it can hold no value: its value
//!     would have to be two constructors at once, or none of its type's
//!     (`refute`, `matched`).
//!   * What is left after the last row is written out
//!     (`inhabiting_patterns`, `render`): a value known to be a
//!     constructor as that constructor over its fields, a value known not
//!     to be some constructors once per constructor it can still be — in
//!     the order of the type's DECLARATION —, a value nothing is known of
//!     as `_`, and a value known only not to be some literals as a name
//!     with a `where` clause (`p where p is not one of {0}`).
//!
//! The list of refinements is exact, but it can grow with every row where
//! the matrix shares work between rows; that is why GHC's checker gives up
//! exactness beyond thirty refinements, and why the verdict here is the
//! matrix's. The list is computed only for a match that is about to be
//! reported, and up to `REFINEMENT_BUDGET` refinements; a larger match is
//! reported with the patterns the matrix found (`Matcher::shapes`), which
//! are as exact and written by the same rules, in the order of the types'
//! declarations.

use super::*;
use std::cell::RefCell;
use std::rc::Rc;

/// How many missing patterns a diagnostic names before it ends the list
/// with `...`: GHC's default (`-fmax-uncovered-patterns=4`).
const WITNESS_CAP: usize = 4;

/// How many refinements the list of uncovered values may hold while a
/// diagnostic's patterns are computed GHC's way. GHC's own checker stops
/// being exact at thirty (`-fmax-pmcheck-models`), so up to this size the
/// list here is GHC's wherever GHC's is exact, and past it GHC's is not
/// the exact list either. The bound keeps the work per row of an
/// incomplete match of any width within a few thousand small steps.
const REFINEMENT_BUDGET: usize = 256;

/// What the coverage check is asked. The three differ only where coverage
/// cannot be decided, and each errs to the side its answer is used for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Posture {
    /// May the match be REJECTED? A value left over is a compile error, so
    /// what cannot be decided counts as covered: a number or string
    /// literal matches anything, and a constructor of an index-refined
    /// GADT covers every value it heads without a look at its fields or at
    /// the columns right of it.
    Reject,
    /// Which values of a literal column does nothing match? A literal
    /// covers exactly itself; a value left over is a warning.
    /// Index-refined constructors are trusted as in `Reject`, so no
    /// warning names a value the index rules out.
    Warn,
    /// Is the match PROVEN total? Nothing is trusted: a literal covers
    /// itself, and an index-refined constructor's fields and sibling
    /// columns are checked like any other's — asking for more than can
    /// arrive, never for less. An empty answer is a proof; a value left
    /// over only says the proof was not found, and the match keeps its
    /// failing alternative (`Checker::case_is_proven_total`).
    Prove,
}

/// What a value can be matched to: GHC's `PmAltCon`.
#[derive(Clone, Copy)]
enum Alt<'a> {
    /// A constructor of the constructor table, by its key there.
    Con(&'a str),
    /// The one constructor of the tuple type of this many components.
    Tuple(usize),
    /// `()`, the one constructor of its type.
    Unit,
    /// `True` and `False` are literals to the parser and the two
    /// constructors of their type to a match.
    Bool(bool),
    /// A number or string literal: one value of a type whose values
    /// cannot be listed.
    Lit(&'a Literal),
}

impl PartialEq for Alt<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Alt::Con(a), Alt::Con(b)) => a == b,
            (Alt::Tuple(a), Alt::Tuple(b)) => a == b,
            (Alt::Unit, Alt::Unit) => true,
            (Alt::Bool(a), Alt::Bool(b)) => a == b,
            (Alt::Lit(a), Alt::Lit(b)) => same_literal(a, b),
            _ => false,
        }
    }
}

/// What a refinement knows of one value. `solution` and `refuted` exclude
/// each other in use: once a value is known to be a constructor, what it
/// is not no longer says anything.
#[derive(Clone)]
struct Value<'a> {
    /// The value's type where it is known: a scrutinee's, or a field's
    /// through the type of the value it is a field of. It selects the
    /// constructors that can build the value at all (a GADT's index) and
    /// is never needed to find the type's constructors — a value that was
    /// tested against a constructor has that constructor's type.
    ty: Option<Rc<Ty>>,
    /// `x ~ K y1 … yn`: the constructor and the indices of its fields'
    /// values in the refinement.
    solution: Option<(Alt<'a>, Vec<usize>)>,
    /// `x ≁ K`, in the order GHC keeps them (`refute`).
    refuted: Vec<Alt<'a>>,
}

/// One refinement of the scrutinees: GHC's `Nabla`. The scrutinees are the
/// first values; a field's value is added when its constructor is matched.
#[derive(Clone)]
struct Refinement<'a> {
    values: Vec<Value<'a>>,
}

impl<'a> Refinement<'a> {
    /// The value a test's path names: a scrutinee, then a field of the
    /// constructor the value before it on the path was matched to. A test
    /// below a constructor is only ever run on refinements that passed the
    /// constructor's own test, so the fields are there.
    fn value_at(&self, path: &[usize]) -> usize {
        let mut value = path[0];
        for &field in &path[1..] {
            value = self.values[value].solution.as_ref().expect("a test below a matched constructor").1[field];
        }
        value
    }
}

/// One constructor test of a row: GHC's `PmCon` guard.
struct Test<'a> {
    /// Which value is tested (`Refinement::value_at`).
    path: Vec<usize>,
    alt: Alt<'a>,
    /// A value that passes is covered whatever the rest of the row asks:
    /// the constructor of an index-refined GADT in the postures that trust
    /// it (`Posture::Reject`).
    covers_rest: bool,
}

/// The constructors of one data type in declaration order, and whether
/// they return different indices of it.
struct DataType<'a> {
    cons: Vec<(&'a str, &'a ConInfo)>,
    /// An INDEX-REFINED type (a GADT whose constructors return different
    /// indices — `VNil :: Vec Z a` vs `VCons :: Vec (S n) a`): matching
    /// one constructor refines the index, which can rule out constructors
    /// in nested positions and in SIBLING columns sharing the index (`vzip
    /// VNil VNil`). Deciding that requires propagating type refinement
    /// through the match — GHC's checker carries the type constraints of
    /// every refinement for it. A missing pattern is a hard error here, so
    /// short of that a constructor of such a type that a row MATCHES
    /// counts as covering everything it heads (never a false rejection);
    /// constructors no row matches are still reported, filtered by the
    /// scrutinee's index (`reachable`). Computed over ALL of the type's
    /// constructors, not the ones a scrutinee's index leaves — the filter
    /// can leave a single survivor (`Vec ('S ('S n))` keeps only VCons),
    /// which says nothing about whether the TYPE refines its index.
    index_refined: bool,
}

/// The two coverage procedures for one match under one posture: the
/// matrix that decides (`missing`) and the refinement list that names
/// (`uncovered`, `witnesses`).
struct Matcher<'a> {
    checker: &'a Checker,
    posture: Posture,
    /// The data types met so far, by name: looking a type's constructors
    /// up walks the constructor table for the types the Prelude builds in.
    types: RefCell<HashMap<&'a str, Rc<DataType<'a>>>>,
}

impl<'a> Matcher<'a> {
    fn new(checker: &'a Checker, posture: Posture) -> Self {
        Matcher { checker, posture, types: RefCell::new(HashMap::new()) }
    }

    /// The constructors of the data type `type_name` in the order of its
    /// declaration — never the order of the constructor table, a hash map
    /// whose order changes from one run of the compiler to the next. The
    /// order is observable: it is the order missing constructors are named
    /// in, and with more of them than a diagnostic names it decides which
    /// are.
    fn data_type(&self, type_name: &'a str) -> Rc<DataType<'a>> {
        if let Some(known) = self.types.borrow().get(type_name) {
            return known.clone();
        }
        let table = &self.checker.constructors;
        let mut cons: Vec<(&'a str, &'a ConInfo)> = match self.checker.type_cons.get(type_name) {
            // A declared type lists its constructors as declared.
            Some(keys) => keys.iter()
                .filter_map(|k| table.get_key_value(k.as_str()))
                .map(|(k, info)| (k.as_str(), info))
                .collect(),
            // A type the Prelude builds in (`Maybe`, the list) is in the
            // constructor table only.
            None => table.iter()
                .filter(|(_, info)| info.type_name == type_name)
                .map(|(k, info)| (k.as_str(), info))
                .collect(),
        };
        cons.sort_by_key(|(key, info)| (info.variant_index, *key));
        let index_refined = cons.iter().enumerate().any(|(i, (_, a))| {
            cons[i + 1..].iter().any(|(_, b)| !self.checker.gadt_reachable(&a.result_type, &b.result_type))
        });
        let data_type = Rc::new(DataType { cons, index_refined });
        self.types.borrow_mut().insert(type_name, data_type.clone());
        data_type
    }

    /// Can constructor `info` build a value of type `ty`? Always when the
    /// type is not known. A constructor is ruled out only when its result
    /// type is definitely APART from the value's (`gadt_reachable`).
    fn reachable(&self, info: &ConInfo, ty: Option<&Ty>) -> bool {
        match ty {
            Some(ty) => self.checker.gadt_reachable(&info.result_type, ty),
            None => true,
        }
    }

    /// Every alternative a value of type `ty` that was tested against
    /// `alt` can be, in declaration order — `None` for a literal, whose
    /// type's values cannot be listed. GHC's COMPLETE set of the type.
    fn alternatives(&self, alt: Alt<'a>, ty: Option<&Ty>) -> Option<Vec<Alt<'a>>> {
        match alt {
            Alt::Lit(_) => None,
            // `data Bool = False | True`.
            Alt::Bool(_) => Some(vec![Alt::Bool(false), Alt::Bool(true)]),
            Alt::Unit | Alt::Tuple(_) => Some(vec![alt]),
            Alt::Con(key) => {
                let info = self.checker.constructors.get(key)?;
                Some(self.data_type(info.type_name.as_str()).cons.iter()
                    .filter(|(_, info)| self.reachable(info, ty))
                    .map(|(k, _)| Alt::Con(k))
                    .collect())
            }
        }
    }

    /// Every alternative a value of type `ty` can be, when the type's
    /// values are built by constructors that can be listed.
    fn alternatives_of_type(&self, ty: &Ty) -> Option<Vec<Alt<'a>>> {
        match ty {
            Ty::Unit => Some(vec![Alt::Unit]),
            Ty::Tuple(components) => Some(vec![Alt::Tuple(components.len())]),
            Ty::List(_) => self.alternatives(Alt::Con("[]"), Some(ty)),
            Ty::Con(name) if name == "Bool" => self.alternatives(Alt::Bool(true), Some(ty)),
            _ => {
                let Ty::Con(type_name) = type_head(ty) else { return None };
                // A declared type is in `type_cons` even when it has no
                // constructor; a type the Prelude builds in is found by
                // its constructors. Any other type name (a number, a
                // string, a host type) is no data type.
                let type_name: &'a str = self.checker.type_cons.get_key_value(type_name.as_str())
                    .map(|(k, _)| k.as_str())
                    .or_else(|| self.checker.constructors.values()
                        .find(|info| info.type_name == *type_name)
                        .map(|info| info.type_name.as_str()))?;
                Some(self.data_type(type_name).cons.iter()
                    .filter(|(_, info)| self.reachable(info, Some(ty)))
                    .map(|(k, _)| Alt::Con(k))
                    .collect())
            }
        }
    }

    /// The types of the fields of `alt` in a value of type `ty`: a tuple's
    /// components, or a constructor's declared field types with the
    /// declaration's type variables replaced by what `ty` gives them
    /// (`Just`'s field in a `Maybe (G Int)` is a `G Int`, so only the
    /// constructors of that index are asked of it). Without `ty` a field
    /// type is known when the declaration closes it.
    fn field_types(&self, alt: Alt<'a>, ty: Option<&Ty>) -> Vec<Option<Rc<Ty>>> {
        match alt {
            Alt::Lit(_) | Alt::Bool(_) | Alt::Unit => Vec::new(),
            Alt::Tuple(n) => match ty {
                Some(Ty::Tuple(components)) if components.len() == n =>
                    components.iter().map(|t| Some(Rc::new(t.clone()))).collect(),
                _ => vec![None; n],
            },
            Alt::Con(key) => {
                let Some(info) = self.checker.constructors.get(key) else { return Vec::new() };
                match ty {
                    Some(ty) => {
                        let mut bound = HashMap::new();
                        bind_type_vars(&info.result_type, ty, &mut bound);
                        let subst = Subst::from_map(bound);
                        info.field_types.iter()
                            .map(|t| Some(Rc::new(t.apply_subst(&subst))))
                            .collect()
                    }
                    None => info.field_types.iter()
                        .map(|t| t.free_vars().is_empty().then(|| Rc::new(t.clone())))
                        .collect(),
                }
            }
        }
    }

    /// The constructor tests the patterns `row` make, in GHC's order: left
    /// to right, a constructor before its fields.
    fn tests(&self, row: &[&'a Pattern]) -> Vec<Test<'a>> {
        let mut tests = Vec::new();
        for (column, pattern) in row.iter().enumerate() {
            if !self.pattern_tests(pattern, vec![column], &mut tests) {
                break;
            }
        }
        tests
    }

    /// What `pattern` asks of the value it is matched against: the
    /// alternative the value must be and the patterns of its fields, or
    /// `None` for a pattern that matches every value — THE reading of a
    /// pattern for coverage, which the matrix and the refinement list
    /// share.
    fn head(&self, pattern: &'a Pattern) -> Option<(Alt<'a>, &'a [Pattern])> {
        let mut pattern = pattern;
        loop {
            match pattern {
                // An as-pattern matches exactly when its inner pattern
                // does, and a bang decides when a value is evaluated, not
                // which values match.
                Pattern::Paren(inner)
                | Pattern::As(_, inner)
                | Pattern::Bang(inner)
                | Pattern::Spanned(_, inner) => pattern = inner.as_ref(),
                Pattern::Lazy { .. } => unreachable!("the parser lowers every lazy pattern"),
                Pattern::OpChain(_) => unreachable!("{}", crate::fixity::UNGROUPED),
                // A variable of the parser's match lowering is a variable
                // to the match that holds it; the rows it stands for are
                // judged in its place by the callers that reject or warn
                // (`written_rows`).
                Pattern::Var(_) | Pattern::Wildcard | Pattern::Lowered { .. } => return None,
                // A record pattern still here has no positional form (see
                // `lower_record_patterns`): inference reports why. Like an
                // unregistered constructor below, it counts as a catch-all
                // so no second error follows.
                Pattern::Record { .. } => return None,
                Pattern::Constructor { name, args } => {
                    return self.checker.constructors.contains_key(name)
                        .then(|| (Alt::Con(name.as_str()), args.as_slice()));
                }
                Pattern::Tuple(components) =>
                    return Some((Alt::Tuple(components.len()), components.as_slice())),
                Pattern::LitPat(Literal::Bool(b)) => return Some((Alt::Bool(*b), &[])),
                // `()` is the only constructor of its type.
                Pattern::LitPat(Literal::Unit) => return Some((Alt::Unit, &[])),
                // Whether a number or string is one of the literals a
                // match lists cannot be decided for the values it does not
                // list; where a leftover value is a compile error, a
                // literal therefore matches anything.
                Pattern::LitPat(literal) => {
                    return (self.posture != Posture::Reject).then_some((Alt::Lit(literal), &[][..]));
                }
            }
        }
    }

    /// How many fields `alt` has.
    fn arity(&self, alt: Alt<'a>) -> usize {
        match alt {
            Alt::Con(key) => self.checker.constructors.get(key).map_or(0, |info| info.field_types.len()),
            Alt::Tuple(n) => n,
            Alt::Unit | Alt::Bool(_) | Alt::Lit(_) => 0,
        }
    }

    /// Does a row that matches `alt` cover every value `alt` heads,
    /// whatever its patterns ask of the fields and of the columns to the
    /// right? So for a constructor of an index-refined GADT, in the
    /// postures that trust it (`DataType::index_refined`).
    fn trusted(&self, alt: Alt<'a>) -> bool {
        match alt {
            Alt::Con(key) if self.posture != Posture::Prove =>
                self.data_type(self.type_name_of(key)).index_refined,
            _ => false,
        }
    }

    /// Append the tests of `pattern`, matched against the value at `path`.
    /// Returns false when the row's tests end here (`Test::covers_rest`).
    fn pattern_tests(&self, pattern: &'a Pattern, path: Vec<usize>, tests: &mut Vec<Test<'a>>) -> bool {
        let Some((alt, fields)) = self.head(pattern) else { return true };
        let covers_rest = self.trusted(alt);
        tests.push(Test { path: path.clone(), alt, covers_rest });
        if covers_rest {
            return false;
        }
        // (A constructor written with the wrong number of arguments is an
        // arity error reported elsewhere; the fields that are there are
        // read.)
        for (field, sub) in fields.iter().take(self.arity(alt)).enumerate() {
            let mut below = path.clone();
            below.push(field);
            if !self.pattern_tests(sub, below, tests) {
                return false;
            }
        }
        true
    }

    /// The name of the data type constructor `key` belongs to, borrowed
    /// from the constructor table.
    fn type_name_of(&self, key: &str) -> &'a str {
        self.checker.constructors[key].type_name.as_str()
    }

    /// `refinement` with "`value` is not `alt`" added, or `None` when no
    /// value is left then: the value is known to be `alt`, or `alt` was
    /// the last alternative its type had for it (GHC's inhabitation test).
    fn refute(&self, refinement: &Refinement<'a>, value: usize, alt: Alt<'a>) -> Option<Refinement<'a>> {
        let known = &refinement.values[value];
        if let Some((solution, _)) = &known.solution {
            // Known to be another constructor: nothing new is learnt.
            return (*solution != alt).then(|| refinement.clone());
        }
        if known.refuted.contains(&alt) {
            return Some(refinement.clone());
        }
        if let Some(alternatives) = self.alternatives(alt, known.ty.as_deref())
            && alternatives.iter().all(|a| *a == alt || known.refuted.contains(a))
        {
            return None;
        }
        let mut refined = refinement.clone();
        let refuted = &mut refined.values[value].refuted;
        // The order GHC keeps the literals a value is not in (its
        // `unionLists` of the list so far with the one new literal): the
        // second goes behind the first, every later one in front of them
        // all. It is the order the `where` clause of a missing pattern
        // lists them in — `{1, 2}`, then `{3, 1, 2}`. Constructors are
        // never listed (the value is split by them instead) and keep the
        // order they were refuted in.
        if matches!(alt, Alt::Lit(_)) && refuted.len() > 1 {
            refuted.insert(0, alt);
        } else {
            refuted.push(alt);
        }
        Some(refined)
    }

    /// `refinement` with "`value` is `alt` over its fields" added, or
    /// `None` when no value is left then: the value is known to be another
    /// constructor, known not to be this one, or of a type this
    /// constructor cannot build.
    fn matched(&self, mut refinement: Refinement<'a>, value: usize, alt: Alt<'a>) -> Option<Refinement<'a>> {
        let known = &refinement.values[value];
        if let Some((solution, _)) = &known.solution {
            return (*solution == alt).then_some(refinement);
        }
        if known.refuted.contains(&alt) {
            return None;
        }
        if let Alt::Con(key) = alt
            && !self.reachable(&self.checker.constructors[key], known.ty.as_deref())
        {
            return None;
        }
        let field_types = self.field_types(alt, known.ty.as_deref());
        let first = refinement.values.len();
        let fields: Vec<usize> = (first..first + field_types.len()).collect();
        refinement.values.extend(
            field_types.into_iter().map(|ty| Value { ty, solution: None, refuted: Vec::new() }),
        );
        refinement.values[value].solution = Some((alt, fields));
        Some(refinement)
    }

    /// What `tests`, the tests of one row, leave of `incoming` — GHC's
    /// `checkGrds`: the values failing the first test, of every incoming
    /// refinement in order, then the values that pass it and fail the
    /// second, and so on. What passes every test is covered by the row.
    /// `None` when the list outgrows `REFINEMENT_BUDGET`.
    fn uncovered_by_row(&self, incoming: Vec<Refinement<'a>>, tests: &[Test<'a>]) -> Option<Vec<Refinement<'a>>> {
        let mut uncovered = Vec::new();
        let mut reaching = incoming;
        for test in tests {
            if reaching.is_empty() {
                break;
            }
            let mut passing = Vec::with_capacity(reaching.len());
            for refinement in reaching {
                let value = refinement.value_at(&test.path);
                uncovered.extend(self.refute(&refinement, value, test.alt));
                if !test.covers_rest {
                    passing.extend(self.matched(refinement, value, test.alt));
                }
            }
            if uncovered.len() + passing.len() > REFINEMENT_BUDGET {
                return None;
            }
            reaching = passing;
        }
        Some(uncovered)
    }

    /// The refinements of the scrutinees no row of `rows` covers, in GHC's
    /// order; empty exactly when the rows cover every value. `None` when
    /// the list outgrows `REFINEMENT_BUDGET` on the way.
    fn uncovered(&self, rows: &[Vec<&'a Pattern>], col_tys: &[Option<Ty>]) -> Option<Vec<Refinement<'a>>> {
        let scrutinees = Refinement {
            values: col_tys.iter()
                .map(|ty| Value { ty: ty.clone().map(Rc::new), solution: None, refuted: Vec::new() })
                .collect(),
        };
        let mut uncovered = vec![scrutinees];
        for row in rows {
            if uncovered.is_empty() {
                break;
            }
            uncovered = self.uncovered_by_row(uncovered, &self.tests(row))?;
        }
        Some(uncovered)
    }

    /// The coverage matrix: up to `cap` values of the types `col_tys` that
    /// no row of `rows` matches, each as one shape per column; empty when
    /// every value is matched. The first column is specialized by each
    /// alternative of its type in turn — the rows that match the
    /// alternative, their patterns for its fields in front of their
    /// remaining columns — and an alternative no row names is missing
    /// exactly when the rows with a catch-all in the column leave
    /// something of the remaining columns out. A column of literals has no
    /// alternatives to go through: each literal a row lists is specialized
    /// like a constructor, and the values that are none of them are
    /// covered by the catch-all rows alone. (A literal reads as a
    /// catch-all in the rejecting posture, see `head`.)
    fn missing(
        &self,
        rows: &[Vec<Cell<'a>>],
        col_tys: &[Option<Rc<Ty>>],
        cap: usize,
    ) -> Vec<Vec<Shape<'a>>> {
        if cap == 0 {
            return Vec::new();
        }
        let Some((ty, rest_tys)) = col_tys.split_first() else {
            // No column left: a value is missing iff no row is.
            return if rows.is_empty() { vec![Vec::new()] } else { Vec::new() };
        };
        let heads: Vec<Option<(Alt<'a>, &'a [Pattern])>> = rows.iter()
            .map(|row| match row[0] {
                Cell::P(pattern) => self.head(pattern),
                Cell::Wild => None,
            })
            .collect();
        // The rows that match a value of the column whatever it is, without
        // the column.
        let catch_all = || -> Vec<Vec<Cell<'a>>> {
            rows.iter().zip(&heads)
                .filter(|(_, head)| head.is_none())
                .map(|(row, _)| row[1..].to_vec())
                .collect()
        };
        // The rows that match a value headed by `alt`: its fields' patterns
        // (a catch-all's are wildcards) in front of the remaining columns.
        let specialized = |alt: Alt<'a>, arity: usize| -> Vec<Vec<Cell<'a>>> {
            rows.iter().zip(&heads)
                .filter_map(|(row, head)| {
                    let mut cells: Vec<Cell<'a>> = match head {
                        None => vec![Cell::Wild; arity],
                        Some((a, fields)) if *a == alt => {
                            let mut cells: Vec<Cell<'a>> = fields.iter().map(Cell::P).collect();
                            cells.resize(arity, Cell::Wild);
                            cells
                        }
                        Some(_) => return None,
                    };
                    cells.extend_from_slice(&row[1..]);
                    Some(cells)
                })
                .collect()
        };
        let in_front = |shape: Shape<'a>, found: Vec<Vec<Shape<'a>>>| -> Vec<Vec<Shape<'a>>> {
            found.into_iter()
                .map(|mut rest| {
                    rest.insert(0, shape.clone());
                    rest
                })
                .collect()
        };
        let mut seen: Vec<Alt<'a>> = Vec::new();
        for (alt, _) in heads.iter().flatten() {
            if !seen.contains(alt) {
                seen.push(*alt);
            }
        }
        let Some(&first) = seen.first() else {
            // Nothing is asked of the column: drop it.
            return in_front(Shape::Any, self.missing(&catch_all(), rest_tys, cap));
        };
        let mut found = Vec::new();
        let Some(alternatives) = self.alternatives(first, ty.as_deref()) else {
            // A literal column.
            for &literal in &seen {
                if found.len() >= cap {
                    return found;
                }
                let sub = self.missing(&specialized(literal, 0), rest_tys, cap - found.len());
                found.extend(in_front(Shape::Is(literal, Vec::new()), sub));
            }
            if found.len() < cap {
                let sub = self.missing(&catch_all(), rest_tys, cap - found.len());
                found.extend(in_front(Shape::NoneOf(seen), sub));
            }
            return found;
        };
        for alt in alternatives {
            if found.len() >= cap {
                break;
            }
            let arity = self.arity(alt);
            if !seen.contains(&alt) {
                let sub = self.missing(&catch_all(), rest_tys, cap - found.len());
                found.extend(in_front(Shape::Is(alt, vec![Shape::Any; arity]), sub));
                continue;
            }
            if self.trusted(alt) {
                continue;
            }
            let mut sub_tys = self.field_types(alt, ty.as_deref());
            sub_tys.resize(arity, None);
            sub_tys.extend(rest_tys.iter().cloned());
            let sub = self.missing(&specialized(alt, arity), &sub_tys, cap - found.len());
            found.extend(sub.into_iter().map(|mut shapes| {
                let rest = shapes.split_off(arity);
                let mut row = vec![Shape::Is(alt, shapes)];
                row.extend(rest);
                row
            }));
        }
        found
    }

    /// The matrix's answer for `rows`, as the refinements a diagnostic's
    /// patterns are written from: what `uncovered` gives for a match within
    /// its budget, in the order the matrix finds values in — the first
    /// column's alternatives in declaration order, each with what is
    /// missing below and right of it.
    fn shapes(&self, rows: &[Vec<&'a Pattern>], col_tys: &[Option<Ty>], cap: usize) -> Vec<Refinement<'a>> {
        fn place<'a>(refinement: &mut Refinement<'a>, value: usize, shape: Shape<'a>) {
            match shape {
                Shape::Any => {}
                Shape::NoneOf(literals) => refinement.values[value].refuted = literals,
                Shape::Is(alt, fields) => {
                    let first = refinement.values.len();
                    let ids: Vec<usize> = (first..first + fields.len()).collect();
                    refinement.values.extend(
                        fields.iter().map(|_| Value { ty: None, solution: None, refuted: Vec::new() }),
                    );
                    refinement.values[value].solution = Some((alt, ids.clone()));
                    for (id, field) in ids.into_iter().zip(fields) {
                        place(refinement, id, field);
                    }
                }
            }
        }
        self.matrix(rows, col_tys, cap)
            .into_iter()
            .map(|shapes| {
                let mut refinement = Refinement {
                    values: shapes.iter()
                        .map(|_| Value { ty: None, solution: None, refuted: Vec::new() })
                        .collect(),
                };
                for (value, shape) in shapes.into_iter().enumerate() {
                    place(&mut refinement, value, shape);
                }
                refinement
            })
            .collect()
    }

    /// `missing` for the rows and column types as the checker holds them.
    fn matrix(&self, rows: &[Vec<&'a Pattern>], col_tys: &[Option<Ty>], cap: usize) -> Vec<Vec<Shape<'a>>> {
        let cells: Vec<Vec<Cell<'a>>> = rows.iter()
            .map(|row| row.iter().map(|p| Cell::P(p)).collect())
            .collect();
        let tys: Vec<Option<Rc<Ty>>> = col_tys.iter().map(|ty| ty.clone().map(Rc::new)).collect();
        self.missing(&cells, &tys, cap)
    }

    /// Does some value of the types `col_tys` match no row of `rows`?
    fn incomplete(&self, rows: &[Vec<&'a Pattern>], col_tys: &[Option<Ty>]) -> bool {
        !self.matrix(rows, col_tys, 1).is_empty()
    }

    /// The missing patterns of `rows` as a diagnostic lists them: GHC's
    /// list (`uncovered`, `witnesses`), or for a match past the budget of
    /// that computation the matrix's own. Empty exactly when the rows
    /// cover every value.
    fn listed(&self, rows: &[Vec<&'a Pattern>], col_tys: &[Option<Ty>]) -> Vec<String> {
        let roots: Vec<usize> = (0..col_tys.len()).collect();
        let cut = |mut shown: Vec<String>| {
            if shown.len() > WITNESS_CAP {
                shown.truncate(WITNESS_CAP);
                shown.push("...".to_string());
            }
            shown
        };
        if let Some(uncovered) = self.uncovered(rows, col_tys) {
            let listed = self.witnesses(uncovered, col_tys.len(), false);
            // (The two procedures answer one question; should the list
            // ever come out empty for a match the matrix finds incomplete,
            // the matrix's values are what is reported.)
            if !listed.is_empty() {
                return listed;
            }
        }
        cut(self.shapes(rows, col_tys, WITNESS_CAP + 1).iter().map(|r| self.render(r, &roots)).collect())
    }

    /// Up to `limit` refinements that each stand for one pattern to print,
    /// from one uncovered refinement — GHC's `generateInhabitingPatterns`.
    /// `pending` are the values still to be looked at, the scrutinees
    /// first. A value known to be a constructor is looked at through its
    /// fields. A value known not to be some constructors is split into one
    /// refinement per constructor it can still be, in declaration order,
    /// whose fields are then left as they are (one split per value, as
    /// GHC: `Just _`, not `Just Nothing` and `Just (Just _)`). A value
    /// nothing is known of, or known only not to be some literals, stays
    /// one refinement: it prints as `_` or as a named variable.
    fn inhabiting_patterns(
        &self,
        mut pending: Vec<usize>,
        limit: usize,
        refinement: Refinement<'a>,
        split_unknown: bool,
    ) -> Vec<Refinement<'a>> {
        if limit == 0 {
            return Vec::new();
        }
        if pending.is_empty() {
            return vec![refinement];
        }
        let value = pending.remove(0);
        let known = &refinement.values[value];
        if let Some((_, fields)) = &known.solution {
            let mut next = fields.clone();
            next.extend(pending);
            return self.inhabiting_patterns(next, limit, refinement, false);
        }
        let alternatives = match known.refuted.first() {
            Some(Alt::Lit(_)) => None,
            Some(&alt) => self.alternatives(alt, known.ty.as_deref()),
            // Only the scrutinee of a case without alternatives is split
            // with nothing known of it (GHC's `CaseSplitTopLevel`).
            None if split_unknown => known.ty.as_deref().and_then(|ty| self.alternatives_of_type(ty)),
            None => None,
        };
        let Some(alternatives) = alternatives else {
            return self.inhabiting_patterns(pending, limit, refinement, false);
        };
        let mut patterns = Vec::new();
        for alt in alternatives {
            if patterns.len() >= limit {
                break;
            }
            if refinement.values[value].refuted.contains(&alt) {
                continue;
            }
            if let Some(split) = self.matched(refinement.clone(), value, alt) {
                patterns.extend(self.inhabiting_patterns(
                    pending.clone(), limit - patterns.len(), split, false,
                ));
            }
        }
        patterns
    }

    /// The missing patterns of `uncovered` as a diagnostic lists them:
    /// GHC's first `WITNESS_CAP` patterns, each as GHC writes it, and
    /// `...` behind them when there are more. GHC puts each on a line of
    /// its own; the diagnostics here are one line, and the callers join
    /// the entries with `, `.
    fn witnesses(&self, uncovered: Vec<Refinement<'a>>, scrutinees: usize, split_unknown: bool) -> Vec<String> {
        let roots: Vec<usize> = (0..scrutinees).collect();
        let mut patterns: Vec<Refinement<'a>> = Vec::new();
        for refinement in uncovered {
            // One more than is shown tells whether the list is cut.
            let room = WITNESS_CAP + 1 - patterns.len();
            if room == 0 {
                break;
            }
            patterns.extend(self.inhabiting_patterns(roots.clone(), room, refinement, split_unknown));
        }
        let cut = patterns.len() > WITNESS_CAP;
        let mut shown: Vec<String> = patterns.iter()
            .take(WITNESS_CAP)
            .map(|pattern| self.render(pattern, &roots))
            .collect();
        if cut {
            shown.push("...".to_string());
        }
        shown
    }

    /// One missing pattern as GHC prints it (`pprUncovered`): the
    /// scrutinees' patterns separated by spaces — a single one as it
    /// stands, several each in the form of an argument —, and behind them
    /// what the named variables are not: `Rect _ p _ where p is not one of
    /// {0}`. GHC puts the `where` lines of two variables below each other;
    /// here they follow each other, separated by `, `.
    fn render(&self, refinement: &Refinement<'a>, roots: &[usize]) -> String {
        let outer = if roots.len() == 1 { Prec::Top } else { Prec::App };
        let mut named: Vec<usize> = Vec::new();
        let mut text = roots.iter()
            .map(|&root| self.render_value(refinement, root, outer, &mut named))
            .collect::<Vec<_>>()
            .join(" ");
        for (i, &value) in named.iter().enumerate() {
            let refuted = &refinement.values[value].refuted;
            // GHC lists three of what a variable is not and ends a longer
            // list with an ellipsis (`pprRefutableShapes`).
            let mut listed: Vec<String> = refuted.iter().take(3).map(|alt| self.alt_name(*alt)).collect();
            if refuted.len() > 3 {
                listed.push("...".to_string());
            }
            text.push_str(if i == 0 { " where " } else { ", " });
            text.push_str(&format!("{} is not one of {{{}}}", variable_name(i), listed.join(", ")));
        }
        text
    }

    /// The pattern of one value at precedence `prec` (GHC's `pprPmVar`).
    /// `named` collects the values printed as a variable, in the order
    /// they are first printed: the position is the variable's name.
    fn render_value(
        &self,
        refinement: &Refinement<'a>,
        value: usize,
        prec: Prec,
        named: &mut Vec<usize>,
    ) -> String {
        let known = &refinement.values[value];
        let Some((alt, fields)) = &known.solution else {
            if known.refuted.is_empty() {
                return "_".to_string();
            }
            let index = named.iter().position(|v| *v == value).unwrap_or_else(|| {
                named.push(value);
                named.len() - 1
            });
            return variable_name(index);
        };
        let field = |value: usize, prec: Prec, named: &mut Vec<usize>| {
            self.render_value(refinement, value, prec, named)
        };
        match *alt {
            Alt::Lit(_) | Alt::Bool(_) | Alt::Unit => self.alt_name(*alt),
            // `(a, b)`: the components in the form of arguments, which
            // puts an application in parentheses of its own — GHC writes
            // `(True, (Just _))`.
            Alt::Tuple(_) => {
                let components: Vec<String> = fields.iter().map(|&f| field(f, Prec::App, named)).collect();
                format!("({})", components.join(", "))
            }
            // A list, as far as its spine is known (GHC's `pmExprAsList`):
            // closed by `[]` it is written in brackets, `[_, _]`; open, as
            // its known elements and the rest joined by colons without
            // spaces and in parentheses, `(_:_:_)`. Elements are in the
            // form of arguments either way.
            Alt::Con(":" | "[]") => {
                let mut elements = Vec::new();
                let mut rest = value;
                let closed = loop {
                    match &refinement.values[rest].solution {
                        Some((Alt::Con(":"), cell)) if cell.len() == 2 => {
                            elements.push(field(cell[0], Prec::App, named));
                            rest = cell[1];
                        }
                        Some((Alt::Con("[]"), _)) => break true,
                        _ => break false,
                    }
                };
                if closed {
                    format!("[{}]", elements.join(", "))
                } else {
                    elements.push(field(rest, Prec::App, named));
                    format!("({})", elements.join(":"))
                }
            }
            Alt::Con(key) => {
                let name = self.alt_name(*alt);
                let infix = self.checker.constructors.get(key).is_some_and(|info| info.infix);
                if infix && let [left, right] = fields.as_slice() {
                    // A constructor DECLARED between its two fields is
                    // written between them, a name without the backticks
                    // of its declaration (GHC prints the bare name: `_
                    // Pair _`). The operands are in the form of an
                    // operand, which GHC makes no tighter than the
                    // operator itself: `Just _ :-: _`, and no parentheses
                    // around an operand that is an infix pattern again.
                    let text = format!(
                        "{} {} {}",
                        field(*left, Prec::Op, named), name, field(*right, Prec::Op, named),
                    );
                    if prec > Prec::Op { format!("({text})") } else { text }
                } else if fields.is_empty() {
                    name
                } else {
                    // Records too: GHC prints every constructor pattern
                    // positionally, and an operator declared in front of
                    // its fields bare, `:+: _ _`.
                    let mut text = name;
                    for &f in fields {
                        text.push(' ');
                        text.push_str(&field(f, Prec::App, named));
                    }
                    if prec > Prec::Op { format!("({text})") } else { text }
                }
            }
        }
    }

    /// How an alternative without fields is written: a constructor by the
    /// name the program knows it by, a literal as GHC prints one.
    fn alt_name(&self, alt: Alt<'a>) -> String {
        match alt {
            Alt::Con(key) => self.checker.source_name(key).to_string(),
            Alt::Tuple(n) => format!("({})", ",".repeat(n.saturating_sub(1))),
            Alt::Unit => "()".to_string(),
            Alt::Bool(b) => if b { "True" } else { "False" }.to_string(),
            Alt::Lit(literal) => literal_text(literal),
        }
    }
}

/// A cell of the coverage matrix: a pattern of the program, or the
/// wildcard that stands for a field of a constructor in a row that has a
/// catch-all where another row names the constructor.
#[derive(Clone, Copy)]
enum Cell<'a> {
    P(&'a Pattern),
    Wild,
}

/// One value of a row the matrix found missing.
#[derive(Clone)]
enum Shape<'a> {
    /// Any value at all.
    Any,
    /// The alternative over these fields.
    Is(Alt<'a>, Vec<Shape<'a>>),
    /// A value that is none of the literals its column lists.
    NoneOf(Vec<Alt<'a>>),
}

/// The precedence a missing pattern is printed at, GHC's `PprPrec` as far
/// as `pprUncovered` uses it: the whole of a diagnostic's entry, an
/// operand of an infix constructor (GHC's `funPrec`, which equals its
/// `opPrec`), an argument.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Prec {
    Top,
    Op,
    App,
}

/// The name of the `index`th variable of a missing pattern that needs one:
/// GHC's `p`, `q`, `r`, `s`, `t`, then `t0`, `t1`, …
fn variable_name(index: usize) -> String {
    match ["p", "q", "r", "s", "t"].get(index) {
        Some(name) => name.to_string(),
        None => format!("t{}", index - 5),
    }
}

/// Bind the type variables of `declared`, a constructor's result type as
/// declared, to what `actual`, the type of a value it builds, has in their
/// place. One-way and best-effort: where the two do not line up nothing is
/// bound, and whether the constructor can build the value at all is
/// `gadt_reachable`'s question, not this one's.
fn bind_type_vars(declared: &Ty, actual: &Ty, bound: &mut HashMap<TyVar, Ty>) {
    match (declared, actual) {
        (Ty::Var(v), _) => {
            bound.entry(v.clone()).or_insert_with(|| actual.clone());
        }
        (Ty::App(f1, a1), Ty::App(f2, a2)) => {
            bind_type_vars(f1, f2, bound);
            bind_type_vars(a1, a2, bound);
        }
        (Ty::List(x), Ty::List(y)) | (Ty::IO(x), Ty::IO(y)) | (Ty::LuaIO(_, x), Ty::LuaIO(_, y)) =>
            bind_type_vars(x, y, bound),
        (Ty::Tuple(xs), Ty::Tuple(ys)) if xs.len() == ys.len() => {
            for (x, y) in xs.iter().zip(ys) {
                bind_type_vars(x, y, bound);
            }
        }
        (Ty::Arrow(x1, y1, _), Ty::Arrow(x2, y2, _)) => {
            bind_type_vars(x1, x2, bound);
            bind_type_vars(y1, y2, bound);
        }
        _ => {}
    }
}

/// Literal identity for coverage: two literal patterns cover the same
/// values iff they are the same literal. (An i64-range integer is never
/// spelled as a `BigInteger` — the parser only falls back past i64 — so
/// the cross-variant case cannot alias.)
fn same_literal(a: &Literal, b: &Literal) -> bool {
    match (a, b) {
        (Literal::Integer(x), Literal::Integer(y)) => x == y,
        (Literal::BigInteger(x), Literal::BigInteger(y)) => x == y,
        (Literal::Number(x), Literal::Number(y)) => x == y,
        (Literal::Str(x), Literal::Str(y)) => x == y,
        (Literal::Bool(x), Literal::Bool(y)) => x == y,
        (Literal::Unit, Literal::Unit) => true,
        _ => false,
    }
}

/// A literal as GHC prints it in a missing pattern: an integer in decimal
/// with its sign and no parentheses (`Just -1`), a string as `show` writes
/// it. GHC repeats a fractional literal as the source spelled it; the
/// spelling is not kept here, so it is written as `show` writes the value
/// (`2.0`, `1.0e-2`), which is the same text for a literal spelled that
/// way.
fn literal_text(literal: &Literal) -> String {
    match literal {
        Literal::Integer(n) => n.to_string(),
        Literal::BigInteger(digits) => digits.clone(),
        Literal::Number(x) => shown_double(*x),
        Literal::Str(bytes) => shown_string(bytes),
        Literal::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        Literal::Unit => "()".to_string(),
    }
}

/// `show` of a `Double` (Haskell 2010 §6.4.3 `showFloat`): digits with a
/// decimal point for a magnitude from 0.1 up to but not including 10^7,
/// and `d.ddde<n>` outside it — the shortest digits that read back as the
/// value either way.
fn shown_double(x: f64) -> String {
    if x == 0.0 || (0.1..1.0e7).contains(&x.abs()) {
        let text = format!("{x}");
        if text.contains('.') { text } else { format!("{text}.0") }
    } else {
        let text = format!("{x:e}");
        let (mantissa, exponent) = text.split_once('e').expect("an exponent");
        let mantissa = if mantissa.contains('.') { mantissa.to_string() } else { format!("{mantissa}.0") };
        format!("{mantissa}e{exponent}")
    }
}

/// `show` of a string (Haskell 2010 §6.1.2 `showLitChar`): printable ASCII
/// as it is, a control character by its letter escape or its ASCII name
/// (`\n`, `\SOH`, `\DEL`), any other byte by its decimal number. Two
/// escapes would read on into what follows and are closed by `\&`: a
/// number before a digit, and `\SO` before an `H`.
fn shown_string(bytes: &[u8]) -> String {
    const NAMES: [&str; 32] = [
        "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "a", "b", "t", "n", "v", "f", "r", "SO", "SI",
        "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS",
        "RS", "US",
    ];
    let mut text = String::from("\"");
    for (i, &b) in bytes.iter().enumerate() {
        let next = bytes.get(i + 1).copied();
        match b {
            b'"' => text.push_str("\\\""),
            b'\\' => text.push_str("\\\\"),
            0x20..=0x7e => text.push(b as char),
            0x00..=0x1f => {
                text.push('\\');
                text.push_str(NAMES[b as usize]);
                if b == 0x0e && next == Some(b'H') {
                    text.push_str("\\&");
                }
            }
            0x7f => text.push_str("\\DEL"),
            _ => {
                text.push_str(&format!("\\{b}"));
                if next.is_some_and(|n| n.is_ascii_digit()) {
                    text.push_str("\\&");
                }
            }
        }
    }
    text.push('"');
    text
}

/// Does this pattern (recursively) contain a literal of an open domain
/// (non-Bool, non-Unit)? The cheap gate for the warning
/// posture: without one, the warning pass cannot differ from the rejecting
/// pass, so it is skipped.
fn has_open_literal(p: &Pattern) -> bool {
    match p {
        Pattern::LitPat(Literal::Bool(_) | Literal::Unit) => false,
        Pattern::LitPat(_) => true,
        Pattern::Paren(inner)
        | Pattern::As(_, inner)
        | Pattern::Bang(inner)
        | Pattern::Spanned(_, inner) => has_open_literal(inner),
        Pattern::Lazy { .. } => unreachable!("the parser lowers every lazy pattern"),
        Pattern::OpChain(_) => unreachable!("{}", crate::fixity::UNGROUPED),
        Pattern::Constructor { args, .. } => args.iter().any(has_open_literal),
        Pattern::Record { fields, .. } => fields.iter().any(|(_, p)| has_open_literal(p)),
        Pattern::Tuple(ps) => ps.iter().any(has_open_literal),
        Pattern::Var(_) | Pattern::Wildcard | Pattern::Lowered { .. } => false,
    }
}

/// The rows of the match the program WROTE, given the rows the checker
/// holds — the patterns of a function's equations, or of a case's
/// alternatives, one slice each. A row the parser's match lowering wrote
/// over fresh variables (`Pattern::Lowered`) is replaced by the rows it
/// stands for; every other row is its own. This is what the rejecting and
/// the warning question are asked of: a match is incomplete when the
/// program's rows leave a value out, whatever the lowering turned them
/// into.
///
/// Guards are not part of a row. Every row counts as covering what its
/// patterns match, whether it has a boolean guard, a pattern guard or
/// none: a guard chain's fall-off is taken for the author's deliberate
/// bottom (CAVEATS, "Non-exhaustive patterns are rejected at compile
/// time"), where GHC's checker also names the values a guard may refuse.
pub(super) fn written_rows<'p>(rows: impl IntoIterator<Item = &'p [Pattern]>) -> Vec<Vec<&'p Pattern>> {
    let mut written = Vec::new();
    for row in rows {
        let columns: Option<Vec<&'p [Pattern]>> = row.iter()
            .map(|p| match p {
                Pattern::Lowered { written, .. } => Some(written.as_slice()),
                _ => None,
            })
            .collect();
        match columns {
            Some(columns) if !columns.is_empty() => {
                for i in 0..columns[0].len() {
                    written.push(columns.iter().map(|column| &column[i]).collect());
                }
            }
            _ => written.push(row.iter().collect()),
        }
    }
    written
}

impl Checker {
    /// The patterns a match that is a compile error leaves out, as the
    /// diagnostic lists them; empty when the match is complete or its
    /// completeness cannot be decided. `col_tys` are the scrutinees' types
    /// where known: GADT constructors that cannot build a value of them
    /// are not asked for.
    ///
    /// WHETHER the match is an error is `Posture::Reject`'s answer. WHAT
    /// the error lists is everything no row matches, the list GHC prints
    /// for the match: with a literal column that is `Posture::Warn`'s
    /// answer, which also names the values the literals leave (`f (Just 1)
    /// = …` is rejected for `Nothing` and lists `Nothing, Just p where p
    /// is not one of {1}`). It holds every value the rejecting answer
    /// holds, so it is never empty for a rejected match.
    pub(super) fn missing_patterns(&self, rows: &[Vec<&Pattern>], col_tys: &[Option<Ty>]) -> Vec<String> {
        let rejecting = Matcher::new(self, Posture::Reject);
        if !rejecting.incomplete(rows, col_tys) {
            return Vec::new();
        }
        if rows.iter().flatten().any(|p| has_open_literal(p)) {
            Matcher::new(self, Posture::Warn).listed(rows, col_tys)
        } else {
            rejecting.listed(rows, col_tys)
        }
    }

    /// The values of literal columns nothing matches (`Posture::Warn`), as
    /// the warning lists them. Run only when `missing_patterns` found
    /// nothing: the result is a warning (GHC's default is silent here;
    /// -Wincomplete-patterns reports the same gap), never an error,
    /// because completeness over an infinite domain is undecidable and the
    /// fall-off may be the author's deliberate bottom. Nothing is computed
    /// for a match without such a literal — the two postures cannot differ
    /// there — nor inside the Prelude, whose warnings are never shown.
    fn literal_gaps(&self, rows: &[Vec<&Pattern>], col_tys: &[Option<Ty>]) -> Vec<String> {
        if self.checking_prelude || !rows.iter().flatten().any(|p| has_open_literal(p)) {
            return Vec::new();
        }
        let warning = Matcher::new(self, Posture::Warn);
        if !warning.incomplete(rows, col_tys) {
            return Vec::new();
        }
        warning.listed(rows, col_tys)
    }

    /// Is every value of the types `col_tys` matched by a row of `rows`
    /// (`Posture::Prove`)? The rows are taken as they stand: a variable of
    /// the parser's match lowering matches everything, which is what the
    /// lowered match does.
    pub(super) fn proven_total(&self, rows: &[Vec<&Pattern>], col_tys: &[Option<Ty>]) -> bool {
        !Matcher::new(self, Posture::Prove).incomplete(rows, col_tys)
    }

    /// Judge the match the program wrote as `rows` — the equations of a
    /// function or the alternatives of a case — and report what it leaves
    /// out: an error naming the missing patterns when the match can be
    /// rejected, or else the warning for literal columns without a
    /// catch-all. `what` names the match in the message (`'f'`, `case
    /// expression in 'f'`), `ctx` is the diagnostic's context line.
    /// Returns whether the match was rejected.
    pub(super) fn report_coverage(
        &mut self,
        what: &str,
        ctx: String,
        rows: &[Vec<&Pattern>],
        col_tys: &[Option<Ty>],
        span: Option<Span>,
    ) -> bool {
        let missing = self.missing_patterns(rows, col_tys);
        if !missing.is_empty() {
            self.report_missing_patterns(what, ctx, &missing, span);
            return true;
        }
        let open = self.literal_gaps(rows, col_tys);
        if !open.is_empty() {
            // The warning says where the literals stand in words of its
            // own: "'f'" for a function, "the case expression in 'f'".
            let where_ = if what.starts_with('\'') { what.to_string() } else { format!("the {what}") };
            self.push_warning_span(
                DiagnosticKind::Other(format!(
                    "literal patterns in {} have no catch-all: nothing matches {}",
                    where_, open.join(", "))),
                ctx,
                span,
                vec![
                    "a match on number or string literals can never be proven \
                     complete (the type has infinitely many values), so the \
                     unmatched values fail at runtime with 'Non-exhaustive \
                     patterns'. Add a final catch-all clause (a variable or '_' \
                     pattern) to cover them.".to_string(),
                    "GHC's default is silent here (-Wincomplete-patterns reports \
                     the same gap); mata-ll warns by default, matching its \
                     compile-time rejection of incomplete matches over \
                     enumerable types.".to_string(),
                ],
            );
        }
        false
    }

    /// The error for a match that leaves `missing` out.
    pub(super) fn report_missing_patterns(&mut self, what: &str, ctx: String, missing: &[String], span: Option<Span>) {
        let kind = DiagnosticKind::NonExhaustive(format!(
            "{}: missing patterns for {}", what, missing.join(", ")
        ));
        match span {
            Some(at) => self.push_error_span(kind, ctx, at),
            None => self.push_error_ctx(kind, ctx),
        }
    }

    /// What a case WITHOUT alternatives (`case v of {}`, GHC's EmptyCase)
    /// fails to match at scrutinee type `ty`: nothing exactly when `ty` is
    /// a data type none of whose constructors can build a value of it — a
    /// type declared without constructors (`data Void`), or a GADT index
    /// no constructor returns. Otherwise one pattern per constructor, in
    /// declaration order, or `_` for a type that is not a data type (a
    /// number, a string, a function, a type variable: any value at all).
    /// The scrutinee is evaluated before anything is matched, so the
    /// question is only about the type's OWN constructor set: a type whose
    /// constructors exist but can never be applied to defined arguments (a
    /// strict field or a newtype over an empty type) counts as inhabited
    /// here, where GHC's checker looks through the strictness (HASKDIFF,
    /// "Types without constructors").
    pub(super) fn empty_case_witnesses(&self, ty: &Ty) -> Vec<String> {
        // (No row, so the one refinement that knows nothing of the
        // scrutinee is what is uncovered; it is written with the
        // scrutinee split by the constructors of its type, GHC's
        // `CaseSplitTopLevel`.)
        let matcher = Matcher::new(self, Posture::Reject);
        let uncovered = matcher.uncovered(&[], &[Some(ty.clone())]).unwrap_or_default();
        matcher.witnesses(uncovered, 1, true)
    }

    /// Could a GADT constructor's result type and the scrutinee type be
    /// EQUAL under some instantiation of their variables?  The negation is
    /// apartness (the same notion the closed-type-family reduction uses):
    /// only a definitely-apart constructor may be dropped from the required
    /// set.  Skolems and variables are flexible — a rigid `b` in
    /// `f :: G b -> …` is chosen by the CALLER, so a `MkInt :: G Int`
    /// result is reachable — and a stuck type-family application could
    /// reduce to anything, so it too is never apart.  Concrete mismatches
    /// (`G Int` vs `MkBool :: G Bool`) are apart and stay excluded.
    /// Unrecognized shape pairs fall back to the old unification probe,
    /// which errs toward excluding (never toward a false missing-case
    /// error — NonExhaustive is a hard error).
    fn gadt_reachable(&self, con_result: &Ty, scrut: &Ty) -> bool {
        // A stuck family application on either side is a wildcard.
        let family_headed = |t: &Ty| {
            let mut head = t;
            while let Ty::App(f, _) = head {
                head = f.as_ref();
            }
            matches!(head, Ty::Con(n) if self.is_type_family(n))
        };
        if family_headed(con_result) || family_headed(scrut) {
            return true;
        }
        match (con_result, scrut) {
            (Ty::Forall(_, x), _) => self.gadt_reachable(x, scrut),
            (_, Ty::Forall(_, y)) => self.gadt_reachable(con_result, y),
            (Ty::Skolem(..), _) | (_, Ty::Skolem(..)) => true,
            (Ty::Var(_), _) | (_, Ty::Var(_)) => true,
            (Ty::Con(x), Ty::Con(y)) => x == y,
            (Ty::Promoted(x), Ty::Promoted(y)) => x == y,
            (Ty::Unit, Ty::Unit) => true,
            (Ty::App(f1, a1), Ty::App(f2, a2)) => {
                self.gadt_reachable(f1, f2) && self.gadt_reachable(a1, a2)
            }
            (Ty::List(x), Ty::List(y)) | (Ty::IO(x), Ty::IO(y)) => self.gadt_reachable(x, y),
            (Ty::LuaIO(_, x), Ty::LuaIO(_, y)) => self.gadt_reachable(x, y),
            (Ty::Tuple(xs), Ty::Tuple(ys)) if xs.len() == ys.len() => {
                xs.iter().zip(ys).all(|(x, y)| self.gadt_reachable(x, y))
            }
            (Ty::Arrow(x1, y1, _), Ty::Arrow(x2, y2, _)) => {
                self.gadt_reachable(x1, x2) && self.gadt_reachable(y1, y2)
            }
            _ => self.unify(con_result, scrut).is_ok(),
        }
    }
}

/// The head of a type application: `T` of `T a b`, the type itself when it
/// is no application.
pub(super) fn type_head(ty: &Ty) -> &Ty {
    let mut head = ty;
    while let Ty::App(f, _) = head {
        head = f.as_ref();
    }
    head
}
