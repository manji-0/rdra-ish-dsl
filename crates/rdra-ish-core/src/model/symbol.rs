use rdra_ish_syntax::ast::Kind;
use std::collections::HashMap;

use super::refs::NodeRef;

/// The result of an unqualified symbol lookup.
pub enum LookupResult<'a> {
    /// Exactly one node with this id.
    Found(&'a NodeRef),
    /// No node with this id.
    NotFound,
    /// Multiple nodes with this id (different kinds or modules). Carries labels.
    Ambiguous(Vec<&'static str>),
}

/// One registered symbol, optionally tagged with its declaring module path.
#[derive(Debug, Clone)]
pub struct SymbolEntry {
    pub node: NodeRef,
    /// `module shared.actors` path, if the declaring file had a module decl.
    pub module: Option<String>,
}

/// Symbol table that allows the same identifier to be reused across different
/// kinds and across different modules.
///
/// Qualified references (`usecase::Add`) resolve when unique for that kind.
/// Module-scoped lookup disambiguates same-kind ids from different modules.
#[derive(Debug, Default, Clone)]
pub struct SymbolTable {
    by_id: HashMap<std::string::String, Vec<SymbolEntry>>,
}

impl SymbolTable {
    /// Insert a node.
    ///
    /// Returns `true` when a node of the **same kind** with the same id already
    /// exists in the **same module** (or both lack a module). Cross-kind and
    /// cross-module duplicates are allowed.
    pub fn insert(&mut self, id: std::string::String, node: NodeRef) -> bool {
        self.insert_in_module(id, node, None)
    }

    pub fn insert_in_module(
        &mut self,
        id: std::string::String,
        node: NodeRef,
        module: Option<String>,
    ) -> bool {
        if self.declares(&id, node.kind_tag(), module.as_deref()) {
            return true;
        }
        self.by_id
            .entry(id)
            .or_default()
            .push(SymbolEntry { node, module });
        false
    }

    /// Whether a node of `kind` (a [`NodeRef::kind_tag`]) with this id is already declared in
    /// `module`.
    pub fn declares(&self, id: &str, kind: &str, module: Option<&str>) -> bool {
        self.by_id.get(id).is_some_and(|entries| {
            entries
                .iter()
                .any(|e| e.node.kind_tag() == kind && e.module.as_deref() == module)
        })
    }

    /// Unqualified lookup across all modules/kinds.
    pub fn lookup(&self, id: &str) -> LookupResult<'_> {
        match self.by_id.get(id) {
            None => LookupResult::NotFound,
            Some(v) if v.len() == 1 => LookupResult::Found(&v[0].node),
            Some(v) => LookupResult::Ambiguous(v.iter().map(|e| e.node.kind_tag()).collect()),
        }
    }

    /// Look up `id` preferring a specific module path.
    pub fn lookup_in_module(&self, id: &str, module: &str) -> Option<&NodeRef> {
        let entries = self.by_id.get(id)?;
        let matches: Vec<_> = entries
            .iter()
            .filter(|e| e.module.as_deref() == Some(module))
            .collect();
        match matches.as_slice() {
            [only] => Some(&only.node),
            _ => None,
        }
    }

    /// Kind-qualified lookup: `kind::id`.
    /// Prefer a unique match; if multiple modules define the same kind+id, None.
    pub fn lookup_qualified(&self, kind: &Kind, id: &str) -> Option<&NodeRef> {
        let entries = self.by_id.get(id)?;
        let matches: Vec<_> = entries
            .iter()
            .filter(|e| e.node.kind().as_ref() == Some(kind))
            .collect();
        match matches.as_slice() {
            [only] => Some(&only.node),
            _ => None,
        }
    }

    /// Kind + module disambiguation.
    pub fn lookup_qualified_in_module(
        &self,
        kind: &Kind,
        id: &str,
        module: &str,
    ) -> Option<&NodeRef> {
        self.by_id.get(id)?.iter().find_map(|e| {
            (e.module.as_deref() == Some(module) && e.node.kind().as_ref() == Some(kind))
                .then_some(&e.node)
        })
    }

    /// Namespace-qualified lookup: `a.Foo` → look up the last segment.
    /// Returns `None` when the id is missing or ambiguous.
    pub fn resolve_qref(&self, parts: &[std::string::String]) -> Option<&NodeRef> {
        let id = parts.last()?;
        match self.lookup(id) {
            LookupResult::Found(n) => Some(n),
            _ => None,
        }
    }

    /// Simple presence check by bare id (any kind).
    pub fn get(&self, id: &str) -> Option<&NodeRef> {
        match self.lookup(id) {
            LookupResult::Found(n) => Some(n),
            _ => None,
        }
    }
}
