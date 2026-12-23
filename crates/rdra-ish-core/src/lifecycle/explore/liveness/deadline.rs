//! The deadline of a search on a graph a cap stopped (`ComponentRun::decide_liveness_until`).

use std::time::Instant;

/// The deadline of a search, if it has one.
#[derive(Clone, Copy)]
pub(super) struct Clock(pub(super) Option<Instant>);

impl Clock {
    pub(super) fn past(self) -> bool {
        let Some(until) = self.0 else { return false };
        #[cfg(test)]
        if let Some(past) = tests::read() {
            return past;
        }
        Instant::now() >= until
    }

    /// `past`, read at every 4,096th state of a scan.
    pub(super) fn past_at(self, state: usize) -> bool {
        self.0.is_some() && state.is_multiple_of(4096) && self.past()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Instant;

    use crate::lifecycle::explore::{Caps, PropertyVerdict};
    use crate::lifecycle::lasso::Fairness;
    use crate::lifecycle::tests::system_from;
    use crate::lifecycle::Bounds;

    thread_local! {
        /// The reads of a clock on this thread before it is past; `None` reads the real one.
        static LEFT: Cell<Option<usize>> = const { Cell::new(None) };
    }

    pub(super) fn read() -> Option<bool> {
        let left = LEFT.get()?;
        LEFT.set(Some(left.saturating_sub(1)));
        Some(left == 0)
    }

    const PAY: &str = r#"
entity Order "注文" { id: Int @pk  status: Enum(pending, paid, shipped) @default(pending) }
usecase Place "注文"
usecase Pay "支払"
usecase Unpay "支払取消"
usecase Ship "出荷"
creates(Place, Order)
transitions(Pay, Order.status, pending -> paid)
transitions(Unpay, Order.status, paid -> pending)
transitions(Ship, Order.status, paid -> shipped)
property Ships leads_to(Order.status == paid, Order.status == shipped)
property Places eventually(Order.status in (pending, paid, shipped))
"#;

    /// The search stopped at each read of its clock in turn: it gives nothing, or a
    /// counterexample that passed its own checks, and once it gives one it does at every later
    /// read. With reads to spare it gives what the search without a deadline does. A stop after
    /// the first binding found its start still gives that one.
    #[test]
    fn a_search_stopped_at_any_read_gives_nothing_or_a_counterexample() {
        let run = system_from(PAY, Bounds::VERIFY).run(Caps::VERIFY.with_states(9));
        assert!(!run.complete);
        let mut late = 0;
        for i in 0..run.system.properties().len() {
            let name = &run.system.properties()[i].name;
            let whole = run.decide_liveness(i, Fairness::WfNext);
            let mut found = false;
            for reads in 0..200 {
                LEFT.set(Some(reads));
                let got = run.decide_liveness_until(i, Fairness::WfNext, Instant::now());
                let ran_out = LEFT.replace(None) == Some(0);
                match &got {
                    None => assert!(ran_out && !found, "{name} at {reads}"),
                    Some(Ok(PropertyVerdict::Violated(_))) => {
                        found = true;
                        late += usize::from(ran_out);
                    }
                    Some(Ok(PropertyVerdict::Undecided)) => assert!(!found, "{name} at {reads}"),
                    other => panic!("{name} at {reads}: {other:?}"),
                }
                if !ran_out {
                    assert_eq!(format!("{got:?}"), format!("{:?}", Some(&whole)), "{name}");
                }
            }
            assert!(
                !format!("{whole:?}").contains("Violated") || found,
                "{name}"
            );
        }
        assert!(late > 1, "a stop after a start was found: {late}");
    }
}
