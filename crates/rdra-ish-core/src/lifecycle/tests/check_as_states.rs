//! `check` lists no rows, so its cones are reduced and decided on the symbolic engine's set where
//! that decides them; `states` lists the rows, from an explicit run of each whole cone. Both say
//! the same of a model.

use std::collections::BTreeSet;

use super::reduce::walked_models_in;
use super::*;
use crate::lifecycle::{derive_states_built, Rows};
use crate::parallel::{in_parallel, jobs};

/// Past this many states the explicit runs of `states` are not worth their time here.
const STATES: usize = 60_000;

/// Each finding by the name it is reported under and the values it is about, and per entity the
/// values its rows hold, each number as `Int`: `check` keeps one of each class.
fn said(model: &SemanticModel, rows: Rows, bounds: Bounds) -> Option<(BTreeSet<String>, String)> {
    let caps = Caps::new(usize::MAX, STATES);
    let (report, _) = derive_states_built(model, &Scope::ALL, bounds, caps, rows);
    if !report.complete() {
        return None;
    }
    let on_views = (report.views.iter())
        .flat_map(|v| (v.diagnostics.iter()).map(|d| d.name(&[v.entity_id.as_str()])));
    let ids = |d: &crate::lifecycle::Diag| {
        (d.entities.iter())
            .map(|k| model.entities[*k].id.as_str())
            .collect::<Vec<_>>()
    };
    let findings = (report.diags.iter())
        .map(|d| d.diag.name(&ids(d)))
        .chain(on_views)
        .collect();
    let held = (report.views.iter())
        .map(|v| numbers_as_one(format!("{} {:?}\n", v.entity_id, v.held)))
        .collect();
    Some((findings, held))
}

fn numbers_as_one(mut held: String) -> String {
    for n in 0..=u8::MAX {
        held = held.replace(&format!("Int({n})"), "Int");
    }
    while held.contains("Int, Int") {
        held = held.replace("Int, Int", "Int");
    }
    held
}

#[test]
fn check_says_of_each_model_what_states_says() {
    let models = walked_models_in(|_| true);
    let n = models.len();
    let compared = in_parallel(models, jobs(), |(name, model)| {
        let Some(states) = said(&model, Rows::Listed, Bounds::STATES) else {
            return 0;
        };
        let check = said(&model, Rows::Unread, Bounds::STATES);
        assert_eq!(check.as_ref(), Some(&states), "{name}");
        1
    });
    let compared: usize = compared.into_iter().sum();
    assert!(compared * 10 >= n * 9, "{compared} of {n} models");
}
