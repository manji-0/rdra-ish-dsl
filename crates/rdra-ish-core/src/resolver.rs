use crate::diagnostics::{Diagnostic, RdraError};
use crate::location::{LocatedSpan, SourceId};
use crate::model::{
    CombinesTarget, EventKey, NodeRef, RelKind, Relation, SemanticModel, UseCaseKey,
};
use crate::parallel::{in_parallel, jobs};
use petgraph::algo::tarjan_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use rdra_ish_syntax::{ast::*, format_parse_error, parse_with_deprecations, Parsed};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// A fully-resolved multi-file program.
#[derive(Debug)]
pub struct ResolvedProgram {
    /// SourceId → (canonical path, source text, AST)
    pub sources: Vec<(PathBuf, String, Ast)>,
    /// Import dependency graph: edge from_id → to_id means from_id imports to_id.
    pub import_graph: DiGraph<SourceId, ()>,
    /// SourceId → petgraph NodeIndex (parallel to `sources`).
    pub node_indices: Vec<NodeIndex>,
    /// The sources of the upper model of an `overlays(...)` block, and the files they import
    /// (`layer::load`); empty for a model without one. The other sources are the overlay's.
    pub upper: std::collections::BTreeSet<SourceId>,
}

/// Load all files reachable from `entry_paths` through `import` declarations,
/// build the dependency graph, detect cycles, and return the resolved program.
pub fn resolve(
    entry_paths: &[PathBuf],
    include_paths: &[PathBuf],
) -> (ResolvedProgram, Vec<Diagnostic>) {
    resolve_overlaid(entry_paths, include_paths, None)
}

