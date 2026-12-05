//! Overlays (#724, docs/design/layered-lifecycles.md): a protocol layer written as a delta over
//! an app model.
//!
//! A model with an `overlays("app.rdra")` block holds only what the layer adds: delta columns,
//! delta entities, delta use cases, guards and effects on delta state, and which use cases of
//! the app it implements (`.implements(U).by(S, ...).commit(C)`). This module reads the block,
//! loads the app model beside it (`load`), and elaborates the two into the whole lower model
//! `L = H ⊕ delta` as a list of items (`elaborate`), before the duplicate-definition pass and
//! the model build see it. The `refines` checker then decides `L` against `H` as it decides
//! any pair: the block's `layer` makes `Pair::build` map everything else by name.
//!
//! The rules, with the decisions of the design note:
//!
//! - Every item of `H` is in `L`, with its own source, so a diagnostic points at the app's file.
//!   `H`'s own `refines(...)` block is dropped.
//! - An implemented use case `U` is hidden (D2). Its declaration goes, `applies_to(_, U)` goes
//!   (D3: the commit step inherits no guards), `after(U)` goes (it arrives by transfer), and
//!   every other predicate that names `U` names the commit step `C` instead, so `C` inherits
//!   `U`'s effects.
//! - An entity of the overlay with the name of an entity of `H` adds columns to it
//!   (`Elaborated::extensions`); it may not restate one.
//! - Every effect the overlay writes is on a delta column or a delta entity (D4, D11).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use rdra_ish_syntax::ast::*;

use crate::diagnostics::{Diagnostic, RdraError};
use crate::location::{LocatedSpan, SourceId};
use crate::project::{collect_rdra_files, root_include_paths};
use crate::resolver::{resolve_overlaid, ResolvedProgram};

/// The predicate that declares an overlay.
pub const BLOCK: &str = "overlays";

// ── Reading the block ───────────────────────────────────────────────────────

/// One `.implements(U).by(S, ...).commit(C)` as written.
#[derive(Debug, Clone, PartialEq)]
pub struct Implementation {
    /// `U`, a use case of the upper model.
    pub upper: QRef,
    /// `S, ...`: the steps, in source order.
    pub steps: Vec<QRef>,
    /// `C`: one of the steps.
    pub commit: QRef,
    /// The `.implements(...)` call.
    pub span: Span,
}

/// What the chain of an `overlays(...)` block says of its implementations.
#[derive(Debug, Default)]
pub struct Block {
    /// The well-formed implementations: those with an error are left out.
    pub implementations: Vec<Implementation>,
    /// The form errors, each at the span it is about. The model build reports them, once.
    pub errors: Vec<(Span, String)>,
}

