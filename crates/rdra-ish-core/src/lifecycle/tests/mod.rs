//! Lifecycle behaviour tests: a model in, views and diagnostics out.

/// One test per shard of `$run`'s inputs, each calling `$run(shard, of)`; `$run` takes the
/// inputs of its shard through [`shard`]. The build checks that the shards are listed 0, 1,
/// ... up to `of`, so together they run every input once. A split keeps each test a pull
/// request runs under the 10 s a test it has (`.config/nextest.toml`) without leaving an
/// input out.
macro_rules! shards {
    ($run:path, of $of:literal: $($name:ident = $shard:literal),+ $(,)?) => {
        $(
            #[test]
            fn $name() {
                $run($shard, $of)
            }
        )+
        const _: () = {
            let shards: &[usize] = &[$($shard),+];
            assert!(shards.len() == $of, "one test per shard");
            let mut i = 0;
            while i < shards.len() {
                assert!(shards[i] == i, "the shards are listed 0, 1, ... in order");
                i += 1;
            }
        };
    };
}
pub(crate) use shards;

mod after_guard_rows;
mod along_branches;
mod along_guards;
mod arm_guards;
mod bare_values;
mod budget;
mod certify;
mod check_as_states;
mod checks;
mod choice;
mod choice_guards;
mod chooses;
mod closure;
mod conditions;
mod cone;
mod constraints;
mod copies;
mod dates;
mod deadlock;
mod delete_restrict;
mod derived_arith;
mod derived_chains;
mod derived_sets;
mod each_updates;
mod effects;
mod events;
mod explored;
mod frontend;
mod given;
mod guard_quantifiers;
mod guards;
mod havoc;
mod joins;
mod lasso;
mod liveness;
mod many_creates;
mod membership;
mod names;
mod never_runs;
mod null_table;
mod offsets;
mod oracle;
mod owners;
mod patterns;
mod prove;
mod ranges;
mod reach;
mod reduce;
mod reduce_steps;
mod reference;
mod refines_inv;
mod role_updates;
mod select;
mod set_guards;
mod system;
mod totals;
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

/// The system of the engine corpus case `case` at the bounds of `verify`.
pub(super) fn corpus_case(case: &str) -> TransitionSystem {
    let path = repo_root().join(format!(
        "crates/rdra-ish-cli/tests/engine_corpus/{case}.rdra"
    ));
    let model = crate::load_project(&[path], None)
        .unwrap_or_else(|e| panic!("{case}: {e}"))
        .model;
    TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts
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
    let (report, _) = super::derive_states_built(model, scope, bounds, caps, super::Rows::Listed);
    Derived {
        views: report.views,
        diags: report.diags,
    }
}

/// What `check` finds at `bounds`: `derive_scoped` without the rows of the views.
pub(super) fn findings_at(model: &SemanticModel, bounds: Bounds) -> Derived {
    let caps = Caps::for_instances(1);
    let (report, _) =
        super::derive_states_built(model, &Scope::ALL, bounds, caps, super::Rows::Unread);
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

/// The items of shard `shard` of `of`, each with its index among all of them: those whose
/// index is `shard` modulo `of`. The shards of a list partition it
/// (`the_shards_partition_their_inputs`).
pub(super) fn shard<T>(
    items: impl IntoIterator<Item = T>,
    shard: usize,
    of: usize,
) -> impl Iterator<Item = (usize, T)> {
    assert!(shard < of, "shard {shard} of {of}");
    (items.into_iter().enumerate()).filter(move |(i, _)| i % of == shard)
}

/// The 64-bit FNV-1a hash of `key`.
pub(super) fn fnv1a(key: &str) -> u64 {
    (key.bytes()).fold(0xCBF2_9CE4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)
    })
}

/// Whether the input named `key` is in shard `shard` of `of`: its FNV-1a hash modulo `of`.
/// For inputs read from a directory, keyed by a name that does not depend on the machine (a
/// path from the repository root, a file name): an input keeps its shard whatever inputs are
/// added or removed beside it. A fixed generated list (seeds, cases of one generator) takes
/// [`shard`] instead.
pub(in crate::lifecycle) fn in_shard(key: &str, shard: usize, of: usize) -> bool {
    assert!(shard < of, "shard {shard} of {of}");
    fnv1a(key) % of as u64 == shard as u64
}

/// Asserts that each of `keys` is in exactly one of the `of` shards of [`in_shard`].
pub(in crate::lifecycle) fn assert_keys_partition<'a>(
    keys: impl IntoIterator<Item = &'a str>,
    of: usize,
) {
    for key in keys {
        let holders: Vec<usize> = (0..of).filter(|&s| in_shard(key, s, of)).collect();
        assert_eq!(holders.len(), 1, "{key} is in shards {holders:?} of {of}");
    }
}

/// Asserts that each of `n` items is in exactly one of the `of` shards of [`shard`]: a test's
/// own fixed list, at its length and its shard count.
pub(super) fn assert_items_partition(n: usize, of: usize) {
    let mut seen: Vec<usize> = (0..of)
        .flat_map(|s| shard(0..n, s, of).map(|(i, _)| i))
        .collect();
    seen.sort_unstable();
    assert_eq!(seen, (0..n).collect::<Vec<_>>(), "{of} shards of {n}");
}

#[test]
fn the_name_shards_partition_their_inputs() {
    // A known value of FNV-1a 64, so that the hash and with it every shard stays put.
    assert_eq!(fnv1a("a"), 0xAF63_DC4C_8601_EC8C);
    let keys: Vec<String> = (0..500)
        .map(|i| format!("case_{i}.rdra@{}", i % 3))
        .collect();
    for of in 1..12 {
        assert_keys_partition(keys.iter().map(String::as_str), of);
    }
}

#[test]
fn the_shards_partition_their_inputs() {
    for n in 0..64 {
        for of in 1..9 {
            let mut seen: Vec<usize> = (0..of)
                .flat_map(|s| {
                    shard(0..n, s, of).map(|(i, x)| {
                        assert_eq!(i, x, "the index is the item's own");
                        x
                    })
                })
                .collect();
            seen.sort_unstable();
            assert_eq!(seen, (0..n).collect::<Vec<_>>(), "{of} shards of {n}");
        }
    }
}

pub(super) fn repo_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub(super) fn sample_model(rel: &str) -> SemanticModel {
    let src = std::fs::read_to_string(repo_root().join(rel)).expect("sample readable");
    model_from(&src)
}