/// Like [`resolve`], but uses in-memory source text for open editor buffers.
///
/// Keys in `overlays` should be canonical paths when possible; non-canonical
/// paths are also checked as a fallback.
pub fn resolve_overlaid(
    entry_paths: &[PathBuf],
    include_paths: &[PathBuf],
    overlays: Option<&HashMap<PathBuf, String>>,
) -> (ResolvedProgram, Vec<Diagnostic>) {
    let mut diags: Vec<Diagnostic> = vec![];
    let mut sources: Vec<(PathBuf, String, Ast)> = vec![];
    let mut path_to_id: HashMap<PathBuf, SourceId> = HashMap::new();
    let mut graph: DiGraph<SourceId, ()> = DiGraph::new();
    let mut node_indices: Vec<NodeIndex> = vec![];

    // Breadth-first over imports, one depth at a time. The files of a depth parse in
    // parallel; ids, diagnostics and the next depth follow the order a one-file-at-a-time
    // walk of the same queue would give.
    let mut frontier: Vec<PathBuf> = entry_paths.to_vec();
    let mut queued: HashSet<PathBuf> = HashSet::new();
    for p in entry_paths {
        if let Ok(c) = dunce::canonicalize(p) {
            queued.insert(c);
        }
    }

    while !frontier.is_empty() {
        let mut read: Vec<(PathBuf, String)> = Vec::new();
        let mut taken: HashSet<PathBuf> = HashSet::new();
        for path in frontier.drain(..) {
            let canon = dunce::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if path_to_id.contains_key(&canon) || taken.contains(&canon) {
                continue;
            }
            match read_source(&canon, overlays) {
                Ok(text) => {
                    taken.insert(canon.clone());
                    read.push((canon, text));
                }
                Err(e) => diags.push(Diagnostic::error(RdraError::IoError {
                    path: canon.display().to_string(),
                    msg: e.to_string(),
                })),
            }
        }

        let parsed = in_parallel(read, jobs(), |(canon, src)| {
            let parsed = parse_with_deprecations(&src);
            (canon, src, parsed)
        });
        for (canon, src, parsed) in parsed {
            let id: SourceId = sources.len();
            let ast = take_parsed(parsed, id, &canon, &mut diags);
            node_indices.push(graph.add_node(id));
            path_to_id.insert(canon.clone(), id);

            // An import with no file at its path may name a module a loaded file declares;
            // `build_import_scopes` reports it when none does.
            for item in &ast.items {
                let Item::Import(imp) = item else {
                    continue;
                };
                if let Some(dep_path) = resolve_import_path(&imp.path, include_paths) {
                    let dep_canon = dunce::canonicalize(&dep_path).unwrap_or(dep_path.clone());
                    if queued.insert(dep_canon) {
                        frontier.push(dep_path);
                    }
                }
            }
            sources.push((canon, src, ast));
        }
    }

    let declared = declared_modules(&sources);

    // Second pass: add edges now that all SourceIds are assigned.
    let mut edges: Vec<ImportEdge> = Vec::new();
    for (from_id, (_, _, ast)) in sources.iter().enumerate() {
        for item in &ast.items {
            let Item::Import(imp) = item else {
                continue;
            };
            let dotted = &imp.path;
            let by_module = declared.get(&dotted.0.join(".")).copied();
            let by_path = || {
                let dep_path = resolve_import_path(dotted, include_paths)?;
                let dep_canon = dunce::canonicalize(&dep_path).ok()?;
                path_to_id.get(&dep_canon).copied()
            };
            if let Some(to_id) = by_module.or_else(by_path) {
                graph.add_edge(node_indices[from_id], node_indices[to_id], ());
                edges.push(ImportEdge {
                    from: from_id,
                    to: to_id,
                    module: dotted.0.join("."),
                    span: imp.span.clone(),
                });
            }
        }
    }

    // Cycle detection via Tarjan's SCC.
    let sccs = tarjan_scc(&graph);
    for scc in &sccs {
        if scc.len() > 1 {
            let files: Vec<String> = scc
                .iter()
                .map(|ni| sources[graph[*ni]].0.display().to_string())
                .collect();
            let members: Vec<SourceId> = scc.iter().map(|ni| graph[*ni]).collect();
            let closing = closing_import(&edges, &members);
            diags.push(Diagnostic::warning_at(
                RdraError::CircularImport {
                    files,
                    closing: closing.module.clone(),
                    closing_file: sources[closing.from].0.display().to_string(),
                },
                LocatedSpan::new(closing.from, closing.span.clone()),
            ));
        }
    }

    (
        ResolvedProgram {
            sources,
            import_graph: graph,
            node_indices,
            upper: Default::default(),
        },
        diags,
    )
}

/// One `import` line that names a loaded file.
struct ImportEdge {
    from: SourceId,
    to: SourceId,
    module: String,
    span: Span,
}

/// The import that closes a cycle among `members`: walking their imports in load order from
/// the first-loaded member, the first one back to a file still on the walk.
fn closing_import<'e>(edges: &'e [ImportEdge], members: &[SourceId]) -> &'e ImportEdge {
    fn walk<'e>(
        at: SourceId,
        edges: &'e [ImportEdge],
        members: &[SourceId],
        stack: &mut Vec<SourceId>,
        done: &mut HashSet<SourceId>,
    ) -> Option<&'e ImportEdge> {
        stack.push(at);
        for edge in edges
            .iter()
            .filter(|e| e.from == at && members.contains(&e.to))
        {
            if stack.contains(&edge.to) {
                return Some(edge);
            }
            if done.contains(&edge.to) {
                continue;
            }
            if let Some(found) = walk(edge.to, edges, members, stack, done) {
                return Some(found);
            }
        }
        stack.pop();
        done.insert(at);
        None
    }
    let start = *members.iter().min().expect("a cycle has members");
    walk(start, edges, members, &mut Vec::new(), &mut HashSet::new())
        .expect("a strongly connected component of two or more files has a cycle")
}

/// Each `module` path to the first loaded source that declares it. A second declarer is
/// `DuplicateModule`, reported by `build_import_scopes`.
fn declared_modules(sources: &[(PathBuf, String, Ast)]) -> HashMap<String, SourceId> {
    let mut declared = HashMap::new();
    for (id, (_, _, ast)) in sources.iter().enumerate() {
        for item in &ast.items {
            if let Item::Module(path, _) = item {
                declared.entry(path.0.join(".")).or_insert(id);
            }
        }
    }
    declared
}

