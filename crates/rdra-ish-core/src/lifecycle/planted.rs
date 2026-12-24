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

/// Whether a test or a `shadow` build (`RDRA_ISH_DROP_RULE=<name>`) plants the fault `name`:
/// it leaves out one rule, or breaks one step, of the code that asks, so that the check that
/// guards it can be shown to find it. Each caller says what its fault is; a unit test sets it
/// per thread (`dropping`). A release build plants nothing.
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

/// Whether a test on this thread plants a fault (`dropped`).
#[cfg(test)]
pub(crate) fn any_dropped() -> bool {
    DROPPED.with(|d| d.borrow().is_some())
}
