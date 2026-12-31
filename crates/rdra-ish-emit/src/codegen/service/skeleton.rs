//! The hand-written files of the service layer as they are first written
//! (docs/design/codegen-skeletons.md): one per store, one per action with open values, and
//! `db`, which holds the transaction. `codegen --code` writes the ones that are missing and
//! changes none, so each holds only what its owner fills in. A function nobody has written yet
//! fails as the unimplemented port does, which `check --code` counts.

mod database;
mod memory;
mod reylo;
mod sqlc;
mod sqlx;
mod statements;
mod value_tests;

pub(super) use statements::test_table;

use std::collections::{BTreeMap, BTreeSet};

pub use self::sqlc::TYPES as SQLC_TYPES;
pub use self::sqlx::SQL_HEADER;
pub use self::value_tests::{cases, Case};

use super::super::go;
use super::super::ir::DomainModel;
use super::super::{one_line, rust as rs, snake, string_literal, ts, Lang};
use super::reads_check::Called;
use super::{name, ActionPlan, EntityStore, Member, Service};
use crate::sql::{DeclaredRead, Dialect, StoreTables, TypedQuery, Wire};

/// The first line of a skeleton, before what it is for.
pub const HEADER: &str = "Written once by rdra-ish codegen for ";

const TEST_ABOUT: &str = "the test of the values of ";

/// Whether `about` is what a test of a values function is for.
pub fn is_value_test(about: &str) -> bool {
    about.starts_with(TEST_ABOUT)
}

/// Where the skeletons are, as they name the generated code and each other.
#[derive(Clone, Debug, Default)]
pub struct SkeletonBinding {
    /// The generated code: an import specifier (TypeScript), `crate::domain` (Rust), or an
    /// import path (Go).
    pub module: String,
    /// TypeScript: the module `db` imports, which has the harness too.
    pub harness: String,
    /// Go: the name in the generated package's `package` clause.
    pub package: String,
    /// Go: the package of the skeletons.
    pub own_package: String,
    /// Go: the import path of that package.
    pub own_module: String,
    /// `sqlx_checked`: the directory of the skeletons from that of the crate's Cargo.toml, as the
    /// macros of `sqlx` find a file.
    pub checked: Option<String>,
    /// Rust: the modules of the other code `codegen` writes in the directory, which `mod.rs`
    /// declares too.
    pub beside: BTreeSet<String>,
    pub stores: Stores,
    /// A test beside each values function, from the [`cases`] of the traces, by action.
    pub value_tests: Option<BTreeMap<String, Case>>,
}

/// What the stores are over.
#[derive(Clone, Debug, Default)]
pub enum Stores {
    /// A database library of the project's: a file per store, to fill in.
    #[default]
    ByHand,
    /// Generated, over the memory of the process.
    Memory,
    /// Generated, over the tables `export --kind sql` writes.
    Database(StoreTables),
    /// Generated, over the same tables by `sqlx`, a file per statement, with a function for each
    /// read, whose statements are of [`Wire::Sqlx`]. Rust only.
    Sqlx(StoreTables, Vec<DeclaredRead>),
    /// Generated, over the same tables by `sqlc`, with a function for each read, whose statements
    /// are of [`Wire::Sqlc`]. Go only.
    Sqlc(StoreTables, Vec<DeclaredRead>),
    /// Generated, over the same tables by `reylo`, a file per statement, with a function for each
    /// read, whose statements are of [`Wire::Reylo`]. TypeScript only.
    Reylo(StoreTables, Vec<DeclaredRead>),
}

/// One file of the skeletons' directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skeleton {
    /// The file's path in the directory, `order_store.rs`.
    pub file: String,
    /// The model name it is about, as a diagnostic names it: `Order`, `Pay1`, `Db`.
    pub subject: String,
    /// What it is for: `the store of Order`.
    pub about: String,
    pub text: String,
    /// Written again on every run (Rust's `mod.rs`), not once.
    pub generated: bool,
    /// A values function: what a use case writes where the model leaves it open. The
    /// conformance traces hold those values themselves, so no run calls it.
    pub values: bool,
}

/// Every statement the generated stores of `domain` run, and the `CREATE TABLE`s of their own
/// tables, which the schema of `export --kind sql` does not hold.
pub fn store_queries(
    domain: &DomainModel,
    tables: &StoreTables,
    wire: Wire,
) -> (Vec<String>, Vec<TypedQuery>) {
    let Some(service) = super::service(domain) else {
        return (Vec::new(), Vec::new());
    };
    statements::queries(domain, tables, &service, wire)
}

/// What a skeleton holds until its function is written, by language.
pub fn unwritten_mark(lang: Lang) -> &'static str {
    match lang {
        Lang::TypeScript => "unwritten(",
        Lang::Rust => "unimplemented!(\"rdra-ish unimplemented port\")",
        Lang::Go => ".ErrUnimplemented",
    }
}