/// The names of `.implements`, `.by` and `.commit` of `pred`, read as one chain: each
/// `.implements(U)` opens an implementation that a `.by(...)` and a `.commit(...)` complete.
pub fn read_block(pred: &PredicateCall) -> Block {
    struct Draft {
        upper: QRef,
        steps: Option<Vec<QRef>>,
        commit: Option<QRef>,
        span: Span,
    }
    fn close(draft: Option<Draft>, block: &mut Block) {
        let Some(d) = draft else {
            return;
        };
        let name = d.upper.parts.join(".");
        let (Some(steps), Some(commit)) = (d.steps, d.commit) else {
            block.errors.push((
                d.span,
                format!("`.implements({name})` needs a `.by(...)` of its steps and a `.commit(...)` of the one that commits it"),
            ));
            return;
        };
        fn id(q: &QRef) -> &str {
            q.parts[0].as_str()
        }
        if !steps.iter().any(|s| id(s) == id(&commit)) {
            block.errors.push((
                commit.span.clone(),
                format!(
                    "`.commit({})` is not one of the steps of `.implements({name})`; list it in `.by(...)` too",
                    id(&commit)
                ),
            ));
            return;
        }
        for (i, s) in steps.iter().enumerate() {
            if steps[..i].iter().any(|t| id(t) == id(s)) {
                block.errors.push((
                    s.span.clone(),
                    format!(
                        "`{}` is listed twice in `.by(...)` of `.implements({name})`",
                        id(s)
                    ),
                ));
                return;
            }
        }
        if block
            .implementations
            .iter()
            .any(|i| id(&i.upper) == id(&d.upper))
        {
            block.errors.push((
                d.upper.span.clone(),
                format!(
                    "`{name}` is implemented twice; one `.implements({name})` lists all its steps"
                ),
            ));
            return;
        }
        for s in &steps {
            if let Some(other) = block
                .implementations
                .iter()
                .find(|i| i.steps.iter().any(|t| id(t) == id(s)))
            {
                block.errors.push((
                    s.span.clone(),
                    format!(
                        "`{}` is a step of `.implements({})` already; a step implements one use case",
                        id(s),
                        id(&other.upper)
                    ),
                ));
                return;
            }
        }
        block.implementations.push(Implementation {
            upper: d.upper,
            steps,
            commit,
            span: d.span,
        });
    }

    let mut block = Block::default();
    let mut draft: Option<Draft> = None;
    for cc in &pred.chain {
        match cc.name.as_str() {
            "implements" => {
                close(draft.take(), &mut block);
                match one_name(cc) {
                    Ok(upper) => {
                        draft = Some(Draft {
                            upper,
                            steps: None,
                            commit: None,
                            span: cc.span.clone(),
                        })
                    }
                    Err(e) => block.errors.push((cc.span.clone(), e)),
                }
            }
            "by" => match (&mut draft, many_names(cc)) {
                (None, _) => block.errors.push((
                    cc.span.clone(),
                    "`.by(...)` follows the `.implements(...)` whose steps it lists".into(),
                )),
                (Some(d), _) if d.steps.is_some() => block.errors.push((
                    cc.span.clone(),
                    "an `.implements(...)` takes one `.by(...)`; list every step in it".into(),
                )),
                (Some(d), Ok(steps)) => d.steps = Some(steps),
                (Some(_), Err(e)) => block.errors.push((cc.span.clone(), e)),
            },
            "commit" => match (&mut draft, one_name(cc)) {
                (None, _) => block.errors.push((
                    cc.span.clone(),
                    "`.commit(...)` follows the `.implements(...)` it commits".into(),
                )),
                (Some(d), _) if d.commit.is_some() => block.errors.push((
                    cc.span.clone(),
                    "an `.implements(...)` takes one `.commit(...)`: one step commits the use case"
                        .into(),
                )),
                (Some(d), Ok(c)) => d.commit = Some(c),
                (Some(_), Err(e)) => block.errors.push((cc.span.clone(), e)),
            },
            // `.variant`, `.invariant` and `.when` are read as `refines` reads them.
            _ => {}
        }
    }
    close(draft, &mut block);
    block
}

/// The one use case name of `.implements(U)` or `.commit(C)`.
fn one_name(cc: &ChainCall) -> Result<QRef, String> {
    match cc.args.as_slice() {
        [PredicateArg::Ref(q)] if is_use_case_name(q) => Ok(q.clone()),
        _ => Err(format!(
            "`.{}(...)` takes the name of one use case, got {} argument(s)",
            cc.name,
            cc.args.len()
        )),
    }
}

/// The use case names of `.by(...)`, at least one.
fn many_names(cc: &ChainCall) -> Result<Vec<QRef>, String> {
    let names: Option<Vec<QRef>> = (cc.args.iter())
        .map(|a| match a {
            PredicateArg::Ref(q) if is_use_case_name(q) => Some(q.clone()),
            _ => None,
        })
        .collect();
    match names {
        Some(names) if !names.is_empty() => Ok(names),
        _ => Err(
            "`.by(...)` takes the names of the use cases that implement it, at least one".into(),
        ),
    }
}

fn is_use_case_name(q: &QRef) -> bool {
    q.parts.len() == 1 && matches!(q.kind_qualifier, None | Some(Kind::UseCase))
}

