//! What a result commits, as data (docs/design/algebraic-codegen.md, "Committing a result"):
//! the model-wide types of a row, an id, a run mark, and an event of any kind, and per result
//! type the rows, marks, and events it writes. Computed here once, so the three printers list
//! the same writes in the same order.

pub(super) mod go;
pub(super) mod rust;
pub(super) mod ts;

use super::ir::{
    Assigned, DomainModel, Expected, Field, FnDecl, KeyDecl, OutKind, RecordKind, RowKey, RowOut,
};

/// The names the commit part declares, claimed after the model's names (`_` appended on a
/// collision): the types, Rust's trait and error, Go's interface, and the helper.
const NAMES: [&str; 13] = [
    "StoredRow",
    "StoredId",
    "RowWrite",
    "RunMark",
    "MarkWrite",
    "RaisedEvent",
    "Writes",
    "IntoWrites",
    "Committable",
    "CommitStore",
    "CommitFailed",
    "CommitWrites",
    // The type parameter of Rust's functions over a store.
    "S",
];

/// The derived names of the commit part, for every language.
pub(super) fn derived_names() -> Vec<super::DerivedName> {
    NAMES
        .iter()
        .map(|n| super::DerivedName {
            key: format!("writes:{n}"),
            name: (*n).to_string(),
            by: format!("the commit type {n}"),
        })
        .collect()
}

/// The name claimed for `base`, one of [`NAMES`].
pub(super) fn name(domain: &DomainModel, base: &str) -> String {
    domain
        .derived(&format!("writes:{base}"))
        .unwrap_or(base)
        .to_string()
}

/// An entity as a store holds it.
pub(super) struct Stored<'d> {
    /// The entity's id, as the model spells it.
    pub entity: &'d str,
    /// Its row type: `<Entity>Row`, or the record itself.
    pub row: &'d str,
    /// The domain type that converts to `row`: a state type, or a record with a row of its
    /// own. `None` for a record that is its own row.
    pub domain: Option<&'d str>,
    /// The id type and the row fields that hold it; `None` when the entity has no primary key.
    pub key: Option<RowKey>,
}

/// The run marks of one split use case on one entity.
pub(super) struct Mark<'d> {
    /// `<UseCase><Entity>`: the case of the mark types.
    pub case: String,
    pub usecase: &'d str,
    pub entity: &'d str,
    pub id_ty: &'d str,
}

/// Every entity, run mark, and event a commit can write.
pub(super) struct Model<'d> {
    pub stored: Vec<Stored<'d>>,
    pub marks: Vec<Mark<'d>>,
    pub events: Vec<&'d str>,
}

/// One write of a result, by its result field.
pub(super) enum Item {
    /// The row in `field` (a state or a record of `stored`) is stored where it is still what
    /// `expected` names.
    Put {
        field: String,
        expected: String,
        stored: usize,
    },
    /// Each row in the list `field` (flat rows of `stored`) is stored where it is still what it
    /// expects.
    Rows { field: String, stored: usize },
    /// The row whose id `field` holds is deleted; `None` when its entity has no id type.
    Delete {
        field: Option<String>,
        expected: String,
        stored: usize,
    },
    /// The mark in `field` (of `marks[mark]`, at `step`) is stored or deleted, where the row's
    /// mark is at `from`, or the row has none.
    Mark {
        field: String,
        mark: usize,
        step: u8,
        from: Option<u8>,
        delete: bool,
    },
    /// The event in `field`, of type `ty`, is raised.
    Event { field: String, ty: String },
}

/// What `items` writes, by field and target, in no order: the cases of one dispatcher must agree on it,
/// since a TypeScript outcome reads their union's fields without telling them apart.
pub(super) fn shape(items: &[Item]) -> Vec<String> {
    let mut shape: Vec<String> = items
        .iter()
        .map(|i| match i {
            Item::Put { field, stored, .. } => format!("put {field} {stored}"),
            Item::Rows { field, stored } => format!("rows {field} {stored}"),
            Item::Delete { field, stored, .. } => format!("delete {field:?} {stored}"),
            Item::Mark {
                field,
                mark,
                step,
                from,
                delete,
            } => format!("mark {field} {mark} {step} {from:?} {delete}"),
            Item::Event { field, ty } => format!("event {field} {ty}"),
        })
        .collect();
    shape.sort();
    shape
}

/// The entities, marks, and events of `domain`.
pub(super) fn model<'d>(domain: &'d DomainModel) -> Model<'d> {
    let key = |entity: &str, fields: &[Field]| domain.row_key(entity, fields);
    let mut stored: Vec<Stored<'_>> = domain
        .records
        .iter()
        .filter(|r| r.kind == RecordKind::Entity)
        .map(|r| {
            let (row, fields) = r.stored();
            Stored {
                entity: &r.id,
                row,
                domain: r.row.as_ref().map(|_| r.name.as_str()),
                key: key(&r.id, fields),
            }
        })
        .collect();
    stored.extend(domain.sums.iter().map(|s| Stored {
        entity: &s.entity,
        row: &s.row,
        domain: Some(&s.name),
        key: key(&s.entity, &s.row_fields),
    }));
    let mut marks: Vec<Mark<'_>> = Vec::new();
    for m in &domain.marks {
        if !marks
            .iter()
            .any(|k| k.usecase == m.usecase && k.entity == m.entity)
        {
            marks.push(Mark {
                case: format!(
                    "{}{}",
                    super::type_ident(&m.usecase),
                    super::type_ident(&m.entity)
                ),
                usecase: &m.usecase,
                entity: &m.entity,
                id_ty: &m.id_ty,
            });
        }
    }
    Model {
        stored,
        marks,
        events: domain.events.iter().map(|e| e.name.as_str()).collect(),
    }
}

