//! A test-only switch that plants one named fault, so that a test or an engine_corpus run
//! under `shadow` can show the check that finds it.

#[cfg(test)]
use std::cell::RefCell;

#[cfg(test)]
thread_local! {
    /// The rule a test on this thread drops (`dropped`).
    static DROPPED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// `f` with the rule `name` dropped on this thread, restored when `f` returns or panics.
#[cfg(test)]
pub(crate) fn dropping<T>(name: &str, f: impl FnOnce() -> T) -> T {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            DROPPED.with(|d| *d.borrow_mut() = None);
        }
    }
    DROPPED.with(|d| *d.borrow_mut() = Some(name.to_string()));
    let _restore = Restore;
    f()
}

/// Whether a `shadow` build drops the group rule `name` (`RDRA_ISH_DROP_RULE=<name>`): a
/// scan rule by its variant (`OrderedId`), a reason `Reduction::fixed_why` gives as
/// `Reduced:<reason>` (`Reduced:S var`), a reason the extended sub-lifecycle fixes an
/// entity for as `Observed:<reason>` (`Observed:obs`), and `bind_stub_params`, which leaves
/// every param on a stub of the extended sub-lifecycle as it is, so that its check fails and
/// the cone is decided unreduced (`reduce/extended.rs`), and `bind_stub_params_unchecked`,
/// which leaves them so and skips that check too, so that the cone is reduced by an
/// extended sub-lifecycle that drops their steps, and `split_sides`, which leaves out of
/// `split_at` the rule that a var and its entity's existence share a side, so that the
/// split's check fails and the cone is decided unreduced (`reduce/lemma5.rs`). Five more
/// plant a fault that a check of `reduce/hypotheses.rs` finds, so that the cone is decided
/// unreduced: `rise_table_by_source` keys a rise by the inputs it leaves,
/// `stages_raw_always` adds the raw inputs as a stage to every stage list the check reads,
/// `divergence_back_edges` marks no class on a back edge, `s_cycles` says nothing loops, and
/// `inner_seed_empty` gives the inner split a seed that reads and keeps nothing. Three plant a
/// fault that a liveness certificate finds, so that the property is a tool error:
/// `fair_components` and `orbit_fair_components` make the plain search and the search up to
/// symmetry mark no component fair, and `orbit_lasso_tau` makes the lasso lift up to symmetry
/// lose the permutation it carries. A test-only
/// switch that plants a bug per rule, so that a witness can show the rule is needed
/// (`witnesses`, and engine_corpus under `shadow`); a unit test sets it per thread. A release
/// build drops nothing.
#[cfg_attr(not(any(test, feature = "shadow")), allow(unused_variables))]
pub(crate) fn dropped(name: &str) -> bool {
    #[cfg(test)]
    let by_test = DROPPED.with(|d| d.borrow().as_deref() == Some(name));
    #[cfg(not(test))]
    let by_test = false;
    #[cfg(feature = "shadow")]
    let by_env = std::env::var("RDRA_ISH_DROP_RULE").is_ok_and(|v| v == name);
    #[cfg(not(feature = "shadow"))]
    let by_env = false;
    by_test || by_env
}

/// Whether a test or a `shadow` build drops some rule (`dropped`), so that the group may on
/// purpose fail the hypotheses `spec.rs` checks.
pub(crate) fn any_dropped() -> bool {
    #[cfg(test)]
    let by_test = DROPPED.with(|d| d.borrow().is_some());
    #[cfg(not(test))]
    let by_test = false;
    #[cfg(feature = "shadow")]
    let by_env = std::env::var_os("RDRA_ISH_DROP_RULE").is_some();
    #[cfg(not(feature = "shadow"))]
    let by_env = false;
    by_test || by_env
}