/// The path the block names, if it is a string.
pub fn block_path(pred: &PredicateCall) -> Option<&str> {
    match pred.args.first() {
        Some(PredicateArg::Lit(path)) if !path.trim().is_empty() => Some(path),
        _ => None,
    }
}

/// The first `overlays(...)` block of the program: the source it is in and the call.
pub fn find_block(program: &ResolvedProgram) -> Option<(SourceId, &PredicateCall)> {
    program
        .sources
        .iter()
        .enumerate()
        .find_map(|(id, (_, _, ast))| {
            ast.items.iter().find_map(|item| match item {
                Item::Predicate(p) if p.name == BLOCK => Some((id, p)),
                _ => None,
            })
        })
}

/// The upper model's path: `path` relative to the directory of the file that holds the block.
pub fn upper_path(program: &ResolvedProgram, source: Option<SourceId>, path: &str) -> PathBuf {
    let dir = source
        .and_then(|s| program.sources.get(s))
        .and_then(|(p, _, _)| p.parent())
        .map(Path::to_path_buf)
        .unwrap_or_default();
    dir.join(path)
}

// ── Loading the upper model ─────────────────────────────────────────────────

/// Loads the upper model beside the overlay when `program` has an `overlays(...)` block: both
/// are resolved as one program, the upper model's files and the files they import recorded in
/// `ResolvedProgram::upper`. Without a block, `program` as it was. The include paths gain the
/// upper model's.
pub(crate) fn load(
    first: (ResolvedProgram, Vec<Diagnostic>),
    entry_files: &[PathBuf],
    mut include_paths: Vec<PathBuf>,
    overlays: Option<&std::collections::HashMap<PathBuf, String>>,
) -> (ResolvedProgram, Vec<Diagnostic>, Vec<PathBuf>) {
    let (program, mut diags) = first;
    let Some((source, block)) = find_block(&program) else {
        return (program, diags, include_paths);
    };
    // A path that is no string is `RefinesPath`, reported where the block is read.
    let Some(path) = block_path(block) else {
        return (program, diags, include_paths);
    };
    let at = LocatedSpan::new(source, block.span.clone());
    let target = upper_path(&program, Some(source), path);
    let files = match collect_rdra_files(std::slice::from_ref(&target), overlays) {
        Ok(files) if !files.is_empty() => files,
        other => {
            let detail = match other {
                Ok(_) => "it holds no .rdra file".to_string(),
                Err(_) => "no such file or directory".to_string(),
            };
            diags.push(Diagnostic::error_at(
                RdraError::OverlayUpper {
                    path: path.to_string(),
                    detail,
                },
                at,
            ));
            return (program, diags, include_paths);
        }
    };
    for p in root_include_paths(&files) {
        if !include_paths.contains(&p) {
            include_paths.push(p);
        }
    }
    let mut all = entry_files.to_vec();
    all.extend(files.iter().cloned());
    let (mut program, diags) = resolve_overlaid(&all, &include_paths, overlays);
    program.upper = upper_closure(&program, &files);
    (program, diags, include_paths)
}

/// The sources of `files` and every file they import.
fn upper_closure(program: &ResolvedProgram, files: &[PathBuf]) -> BTreeSet<SourceId> {
    let canon = |p: &Path| dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let mut stack: Vec<SourceId> = files
        .iter()
        .filter_map(|f| {
            let f = canon(f);
            program.sources.iter().position(|(p, _, _)| *p == f)
        })
        .collect();
    let mut seen = BTreeSet::new();
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        let node = program.node_indices[id];
        for next in program.import_graph.neighbors(node) {
            stack.push(program.import_graph[next]);
        }
    }
    seen
}

// ── Elaboration ─────────────────────────────────────────────────────────────

/// The elaborated lower model: the items of the model build, and the columns the overlay adds
/// to entities of the upper model.
#[derive(Debug, Clone, Default)]
pub struct Elaborated {
    pub items: Vec<(SourceId, Item)>,
    /// `entity E { ... }` of the overlay, for each `E` the upper model declares: only the new
    /// columns, with the overlay's source, so a diagnostic about one points at the overlay.
    pub extensions: Vec<(SourceId, InstanceDecl)>,
}