/// The entity of the row `o` of `f`'s result.
fn written_entity<'d>(domain: &'d DomainModel, f: &'d FnDecl, o: &'d RowOut) -> &'d str {
    match &o.kind {
        OutKind::Deleted { row, .. } => &f.row(*row).entity,
        OutKind::Row { ty, .. } => (domain.sums.iter())
            .find(|s| s.variants.iter().any(|v| v.name == *ty))
            .map(|s| s.entity.as_str())
            .or_else(|| {
                (domain.records.iter())
                    .find(|r| r.name == *ty)
                    .map(|r| r.id.as_str())
            })
            .expect("a written row is of an entity's state or record"),
    }
}

/// The rows of `f`'s result in an order a database with the model's foreign keys takes: a
/// created row before the rows that may name it, and a deleted row after them. Otherwise, and
/// where the keys go round in a circle, they keep the order of the fields.
///
/// A row that may still name a deleted one through an `on_delete(cascade)` comes after it, so
/// that the call fails: written first, it would be deleted along with it and the call pass.
fn rows_in_order<'d>(domain: &'d DomainModel, f: &'d FnDecl) -> Vec<&'d RowOut> {
    let deleted = |o: &RowOut| matches!(o.kind, OutKind::Deleted { .. });
    let created = |o: &RowOut| matches!(f.expected(o), Expected::Absent);
    let keeps = |o: &RowOut, key: &KeyDecl| match &o.kind {
        OutKind::Deleted { .. } => false,
        OutKind::Row { fields, .. } => {
            created(o)
                || fields.iter().any(|(to, assigned)| {
                    key.columns.contains(&to.wire)
                        && matches!(assigned, Assigned::From { field, .. } if field.wire == to.wire)
                })
        }
    };
    let keys = |child: &RowOut, parent: &RowOut| -> Vec<&KeyDecl> {
        let [child, parent] = [child, parent].map(|o| written_entity(domain, f, o).to_string());
        (domain.keys.iter())
            .filter(|k| k.child == child && k.parent == parent)
            .collect()
    };
    let cascades = |child: &RowOut, parent: &RowOut| {
        (keys(child, parent).iter()).any(|k| k.cascade && keeps(child, k))
    };
    let before = |a: &RowOut, b: &RowOut| {
        a.param != b.param
            && match (deleted(a), deleted(b)) {
                (true, false) => cascades(b, a),
                (_, true) => !keys(a, b).is_empty() && !cascades(a, b),
                (false, false) => created(a) && !keys(b, a).is_empty(),
            }
    };
    let mut left: Vec<&RowOut> = f.outputs.iter().collect();
    let mut rows = Vec::with_capacity(left.len());
    while !left.is_empty() {
        let next = (0..left.len())
            .find(|&i| !left.iter().any(|o| before(o, left[i])))
            .unwrap_or(0);
        rows.push(left.remove(next));
    }
    rows
}

/// The writes of the result of `f`, in order: rows in the order of its fields where no foreign
/// key asks for another ([`rows_in_order`]), then marks, then events.
pub(super) fn items(domain: &DomainModel, model: &Model<'_>, f: &FnDecl) -> Vec<Item> {
    let stored_of = |entity: &str| model.stored.iter().position(|s| s.entity == entity);
    let mark_of = |ty: &str| {
        let decl = domain.marks.iter().find(|m| m.name == ty)?;
        let at = model
            .marks
            .iter()
            .position(|k| k.usecase == decl.usecase && k.entity == decl.entity)?;
        Some((at, decl.step))
    };
    let mut items = Vec::new();
    for o in rows_in_order(domain, f) {
        let expected = o.expected_name();
        let stored =
            stored_of(written_entity(domain, f, o)).expect("a written row's entity is stored");
        match &o.kind {
            OutKind::Row { .. } => {
                items.push(Item::Put {
                    field: o.name.clone(),
                    expected,
                    stored,
                });
            }
            OutKind::Deleted { id, .. } => {
                items.push(Item::Delete {
                    field: id.as_ref().map(|_| o.name.clone()),
                    expected,
                    stored,
                });
            }
        }
    }
    for list in f.each.iter().flat_map(|e| e.lists()) {
        items.push(Item::Rows {
            field: list.field.clone(),
            stored: stored_of(&f.row(list.elem).entity).expect("a written row's entity is stored"),
        });
    }
    for m in &f.marks_out {
        let (mark, _) = mark_of(&m.ty).expect("a mark a step leaves is declared");
        items.push(Item::Mark {
            field: m.name.clone(),
            mark,
            step: m.step,
            from: m.from,
            delete: false,
        });
    }
    for (m, field) in f.marks_ended() {
        let (mark, step) = mark_of(&m.ty).expect("a mark a step takes is declared");
        items.push(Item::Mark {
            field,
            mark,
            step,
            from: Some(step),
            delete: true,
        });
    }
    for e in &f.raises {
        items.push(Item::Event {
            field: super::snake(&e.ty),
            ty: e.ty.clone(),
        });
    }
    items
}
