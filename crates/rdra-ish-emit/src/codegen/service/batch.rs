//! What a call that adds several rows (`creates(..).many()`) runs once for all of them. Such a call
//! runs over stores of its own, which keep the rows it has read and written until it commits. A
//! further row then takes no statement of its own: the rows they name are read by one, their ids
//! numbered by one, and what they write is stored by one per table. A call that changes every
//! matching row (`updates(..).each(..)`) runs so too: those it changes are stored by one per table.
//!
//! The operations on several rows are members a store may leave out: without them the call runs
//! the ones on one row.

use super::{is_of, ActionPlan, Expected, OutKind, RowList, Service, Source};
use crate::codegen::ir::{DomainModel, FieldType, Scalar};

/// What the calls that add several rows do with the rows of one entity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::codegen) struct Batch {
    /// Each further row names one that it loads and writes.
    pub load: bool,
    /// Each further row names one that it loads and leaves as it is.
    pub read: bool,
    /// Each further row creates one.
    pub insert: bool,
    /// Each further row changes one.
    pub update: bool,
    /// The store numbers one that each further row creates.
    pub number: bool,
}

/// Per entity of `service`: `None` where no call that adds several rows reads or writes it, and
/// none changes its rows as those of a list.
pub(super) fn plan(service: &Service<'_>) -> Vec<Option<Batch>> {
    let calls = || service.actions.iter().filter(|a| !a.more.is_empty());
    let steps = || calls().flat_map(|a| &a.more);
    (service.entities.iter())
        .map(|e| {
            let of = |entity: &str| entity == e.port.entity;
            let writes = |a: &ActionPlan<'_>, created: bool| {
                a.fns.iter().any(|f| {
                    f.outputs.iter().any(|o| {
                        matches!(&o.kind, OutKind::Row { ty, .. } if is_of(e, ty))
                            && (f.expected(o) == Expected::Absent) == created
                    })
                })
            };
            let touches = |a: &ActionPlan<'_>| {
                a.fns[0].rows.iter().any(|r| of(&r.entity))
                    || a.lists.iter().any(|l| of(&l.entity))
                    || writes(a, true)
                    || writes(a, false)
            };
            // The lists of `e` whose rows a call changes.
            let changed = || {
                let lists = |a: &'_ ActionPlan<'_>| {
                    (a.lists.iter().filter(|l| of(&l.entity) && a.changes(l)))
                        .map(|l| l.sources.iter().any(|s| a.in_order(l, s)))
                        .collect::<Vec<bool>>()
                };
                service.actions.iter().flat_map(lists)
            };
            let used = calls().any(touches)
                || steps().any(|m| touches(m.step(service)))
                || changed().next().is_some();
            used.then(|| {
                let mut batch = Batch {
                    update: changed().next().is_some(),
                    load: changed().any(|by_id| by_id),
                    ..Batch::default()
                };
                for more in steps() {
                    let step = more.step(service);
                    if (more.given_rows(service).into_iter())
                        .any(|r| of(&step.fns[0].rows[r].entity))
                    {
                        if step.writes(service, e) {
                            batch.load = true;
                        } else {
                            batch.read = true;
                        }
                    }
                    batch.insert |= writes(step, true);
                    batch.update |= writes(step, false);
                    batch.number |= step.numbered.iter().any(|n| of(n.entity));
                }
                batch
            })
        })
        .collect()
}

/// Whether two values of a column are one value of the database exactly where their texts are the
/// same: a lookup by it can then be answered from the rows a call keeps.
pub(super) fn by_text(domain: &DomainModel, ty: &FieldType) -> bool {
    let scalar = match ty {
        FieldType::Scalar(s) => *s,
        FieldType::Enum(_) => return true,
        FieldType::Id(id) => domain.id_repr(id),
    };
    matches!(scalar, Scalar::Int | Scalar::Bool | Scalar::String)
}