impl Elaborated {
    /// The items as one plain model: each extension's columns written into the declaration of
    /// the entity it extends.
    pub fn plain(&self) -> Vec<(SourceId, Item)> {
        let mut items = self.items.clone();
        for (_, ext) in &self.extensions {
            let found = items.iter_mut().find_map(|(_, item)| match item {
                Item::Instance(i) if i.kind == Kind::Entity && i.id == ext.id => Some(i),
                _ => None,
            });
            if let Some(entity) = found {
                entity.columns.extend(ext.columns.iter().cloned());
            }
        }
        items
    }
}

/// What a use case of the upper model is renamed to: `U` to its commit step `C`.
type Hidden = HashMap<String, String>;

/// `items`, the items of every source of the program in load order, as the lower model's:
/// `upper` names the sources of the upper model, the others are the overlay's. Errors are
/// reported at the overlay or, for what the upper model's own items do, at theirs.
pub fn elaborate(
    items: Vec<(SourceId, Item)>,
    upper: &BTreeSet<SourceId>,
    diags: &mut Vec<Diagnostic>,
) -> Elaborated {
    let is_upper = |s: &SourceId| upper.contains(s);
    let block = items.iter().find_map(|(s, item)| match item {
        Item::Predicate(p) if !is_upper(s) && p.name == BLOCK => Some((*s, p.clone())),
        _ => None,
    });
    let Some((block_source, block)) = block else {
        return Elaborated {
            items,
            extensions: Vec::new(),
        };
    };
    let upper_name = block_path(&block).unwrap_or("").to_string();
    let mut err = |source: SourceId, span: Span, error: RdraError| {
        diags.push(Diagnostic::error_at(error, LocatedSpan::new(source, span)));
    };

    // An overlay of an overlay: the middle file is a delta, so there is no whole model to
    // elaborate from, and what is read of it would only say it lacks the app model's names.
    if (items.iter())
        .any(|(s, item)| is_upper(s) && matches!(item, Item::Predicate(p) if p.name == BLOCK))
    {
        err(
            block_source,
            block.span.clone(),
            RdraError::OverlayUnsupported {
                detail: format!(
                    "the upper model `{upper_name}` is itself an overlay; an overlay's upper model is a whole model in this version"
                ),
            },
        );
        return Elaborated::default();
    }

    // What each side declares.
    let mut up_kinds: HashMap<String, Vec<Kind>> = HashMap::new();
    let mut up_entities: HashMap<String, HashSet<String>> = HashMap::new();
    let mut delta_entities: HashSet<String> = HashSet::new();
    for (s, item) in &items {
        if let Item::Instance(i) = item {
            if is_upper(s) {
                up_kinds.entry(i.id.clone()).or_default().push(i.kind);
                if i.kind == Kind::Entity {
                    up_entities
                        .entry(i.id.clone())
                        .or_default()
                        .extend(i.columns.iter().map(|c| c.name.clone()));
                }
            }
        }
    }
    for (s, item) in &items {
        if let Item::Instance(i) = item {
            if !is_upper(s) && i.kind == Kind::Entity && !up_entities.contains_key(&i.id) {
                delta_entities.insert(i.id.clone());
            }
        }
    }

    // The upper use cases it implements, each hidden behind its commit step.
    let mut hidden: Hidden = HashMap::new();
    // Where each is implemented: the overlay's `.implements(U)`, which a use of U the overlay
    // cannot carry is reported at.
    let mut sites: HashMap<String, Span> = HashMap::new();
    let implementations = read_block(&block).implementations;
    for imp in &implementations {
        let u = imp.upper.parts[0].as_str();
        let kinds = up_kinds.get(u).map(Vec::as_slice).unwrap_or(&[]);
        if !kinds.contains(&Kind::UseCase) {
            err(
                block_source,
                imp.upper.span.clone(),
                RdraError::OverlayUnknownUpper {
                    name: u.to_string(),
                    upper: upper_name.clone(),
                },
            );
            continue;
        }
        if kinds.iter().any(|k| *k != Kind::UseCase) {
            err(
                block_source,
                imp.upper.span.clone(),
                RdraError::OverlayUnsupported {
                    detail: format!(
                        "`{u}` names a use case and another declaration of the upper model, so its uses cannot be told apart"
                    ),
                },
            );
            continue;
        }
        let step_of_upper = imp.steps.iter().find(|q| {
            up_kinds
                .get(&q.parts[0])
                .is_some_and(|ks| ks.contains(&Kind::UseCase))
        });
        if let Some(q) = step_of_upper {
            err(
                block_source,
                q.span.clone(),
                RdraError::OverlayStep {
                    name: q.parts[0].clone(),
                    upper: u.to_string(),
                },
            );
            continue;
        }
        hidden.insert(u.to_string(), imp.commit.parts[0].clone());
        sites.insert(u.to_string(), imp.upper.span.clone());
    }

    let mut out: Vec<(SourceId, Item)> = Vec::new();
    let mut extensions: Vec<(SourceId, InstanceDecl)> = Vec::new();
    for (s, item) in items {
        if is_upper(&s) {
            let kept = match item {
                Item::Instance(i) if i.kind == Kind::UseCase && hidden.contains_key(&i.id) => None,
                Item::Predicate(p) if p.name == "refines" => None,
                Item::Predicate(p) => rename_predicate(p, &hidden, &mut |name, detail| {
                    err(
                        block_source,
                        sites[name].clone(),
                        RdraError::OverlayUnsupported { detail },
                    )
                })
                .map(Item::Predicate),
                Item::Property(mut prop) => {
                    for cc in &mut prop.chain {
                        for arg in &mut cc.args {
                            rename_arg(arg, &hidden, &mut |_, _| {});
                        }
                    }
                    Some(Item::Property(prop))
                }
                other => Some(other),
            };
            if let Some(item) = kept {
                out.push((s, item));
            }
            continue;
        }
        match item {
            Item::Instance(i) if i.kind == Kind::Entity && up_entities.contains_key(&i.id) => {
                let have = &up_entities[&i.id];
                for c in &i.columns {
                    if have.contains(&c.name) {
                        err(
                            s,
                            c.span.clone(),
                            RdraError::OverlayRedeclared {
                                entity: i.id.clone(),
                                column: c.name.clone(),
                            },
                        );
                    }
                }
                extensions.push((s, i));
            }
            Item::Predicate(p) if p.name == BLOCK => out.push((s, Item::Predicate(p))),
            Item::Predicate(p) => {
                let mut ok = true;
                for (name, span) in hidden_names(&p, &hidden) {
                    ok = false;
                    err(
                        s,
                        span,
                        RdraError::OverlayHidden {
                            commit: hidden[&name].clone(),
                            name,
                        },
                    );
                }
                for (span, usecase, what) in effects_on_upper(&p, &up_entities, &delta_entities) {
                    ok = false;
                    err(s, span, RdraError::OverlayEffect { usecase, what });
                }
                if ok {
                    out.push((s, Item::Predicate(p)));
                }
            }
            Item::Property(prop) => {
                let mut ok = true;
                for cc in &prop.chain {
                    for arg in &cc.args {
                        if let PredicateArg::Ref(q) = arg {
                            if names_hidden(q, &hidden) {
                                ok = false;
                                err(
                                    s,
                                    q.span.clone(),
                                    RdraError::OverlayHidden {
                                        commit: hidden[&q.parts[0]].clone(),
                                        name: q.parts[0].clone(),
                                    },
                                );
                            }
                        }
                    }
                }
                if ok {
                    out.push((s, Item::Property(prop)));
                }
            }
            other => out.push((s, other)),
        }
    }
    Elaborated {
        items: out,
        extensions,
    }
}