/// The modules loaded files declare that look like `module`: the same last segment, one last
/// segment of four or more characters inside the other (`registration` and
/// `buc_registration`), or at most two edits apart. Each is `<module> (<file>)`, the file relative to the include path nearest it.
fn similar_modules(
    program: &ResolvedProgram,
    include_paths: &[PathBuf],
    module: &str,
) -> Vec<String> {
    let bases: Vec<PathBuf> = include_paths
        .iter()
        .map(|base| dunce::canonicalize(base).unwrap_or_else(|_| base.clone()))
        .collect();
    let last = |m: &str| m.rsplit('.').next().unwrap_or(m).to_lowercase();
    let wanted = last(module);
    let mut found: Vec<String> = Vec::new();
    for (path, _, ast) in &program.sources {
        for item in &ast.items {
            let Item::Module(declared, _) = item else {
                continue;
            };
            let declared = declared.0.join(".");
            let have = last(&declared);
            let inside = |long: &str, short: &str| short.len() >= 4 && long.contains(short);
            let like = have == wanted
                || inside(&have, &wanted)
                || inside(&wanted, &have)
                || edit_distance(&declared, module) <= 2;
            if !like || declared == module {
                continue;
            }
            let shown = bases
                .iter()
                .filter_map(|base| path.strip_prefix(base).ok())
                .min_by_key(|rel| rel.components().count())
                .unwrap_or(path);
            // `/` on every platform, so a hint reads the same as the import paths it sits beside.
            let shown: Vec<String> = shown
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            found.push(format!("{declared} ({})", shown.join("/")));
        }
    }
    found.sort();
    found.dedup();
    found
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(diag + usize::from(ca != *cb));
            diag = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// Convert a dotted module path to a file path and search `include_paths`.
///
/// `shared.actors` → `shared/actors.rdra`
fn resolve_import_path(dotted: &DottedName, include_paths: &[PathBuf]) -> Option<PathBuf> {
    let mut rel = PathBuf::new();
    for segment in &dotted.0 {
        rel.push(segment);
    }
    let rel = rel.with_extension("rdra");

    for base in include_paths {
        let candidate = base.join(&rel);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

/// The text of the file at `path`: its entry of `overlays`, unsaved editor text, or else what
/// is on disk.
pub fn read_source(
    path: &std::path::Path,
    overlays: Option<&HashMap<PathBuf, String>>,
) -> std::io::Result<String> {
    if let Some(overlays) = overlays {
        if let Some(text) = overlays.get(path) {
            return Ok(text.clone());
        }
        if let Ok(canon) = dunce::canonicalize(path) {
            if let Some(text) = overlays.get(&canon) {
                return Ok(text.clone());
            }
        }
        for (key, text) in overlays {
            let same = dunce::canonicalize(key)
                .ok()
                .zip(dunce::canonicalize(path).ok())
                .is_some_and(|(a, b)| a == b)
                || key == path;
            if same {
                return Ok(text.clone());
            }
        }
    }
    std::fs::read_to_string(path)
}

/// The AST of one parsed file, reporting its parse errors as errors and its deprecated forms
/// (already rewritten in the AST) as `DeprecatedSyntax` warnings.
fn take_parsed(
    parsed: Parsed,
    id: SourceId,
    path: &std::path::Path,
    diags: &mut Vec<Diagnostic>,
) -> Ast {
    let path = path.display().to_string();
    for err in &parsed.errors {
        diags.push(Diagnostic::error_at(
            RdraError::SyntaxError {
                path: path.clone(),
                msg: format_parse_error(err),
            },
            LocatedSpan::new(id, err.span()),
        ));
    }
    for deprecation in parsed.deprecations {
        diags.push(Diagnostic::warning_at(
            RdraError::DeprecatedSyntax {
                path: path.clone(),
                msg: deprecation.message,
            },
            LocatedSpan::new(id, deprecation.span),
        ));
    }
    parsed.ast
}

/// Build a semantic model from located items collected across source files.
pub fn build_merged_model(
    program: &ResolvedProgram,
    include_paths: &[PathBuf],
) -> (SemanticModel, Vec<Diagnostic>) {
    let mut all_diags: Vec<Diagnostic> = vec![];
    let mut located_items: Vec<(SourceId, Item)> = Vec::new();
    // (kind, id, module_path) — same id is allowed across different modules.
    let mut seen_ids: HashSet<(String, String, Option<String>)> = HashSet::new();

    let (mut import_scopes, scope_diags) =
        crate::import_scope::build_import_scopes(&program.sources);
    for d in scope_diags {
        match d.kind {
            crate::import_scope::ImportScopeDiagKind::UnknownSelect { name, module } => {
                all_diags.push(Diagnostic::error_at(
                    RdraError::UnknownImportName { name, module },
                    LocatedSpan::new(d.source_id, d.span),
                ));
            }
            crate::import_scope::ImportScopeDiagKind::UnknownModule { module } => {
                let similar = similar_modules(program, include_paths, &module);
                let similar = match similar.is_empty() {
                    true => String::new(),
                    false => format!("; similar modules: {}", similar.join(", ")),
                };
                all_diags.push(Diagnostic::error_at(
                    RdraError::UnknownImportModule { module, similar },
                    LocatedSpan::new(d.source_id, d.span),
                ));
            }
            crate::import_scope::ImportScopeDiagKind::DuplicateModule { module } => {
                all_diags.push(Diagnostic::error_at(
                    RdraError::DuplicateModule { module },
                    LocatedSpan::new(d.source_id, d.span),
                ));
            }
            crate::import_scope::ImportScopeDiagKind::DuplicateAlias { alias } => {
                all_diags.push(Diagnostic::error_at(
                    RdraError::DuplicateAlias { alias },
                    LocatedSpan::new(d.source_id, d.span),
                ));
            }
            crate::import_scope::ImportScopeDiagKind::DuplicateVisible { name, .. } => {
                all_diags.push(Diagnostic::error_at(
                    RdraError::DuplicateDefinition { id: name },
                    LocatedSpan::new(d.source_id, d.span),
                ));
            }
        }
    }

    // The items of every source, except the module and import lines. An overlay's program is
    // elaborated to the whole lower model first, so that an entity of the overlay with the name
    // of an upper entity is read as its extension and not as a duplicate.
    let mut all_items: Vec<(SourceId, Item)> = Vec::new();
    for (source_id, (_path, _src, ast)) in program.sources.iter().enumerate() {
        for item in &ast.items {
            if !matches!(item, Item::Module(_, _) | Item::Import(_)) {
                all_items.push((source_id, item.clone()));
            }
        }
    }
    let mut extensions: Vec<(SourceId, InstanceDecl)> = Vec::new();
    if !program.upper.is_empty() {
        crate::layer::share_scopes(&mut import_scopes, &all_items, &program.upper);
        let elaborated =
            crate::layer::elaborate(all_items, &program.upper, &import_scopes, &mut all_diags);
        all_items = elaborated.items;
        extensions = elaborated.extensions;
    }

    for (source_id, item) in all_items {
        match &item {
            Item::Instance(inst) => {
                let module = import_scopes
                    .module_for_source(source_id)
                    .map(str::to_string);
                let key = (inst.kind.name().to_string(), inst.id.clone(), module);
                if seen_ids.contains(&key) {
                    all_diags.push(Diagnostic::error_at(
                        RdraError::DuplicateDefinition {
                            id: inst.id.clone(),
                        },
                        LocatedSpan::new(source_id, inst.span.clone()),
                    ));
                } else {
                    seen_ids.insert(key);
                    located_items.push((source_id, item));
                }
            }
            Item::Predicate(_) | Item::Property(_) => {
                located_items.push((source_id, item));
            }
            Item::Module(_, _) | Item::Import(_) => {}
        }
    }

    let (model, mut model_diags) =
        crate::analysis::build_model_layered(&located_items, &extensions, import_scopes);
    name_missing_imports(&model, &mut model_diags);
    all_diags.extend(model_diags);

    (model, all_diags)
}

/// Gives the first `UndefinedSymbol` of a file per module the hint `add import <module>`,
/// when one loaded module the file does not import declares the name.
fn name_missing_imports(model: &SemanticModel, diags: &mut [Diagnostic]) {
    let mut hinted: HashSet<(SourceId, String)> = HashSet::new();
    for d in diags {
        let (RdraError::UndefinedSymbol { id, import }, Some(at)) = (&mut d.error, &d.location)
        else {
            continue;
        };
        let name = id.rsplit("::").next().unwrap_or(id);
        let Some(module) = model.import_scopes.unimported_declarer(at.source_id, name) else {
            continue;
        };
        if hinted.insert((at.source_id, module.to_string())) {
            *import = Some(module.to_string());
        }
    }
}

/// Return the union of the causal chains starting at the named events, with the
/// model elements those chains touch. Unknown ids add nothing.
pub fn reachable_from_events(model: &SemanticModel, event_ids: &[String]) -> HashSet<NodeRef> {
    reachable_from_event_keys(model, event_keys(model, event_ids))
}

/// Return the causal chains starting at `events`, with their diagram context.
/// A BUC reached as context does not start its other use cases, and `relate`
/// edges do not expand the chain.
pub fn reachable_from_event_keys(
    model: &SemanticModel,
    events: impl IntoIterator<Item = EventKey>,
) -> HashSet<NodeRef> {
    let graph = EventChainGraph::new(model);
    let (mut nodes, use_cases) = graph.walk(events);
    graph.add_context(&mut nodes, &use_cases);
    nodes
}

/// The use case keys of the named event chains: direct raisers first, then each
/// trigger wave, sorted by id within a wave. Each use case appears once.
pub fn event_chain_use_case_keys(model: &SemanticModel, event_ids: &[String]) -> Vec<UseCaseKey> {
    EventChainGraph::new(model)
        .walk(event_keys(model, event_ids))
        .1
}

/// The use case ids of the named event chains: direct raisers first, then each
/// trigger wave, sorted by id within a wave. Each use case appears once.
pub fn event_chain_use_cases(model: &SemanticModel, event_ids: &[String]) -> Vec<String> {
    event_chain_use_case_keys(model, event_ids)
        .into_iter()
        .map(|key| model.use_cases[key].id.clone())
        .collect()
}

fn event_keys<'a>(
    model: &'a SemanticModel,
    ids: &'a [String],
) -> impl Iterator<Item = EventKey> + 'a {
    ids.iter().filter_map(|id| {
        let NodeRef::Event(key) = model.symbols.lookup_qualified(&Kind::Event, id)? else {
            return None;
        };
        Some(*key)
    })
}

struct EventChainGraph<'a> {
    model: &'a SemanticModel,
    outgoing: HashMap<&'a NodeRef, Vec<&'a Relation>>,
    incoming: HashMap<&'a NodeRef, Vec<&'a Relation>>,
    navigation: HashMap<UseCaseKey, Vec<&'a Relation>>,
}

