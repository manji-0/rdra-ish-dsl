use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use rdra_ish_core::model::{NodeRef, RelKind, UseCaseKey};
use rdra_ish_core::tx::infer_usecase_transactions;
use rdra_ish_core::{reachable_from_bucs, reachable_from_events, SemanticModel};
use rdra_ish_syntax::ast::Kind;

use super::ir::{
    DomainModel, FieldType, FnDecl, InputType, Obligation, OutKind, RecordKind, RowKey,
};

/// Roots of a JSON projection. IDs are model identifiers, not generated type names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JsonSlice {
    pub bucs: Vec<String>,
    pub usecases: Vec<String>,
    pub entities: Vec<String>,
    pub events: Vec<String>,
}

impl JsonSlice {
    pub fn is_empty(&self) -> bool {
        self.bucs.is_empty()
            && self.usecases.is_empty()
            && self.entities.is_empty()
            && self.events.is_empty()
    }
}

#[derive(Default)]
struct Access<'m> {
    entities: BTreeSet<&'m str>,
    dtos: BTreeSet<&'m str>,
}

fn accesses(model: &SemanticModel) -> BTreeMap<UseCaseKey, Access<'_>> {
    let mut by_source: HashMap<&NodeRef, Access<'_>> = HashMap::new();
    for r in &model.relations {
        match (&r.kind, &r.to) {
            (RelKind::Reads, NodeRef::Entity(e)) => {
                by_source
                    .entry(&r.from)
                    .or_default()
                    .entities
                    .insert(&model.entities[*e].id);
            }
            (RelKind::Request | RelKind::Response | RelKind::ErrorResponse, NodeRef::Dto(d)) => {
                by_source
                    .entry(&r.from)
                    .or_default()
                    .dtos
                    .insert(&model.dtos[*d].id);
            }
            _ => {}
        }
    }
    let mut by_usecase = BTreeMap::<_, Access<'_>>::new();
    for (uc, _) in &model.use_cases {
        if let Some(access) = by_source.remove(&NodeRef::UseCase(uc)) {
            by_usecase.insert(uc, access);
        }
    }
    for r in &model.relations {
        if let (RelKind::Invokes, NodeRef::UseCase(uc), NodeRef::Api(_)) = (&r.kind, &r.from, &r.to)
        {
            if let Some(api) = by_source.get(&r.to) {
                let access = by_usecase.entry(*uc).or_default();
                access.entities.extend(&api.entities);
                access.dtos.extend(&api.dtos);
            }
        }
    }
    for tx in infer_usecase_transactions(model) {
        by_usecase
            .entry(tx.usecase)
            .or_default()
            .entities
            .extend(tx.writes().map(|w| model.entities[w.entity].id.as_str()));
    }
    by_usecase
}

pub(super) struct Projection<'a> {
    pub(super) usecases: BTreeSet<&'a str>,
    pub(super) events: BTreeSet<&'a str>,
    pub(super) names: BTreeSet<&'a str>,
    entities: BTreeSet<&'a str>,
    has_functions: bool,
}

impl<'a> Projection<'a> {
    pub(super) fn new(
        model: &'a SemanticModel,
        domain: &'a DomainModel,
        roots: &'a JsonSlice,
    ) -> Self {
        let accesses = accesses(model);
        let root_entities: BTreeSet<_> = roots.entities.iter().map(String::as_str).collect();
        let mut event_ids = BTreeSet::new();
        let mut ucs = BTreeSet::new();
        for node in reachable_from_events(model, &roots.events) {
            match node {
                NodeRef::UseCase(uc) => {
                    ucs.insert(uc);
                }
                NodeRef::Event(event) => {
                    event_ids.insert(event);
                }
                _ => {}
            }
        }
        ucs.extend(
            reachable_from_bucs(model, &roots.bucs)
                .into_iter()
                .filter_map(|node| match node {
                    NodeRef::UseCase(uc) => Some(uc),
                    _ => None,
                }),
        );
        ucs.extend(roots.usecases.iter().filter_map(|id| {
            match model.symbols.lookup_qualified(&Kind::UseCase, id) {
                Some(NodeRef::UseCase(uc)) => Some(*uc),
                _ => None,
            }
        }));
        ucs.extend(
            accesses
                .iter()
                .filter(|(_, access)| !access.entities.is_disjoint(&root_entities))
                .map(|(&uc, _)| uc),
        );

        let mut entities = root_entities;
        let mut dtos = BTreeSet::new();
        for uc in &ucs {
            if let Some(access) = accesses.get(uc) {
                entities.extend(&access.entities);
                dtos.extend(&access.dtos);
            }
        }
        for r in &model.relations {
            if let (RelKind::Raises, NodeRef::UseCase(uc), NodeRef::Event(event)) =
                (&r.kind, &r.from, &r.to)
            {
                if ucs.contains(uc) {
                    event_ids.insert(*event);
                }
            }
        }
        let event_ids: BTreeSet<_> = event_ids
            .iter()
            .map(|&e| model.events[e].id.as_str())
            .collect();
        let usecases: BTreeSet<_> = ucs
            .iter()
            .map(|&uc| model.use_cases[uc].id.as_str())
            .collect();
        let mut events = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut has_functions = false;
        for f in domain
            .fns
            .iter()
            .filter(|f| usecases.contains(f.usecase.as_str()))
        {
            has_functions = true;
            entities.extend(f.rows.iter().chain(&f.elems).map(|row| row.entity.as_str()));
            names.extend(f.inputs.iter().filter_map(|i| match &i.ty {
                InputType::Value(ty) => reference(ty),
                InputType::Rows(name) => Some(name.as_str()),
            }));
            names.extend(result_fields(f).map(|(_, ty)| ty));
            events.extend(f.raises.iter().map(|r| r.ty.as_str()));
            events.extend(f.event_in.iter().map(|e| e.ty.as_str()));
        }
        for mark in domain
            .marks
            .iter()
            .filter(|m| usecases.contains(m.usecase.as_str()))
        {
            entities.insert(&mark.entity);
            names.insert(&mark.id_ty);
        }
        for event in &domain.events {
            if events.contains(event.name.as_str()) || event_ids.contains(event.id.as_str()) {
                events.insert(&event.name);
                entities.extend(event.fields.iter().map(|f| f.entity.as_str()));
                names.extend(event.fields.iter().map(|f| f.id_ty.as_str()));
            }
        }
        close_types(domain, &mut entities, &dtos, &mut names);
        Self {
            usecases,
            events,
            names,
            entities,
            has_functions,
        }
    }