/// The skeletons of `domain`: none for a model with no contract to run.
pub fn skeletons(lang: Lang, domain: &DomainModel, binding: &SkeletonBinding) -> Vec<Skeleton> {
    let Some(service) = super::service(domain) else {
        return Vec::new();
    };
    let mut files = Files {
        lang,
        taken: BTreeSet::new(),
        out: Vec::new(),
    };
    let printer: &dyn Printer = match lang {
        Lang::TypeScript => &TypeScript { domain, binding },
        Lang::Rust => &Rust { domain, binding },
        Lang::Go => &Go { domain, binding },
    };
    // The stores first: `db` names their modules.
    let db = files.claim("db");
    let about = "the database".to_string();
    let harness = service.port.harness;
    let mut reads = None;
    let (generated, text) = match &binding.stores {
        Stores::ByHand => {
            let stores = by_hand(&mut files, printer, domain, &service);
            (None, printer.db(&stores, harness, &about))
        }
        Stores::Memory => (
            Some(printer.memory_stores(&service)),
            printer.memory_database(harness, &about),
        ),
        Stores::Database(tables) => (
            Some(printer.database_stores(&service, tables)),
            printer.database(tables.dialect, harness, &about),
        ),
        Stores::Sqlx(tables, declared) => {
            let rust = Rust { domain, binding };
            let (stores, sql) = rust.sqlx_stores(&service, tables);
            files.out.extend(sql);
            if !declared.is_empty() {
                let (text, sql, _) = rust.sqlx_reads(&service, tables.dialect, declared);
                files.out.extend(sql);
                reads = Some(text);
            }
            (
                Some(stores),
                rust.sqlx_database(tables.dialect, harness, &about),
            )
        }
        Stores::Sqlc(tables, declared) => {
            let go = Go { domain, binding };
            let sqlc::Files {
                sources,
                stores,
                reads: read,
                database,
                ..
            } = go.sqlc(&service, tables, declared, &about);
            files.out.extend(sources);
            reads = read;
            (Some(stores), database)
        }
        Stores::Reylo(tables, declared) => {
            let ts = TypeScript { domain, binding };
            let (stores, sql) = ts.reylo_stores(&service, tables);
            files.out.extend(sql);
            if !declared.is_empty() {
                let (text, sql, _) = ts.reylo_reads(&service, tables.dialect, declared);
                files.out.extend(sql);
                reads = Some(text);
            }
            (
                Some(stores),
                ts.reylo_database(tables.dialect, harness, &about),
            )
        }
    };
    if let Some(text) = generated {
        let stem = files.claim("stores");
        files.push(&stem, "Stores", "the stores".to_string(), text);
        files.last().generated = true;
    }
    if let Some(text) = reads {
        let stem = files.claim("reads");
        files.push(&stem, "Reads", "the declared reads".to_string(), text);
        files.last().generated = true;
    }
    files.push(&db, "Db", about, text);
    let mut tests = Vec::new();
    for a in service.actions.iter().filter(|a| a.open() && !a.added()) {
        let stem = files.claim(&snake(&a.method.name));
        let about = format!("the values of {}", a.method.name);
        let text = printer.action(a, &about);
        files.push(&stem, &a.method.name, about, text);
        files.last().values = true;
        // The function of an action whose every value the store can give is complete as written.
        let complete = a.all_numbered() && a.more.is_empty();
        if let Some(cases) = binding.value_tests.as_ref().filter(|_| !complete) {
            let about = format!("{TEST_ABOUT}{}", a.method.name);
            let text = printer.value_test(a, &stem, cases.get(&a.method.action), &about);
            // No function's file has such a name, whatever use cases the model gets.
            let test = match lang {
                Lang::TypeScript | Lang::Rust => format!("{stem}.test"),
                Lang::Go => format!("{stem}_test"),
            };
            files.push(&test, &a.method.name, about, text);
            tests.push(stem);
        }
    }
    if lang == Lang::Rust {
        let stems: BTreeSet<&String> = files.taken.iter().chain(&binding.beside).collect();
        let mut text = String::from(
            "// Generated by rdra-ish codegen (experimental): the modules of the hand-written files.\n",
        );
        text.push_str("//! What the service writes by hand: its stores, and the values the model leaves open.\n\n");
        for stem in stems {
            text.push_str(&format!("pub mod {};\n", rs::ident(stem)));
        }
        for stem in tests {
            let mut module = format!("{stem}_test");
            while files.taken.contains(&module) || binding.beside.contains(&module) {
                module.push('s');
            }
            text.push_str(&format!(
                "\n#[cfg(test)]\n#[path = \"{stem}.test.rs\"]\nmod {module};\n"
            ));
        }
        files.out.push(Skeleton {
            file: "mod.rs".to_string(),
            subject: "mod".to_string(),
            about: "the modules".to_string(),
            text: text.trim_end().to_string(),
            generated: true,
            values: false,
        });
    }
    files.out
}

/// How each function of `reads.*` is called: none where nothing generates it.
pub(super) fn called<'b>(domain: &DomainModel, stores: &'b Stores) -> Option<ReadsCalled<'b>> {
    let service = super::service(domain)?;
    let binding = &SkeletonBinding::default();
    let (tables, declared, called) = match stores {
        Stores::ByHand | Stores::Memory | Stores::Database(_) => return None,
        Stores::Sqlx(tables, declared) => {
            let rust = Rust { domain, binding };
            let (_, _, called) = rust.sqlx_reads(&service, tables.dialect, declared);
            (tables, declared, called)
        }
        Stores::Sqlc(tables, declared) => {
            let go = Go { domain, binding };
            (
                tables,
                declared,
                go.sqlc(&service, tables, declared, "").called,
            )
        }
        Stores::Reylo(tables, declared) => {
            let ts = TypeScript { domain, binding };
            let (_, _, called) = ts.reylo_reads(&service, tables.dialect, declared);
            (tables, declared, called)
        }
    };
    (!declared.is_empty()).then_some((tables, declared, called))
}

/// The tables, the declared reads, and the function of each.
pub(super) type ReadsCalled<'b> = (&'b StoreTables, &'b [DeclaredRead], Vec<Called>);