impl<'a> EventChainGraph<'a> {
    fn new(model: &'a SemanticModel) -> Self {
        let mut graph = Self {
            model,
            outgoing: HashMap::new(),
            incoming: HashMap::new(),
            navigation: HashMap::new(),
        };
        for rel in &model.relations {
            graph.outgoing.entry(&rel.from).or_default().push(rel);
            graph.incoming.entry(&rel.to).or_default().push(rel);
            if let (RelKind::Navigates, Some(NodeRef::UseCase(key))) = (&rel.kind, &rel.via) {
                graph.navigation.entry(*key).or_default().push(rel);
            }
        }
        graph
    }

    fn outgoing(&self, node: &NodeRef) -> impl Iterator<Item = &'a Relation> + '_ {
        self.outgoing.get(node).into_iter().flatten().copied()
    }

    fn incoming(&self, node: &NodeRef) -> impl Iterator<Item = &'a Relation> + '_ {
        self.incoming.get(node).into_iter().flatten().copied()
    }

    fn walk(
        &self,
        events: impl IntoIterator<Item = EventKey>,
    ) -> (HashSet<NodeRef>, Vec<UseCaseKey>) {
        let mut events: HashSet<_> = events.into_iter().map(NodeRef::Event).collect();
        let mut nodes = HashSet::new();
        let mut ordered = Vec::new();
        for event in &events {
            for rel in self.incoming(event).filter(|r| r.kind == RelKind::Raises) {
                match rel.from {
                    NodeRef::UseCase(key) if nodes.insert(rel.from.clone()) => ordered.push(key),
                    NodeRef::ExtSystem(_) => {
                        nodes.insert(rel.from.clone());
                    }
                    _ => {}
                }
            }
        }
        ordered.sort_unstable_by_key(|key| &self.model.use_cases[*key].id);

        let mut triggered = HashSet::new();
        let mut wave = Vec::new();
        while !events.is_empty() {
            for event in events.drain() {
                if !nodes.insert(event.clone()) {
                    continue;
                }
                for rel in self
                    .outgoing(&event)
                    .filter(|r| r.kind == RelKind::Triggers)
                {
                    match rel.to {
                        NodeRef::UseCase(key) => wave.push(key),
                        NodeRef::Buc(_) => {
                            self.expand_triggered_buc(&rel.to, &mut nodes, &mut wave)
                        }
                        NodeRef::ExtSystem(_) => {
                            nodes.insert(rel.to.clone());
                        }
                        _ => {}
                    }
                }
            }
            wave.sort_unstable_by_key(|key| &self.model.use_cases[*key].id);
            for key in wave.drain(..) {
                if !triggered.insert(key) {
                    continue;
                }
                let uc = NodeRef::UseCase(key);
                events.extend(
                    self.outgoing(&uc)
                        .filter(|rel| rel.kind == RelKind::Raises)
                        .map(|rel| rel.to.clone()),
                );
                if nodes.insert(uc) {
                    ordered.push(key);
                }
            }
        }
        (nodes, ordered)
    }

