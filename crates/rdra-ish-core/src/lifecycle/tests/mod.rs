//! Lifecycle behaviour tests: a model in, views and diagnostics out.

mod along_guards;
mod arm_guards;
mod bare_values;
mod budget;
mod certify;
mod checks;
mod choice;
mod choice_guards;
mod chooses;
mod conditions;
mod cone;
mod constraints;
mod copies;
mod deadlock;
mod delete_restrict;
mod derived_chains;
mod effects;
mod events;
mod explored;
mod frontend;
mod guard_quantifiers;
mod guards;
mod joins;
mod lasso;
mod liveness;
mod membership;
mod names;
mod never_runs;
mod null_table;
mod oracle;
mod owners;
mod prove;
mod reach;
mod reduce;
mod reduce_steps;
mod reference;
mod select;
mod set_guards;
mod system;
mod trace;
mod transition_audit;
mod tx_groups;
mod unique_sets;
mod unjoined_writes;
mod vacuous;
mod vouch;
mod witness;

use super::{
    Bounds, Built, Caps, Diag, EntId, EntityStateResult, Scope, StateDiag, TransitionSystem,
};
use crate::analysis::build_model;
use crate::model::SemanticModel;
use rdra_ish_syntax::parse;

pub(super) fn model_from(src: &str) -> SemanticModel {
    let (ast, errors) = parse(src);
    assert!(errors.is_empty(), "parse errors: {errors:?}");
    let (model, diags) = build_model(&ast);
    let errs: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(errs.is_empty(), "model errors: {errs:?}");
    model
}

/// What `TransitionSystem::build` makes of `src` at `bounds`, every use case in scope.
pub(super) fn built_from(src: &str, bounds: Bounds) -> Built {
    TransitionSystem::build(&model_from(src), bounds, &Scope::ALL)
}

/// The system `src` builds at `bounds` (`built_from`).
pub(super) fn system_from(src: &str, bounds: Bounds) -> TransitionSystem {
    built_from(src, bounds).ts
}

/// The entity of `ts` declared as `id`.
pub(super) fn ent(ts: &TransitionSystem, id: &str) -> EntId {
    ts.entity_ids()
        .find(|e| ts.entity(*e).id == id)
        .unwrap_or_else(|| panic!("no entity {id}"))
}

pub(super) fn names(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|x| x.to_string()).collect()
}

pub(super) struct Derived {
    pub views: Vec<EntityStateResult>,
    pub diags: Vec<Diag>,
}

impl Derived {
    pub fn entity(&self, id: &str) -> &EntityStateResult {
        self.views
            .iter()
            .find(|v| v.entity_id == id)
            .unwrap_or_else(|| panic!("no view for {id}"))
    }

    /// `col=val, ..` rows of an entity's patterns, in discovery order.
    pub fn rows(&self, id: &str) -> Vec<String> {
        self.entity(id)
            .patterns
            .iter()
            .map(|p| {
                p.pattern
                    .values
                    .iter()
                    .map(|(c, v)| format!("{c}={}", v.display()))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .collect()
    }

    pub fn has(&self, id: &str, pred: impl Fn(&StateDiag) -> bool) -> bool {
        self.entity(id).diagnostics.iter().any(pred)
    }
}

pub(super) fn derive_scoped(model: &SemanticModel, bounds: Bounds, scope: &Scope) -> Derived {
    let caps = Caps::new(Caps::for_instances(1).patterns, 100_000);
    let (report, _) = super::derive_states_built(model, scope, bounds, caps);
    Derived {
        views: report.views,
        diags: report.diags,
    }
}

/// What `states` derives: `Bounds::STATES`, each view and verdict on its own cone.
pub(super) fn derive(model: &SemanticModel) -> Derived {
    let report = super::derive_states(model, &Scope::ALL, Caps::for_instances(1));
    Derived {
        views: report.views,
        diags: report.diags,
    }
}

pub(super) fn derive_src(src: &str) -> Derived {
    derive(&model_from(src))
}

pub(super) fn repo_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub(super) fn sample_model(rel: &str) -> SemanticModel {
    let src = std::fs::read_to_string(repo_root().join(rel)).expect("sample readable");
    model_from(&src)
}