fn names_hidden(q: &QRef, hidden: &Hidden) -> bool {
    is_use_case_name(q) && hidden.contains_key(&q.parts[0])
}

/// A predicate of the upper model with each hidden use case renamed to its commit step; `None`
/// when it goes: a guard of a hidden use case (D3) or its `after` assertion. `unsupported`
/// takes the name of a hidden use case and what is wrong with a use of it the first milestone
/// leaves out, and the predicate goes too.
fn rename_predicate(
    mut p: PredicateCall,
    hidden: &Hidden,
    unsupported: &mut dyn FnMut(&str, String),
) -> Option<PredicateCall> {
    let first_hidden = |args: &[PredicateArg], at: usize| matches!(args.get(at), Some(PredicateArg::Ref(q)) if names_hidden(q, hidden));
    match p.name.as_str() {
        "applies_to" if first_hidden(&p.args, 1) => return None,
        "after" if first_hidden(&p.args, 0) => return None,
        "invokes" | "triggers" | "raises" => {
            if let Some(q) = p.args.iter().find_map(|a| match a {
                PredicateArg::Ref(q) if names_hidden(q, hidden) => Some(q),
                _ => None,
            }) {
                unsupported(
                    &q.parts[0],
                    format!(
                        "`{}` is implemented by an overlay and `{}(...)` of the upper model names it: an overlay does not implement a use case that invokes an API, raises or is triggered by an event",
                        q.parts[0], p.name
                    ),
                );
                return None;
            }
        }
        _ => {}
    }
    let mut dropped = false;
    for arg in &mut p.args {
        rename_arg(arg, hidden, &mut |name, detail| {
            dropped = true;
            unsupported(name, detail);
        });
    }
    for cc in &mut p.chain {
        for arg in &mut cc.args {
            rename_arg(arg, hidden, &mut |name, detail| {
                dropped = true;
                unsupported(name, detail);
            });
        }
    }
    (!dropped).then_some(p)
}