    fn expand_triggered_buc(
        &self,
        buc: &NodeRef,
        nodes: &mut HashSet<NodeRef>,
        wave: &mut Vec<UseCaseKey>,
    ) {
        let mut pending = vec![buc.clone()];
        while let Some(parent) = pending.pop() {
            if !nodes.insert(parent.clone()) {
                continue;
            }
            for rel in self.outgoing(&parent) {
                match (&parent, &rel.kind, &rel.to) {
                    (NodeRef::Buc(_), RelKind::Contains, NodeRef::Flow(_))
                    | (NodeRef::Flow(_), RelKind::Contains, NodeRef::Step(_)) => {
                        pending.push(rel.to.clone());
                    }
                    (NodeRef::Buc(_), RelKind::Contains, NodeRef::UseCase(key))
                    | (NodeRef::Step(_), RelKind::Covers, NodeRef::UseCase(key)) => wave.push(*key),
                    _ => {}
                }
            }
        }
    }

    fn add_context(&self, nodes: &mut HashSet<NodeRef>, use_cases: &[UseCaseKey]) {
        let mut pending: Vec<_> = nodes.iter().cloned().collect();
        for key in use_cases {
            for rel in self.navigation.get(key).into_iter().flatten() {
                pending.extend(
                    [rel.from.clone(), rel.to.clone()]
                        .into_iter()
                        .filter(|n| nodes.insert(n.clone())),
                );
            }
        }
        while let Some(node) = pending.pop() {
            for rel in self.outgoing(&node) {
                if matches!(
                    (&rel.kind, &node),
                    (
                        RelKind::Reads
                            | RelKind::Creates
                            | RelKind::Updates
                            | RelKind::Deletes
                            | RelKind::RequiresMedium
                            | RelKind::RequiresPermission,
                        NodeRef::UseCase(_) | NodeRef::Api(_)
                    ) | (RelKind::Displays | RelKind::Invokes, NodeRef::UseCase(_))
                        | (RelKind::Contains | RelKind::Shows, NodeRef::Screen(_))
                        | (RelKind::MapsField, NodeRef::Field(_))
                        | (
                            RelKind::Request | RelKind::Response | RelKind::ErrorResponse,
                            NodeRef::Api(_)
                        )
                ) && nodes.insert(rel.to.clone())
                {
                    pending.push(rel.to.clone());
                }
            }
        }

        let mut upward: Vec<_> = use_cases.iter().copied().map(NodeRef::UseCase).collect();
        let mut ancestors = HashSet::new();
        while let Some(member) = upward.pop() {
            for rel in self.incoming(&member) {
                let is_container = matches!(
                    (&rel.from, &rel.kind, &member),
                    (
                        NodeRef::Buc(_),
                        RelKind::Contains,
                        NodeRef::UseCase(_) | NodeRef::Flow(_)
                    ) | (NodeRef::Flow(_), RelKind::Contains, NodeRef::Step(_))
                        | (NodeRef::Step(_), RelKind::Covers, NodeRef::UseCase(_))
                );
                if is_container && ancestors.insert(rel.from.clone()) {
                    upward.push(rel.from.clone());
                }
            }
        }
        for ancestor in &ancestors {
            if matches!(ancestor, NodeRef::Buc(_)) {
                for rel in self
                    .outgoing(ancestor)
                    .filter(|r| r.kind == RelKind::Belongs)
                {
                    nodes.insert(rel.to.clone());
                }
            }
        }
        nodes.extend(ancestors);

        let model = self.model;
        let implicit_writes = model
            .column_effects
            .iter()
            .map(|e| (e.origin, e.entity))
            .chain(model.column_choices.iter().map(|c| (c.origin, c.entity)))
            .chain(model.links.iter().map(|l| (l.origin, l.child)))
            .chain(
                model
                    .proposition_effects
                    .iter()
                    .map(|e| (e.origin, e.entity)),
            );
        for (origin, entity) in implicit_writes {
            if nodes.contains(&NodeRef::UseCase(origin)) {
                nodes.insert(NodeRef::Entity(entity));
            }
        }

        for transition in &self.model.state_transitions {
            if nodes.contains(&NodeRef::UseCase(transition.usecase)) {
                nodes.insert(NodeRef::Entity(transition.entity));
                nodes.extend(
                    [&transition.from, &transition.to]
                        .into_iter()
                        .filter_map(|value| {
                            crate::state_key(
                                self.model,
                                transition.entity,
                                &transition.column,
                                value,
                            )
                        })
                        .map(NodeRef::State),
                );
            }
        }
        let mut boundaries = HashSet::new();
        for rel in &self.model.relations {
            if !nodes.contains(&rel.to) {
                continue;
            }
            match (&rel.kind, &rel.from) {
                (RelKind::Performs, NodeRef::Actor(_)) | (RelKind::Triggers, NodeRef::Timer(_)) => {
                    boundaries.insert(rel.from.clone());
                }
                (RelKind::AppliesTo | RelKind::Guards, NodeRef::Condition(key)) => {
                    boundaries.insert(rel.from.clone());
                    boundaries.extend(
                        crate::analysis::condition_edges(self.model, *key)
                            .into_iter()
                            .filter_map(|edge| match edge {
                                CombinesTarget::Variation(key) => Some(NodeRef::Variation(key)),
                                CombinesTarget::StateModel { .. } => None,
                            }),
                    );
                }
                _ => {}
            }
        }
        nodes.extend(boundaries);
    }
}