/// The stores that are written by hand: each one's module with its entity, `None` for the run
/// marks' and events'.
fn by_hand<'s, 'd>(
    files: &mut Files,
    printer: &dyn Printer,
    domain: &DomainModel,
    service: &'s Service<'d>,
) -> Vec<(String, Option<&'s EntityStore<'d>>)> {
    let runs = (domain.keeps_runs()).then(|| files.claim("run_store"));
    let mut stores: Vec<(String, Option<&EntityStore<'_>>)> = Vec::new();
    for e in &service.entities {
        let stem = files.claim(&format!("{}_store", snake(&e.port.entity)));
        let about = format!("the store of {}", e.port.entity);
        let text = printer.store(e, &about);
        files.push(&stem, &e.port.entity, about, text);
        stores.push((stem, Some(e)));
    }
    if let Some(stem) = runs {
        let about = "the run marks and the events".to_string();
        let text = printer.runs(&about);
        files.push(&stem, "Runs", about, text);
        stores.push((stem, None));
    }
    stores
}

struct Files {
    lang: Lang,
    taken: BTreeSet<String>,
    out: Vec<Skeleton>,
}

impl Files {
    /// A file name without its extension that no other skeleton has and the language gives no
    /// meaning of its own.
    fn claim(&mut self, stem: &str) -> String {
        let mut stem = stem.to_string();
        // Go builds `x_test.go` and `x_windows.go` only at times; Rust has no `mod self`.
        let last = stem.rsplit('_').next().unwrap_or_default();
        let special = match self.lang {
            Lang::Go => stem.contains('_') && GO_SUFFIXES.contains(&last),
            Lang::Rust => ["mod", "self", "super", "crate", "lib", "main"].contains(&stem.as_str()),
            Lang::TypeScript => false,
        };
        if special {
            stem.push_str("_action");
        }
        while !self.taken.insert(stem.clone()) {
            stem.push_str("_action");
        }
        stem
    }

    fn push(&mut self, stem: &str, subject: &str, about: String, text: String) {
        let ext = match self.lang {
            Lang::TypeScript => "ts",
            Lang::Rust => "rs",
            Lang::Go => "go",
        };
        self.out.push(Skeleton {
            file: format!("{stem}.{ext}"),
            subject: subject.to_string(),
            about,
            text,
            generated: false,
            values: false,
        });
    }

    fn last(&mut self) -> &mut Skeleton {
        self.out.last_mut().expect("a file")
    }
}

/// The last parts of a Go file name that are a build constraint: `test`, and each GOOS and
/// GOARCH (`go tool dist list`, with those go/build still knows).
const GO_SUFFIXES: [&str; 45] = [
    "test",
    "aix",
    "android",
    "darwin",
    "dragonfly",
    "freebsd",
    "hurd",
    "illumos",
    "ios",
    "js",
    "linux",
    "nacl",
    "netbsd",
    "openbsd",
    "plan9",
    "solaris",
    "wasip1",
    "windows",
    "zos",
    "386",
    "amd64",
    "amd64p32",
    "arm",
    "armbe",
    "arm64",
    "arm64be",
    "loong64",
    "mips",
    "mipsle",
    "mips64",
    "mips64le",
    "mips64p32",
    "mips64p32le",
    "ppc",
    "ppc64",
    "ppc64le",
    "riscv",
    "riscv64",
    "s390",
    "s390x",
    "sparc",
    "sparc64",
    "wasm",
    "unix",
    "cgo",
];

/// One language's text of each file.
trait Printer {
    fn store(&self, e: &EntityStore<'_>, about: &str) -> String;
    fn runs(&self, about: &str) -> String;
    /// `stores`: each store's module with its entity, `None` for the run marks' and events'.
    fn db(
        &self,
        stores: &[(String, Option<&EntityStore<'_>>)],
        harness: bool,
        about: &str,
    ) -> String;
    fn action(&self, a: &ActionPlan<'_>, about: &str) -> String;
    /// The test of the function [`Self::action`] prints in the file `stem`, from `case`.
    fn value_test(
        &self,
        a: &ActionPlan<'_>,
        stem: &str,
        case: Option<&Case>,
        about: &str,
    ) -> String;
    /// The generated stores, over the memory of the process, and `db` over them, complete.
    fn memory_stores(&self, service: &Service<'_>) -> String;
    fn memory_database(&self, harness: bool, about: &str) -> String;
    /// The generated stores, over `tables`, and `db` over a driver of the dialect, complete.
    fn database_stores(&self, service: &Service<'_>, tables: &StoreTables) -> String;
    fn database(&self, dialect: Dialect, harness: bool, about: &str) -> String;
}

fn header(about: &str) -> String {
    format!("{HEADER}{about}: yours to edit, and never written again.")
}

/// What the function of `a` is for: `Pay "Pay for an order"`.
fn titled(a: &ActionPlan<'_>) -> String {
    format!(
        "{} {} (the action {})",
        a.method.usecase,
        string_literal(&one_line(&a.contract.label)).replace("*/", "* /"),
        a.method.action
    )
}

/// What the comment of the function for `a` says: its title, and the versions its caller passes.
fn described(a: &ActionPlan<'_>, spelled: fn(&str) -> String) -> Vec<String> {
    let mut lines = vec![titled(a)];
    lines.extend(super::seen_docs(a, spelled));
    lines
}

// ── Names of the generated code ──────────────────────────────────────────────

const OPEN: char = '\u{1}';
const CLOSE: char = '\u{2}';
const VAL_OPEN: char = '\u{3}';

/// `name`, a name of the generated code: [`resolve`] qualifies or imports it.
fn d(name: &str) -> String {
    format!("{OPEN}{name}{CLOSE}")
}

/// The name that [`d`] marked, if it did.
pub(super) fn unmarked(name: &str) -> Option<&str> {
    name.strip_prefix(OPEN)?.strip_suffix(CLOSE)
}

/// `name`, a value exported by the generated code (such as a companion with `parse`): imported
/// without `type` in TypeScript even when its name starts uppercase.
fn d_val(name: &str) -> String {
    format!("{VAL_OPEN}{name}{CLOSE}")
}

/// Those of `names`, the marked names of `body`, that the file has for something else: a name of its
/// own, of the language, or of what it imports in `siblings`.
fn taken(siblings: &str, body: &str, names: &BTreeSet<String>) -> BTreeSet<String> {
    let mut own = unmarked_words(body, false);
    own.extend(unmarked_words(siblings, true));
    let taken = names.iter().filter(|n| own.contains(n.as_str()));
    taken.cloned().collect()
}

/// The names of `text` outside comments, literals and the marked names: but for the end of a path,
/// unless `text` is of `imports`.
fn unmarked_words(text: &str, imports: bool) -> BTreeSet<&str> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut words = BTreeSet::new();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let to = |end: &str| {
            rest[1..]
                .find(end)
                .map_or(rest.len(), |n| 1 + n + end.len())
        };
        at += if rest.starts_with("//") {
            to("\n")
        } else if rest.starts_with("/*") {
            to("*/")
        } else if rest.starts_with("r#\"") {
            to("\"#")
        } else if matches!(c, '"' | '`') {
            let mut escaped = false;
            let end = rest[1..].find(|d: char| {
                let ends = d == c && !escaped;
                escaped = d == '\\' && !escaped;
                ends
            });
            end.map_or(rest.len(), |n| n + 2)
        } else if matches!(c, OPEN | VAL_OPEN) {
            to(&CLOSE.to_string())
        } else if word(c) {
            let len = rest.find(|c| !word(c)).unwrap_or(rest.len());
            if imports || !text[..at].ends_with("::") {
                words.insert(&rest[..len]);
            }
            len
        } else {
            c.len_utf8()
        };
    }
    words
}

/// The words of TypeScript's own in a type.
const TS_OWN: [&str; 2] = ["Promise", "Readonly"];

/// A type as a printer writes it, with each name of the generated code marked: every
/// capitalized word but the language's `own`.
fn typed(ty: &str, own: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = ty;
    while let Some(c) = rest.chars().next() {
        let len = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        if len == 0 {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let word = &rest[..len];
        let qualified = out.ends_with("::") || out.ends_with('.');
        out.push_str(&if c.is_uppercase() && !qualified && !own.contains(&word) {
            d(word)
        } else {
            word.to_string()
        });
        rest = &rest[len..];
    }
    out
}

/// `text` with each marked name printed as `prefix` and the name, and the names in order.
fn resolve(text: &str, prefix: &str) -> (String, BTreeSet<String>) {
    let (out, names, _) = resolve_marked(text, prefix);
    (out, names)
}

/// Like [`resolve`], also returning the subset of names marked as values via [`d_val`].
fn resolve_marked(text: &str, prefix: &str) -> (String, BTreeSet<String>, BTreeSet<String>) {
    let mut names = BTreeSet::new();
    let mut values = BTreeSet::new();
    let mut out = String::new();
    let mut rest = text;
    while let Some(pos) = rest.find([OPEN, VAL_OPEN]) {
        let is_val = rest.as_bytes()[pos] == VAL_OPEN as u8;
        out.push_str(&rest[..pos]);
        let after_open = &rest[pos + 1..];
        let (name, after) = after_open
            .split_once(CLOSE)
            .expect("a marked name is closed");
        out.push_str(prefix);
        out.push_str(name);
        names.insert(name.to_string());
        if is_val {
            values.insert(name.to_string());
        }
        rest = after;
    }
    out.push_str(rest);
    (out, names, values)
}

/// `{open}a, b{close}` on one line, or over 100 columns the names on lines of their own.
fn imported(open: &str, names: &[String], close: &str) -> String {
    let line = format!("{open}{}{close}\n", names.join(", "));
    if line.len() <= 100 {
        return line;
    }
    let names: String = names.iter().map(|n| format!("  {n},\n")).collect();
    format!("{}\n{names}{}\n", open.trim_end(), close.trim_start())
}

/// `use <module>::{names};`, filled to 100 columns as rustfmt fills it.
fn rs_use(module: &str, names: &[String]) -> String {
    if names.is_empty() {
        return String::new();
    }
    let line = format!("use {module}::{{{}}};\n", names.join(", "));
    // Two columns short of the width, which is where rustfmt breaks a list of names.
    if line.trim_end().len() <= 98 {
        return line;
    }
    let mut lines = vec![String::from("   ")];
    for (i, n) in names.iter().enumerate() {
        // The last name may fill the line.
        let width = if i + 1 == names.len() { 100 } else { 99 };
        let last = lines.last_mut().expect("starts with one");
        if last.len() + n.len() + 2 > width {
            lines.push(format!("    {n},"));
        } else {
            last.push_str(&format!(" {n},"));
        }
    }
    format!("use {module}::{{\n{}\n}};\n", lines.join("\n"))
}

/// `names` and types of the values of `a`, one comment line each, and the lists of further rows,
/// as `(name, type, doc)`.
fn values(
    given: impl IntoIterator<Item = (String, String)>,
    more: &[(String, String, String)],
    a: &ActionPlan<'_>,
    indent: &str,
) -> String {
    let own = (given.into_iter().zip(super::value_docs(a)))
        .map(|((name, ty), line)| format!("{indent}// - {name}: {ty}. {line}\n"));
    let more = (more.iter()).map(|(name, ty, line)| format!("{indent}// - {name}: {ty}. {line}\n"));
    own.chain(more).collect()
}

/// Where the function that gives the values of `a` finds what it has to keep to. The comment there
/// is written again with the model, and this file is not.
fn rules(
    domain: &DomainModel,
    a: &ActionPlan<'_>,
    indent: &str,
    spelled: fn(&str) -> String,
) -> String {
    let execute = spelled(&name(domain, &format!("Execute{}", a.method.name)));
    format!("{indent}// This runs in the transaction, before the conditions are checked. The comment of {execute}\n{indent}// says what it must not do, and when it needs another isolation level.\n")
}

/// The lists of further rows `a` takes, as `(name, type, doc)`: the name as `member` spells it,
/// the type of a list of `T` as `list` does.
fn further(
    domain: &DomainModel,
    a: &ActionPlan<'_>,
    member: fn(&str) -> String,
    list: fn(&str) -> String,
    none: &str,
) -> Vec<(String, String, String)> {
    let service = super::service(domain).expect("a skeleton is of a service");
    (a.more.iter())
        .map(|m| {
            (
                member(&m.field(&service)),
                list(&m.ty(domain, &service)),
                format!("{} {none}", m.doc(&service)),
            )
        })
        .collect()
}

// ── TypeScript ───────────────────────────────────────────────────────────────

struct TypeScript<'a> {
    domain: &'a DomainModel,
    binding: &'a SkeletonBinding,
}

impl TypeScript<'_> {
    fn name(&self, base: &str) -> String {
        d(&name(self.domain, base))
    }

    /// `unwritten("<member>", <given>)`.
    fn unwritten(&self, member: &str, given: &[&str]) -> String {
        let given: String = given.iter().map(|g| format!(", {g}")).collect();
        format!(
            "{}({}{given})",
            d(&ts::fn_name(&name(self.domain, "Unwritten"))),
            string_literal(member)
        )
    }

    /// A file that is written on every run: `first` is its first line.
    fn generated_file(&self, first: &str, body: &str) -> String {
        self.generated_over(first, "", body)
    }

    /// [`Self::generated_file`] that imports `siblings` too.
    fn generated_over(&self, first: &str, siblings: &str, body: &str) -> String {
        let text = self.file(&self.binding.module, "", siblings, body);
        let (_, rest) = text.split_once('\n').expect("a first line");
        format!("// {first}\n{rest}")
    }

    /// `module`: the generated module it imports from.
    fn file(&self, module: &str, about: &str, siblings: &str, body: &str) -> String {
        let (_, names, values) = resolve_marked(body, "");
        let mut body = body.to_string();
        let taken = taken(siblings, &body, &names);
        // A name used as a value is a function, a constant, or an uppercase companion (`d_val`).
        let names: Vec<String> = (names.iter())
            .map(|n| {
                let ty = n.starts_with(char::is_uppercase) && !values.contains(n);
                let ty = if ty { "type " } else { "" };
                if !taken.contains(n) {
                    return format!("{ty}{n}");
                }
                let mut other = format!("{n}_");
                while names.contains(&other) {
                    other.push('_');
                }
                for marked in [d(n), d_val(n)] {
                    body = body.replace(&marked, &other);
                }
                format!("{ty}{n} as {other}")
            })
            .collect();
        let (body, _) = resolve(&body, "");
        let from = format!(" }} from {};", string_literal(module));
        format!(
            "// {}\n{}{siblings}\n{}",
            header(about),
            imported("import { ", &names, &from),
            body.trim_end()
        )
    }

    fn members(&self, function: &str, ty: &str, members: &[Member], line: &str) -> String {
        let bare = ty.trim_matches([OPEN, CLOSE]);
        let mut out =
            format!("/** {line} */\nexport const {function} = (tx: Tx): {ty}<DbError> => ({{\n");
        for m in members {
            let params: Vec<&str> = m.params.iter().map(|(n, _)| n.as_str()).collect();
            let given: Vec<&str> = std::iter::once("tx")
                .chain(params.iter().copied())
                .collect();
            out.push_str(&format!(
                "  // {}\n  {}: async ({}) => {},\n",
                m.doc,
                m.name,
                params.join(", "),
                self.unwritten(&format!("{bare}.{}", m.name), &given)
            ));
        }
        out.push_str("});\n");
        out
    }
}

/// The function that reads a row of type `ty`, `order_row_of`: with `_` appended where a helper
/// of the stores has the name in any language.
fn row_reader(ty: &str, case: impl Fn(&str) -> String, of: &str) -> String {
    const HELPERS: [&str; 9] = [
        "Event", "Flag", "Number", "Optional", "Place", "RunMark", "Step", "Text", "Texts",
    ];
    let read = format!("{}{of}", case(ty));
    let taken = |helper: &str| format!("{}{of}", case(helper)) == read;
    if HELPERS.iter().any(|h| taken(h)) {
        read + "_"
    } else {
        read
    }
}

/// The function that makes the store of an entity (`None`: of the run marks and events).
fn ts_store(e: Option<&EntityStore<'_>>) -> String {
    match e {
        // The store of an entity `Run` is not the one of the run marks.
        Some(e) if super::super::type_ident(&e.port.entity) == "Run" => "runStore_".to_string(),
        Some(e) => super::super::camel(&format!(
            "{}Store",
            super::super::type_ident(&e.port.entity)
        )),
        None => "runStore".to_string(),
    }
}

const TS_DB: &str = "import type { DbError, Tx } from \"./db.ts\";\n";

impl Printer for TypeScript<'_> {
    fn value_test(
        &self,
        a: &ActionPlan<'_>,
        stem: &str,
        case: Option<&Case>,
        about: &str,
    ) -> String {
        self.value_test(a, stem, case, about)
    }

    fn memory_stores(&self, service: &Service<'_>) -> String {
        self.memory_stores(service)
    }

    fn memory_database(&self, harness: bool, about: &str) -> String {
        self.memory_database(harness, about)
    }

    fn database_stores(&self, service: &Service<'_>, tables: &StoreTables) -> String {
        self.database_stores(service, tables)
    }

    fn database(&self, dialect: Dialect, harness: bool, about: &str) -> String {
        self.database(dialect, harness, about)
    }

    fn store(&self, e: &EntityStore<'_>, about: &str) -> String {
        let body = self.members(
            &ts_store(Some(e)),
            &d(&super::ts::store_name(self.domain, e)),
            &super::ts::store_members(e),
            &format!(
                "Reads and writes the {} rows in `tx`.{}",
                e.port.entity,
                super::hold_note(e, "`hold`")
            ),
        );
        self.file(&self.binding.module, about, TS_DB, &body)
    }

    fn runs(&self, about: &str) -> String {
        let body = self.members(
            &ts_store(None),
            &self.name("RunStore"),
            &super::ts::run_members(self.domain),
            "Keeps the run marks and the raised events in `tx`.",
        );
        self.file(&self.binding.module, about, TS_DB, &body)
    }

    fn db(
        &self,
        stores: &[(String, Option<&EntityStore<'_>>)],
        harness: bool,
        about: &str,
    ) -> String {
        let siblings: String = stores
            .iter()
            .map(|(stem, e)| format!("import {{ {} }} from \"./{stem}.ts\";\n", ts_store(*e)))
            .collect();
        let mut out = String::from(
            "/** A transaction of your database library. */\nexport type Tx = unknown;\n\n/** What your database library fails with. */\nexport type DbError = unknown;\n\n/** The stores of one transaction. */\n",
        );
        out.push_str(&format!(
            "export const stores = (tx: Tx): {}<DbError> => ({{\n",
            self.name("Stores")
        ));
        for (_, e) in stores {
            let member = e.map_or("runs".to_string(), |e| super::ts::member(&e.port.entity));
            out.push_str(&format!(
                "  {}: {}(tx),\n",
                ts::property(&member),
                ts_store(*e)
            ));
        }
        out.push_str(&format!(
            "}});\n\n/** The database of the service. */\nexport const openDb = (): {}<DbError> => ({{\n  // Begin a transaction, run `body(stores(tx))`, commit when its result is ok, and roll back when\n  // it is not or `body` rejects. Return its result. The comment of `{}` says which\n  // isolation level it needs.\n  transaction: async (body) => {},\n}});\n",
            self.name("Db"),
            name(self.domain, "Db"),
            self.unwritten("Db.transaction", &["stores", "body"])
        ));
        if harness {
            out.push_str(&format!(
                "\n/** A database the tests may empty. */\nexport const openTestDb = (): {}<DbError> => ({{\n  ...openDb(),\n  // Delete everything, and turn foreign key checks off: the tests store rows without parents.\n  reset: async () => {},\n}});\n\n/** What `check --code` drives along the model's traces. */\nexport type Port = {};\nexport const testPort = (): Port => {}(openTestDb());\n",
                self.name("TestDb"),
                self.unwritten("TestDb.reset", &[]),
                d("ConformancePort"),
                d(&ts::fn_name(&name(self.domain, "ServicePort")))
            ));
        }
        self.file(&self.binding.harness, about, &siblings, &out)
    }

    fn action(&self, a: &ActionPlan<'_>, about: &str) -> String {
        let m = a.method;
        let execute = d(&ts::fn_name(&name(
            self.domain,
            &format!("Execute{}", m.name),
        )));
        let mut params = format!("db: {}<DbError>", self.name("Db"));
        let mut pass = String::from("db");
        if let Some(c) = &a.contract.caller {
            params.push_str(&format!(", by: {}", typed(&c.name, &TS_OWN)));
            pass.push_str(", by");
        }
        let args = super::ts::call_args(a);
        if !args.is_empty() {
            params.push_str(&format!(
                ", args: {}",
                typed(&ts::args_type(&args), &TS_OWN)
            ));
            pass.push_str(", args");
        }
        let given = self.open_values(a, "    ") + &rules(self.domain, a, "    ", ts::fn_name);
        let written = if a.all_numbered() {
            // Complete as it is: nothing is left to the caller.
            format!("async () => {{\n    // Every value may be left out. An error of your own (add it to the return type) refuses the call.\n{given}    return {{ ok: true, value: {{}} }};\n  }}")
        } else {
            format!(
                "async (context, stores) => {{\n    // Return {{ ok: true, value: {{ .. }} }} with what the model leaves open, or an error of your own\n    // (add it to the return type) to refuse the call:\n{given}    return {};\n  }}",
                self.unwritten(&m.name, &["context", "stores"])
            )
        };
        let body = format!(
            "{}export function {}({params}): Promise<{}<{}, {}>> {{\n  return {execute}({pass}, {written});\n}}\n",
            ts::doc(&described(a, ts::local), ""),
            ts::fn_name(&m.name),
            d("Result"),
            d(&m.write),
            d(&a.contract.error)
        );
        self.file(
            &self.binding.module,
            about,
            "import type { DbError } from \"./db.ts\";\n",
            &body,
        )
    }
}

// ── Rust ─────────────────────────────────────────────────────────────────────

struct Rust<'a> {
    domain: &'a DomainModel,
    binding: &'a SkeletonBinding,
}

const RS_UNWRITTEN: &str = "unimplemented!(\"rdra-ish unimplemented port\")";

impl Rust<'_> {
    fn asynchronous(&self) -> bool {
        self.domain.port.as_ref().is_some_and(|p| p.asynchronous)
    }

    fn name(&self, base: &str) -> String {
        d(&name(self.domain, base))
    }

    /// A file that is written on every run: `first` is its first line, `about` its module's.
    fn generated_file(&self, first: &str, about: &str, uses: &str, body: &str) -> String {
        let text = self.file("", uses, body);
        let (_, rest) = text.split_once("\n\n").expect("a first line");
        format!("// {first}\n//! {about}\n\n{rest}")
    }

    fn file(&self, about: &str, siblings: &str, body: &str) -> String {
        let body = self.apart(siblings, body);
        let (body, names) = resolve(&body, "");
        // As rustfmt sorts them: `super` before `crate`, and functions before types.
        let mut names: Vec<String> = names.into_iter().collect();
        names.sort_by_key(|n| (n.starts_with(char::is_uppercase), n.clone()));
        let mut uses = format!("{siblings}{}", rs_use(&self.binding.module, &names));
        if !uses.is_empty() {
            uses.push('\n');
        }
        format!("//! {}\n\n{uses}{}", header(about), body.trim_end())
    }

    /// `body` with the whole path of each marked name that the file has for something else, such as
    /// the `Tx` of an entity beside the `Tx` of `db`, or a `Result` beside the prelude's.
    fn apart(&self, siblings: &str, body: &str) -> String {
        let (_, names) = resolve(body, "");
        let module = &self.binding.module;
        (taken(siblings, body, &names).iter()).fold(body.to_string(), |body, n| {
            body.replace(&d(n), &format!("{module}::{n}"))
        })
    }

    /// A type with the prelude's names short.
    fn typed(ty: &str) -> String {
        // A model may have a type of these names too: the prelude's keep apart from it.
        const PRELUDE: [(&str, &str, &str); 3] = [
            ("::std::vec::Vec", "\u{4}", "Vec"),
            (rs::OPTION, "\u{5}", "Option"),
            (rs::STRING, "\u{6}", "String"),
        ];
        let held = (PRELUDE.iter()).fold(ty.to_string(), |ty, (path, at, _)| ty.replace(path, at));
        (PRELUDE.iter()).fold(typed(&held, &[]), |ty, (_, at, short)| {
            ty.replace(at, short)
        })
    }

    fn members(&self, ty: &str, members: &[Member]) -> String {
        let fun = if self.asynchronous() {
            "async fn"
        } else {
            "fn"
        };
        let methods: Vec<String> = members
            .iter()
            .map(|m| {
                let params: Vec<String> = std::iter::once("&mut self".to_string())
                    .chain((m.params.iter()).map(|(n, ty)| format!("{n}: {}", Self::typed(ty))))
                    .collect();
                let head = rs_head(
                    &format!("    {fun} {}", m.name),
                    &params,
                    &format!("Result<{}, DbError>", Self::typed(&m.ok)),
                );
                let names: Vec<&str> = m.params.iter().map(|(n, _)| n.as_str()).collect();
                let unused = match names.as_slice() {
                    [] => String::new(),
                    [one] => format!("        let _ = {one};\n"),
                    more => format!("        let _ = ({});\n", more.join(", ")),
                };
                format!(
                    "{}{head}{unused}        {RS_UNWRITTEN}\n    }}\n",
                    rs::doc(std::slice::from_ref(&m.doc), "    ").replace("/// ", "// "),
                )
            })
            .collect();
        format!("impl {ty} for Tx {{\n{}}}\n", methods.join("\n"))
    }
}

/// The head of a function, `<fun>(<params>) -> <returns> {`, broken as rustfmt breaks it when it
/// is over 100 columns.
fn rs_head(fun: &str, params: &[String], returns: &str) -> String {
    let line = format!("{fun}({}) -> {returns} {{", params.join(", "));
    // The marks of the generated names are not columns.
    if line.replace([OPEN, CLOSE], "").len() <= 100 {
        return line + "\n";
    }
    let indent = &fun[..fun.len() - fun.trim_start().len()];
    let lines: String = (params.iter())
        .map(|p| format!("{indent}    {p},\n"))
        .collect();
    format!("{fun}(\n{lines}{indent}) -> {returns} {{\n")
}

const RS_DB: &str = "use super::db::{DbError, Tx};\n";

impl Printer for Rust<'_> {
    fn value_test(
        &self,
        a: &ActionPlan<'_>,
        stem: &str,
        case: Option<&Case>,
        about: &str,
    ) -> String {
        self.value_test(a, stem, case, about)
    }

    fn memory_stores(&self, service: &Service<'_>) -> String {
        self.memory_stores(service)
    }

    fn memory_database(&self, harness: bool, about: &str) -> String {
        self.memory_database(harness, about)
    }

    fn database_stores(&self, service: &Service<'_>, tables: &StoreTables) -> String {
        self.database_stores(service, tables)
    }

    fn database(&self, dialect: Dialect, harness: bool, about: &str) -> String {
        self.database(dialect, harness, about)
    }

    fn store(&self, e: &EntityStore<'_>, about: &str) -> String {
        let cx = super::rust::cx(self.domain).expect("a skeleton is of a service");
        let hold = super::hold_note(e, &format!("`{}`", super::rust::hold(e)));
        let note = match hold.is_empty() {
            true => String::new(),
            false => format!("//{hold}\n"),
        };
        let body = note + &self.members(&d(&cx.store_name(e)), &cx.store_members(e));
        self.file(about, RS_DB, &body)
    }

    fn runs(&self, about: &str) -> String {
        let cx = super::rust::cx(self.domain).expect("a skeleton is of a service");
        let body = self.members(&self.name("RunStore"), &cx.run_members());
        self.file(about, RS_DB, &body)
    }

    fn db(&self, _: &[(String, Option<&EntityStore<'_>>)], harness: bool, about: &str) -> String {
        let (fun, of, life, me) = if self.asynchronous() {
            ("async fn", "", "", "&self")
        } else {
            ("fn", "<'t>", "<'_>", "&mut self")
        };
        let own = if self.asynchronous() {
            "It owns its connection."
        } else {
            "Give it the lifetime `'t` of `Db::Tx` to borrow the connection."
        };
        let mut out = format!(
            "/// What your database library fails with.\npub type DbError = std::io::Error;\n\n/// A transaction of your database library. {own}\n///\n/// Dropping it rolls it back. Every store is implemented for it.\npub struct Tx;\n\nimpl {} for Tx {{\n    type Error = DbError;\n\n    {fun} commit(self) -> Result<(), DbError> {{\n        {RS_UNWRITTEN}\n    }}\n}}\n\n/// The database of the service.\npub struct Database;\n\nimpl {} for Database {{\n    type Tx{of} = Tx;\n\n    // The comment of `{db}` says which isolation level it needs.\n    {fun} begin({me}) -> Result<Self::Tx{life}, DbError> {{\n        {RS_UNWRITTEN}\n    }}\n}}\n",
            self.name("StoreTx"),
            self.name("Db"),
            db = name(self.domain, "Db")
        );
        if harness {
            out.push_str(&format!(
                "\n/// A database the tests may empty: make it one of its own when `Database` holds data to keep.\npub type TestDatabase = Database;\n\nimpl {} for TestDatabase {{\n    // Delete everything, and turn foreign key checks off: the tests store rows without parents.\n    {fun} reset({me}) {{\n        {RS_UNWRITTEN}\n    }}\n}}\n\n/// What `check --code` drives along the model's traces.\npub type Port = {port}<TestDatabase>;\n\n/// A port over an empty database.\npub fn test_port() -> Port {{\n    {port}(Database)\n}}\n",
                self.name("TestDb"),
                port = self.name("ServicePort")
            ));
        }
        self.file(about, "", &out)
    }

    fn action(&self, a: &ActionPlan<'_>, about: &str) -> String {
        let m = a.method;
        let cx = super::rust::cx(self.domain).expect("a skeleton is of a service");
        let execute = d(&snake(&name(self.domain, &format!("Execute{}", m.name))));
        let (ids, names) = cx.call_params(a);
        let (fun, reference, closure, wait) = if self.asynchronous() {
            ("async fn", "&", "async ", "\n    .await")
        } else {
            ("fn", "&mut ", "", "")
        };
        let db = if names.iter().any(|n| n == "db") {
            "db_"
        } else {
            "db"
        };
        let mut params = vec![format!("{db}: {reference}Database")];
        let mut pass = String::from(db);
        if let Some(c) = &a.contract.caller {
            params.push(format!("by: {}", d(&c.name)));
            pass.push_str(", by");
        }
        for (p, n) in ids.iter().zip(&names) {
            params.push(Self::typed(p));
            pass.push_str(&format!(", {n}"));
        }
        let error = d(&a.contract.error);
        // An argument a line where rustfmt breaks the call: from 60 columns of arguments, or over
        // 98 of the line.
        let bound = if a.all_numbered() { "_, _" } else { "cx, tx" };
        let given_to = format!("{pass}, {closure}|{bound}| {{");
        let call = format!("    {execute}({given_to}");
        let width = |s: &str| s.replace([OPEN, CLOSE], "").len();
        let broken = width(&given_to) >= 60 || width(&call) > 98;
        let (call, indent, end) = if broken {
            let args = pass.replace(", ", ",\n        ");
            (
                format!("    {execute}(\n        {args},\n        {closure}|{bound}| {{"),
                "            ",
                "        },\n    )",
            )
        } else {
            (call, "        ", "    })")
        };
        let values_ty = name(self.domain, &format!("{}Values", m.name));
        let more = further(
            self.domain,
            a,
            rs::ident,
            |ty| format!("Vec<{ty}>"),
            "`Vec::new()` for none.",
        );
        let given = self.open_values(a, indent) + &rules(self.domain, a, indent, snake);
        let written = if a.all_numbered() {
            // Complete as it is: nothing is left to the caller.
            let fields: String = (a.numbered.iter())
                .map(|n| format!("{indent}    {}: None,\n", rs::ident(n.input)))
                .chain((more.iter()).map(|(n, ..)| format!("{indent}    {n}: Vec::new(),\n")))
                .collect();
            format!(
                "{indent}// Every value may be left out. An error refuses the call.\n{given}{indent}Ok({} {{\n{fields}{indent}}})\n",
                d(&values_ty)
            )
        } else {
            format!("{indent}// Return Ok({values_ty} {{ .. }}) with what the model leaves open, or an error to refuse the call:\n{given}{indent}let _ = (cx, tx);\n{indent}{RS_UNWRITTEN}\n")
        };
        let body = format!(
            "{}///\n/// # Errors\n///\n/// The use case's, or your own: return any error that is `From<{}>`.\n{}{call}\n{written}{end}{wait}\n}}\n",
            rs::doc(&described(a, rs::ident), ""),
            a.contract.error,
            rs_head(
                &format!("pub {fun} {}", rs::fn_ident(&m.name)),
                &params,
                &format!("Result<{}, {error}>", d(&m.write)),
            ),
        );
        self.file(about, "use super::db::Database;\n", &body)
    }
}

// ── Go ───────────────────────────────────────────────────────────────────────

struct Go<'a> {
    domain: &'a DomainModel,
    binding: &'a SkeletonBinding,
}

impl Go<'_> {
    fn name(&self, base: &str) -> String {
        d(&name(self.domain, base))
    }

    fn unwritten(&self) -> String {
        d("ErrUnimplemented")
    }

    fn file(&self, about: &str, body: &str) -> String {
        self.file_with(&header(about), &["context"], body)
    }

    /// `first`: the first line; `std`: the packages of Go's own library it uses.
    fn file_with(&self, first: &str, std: &[&str], body: &str) -> String {
        self.file_over(first, std, &[], body)
    }

    /// `driver`: the import lines of a database library.
    fn file_over(&self, first: &str, std: &[&str], driver: &[&str], body: &str) -> String {
        let SkeletonBinding {
            module,
            package,
            own_package,
            own_module: _,
            harness: _,
            checked: _,
            beside: _,
            stores: _,
            value_tests: _,
        } = self.binding;
        let (body, _) = resolve(body, &format!("{package}."));
        let alias = if module.rsplit('/').next() == Some(package) {
            String::new()
        } else {
            format!("{package} ")
        };
        let mut std: String = std.iter().map(|p| format!("\t\"{p}\"\n")).collect();
        if !std.is_empty() {
            std.push('\n');
        }
        if !driver.is_empty() {
            std.push_str(&format!("{}\n\n", driver.join("\n")));
        }
        format!(
            "// {first}\n\npackage {own_package}\n\nimport (\n{std}{}\n{}",
            go::import_group([(module.as_str(), alias)]),
            body.trim_end()
        )
    }

    fn members(&self, ty: &str, members: &[Member], line: &str) -> String {
        let mut out = format!("// {ty} {line}\ntype {ty} struct{{ tx Tx }}\n");
        for m in members {
            let (declared, none) = match m.ok.as_str() {
                "" => (String::new(), ""),
                "bool" => (String::new(), "false, "),
                ok if ok.starts_with(['*', '[']) => (String::new(), "nil, "),
                id => (format!("\tvar none {}\n", typed(id, &[])), "none, "),
            };
            out.push_str(&format!(
                "\n{}func (s {ty}) {}{} {{\n{declared}\treturn {none}{}\n}}\n",
                go::comment(&format!("{} {}", m.name, m.doc), ""),
                m.name,
                typed(&super::go::signature(m), &[]),
                self.unwritten()
            ));
        }
        out
    }
}

/// The store type of an entity (`None`: of the run marks and events).
fn go_store(e: Option<&EntityStore<'_>>) -> String {
    ts_store(e)
}

/// The names `db.go` declares, which no action's function may take.
const GO_DB: [&str; 8] = [
    "Tx",
    "Database",
    "TestDatabase",
    "Port",
    "NewTestPort",
    "NewDatabase",
    "Open",
    "StoreTables",
];

impl Printer for Go<'_> {
    fn value_test(
        &self,
        a: &ActionPlan<'_>,
        _stem: &str,
        case: Option<&Case>,
        about: &str,
    ) -> String {
        self.value_test(a, case, about)
    }

    fn memory_stores(&self, service: &Service<'_>) -> String {
        self.memory_stores(service)
    }

    fn memory_database(&self, harness: bool, about: &str) -> String {
        self.memory_database(harness, about)
    }

    fn database_stores(&self, service: &Service<'_>, tables: &StoreTables) -> String {
        self.database_stores(service, tables)
    }

    fn database(&self, dialect: Dialect, harness: bool, about: &str) -> String {
        self.database(dialect, harness, about)
    }

    fn store(&self, e: &EntityStore<'_>, about: &str) -> String {
        let cx = super::go::cx(self.domain).expect("a skeleton is of a service");
        let line = format!(
            "reads and writes the {} rows in tx.{}",
            e.port.entity,
            super::hold_note(e, "Hold")
        );
        self.file(
            about,
            &self.members(&go_store(Some(e)), &cx.store_members(e), &line),
        )
    }

    fn runs(&self, about: &str) -> String {
        let cx = super::go::cx(self.domain).expect("a skeleton is of a service");
        let line = "keeps the run marks and the raised events in tx.";
        self.file(
            about,
            &self.members(&go_store(None), &cx.run_members(), line),
        )
    }

    fn db(
        &self,
        stores: &[(String, Option<&EntityStore<'_>>)],
        harness: bool,
        about: &str,
    ) -> String {
        let cx = super::go::cx(self.domain).expect("a skeleton is of a service");
        let all = self.name("Stores");
        let mut out = format!(
            "// Tx is a transaction of your database library.\ntype Tx struct{{}}\n\n// txStores holds the stores of one transaction.\ntype txStores struct{{ tx Tx }}\n\nvar _ {all} = txStores{{}}\n"
        );
        for (_, e) in stores {
            let (member, ty) = match e {
                Some(e) => (super::go::member(&e.port.entity), d(&cx.store_name(e))),
                None => ("Runs".to_string(), self.name("RunStore")),
            };
            out.push_str(&format!(
                "\n// {member} returns its store in the transaction.\nfunc (s txStores) {member}() {ty} {{\n\treturn {}{{s.tx}}\n}}\n",
                go_store(*e)
            ));
        }
        out.push_str(&format!(
            "\n// Database is the database of the service.\ntype Database struct{{}}\n\n// Transaction begins a transaction, runs body(ctx, txStores{{tx}}), commits when it returns nil, and\n// rolls back when it returns an error, which it returns, or panics. The comment of {db} says which\n// isolation level it needs.\nfunc (d Database) Transaction(ctx context.Context, body func(ctx context.Context, stores {all}) error) error {{\n\treturn {}\n}}\n",
            self.unwritten(),
            db = name(self.domain, "Db")
        ));
        if harness {
            let port = self.name("ServicePort");
            out.push_str(&format!(
                "\n// TestDatabase is a database the tests may empty.\ntype TestDatabase struct{{ Database }}\n\n// Reset deletes everything. Turn foreign key checks off: the tests store rows without parents.\nfunc (d TestDatabase) Reset(ctx context.Context) error {{\n\treturn {}\n}}\n\n// Port is what check --code drives along the model's traces.\ntype Port struct{{ {port} }}\n\n// NewTestPort returns a port over an empty database.\nfunc NewTestPort() Port {{\n\treturn Port{{{port}{{Db: TestDatabase{{}}}}}}\n}}\n",
                self.unwritten()
            ));
        }
        self.file(about, &out)
    }

    fn action(&self, a: &ActionPlan<'_>, about: &str) -> String {
        let m = a.method;
        let cx = super::go::cx(self.domain).expect("a skeleton is of a service");
        let [context, values_ty, execute] = ["Context", "Values", ""].map(|s| {
            if s.is_empty() {
                self.name(&format!("Execute{}", m.name))
            } else {
                self.name(&format!("{}{s}", m.name))
            }
        });
        let function = Self::function(&m.name);
        let mut params = format!("ctx context.Context, db {}", self.name("Db"));
        let mut pass = String::from("ctx, db");
        if let Some(c) = &a.contract.caller {
            params.push_str(&format!(", by {}", d(&c.name)));
            pass.push_str(", by");
        }
        for p in cx.call_params(a) {
            let (n, ty) = (super::go::name_of(&p), super::go::type_of(&p));
            // The package's own name is not shadowed.
            let n = if *n == self.binding.package {
                format!("{n}_")
            } else {
                n.to_string()
            };
            params.push_str(&format!(", {n} {}", typed(ty, &[])));
            pass.push_str(&format!(", {n}"));
        }
        let new_values = self.name(&format!("New{}Values", m.name));
        let given = self.open_values(a, "\t\t") + &rules(self.domain, a, "\t\t", str::to_string);
        let written = if a.all_numbered() {
            // Complete as it is: nothing is left to the caller.
            format!("\t\t// Every value may be left out. An error of your own refuses the call.\n{given}\t\treturn {new_values}(), nil\n")
        } else {
            format!(
                "\t\t// Return {new_values}(..) with what the model leaves open, or an error of your own to refuse the call:\n{given}\t\treturn {values_ty}{{}}, {}\n",
                self.unwritten()
            )
        };
        let seen: String = (super::seen_docs(a, super::super::go::local).iter())
            .map(|l| format!("// {}\n", l.replace('`', "")))
            .collect();
        let body = format!(
            "// {function} runs {}.\n{seen}func {function}({params}) ({}, error) {{\n\treturn {execute}({pass}, func(ctx context.Context, cx {context}, stores {}) ({values_ty}, error) {{\n{written}\t}})\n}}\n",
            titled(a),
            d(&m.write),
            self.name("Stores"),
        );
        self.file(about, &body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_name_the_code_has_for_something_else_is_taken() {
        let body = format!(
            "// Row\n/** Cell */\nconst A: &str = \"INTO \\\"Shop\\\"\";\nconst B: &str = r#\"FROM \"Sale\"\"#;\n\
             type Tx = {};\nfn f(x: Id::Case) -> Result<{}, {}> {{}}\n",
            d("Tx"),
            d("Result"),
            d_val("Item")
        );
        let names = [
            "Row", "Cell", "Shop", "Sale", "Case", "Tx", "Result", "Item", "Pool",
        ];
        let names: BTreeSet<String> = names.map(str::to_string).into();
        let taken = taken("use db::Pool;\n", &body, &names);
        assert_eq!(Vec::from_iter(taken), ["Pool", "Result", "Tx"]);
    }
}
