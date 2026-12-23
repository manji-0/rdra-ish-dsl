//! The search of one binding as it was before the bindings of a property shared one adjacency:
//! the moves inside `N` listed for each binding alone. A `shadow` build holds every binding's
//! witness (`ComponentRun::avoid`) to it.

use std::collections::VecDeque;

use super::*;

impl ComponentRun {
    /// The search for one binding over its own lists: `N`, its components, the fair ends, and the backward walk.
    /// `None` past the clock's deadline.
    pub(super) fn avoid_alone(
        &self,
        fair: &FairSteps,
        goal: &Pred,
        b: &[u8],
        rule: StopRule,
        clock: Clock,
    ) -> Option<Avoid> {
        let ts = &self.system;
        let n = self.states.len();
        let expanded = self.expanded();
        let in_n: Vec<bool> = self
            .states
            .iter()
            .enumerate()
            .map(|(k, s)| (!clock.past_at(k)).then(|| !ts.holds_bound(goal, &s, b)))
            .collect::<Option<_>>()?;
        let inside = |e: &Edge| in_n[e.from as usize] && in_n[e.to as usize];
        let adjacency = Adjacency::new(n, || {
            self.edges().iter().filter(inside).map(|e| (e.from, e.to))
        });
        if clock.past() {
            return None;
        }
        let (comp, count) = adjacency.components();
        if clock.past() {
            return None;
        }
        let w = fair.words;
        let mut size = vec![0u32; count];
        let mut open = vec![false; count];
        let mut always = vec![!0u64; count * w];
        for s in (0..n).filter(|&s| in_n[s]) {
            let c = comp[s] as usize;
            size[c] += 1;
            open[c] |= s >= expanded;
            for (acc, en) in always[c * w..][..w].iter_mut().zip(fair.enabled(id32(s))) {
                *acc &= en;
            }
        }
        let mut taken = vec![0u64; count * w];
        self.edges().iter().filter(inside).for_each(|e| {
            let c = comp[e.from as usize];
            if e.from != e.to && c == comp[e.to as usize] {
                set(
                    &mut taken[c as usize * w..],
                    fair.instance[e.binding as usize],
                );
            }
        });
        let fair_cycle: Vec<bool> = (0..count)
            .map(|c| {
                let range = c * w..(c + 1) * w;
                size[c] >= 2
                    && !open[c]
                    && !dropped("fair_components")
                    && always[range.clone()]
                        .iter()
                        .zip(&taken[range])
                        .all(|(en, tk)| en & !tk == 0)
            })
            .collect();
        let stops: Vec<bool> = (0..n)
            .map(|s| {
                in_n[s]
                    && s < expanded
                    && match rule {
                        StopRule::Fair(Fairness::Plain) => {
                            fair.enabled(id32(s)).iter().all(|w| *w == 0)
                        }
                        StopRule::Fair(Fairness::WfNext) => !fair.moves_on[s],
                        StopRule::Looping(looping) => {
                            fair.enabled(id32(s)).iter().all(|w| *w == 0)
                                && (!fair.moves_on[s] || looping[s])
                        }
                    }
            })
            .collect();
        if clock.past() {
            return None;
        }
        let mut toward = vec![NONE; n];
        let mut queue = VecDeque::new();
        for s in 0..n {
            if stops[s] || (in_n[s] && fair_cycle[comp[s] as usize]) {
                toward[s] = id32(s);
                queue.push_back(id32(s));
            }
        }
        while let Some(at) = queue.pop_front() {
            for &from in adjacency.preds(at) {
                if toward[from as usize] == NONE {
                    toward[from as usize] = at;
                    queue.push_back(from);
                }
            }
        }
        Some(Avoid {
            comp,
            fair_cycle,
            toward,
            stops,
        })
    }
}