/// Return the union of the closures of the BUCs `buc_ids` names. An id that names no BUC
/// adds nothing. When `buc_ids` is empty the result is an empty set (callers should treat
/// that as "show everything" / `Scope::Whole`).
pub fn reachable_from_bucs(
    model: &SemanticModel,
    buc_ids: &[String],
) -> HashSet<crate::model::NodeRef> {
    use crate::model::NodeRef;
    let bucs =
        buc_ids
            .iter()
            .filter_map(|id| match model.symbols.lookup_qualified(&Kind::Buc, id) {
                Some(NodeRef::Buc(buc)) => Some(*buc),
                _ => None,
            });
    reachable_from_buc_keys(model, bucs)
}

/// Return the union of the closures of `bucs`. The closure of a BUC is every `NodeRef`
/// reachable from it via RDRA relations (forward BFS only), the events that trigger a use case
/// in it, and the actors, timers, external systems and conditions that enter it directly.
/// ER entity-to-entity relations (Relate*) are intentionally excluded so that shared
/// entities don't pull in unrelated BUCs through the ER graph.
pub fn reachable_from_buc_keys(
    model: &SemanticModel,
    bucs: impl IntoIterator<Item = crate::model::BucKey>,
) -> HashSet<crate::model::NodeRef> {
    use crate::model::{NodeRef, RelKind};
    let mut forward: HashMap<&NodeRef, Vec<&NodeRef>> = HashMap::new();
    for rel in &model.relations {
        if !matches!(
            rel.kind,
            RelKind::RelateOneToOne
                | RelKind::RelateOneToMany
                | RelKind::RelateManyToOne
                | RelKind::RelateManyToMany
        ) {
            forward.entry(&rel.from).or_default().push(&rel.to);
        }
    }

    let mut union = HashSet::new();
    for buc_key in bucs {
        let start = NodeRef::Buc(buc_key);
        let mut visited: HashSet<NodeRef> = HashSet::from([start.clone()]);
        let mut queue = vec![start];
        while let Some(current) = queue.pop() {
            for to in forward.get(&current).into_iter().flatten() {
                if visited.insert((*to).clone()) {
                    queue.push((*to).clone());
                }
            }
        }

        // 閉包内のユースケースを起動するイベント（外部システムからの inbound）も閉包に入れる。
        // 前向き BFS は inbound イベントに到達しない。
        let inbound: Vec<NodeRef> = model
            .relations
            .iter()
            .filter(|rel| {
                rel.kind == RelKind::Triggers
                    && matches!(rel.from, NodeRef::Event(_))
                    && visited.contains(&rel.to)
            })
            .map(|rel| rel.from.clone())
            .collect();
        visited.extend(inbound);

        // 第2パス: 起点 BUC に直接 performs している Actor と、閉包内へ入る Timer（triggers）/
        // 外部システム（raises）/ 条件（applies_to）を追加する（推移的探索はしない — 他 BUC への連鎖を防ぐ）。
        // 条件はそのバリエーションも連れてくる（バリエーションは関係では閉包に入らない）。
        let buc_ref = NodeRef::Buc(buc_key);
        let mut sources = Vec::new();
        for rel in &model.relations {
            let enters = match (&rel.kind, &rel.from) {
                (RelKind::Performs, _) => rel.to == buc_ref,
                (RelKind::Triggers, NodeRef::Timer(_))
                | (RelKind::Raises, NodeRef::ExtSystem(_))
                | (RelKind::AppliesTo | RelKind::Guards, NodeRef::Condition(_)) => {
                    visited.contains(&rel.to)
                }
                _ => false,
            };
            if enters {
                if let NodeRef::Condition(condition) = &rel.from {
                    for edge in crate::analysis::condition_edges(model, *condition) {
                        if let crate::model::CombinesTarget::Variation(variation) = edge {
                            sources.push(NodeRef::Variation(variation));
                        }
                    }
                }
                sources.push(rel.from.clone());
            }
        }
        visited.extend(sources);
        union.extend(visited);
    }
    union
}

#[cfg(test)]
mod tests;