/// Renames the hidden use cases `arg` names; a mark of one (`E.in_run(U)`) is reported.
fn rename_arg(arg: &mut PredicateArg, hidden: &Hidden, unsupported: &mut dyn FnMut(&str, String)) {
    match arg {
        PredicateArg::Ref(q) if names_hidden(q, hidden) => {
            q.parts[0] = hidden[&q.parts[0]].clone();
        }
        PredicateArg::Expr(e) => marks_of_hidden(e, hidden, unsupported),
        _ => {}
    }
}

fn marks_of_hidden(e: &Expr, hidden: &Hidden, unsupported: &mut dyn FnMut(&str, String)) {
    match e {
        Expr::Mark(m) => {
            if let MarkKind::InRun { usecase, .. } = &m.mark {
                if names_hidden(usecase, hidden) {
                    unsupported(
                        &usecase.parts[0],
                        format!(
                            "`{}` is implemented by an overlay and `in_run({})` of the upper model names it: a split use case is not implemented by an overlay",
                            usecase.parts[0], usecase.parts[0]
                        ),
                    );
                }
            }
        }
        Expr::Cmp(_) => {}
        Expr::Not(a) => marks_of_hidden(a, hidden, unsupported),
        Expr::And(a, b) | Expr::Or(a, b) => {
            marks_of_hidden(a, hidden, unsupported);
            marks_of_hidden(b, hidden, unsupported);
        }
    }
}

/// Each name of a hidden use case the predicate of the overlay writes, with its span, except
/// in the `overlays(...)` block itself.
fn hidden_names(p: &PredicateCall, hidden: &Hidden) -> Vec<(String, Span)> {
    let mut found = Vec::new();
    let mut visit = |arg: &PredicateArg| match arg {
        PredicateArg::Ref(q) if names_hidden(q, hidden) => {
            found.push((q.parts[0].clone(), q.span.clone()))
        }
        PredicateArg::Expr(e) => mark_names(e, hidden, &mut found),
        _ => {}
    };
    for arg in &p.args {
        visit(arg);
    }
    for cc in &p.chain {
        for arg in &cc.args {
            visit(arg);
        }
    }
    found
}