/// What the statements of a call cost beyond its rows, one line each, where the service layer has no
/// cheaper way to ask: `// SQL cost:` in the generated code.
pub(super) fn costs(
    domain: &DomainModel,
    service: &Service<'_>,
    a: &ActionPlan<'_>,
) -> Vec<String> {
    let mut out = Vec::new();
    for step in std::iter::once(a).chain(a.more.iter().map(|m| m.step(service))) {
        for source in step
            .lists
            .iter()
            .flat_map(|l| l.sources.iter().map(move |s| (l, s)))
        {
            out.extend(reads_more(service, step, source));
        }
    }
    out.extend(per_row(domain, service, a));
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|line| seen.insert(line.clone()));
    (out.into_iter())
        .map(|line| format!("SQL cost: {line}"))
        .collect()
}

impl ActionPlan<'_> {
    /// Whether there may be more than one row of `from`.
    pub(super) fn several(&self, from: &super::From) -> bool {
        let super::From::List(l) = from else {
            return false;
        };
        match self.lists[*l].sources.as_slice() {
            [Source::Key { from, .. }] => self.several(from),
            _ => true,
        }
    }
}

fn reads_more(
    service: &Service<'_>,
    a: &ActionPlan<'_>,
    (list, source): (&RowList, &Source),
) -> Vec<String> {
    let of = &list.entity;
    let e = (service.entities.iter())
        .find(|e| e.port.entity == *of)
        .expect("a list is of an entity of the port");
    let mut out = Vec::new();
    let locked = match source {
        Source::All => {
            out.push(format!(
                "a call reads every {of} row, since no key links those its conditions range over to a row it loads. The time grows with the table."
            ));
            e.whole
        }
        Source::Key { from, value } => {
            if a.several(from) && !a.in_order(list, source) {
                out.push(format!(
                    "the {of} rows that `{}` of the {} rows names are loaded one by one, a statement each.",
                    value.wire,
                    a.entity_of(*from)
                ));
            }
            false
        }
        Source::Column { column, .. } => e.guarded.contains(column),
    };
    if locked {
        out.push(format!(
            "a PostgreSQL store locks the {of} table against every other write until the call ends, since it loads no row whose lock keeps a {of} row from being added. Such calls run one at a time."
        ));
    }
    out
}

/// The statements that each further row of a call still runs, one line each: none can be asked for
/// all of the rows at once.
fn per_row(domain: &DomainModel, service: &Service<'_>, a: &ActionPlan<'_>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for more in &a.more {
        let step = more.step(service);
        let child = &more.row(service).child;
        let holds = step.holds(service);
        let parent = more.row(service).at;
        for (l, held) in step.lists.iter().zip(&holds.lists) {
            for source in &l.sources {
                out.extend(looks_up(domain, parent, child, l, source));
            }
            if *held {
                out.push(format!(
                    "each further {child} row locks the {} rows its conditions read, one statement for those the call has not locked yet.",
                    l.entity
                ));
            }
        }
        for (r, _) in holds
            .rows
            .iter()
            .enumerate()
            .filter(|(r, held)| **held && *r != parent)
        {
            out.push(format!(
                "each further {child} row locks its {} row, one statement for each distinct one.",
                step.fns[0].rows[r].entity
            ));
        }
    }
    out
}

fn looks_up(
    domain: &DomainModel,
    parent: usize,
    child: &str,
    list: &RowList,
    source: &Source,
) -> Option<String> {
    let of = &list.entity;
    Some(match source {
        // The call's own new row: one lookup serves all of its rows.
        Source::Column { from: super::From::Row(r), value, .. }
            if *r == parent && by_text(domain, &value.ty) =>
        {
            return None
        }
        Source::All => return None,
        Source::Column { column, value, .. } if by_text(domain, &value.ty) => format!(
            "each further {child} row looks up the {of} rows by `{column}`, one statement for each distinct value: its conditions read them."
        ),
        Source::Column { column, .. } => format!(
            "each further {child} row looks up the {of} rows by `{column}`, one statement each, after what the rows before it wrote: its conditions read them."
        ),
        Source::Key { value, .. } => format!(
            "each further {child} row loads the {of} row its `{}` names, one statement for each distinct one: its conditions read it.",
            value.wire
        ),
    })
}
