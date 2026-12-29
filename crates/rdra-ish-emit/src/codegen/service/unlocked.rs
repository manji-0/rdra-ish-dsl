//! The lists that hand-written code can read in a use case's transaction, and that no lock of the
//! generated stores keeps a new row out of. What the model's conditions read is locked: a list by
//! its parent, or by its table ([`ActionPlan::holds`], [`EntityStore::guarded`]). A values function
//! or an `allow` that reads another list holds the rows it finds, and not the absence of others.

use super::super::ir::{DomainModel, Field};
use super::super::{snake, Lang};
use super::{go, rust, ts, ActionPlan, EntityStore, Service, Source};

/// The function that runs a use case, and the calls that read a list its locks leave open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenLists {
    /// `executePay(`, as a caller writes it. Rust has a second one, `execute_pay_if(`.
    pub runs: Vec<String>,
    /// `order.byAccountId(`, without what stands before the store.
    pub calls: Vec<String>,
}

/// The lists each use case of `domain` leaves open, under the names of `lang`.
pub fn open_lists(lang: Lang, domain: &DomainModel) -> Vec<OpenLists> {
    let Some(service) = super::service(domain) else {
        return Vec::new();
    };
    (service.actions.iter().filter(|a| !a.added()))
        .map(|a| {
            let name = &a.method.name;
            OpenLists {
                runs: match lang {
                    Lang::TypeScript => vec![format!("execute{name}(")],
                    Lang::Rust => ["", "_if"]
                        .map(|more| format!("execute_{}{more}(", snake(name)))
                        .to_vec(),
                    Lang::Go => vec![format!("Execute{name}(")],
                },
                calls: (service.entities.iter())
                    .flat_map(|e| open(lang, &service, a, e))
                    .collect(),
            }
        })
        .collect()
}

fn open(lang: Lang, service: &Service<'_>, a: &ActionPlan<'_>, e: &EntityStore<'_>) -> Vec<String> {
    let mut calls = Vec::new();
    // A store locks its table in `all` where the condition of some use case reads every row.
    if !e.whole {
        calls.push(match lang {
            Lang::TypeScript => format!("{}.all(", ts::member(&e.port.entity)),
            Lang::Rust => format!("all_{}(", rust::noun(&e.port.entity)),
            Lang::Go => format!("{}().All(", go::member(&e.port.entity)),
        });
    }
    for f in e.finders.iter().filter(|f| !keeps(service, a, e, f)) {
        let (one, many) = match lang {
            Lang::TypeScript => {
                let of = format!("{}.{}", ts::member(&e.port.entity), ts::finder(&f.wire));
                (format!("{of}("), format!("{of}Many("))
            }
            Lang::Rust => {
                let of = rust::finder(e, f);
                (format!("{of}("), format!("{of}_many("))
            }
            Lang::Go => {
                let of = format!("{}().{}", go::member(&e.port.entity), go::finder(&f.wire));
                (format!("{of}("), format!("{of}Many("))
            }
        };
        calls.extend([one, many]);
    }
    calls
}

/// Whether a call of `a` keeps rows from joining those that `finder` finds: the store locks the
/// table, or the call holds the parent of a list it looks up by the same column.
fn keeps(service: &Service<'_>, a: &ActionPlan<'_>, e: &EntityStore<'_>, finder: &Field) -> bool {
    let writes = a.writes(service, e);
    e.guarded.contains(&finder.wire)
        || a.lists.iter().any(|l| {
            l.entity == e.port.entity
                && (l.closed || writes)
                && l.sources.iter().any(|s| {
                    matches!(s, Source::Column { column, from, value }
                        if *column == finder.wire && service.is_key(a.entity_of(*from), value))
                })
        })
}