fn mark_names(e: &Expr, hidden: &Hidden, found: &mut Vec<(String, Span)>) {
    match e {
        Expr::Mark(m) => {
            if let MarkKind::InRun { usecase, .. } = &m.mark {
                if names_hidden(usecase, hidden) {
                    found.push((usecase.parts[0].clone(), usecase.span.clone()));
                }
            }
        }
        Expr::Cmp(_) => {}
        Expr::Not(a) => mark_names(a, hidden, found),
        Expr::And(a, b) | Expr::Or(a, b) => {
            mark_names(a, hidden, found);
            mark_names(b, hidden, found);
        }
    }
}

/// The effects `p`, a predicate of the overlay, writes on state the upper model declares: a
/// column of an upper entity, or a row of one. Each is `(span, use case, what)`. An effect on
/// a name that is no column or entity is left to the model build.
fn effects_on_upper(
    p: &PredicateCall,
    up_entities: &HashMap<String, HashSet<String>>,
    delta_entities: &HashSet<String>,
) -> Vec<(Span, String, String)> {
    let usecase = match p.args.first() {
        Some(PredicateArg::Ref(q)) => q.parts.join("."),
        _ => return Vec::new(),
    };
    let upper_column = |entity: &str, column: &str| {
        up_entities
            .get(entity)
            .is_some_and(|cols| cols.contains(column))
    };
    let upper_entity =
        |entity: &str| up_entities.contains_key(entity) && !delta_entities.contains(entity);
    let mut found = Vec::new();
    match p.name.as_str() {
        "transitions" | "chooses" => {
            if let Some(PredicateArg::Ref(q)) = p.args.get(1) {
                if let [e, c] = q.parts.as_slice() {
                    if upper_column(e, c) {
                        found.push((q.span.clone(), usecase, format!("column `{e}.{c}`")));
                    }
                }
            }
        }
        "sets" | "drives" => {
            if let Some(PredicateArg::Expr(e)) = p.args.get(1) {
                for (entity, column, span) in written_columns(e) {
                    if upper_column(&entity, &column) {
                        found.push((span, usecase.clone(), format!("column `{entity}.{column}`")));
                    }
                }
            }
        }
        "creates" | "deletes" | "links" | "relinks" | "unlinks" => {
            if let Some(PredicateArg::Ref(q)) = p.args.get(1) {
                if let [e] = q.parts.as_slice() {
                    if upper_entity(e) {
                        found.push((
                            q.span.clone(),
                            usecase,
                            format!("rows of `{e}` (`{}`)", p.name),
                        ));
                    }
                }
            }
        }
        _ => {}
    }
    found
}

/// The columns an expression of `sets` or `drives` writes: the left side of each comparison.
fn written_columns(e: &Expr) -> Vec<(String, String, Span)> {
    match e {
        Expr::Cmp(c) => match &c.lhs {
            Operand::QualifiedColumn(q) => match q.entity.parts.as_slice() {
                [entity] => vec![(entity.clone(), q.column.clone(), q.span.clone())],
                _ => Vec::new(),
            },
            _ => Vec::new(),
        },
        Expr::Not(a) => written_columns(a),
        Expr::And(a, b) | Expr::Or(a, b) => {
            let mut v = written_columns(a);
            v.extend(written_columns(b));
            v
        }
        Expr::Mark(_) => Vec::new(),
    }
}

// ── Printing ────────────────────────────────────────────────────────────────