    pub(super) fn keeps_obligation(&self, o: &Obligation) -> bool {
        let subject = &o.subject;
        subject
            .entity
            .iter()
            .chain(&subject.parent)
            .any(|e| self.entities.contains(e.as_str()))
            || (subject.usecases.iter()).any(|uc| self.usecases.contains(uc.as_str()))
            || (subject.kind == "run-marks"
                && o.name
                    .strip_prefix("RunMarks_")
                    .is_some_and(|uc| self.usecases.contains(uc)))
            || (self.has_functions
                && match subject.kind {
                    "transaction" | "rule-checks" | "not-met" => true,
                    "complete-rows" => o
                        .name
                        .strip_prefix("CompleteRows_")
                        .is_some_and(|ty| self.names.contains(ty)),
                    _ => false,
                })
    }
}

fn reference(ty: &FieldType) -> Option<&str> {
    match ty {
        FieldType::Scalar(_) => None,
        FieldType::Id(name) | FieldType::Enum(name) => Some(name),
    }
}

fn close_types<'a>(
    domain: &'a DomainModel,
    entities: &mut BTreeSet<&'a str>,
    dtos: &BTreeSet<&str>,
    names: &mut BTreeSet<&'a str>,
) {
    loop {
        let before = (entities.len(), names.len());
        for id in &domain.ids {
            if entities.contains(id.entity.as_str()) || names.contains(id.name.as_str()) {
                entities.insert(&id.entity);
                names.insert(&id.name);
                names.extend(id.alias.as_deref());
                names.extend(id.parts.iter().filter_map(|f| reference(&f.ty)));
            }
        }
        for record in &domain.records {
            let keep = match record.kind {
                RecordKind::Entity => entities.contains(record.id.as_str()),
                RecordKind::Dto => dtos.contains(record.id.as_str()),
            } || names.contains(record.name.as_str())
                || names.contains(record.stored().0.as_str());
            if keep {
                if record.kind == RecordKind::Entity {
                    entities.insert(&record.id);
                }
                names.insert(&record.name);
                names.extend(record.fields.iter().filter_map(|f| reference(&f.ty)));
                names.extend(record.lists.iter().map(|list| list.of.as_str()));
            }
        }
        for s in &domain.sums {
            let declared = [&s.name, &s.row, &s.kind]
                .into_iter()
                .chain(s.variants.iter().map(|v| &v.name));
            if entities.contains(s.entity.as_str())
                || declared.clone().any(|name| names.contains(name.as_str()))
            {
                entities.insert(&s.entity);
                names.extend(declared.map(String::as_str));
                names.extend(s.row_fields.iter().filter_map(|f| reference(&f.ty)));
            }
        }
        if (entities.len(), names.len()) == before {
            break;
        }
    }
}

pub(super) fn result_fields(f: &FnDecl) -> impl Iterator<Item = (Cow<'_, str>, &str)> {
    f.outputs
        .iter()
        .filter_map(|out| {
            let ty = match &out.kind {
                OutKind::Row { ty, .. }
                | OutKind::Deleted {
                    id: Some(RowKey { ty, .. }),
                    ..
                } => ty.as_str(),
                OutKind::Deleted { id: None, .. } => return None,
            };
            Some((Cow::Borrowed(out.name.as_str()), ty))
        })
        .chain(
            f.outputs
                .iter()
                .map(|out| (Cow::Owned(out.expected_name()), "ExpectedSource")),
        )
        .chain((f.each.iter().flat_map(|e| e.lists())).map(|list| {
            (
                Cow::Borrowed(list.field.as_str()),
                f.row(list.elem).ty.as_str(),
            )
        }))
        .chain(
            f.marks_out
                .iter()
                .map(|m| (Cow::Borrowed(m.name.as_str()), m.ty.as_str())),
        )
        .chain(
            f.raises
                .iter()
                .map(|e| (Cow::Owned(super::snake(&e.ty)), e.ty.as_str())),
        )
        .chain(
            f.marks_ended()
                .into_iter()
                .map(|(m, name)| (Cow::Owned(name), m.ty.as_str())),
        )
}
