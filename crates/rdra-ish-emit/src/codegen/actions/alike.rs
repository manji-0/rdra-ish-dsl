//! One function for a row it only reads the key of, in whatever state the row is.
//!
//! A parent row that a use case links a child to has a source per state, and each gives a
//! function that differs from the others in the parameter's type alone. Those are one function
//! of the entity's type.

use super::super::ir::{MarkSource, RowKey};
use super::*;

/// Whether the functions differ in the state of param `p` by its type alone, for every state
/// of `sum`: whatever the state, the call does the same.
pub(super) fn in_every_state(built: &[Built], p: usize, sum: &SumDecl) -> bool {
    let mut groups: BTreeMap<(Vec<usize>, usize), Vec<&FnDecl>> = BTreeMap::new();
    for b in built {
        let mut rest = b.combo.clone();
        rest[p] = 0;
        groups.entry((rest, b.choice)).or_default().push(&b.f);
    }
    !groups.is_empty()
        && groups.values().all(|fs| {
            fs.len() == sum.variants.len() && fs.iter().all(|f| reads_shared_keys(f, p, sum)) && {
                let first = without_state(fs[0], p);
                fs[1..].iter().all(|f| without_state(f, p) == first)
            }
        })
}

/// Makes the row of param `p` one of any state.
pub(super) fn take_any_state(f: &mut FnDecl, p: usize, sum: &SumDecl) {
    for row in f.rows.iter_mut().filter(|r| r.param == Some(p)) {
        row.state = None;
        row.ty.clone_from(&sum.name);
        row.fields = sum.shared_fields().into_iter().cloned().collect();
        row.always_null.clear();
        row.any_state = true;
    }
}

/// `f` spelled out without what names the state of param `p`.
fn without_state(f: &FnDecl, p: usize) -> String {
    let mut f = f.clone();
    f.name.clear();
    f.result.clear();
    for row in f.rows.iter_mut().filter(|r| r.param == Some(p)) {
        row.state = None;
        row.ty.clear();
        row.fields.clear();
        row.always_null.clear();
    }
    format!("{f:?}")
}

/// Whether `f` takes the row of param `p`, writes none of it, and reads only its key, from
/// columns every state holds.
fn reads_shared_keys(f: &FnDecl, p: usize, sum: &SumDecl) -> bool {
    let Some(at) = f.rows.iter().position(|r| r.param == Some(p)) else {
        return false;
    };
    if f.outputs.iter().any(|o| o.param == p) || f.chosen.iter().any(|c| c.row == at) {
        return false;
    }
    let shared = sum.shared_fields();
    // Rust leaves out the accessor of a column named like a method of the state type.
    const METHODS: [&str; 4] = ["kind", "rule_violations", "from_row", "into_row"];
    let holds = |field: &Field| {
        !field.nullable
            && !field.wrapped
            && !METHODS.contains(&field.name.as_str())
            && shared.iter().any(|s| s.wire == field.wire)
    };
    let key = |row: usize, key: &RowKey| row != at || key.parts.iter().all(holds);
    let checks = f.checks.iter().all(|c| match c {
        ArgCheck::Link {
            child,
            parent,
            parent_field,
            ..
        } => *child != at && (*parent != at || holds(parent_field)),
        ArgCheck::EventRow { row, key: k, .. } | ArgCheck::MarkRow { row, key: k, .. } => {
            key(*row, k)
        }
        ArgCheck::MustBeNull { row, .. } => *row != at,
    });
    fn source(s: &MarkSource, ok: &dyn Fn(usize, &Field) -> bool) -> bool {
        match s {
            MarkSource::Row { row, field } => ok(*row, field),
            MarkSource::Key { parts, .. } => parts.iter().all(|(_, s)| source(s, ok)),
            MarkSource::Input(_) | MarkSource::Mark(_) | MarkSource::Lit { .. } => true,
        }
    }
    let read = |row: usize, field: &Field| row != at || holds(field);
    let sources = (f.marks_out.iter())
        .map(|m| &m.source)
        .chain(f.raises.iter().flat_map(|e| e.ids.iter().map(|(_, s)| s)))
        .all(|s| source(s, &read));
    let outputs = f.outputs.iter().all(|o| match &o.kind {
        OutKind::Deleted { row, .. } => *row != at,
        OutKind::Row { fields, .. } => fields.iter().all(|(_, a)| match a {
            Assigned::ParentId { row, field, .. } => read(*row, field),
            Assigned::From { row, .. }
            | Assigned::Sum { row, .. }
            | Assigned::Switch { row, .. } => *row != at,
            Assigned::SumOf { base, amount, .. } => !base.reads_row(at) && !amount.reads_row(at),
            Assigned::Derived { expr, fails, .. } => {
                !expr.reads_row(at) && !fails.as_ref().is_some_and(|e| e.reads_row(at))
            }
            Assigned::Lit { .. }
            | Assigned::Input { .. }
            | Assigned::EventId { .. }
            | Assigned::MarkId { .. }
            | Assigned::Local { .. }
            | Assigned::Written { .. }
            | Assigned::Null => true,
        }),
    });
    let locals =
        !f.locals.iter().any(|l| l.reads_row(at)) && !f.dates.iter().any(|d| d.reads_row(at));
    checks && sources && outputs && locals && !f.conditions.iter().any(|c| c.expr.reads_row(at))
}