/// The elaborated lower model of `program` as plain `.rdra` source, followed by the
/// `refines(...)` block that stands for the overlay's: `written`, the mapping of `Written`, and the
/// block's own `.variant(...)`, `.invariant(...)` and `.when(...)`. Run as a model beside the
/// app model, it gives the overlay's verdict. Comments are not kept. `Err` says why a program
/// cannot be printed as one flat model.
pub fn print_elaborated(
    program: &ResolvedProgram,
    written: &crate::lifecycle::refines::Written,
) -> Result<String, String> {
    let mut items: Vec<(SourceId, Item)> = Vec::new();
    for (id, (path, _, ast)) in program.sources.iter().enumerate() {
        for item in &ast.items {
            if matches!(item, Item::Module(..) | Item::Import(_)) {
                return Err(format!(
                    "{} declares a module or an import, which one flat model cannot say",
                    path.display()
                ));
            }
            items.push((id, item.clone()));
        }
    }
    let elaborated = elaborate(items, &program.upper, &mut Vec::new());
    let mut plain = elaborated.plain();
    let at = plain
        .iter()
        .position(|(s, item)| {
            !program.upper.contains(s) && matches!(item, Item::Predicate(p) if p.name == BLOCK)
        })
        .ok_or("the model has no `overlays(...)` block")?;
    let Item::Predicate(block) = plain.remove(at).1 else {
        unreachable!("position found a predicate")
    };
    // The app's items first, then the overlay's.
    plain.sort_by_key(|(s, _)| !program.upper.contains(s));

    let mut out = String::from(
        "// The elaborated lower model of an overlay: the app model's items and the overlay's, one\n\
         // model, followed by the `refines(...)` block the overlay stands for. Printed by\n\
         // `rdra-ish refines --print-elaborated`; run in the overlay's directory it gives the verdict\n\
         // of the overlay. Comments are not kept.\n",
    );
    let mut last: Option<(String, usize)> = None;
    let mut seen: HashSet<String> = HashSet::new();
    for (_, item) in &plain {
        let text = format_item(item);
        // The app's and the overlay's items can say one thing twice: the overlay's `contains`
        // of a step, and the app's of the use case the step replaces.
        if matches!(item, Item::Predicate(_)) && !seen.insert(text.clone()) {
            continue;
        }
        let group = group_of(item);
        let lines = text.lines().count();
        match &last {
            Some((before, before_lines)) => {
                if *before != group || *before_lines > 1 || lines > 1 {
                    out.push('\n');
                }
            }
            None => out.push('\n'),
        }
        out.push_str(&text);
        last = Some((group, lines));
    }
    out.push('\n');
    out.push_str(&format_item(&Item::Predicate(written_block(
        &block, written,
    ))));
    Ok(out)
}

fn format_item(item: &Item) -> String {
    rdra_ish_syntax::format::format_ast(&Ast {
        items: vec![item.clone()],
        comments: Vec::new(),
        source: String::new(),
    })
}

/// What kind of item, so that a blank line separates two runs of different kinds.
fn group_of(item: &Item) -> String {
    match item {
        Item::Instance(i) => i.kind.name().to_string(),
        Item::Predicate(p) => p.name.clone(),
        Item::Property(_) => "property".to_string(),
        Item::Module(..) | Item::Import(_) => String::new(),
    }
}

/// The `refines(...)` block `overlays` stands for: `written`'s pairs, then its variant,
/// invariant and when, as written.
fn written_block(
    overlays: &PredicateCall,
    written: &crate::lifecycle::refines::Written,
) -> PredicateCall {
    let name = |parts: &[&str]| {
        PredicateArg::Ref(QRef {
            kind_qualifier: None,
            parts: parts.iter().map(|p| p.to_string()).collect(),
            span: 0..0,
        })
    };
    let call = |method: &str, args: Vec<PredicateArg>| ChainCall {
        name: method.to_string(),
        args,
        span: 0..0,
    };
    let dotted = |text: &str| {
        let parts: Vec<&str> = text.split('.').collect();
        name(&parts)
    };
    let mut chain = Vec::new();
    for e in &written.entities {
        chain.push(call("maps", vec![name(&[e]), name(&[e])]));
    }
    for (low, high) in &written.columns {
        chain.push(call("maps", vec![dotted(low), dotted(high)]));
    }
    let mut stutters = Vec::new();
    for (low, high) in &written.use_cases {
        match high {
            Some(high) => chain.push(call("maps", vec![name(&[low]), name(&[high])])),
            None => stutters.push(name(&[low])),
        }
    }
    if !stutters.is_empty() {
        chain.push(call("stutter", stutters));
    }
    chain.extend(
        (overlays.chain.iter())
            .filter(|c| matches!(c.name.as_str(), "variant" | "invariant" | "when"))
            .cloned(),
    );
    PredicateCall {
        name: "refines".to_string(),
        args: overlays.args.clone(),
        chain,
        span: 0..0,
    }
}
