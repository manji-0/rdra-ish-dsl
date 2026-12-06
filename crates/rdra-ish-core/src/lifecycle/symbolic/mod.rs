//! The symbolic set engine of docs/design/symbolic-engine.md, stages 1.1 and 1.2: the reachable
//! set and count of a plain cone as an MDD, computed by saturation with relations learned on
//! the fly from the move generator (`learn.rs`), and the readers that decide the cone's checks
//! from that set (`decide.rs`, `read.rs`, `deadlock.rs`).
//!
//! The engine runs only under `RDRA_ISH_SYMBOLIC` (`enabled`). A plain cone whose checks the
//! readers all read, with no finding, is decided from the set and runs no BFS (`decide`); every
//! other cone runs explicitly, with the engine beside it when the engine did not try it
//! (`beside`). A `shadow` build holds the set, the count and each reader's verdict to the
//! explicit run's; the twin is explicit BFS itself. Under `RDRA_ISH_SYMBOLIC_STATS` each cone
//! prints one line to stderr: whether the engine decided it or why not, and its time.

mod deadlock;
mod decide;
mod learn;
mod mdd;
mod order;
mod read;
mod saturate;
#[cfg(test)]
mod tests;

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::explore::ComponentRun;

use learn::reach;

pub(crate) use decide::{decide, fell_back};

/// The most projections the engine asks of the move generator on one system before it gives
/// up on it: each is two calls of `each_raw_move` on one action. On the samples (#256) the
/// cones where the engine gains took 7.5 k to 17 k projections on 1 to 5 M states, and those
/// where it loses, insurance-claim-ops' reduced cones, 570 k to 605 k. At about 5.3 µs a
/// projection the engine gives up within about 0.27 s. A count of calls does not depend on the
/// machine; a count of nodes does not tell the two kinds of cone apart.
pub(crate) const CALL_BUDGET: usize = 50_000;

/// Whether the engine runs: `RDRA_ISH_SYMBOLIC` is set. Off by default.
pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RDRA_ISH_SYMBOLIC").is_some())
}

fn stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RDRA_ISH_SYMBOLIC_STATS").is_some())
}

/// The engine run beside `run`, a cone's explicit run that took `explicit`. It runs on a plain
/// run that completed; a reduced cone, or one explicit BFS stopped on, it leaves alone.
pub(crate) fn beside(run: &ComponentRun, explicit: Duration) {
    let ts = &run.system;
    let skip = match (ts.reduction().is_some(), run.complete) {
        (true, _) => Some("reduced"),
        (false, false) => Some("stopped"),
        (false, true) => None,
    };
    if let Some(why) = skip {
        if stats() {
            eprintln!(
                "symbolic: skip={why} states={} explicit_ms={:.2}",
                run.states.len(),
                explicit.as_secs_f64() * 1e3
            );
        }
        return;
    }
    let started = Instant::now();
    let reached = reach(ts, CALL_BUDGET);
    let took = started.elapsed();
    if stats() {
        let what = match &reached {
            Ok(r) => format!(
                "finished count={} calls={} rounds={} nodes={}",
                r.count, r.calls, r.rounds, r.nodes
            ),
            Err(why) => format!("gave_up={why:?}"),
        };
        eprintln!(
            "symbolic: {what} states={} engine_ms={:.2} explicit_ms={:.2}",
            run.states.len(),
            took.as_secs_f64() * 1e3,
            explicit.as_secs_f64() * 1e3
        );
    }
    #[cfg(feature = "shadow")]
    if let Ok(reached) = &reached {
        twin(run, reached);
    }
}

/// The `shadow` twin of the engine: explicit BFS's run of the same system. The set holds every
/// state the run stored and as many states as it stored, so it is the run's set.
#[cfg(feature = "shadow")]
fn twin(run: &ComponentRun, reached: &learn::Reached) {
    let names = || {
        (run.system.entities.iter())
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>()
    };
    let n = run.states.len();
    assert!(
        reached.count == n as u128,
        "shadow: symbolic::reach: the engine counted {} states of the cone over {:?}, explicit BFS {n}",
        reached.count,
        names(),
    );
    let mut row = vec![0u8; run.states.width()];
    for i in 0..n {
        run.states.read_into(i, &mut row);
        assert!(
            reached.contains(&row),
            "shadow: symbolic::reach: the engine's set of the cone over {:?} lacks explicit BFS's state {i} {row:?}",
            names(),
        );
    }
    crate::shadow::compared(crate::shadow::Twin::SymbolicSet);
}
