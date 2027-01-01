//! The split of a cone into the target side T and the independent sub-lifecycle S.
use crate::lifecycle::narrow::id8;
use std::collections::{BTreeSet, HashMap};

use super::fold::Fold;
use crate::lifecycle::cone::{Seed, VarSet};
use crate::lifecycle::planted::dropped;
use crate::lifecycle::types::{ActId, Effect, Rhs, Value, VarId};
use crate::lifecycle::TransitionSystem;

/// The split of a cone.
pub(in crate::lifecycle) struct Split {
    pub(super) t: VarSet,
    pub(in crate::lifecycle) s: VarSet,
    pub(super) t_actions: BTreeSet<ActId>,
    pub(in crate::lifecycle) s_actions: BTreeSet<ActId>,
    pub(super) obs: VarSet,
    /// T vars the S actions read raw (#112), each monotone, with the existence of each one's
    /// entity: the raw inputs of S.
    pub(in crate::lifecycle) inputs: VarSet,
    /// The S actions whose reads of T fold into a bit.
    pub(in crate::lifecycle) folds: Vec<Fold>,
}

impl TransitionSystem {
    /// Per var, whether no action lowers it (#112): the writes of the system, as edges
    /// between the var's values, form no cycle (`write_graphs`). Such a var changes at most as
    /// often as its domain has values, so a sub-lifecycle that reads it as a free input sees
    /// finitely many input histories.
    pub(crate) fn monotone_vars(&self) -> Vec<bool> {
        let (edges, cyclic) = self.write_graphs();
        (0..edges.len())
            .map(|v| !cyclic[v] && acyclic(&edges[v]).is_some())
            .collect()
    }

    /// Per var, the edges between its values that the writes of the system make, and whether
    /// it is counted cyclic whatever its edges. A create takes an existence from absent to
    /// present and a delete from present to deleted; a delete resets the entity's columns,
    /// which makes them cyclic, and keeps its owners (`explore/moves.rs`), which are counted
    /// cyclic too, a conservative choice that only gives up a reduction; an assignment or a
    /// choice in the action that creates the row starts from base, elsewhere from any value;
    /// a transition is its arms; the clock ticks up. A counted mark is cyclic, whatever arms
    /// this system holds: its handler takes it down, also where this system holds the raiser
    /// alone (docs/design/counted-events.md).
    pub(crate) fn write_graphs(&self) -> (Vec<BTreeSet<(u8, u8)>>, Vec<bool>) {
        let n = self.vars.len();
        let mut edges: Vec<BTreeSet<(u8, u8)>> = vec![BTreeSet::new(); n];
        let mut cyclic: Vec<bool> = self.var_ids().map(|v| self.is_counted(v)).collect();
        // A test or a `shadow` build may start every write from base (`dropped`), so that a
        // var set both ways reads as monotone and the run's check of its rises fails
        // (`hypotheses::rise_faults`).
        let from_base = dropped("writes_from_base");
        for a in &self.actions {
            let creates: BTreeSet<u8> = a
                .effects
                .iter()
                .filter_map(|e| match e {
                    Effect::Create { param } => Some(*param),
                    _ => None,
                })
                .collect();
            let entity = |p: &u8| self.entity(a.params[usize::from(*p)].entity);
            let froms = |var: VarId, param: &u8| -> Vec<u8> {
                let decl = self.var(var);
                if from_base || creates.contains(param) {
                    vec![decl.base.0]
                } else {
                    (0..decl.domain.size(self)).map(id8).collect()
                }
            };
            for eff in &a.effects {
                match eff {
                    Effect::Create { param } => {
                        edges[entity(param).exists.index()]
                            .insert((Value::ABSENT.0, Value::PRESENT.0));
                    }
                    Effect::Delete { param } => {
                        let d = entity(param);
                        edges[d.exists.index()].insert((Value::PRESENT.0, Value::DELETED.0));
                        for v in d.columns.iter().chain(&d.owners) {
                            cyclic[v.index()] = true;
                        }
                    }
                    Effect::Assign {
                        var, param, rhs, ..
                    } => {
                        let tos: Vec<u8> = match rhs {
                            Rhs::Lit(v) => vec![v.0],
                            Rhs::Param(q) => (0..id8(self.slots(a.params[usize::from(*q)].entity)))
                                .map(|c| self.var(*var).domain.of_slot(c).0)
                                .collect(),
                        };
                        for f in froms(*var, param) {
                            edges[var.index()].extend(tos.iter().map(|t| (f, *t)));
                        }
                    }
                    Effect::Transition { var, arms, .. } => {
                        edges[var.index()].extend(arms.iter().map(|arm| (arm.from.0, arm.to.0)));
                    }
                    Effect::Choose {
                        var, param, values, ..
                    } => {
                        for f in froms(*var, param) {
                            edges[var.index()].extend(values.iter().map(|c| (f, c.value.0)));
                        }
                    }
                    Effect::Each(e) => e.writes().for_each(|v| cyclic[v.index()] = true),
                    Effect::Tick => {
                        if let Some(now) = self.now {
                            edges[now.index()].extend((0..self.bounds.int_max).map(|i| (i, i + 1)));
                        }
                    }
                }
            }
        }
        (edges, cyclic)
    }

    /// The split for one anchor: T holds the anchor and the writes of the kept actions, and
    /// any action that writes a T var, or that writes into the cone while reading a T var
    /// that is not monotone, has every write in T. So S is closed up to its inputs: its
    /// writers read S and monotone T vars, and write only S. An entity's vars share a side
    /// (`own_existence`): a T entity's view is observed in full, and S is a system of whole
    /// entities, whose owner vars may name a parent in T (`restrict_to`). T also holds every
    /// counted mark, so a counter, its raisers, and its handler are never reduced
    /// (docs/design/counted-events.md, "The reduction"), and every var the effect of a step on
    /// every matching row reads or writes (`Effect::Each`).
    pub(super) fn split_at(
        &self,
        anchor: Option<VarId>,
        keep: &BTreeSet<ActId>,
        reads: &[VarSet],
        writes: &[VarSet],
        monotone: &[bool],
    ) -> Seed {
        let own: Vec<Option<VarId>> = self.var_ids().map(|v| self.own_existence(v)).collect();
        let mut t: VarSet = anchor
            .into_iter()
            .chain(self.var_ids().filter(|v| self.is_counted(*v)))
            .collect();
        let mut t_actions = BTreeSet::new();
        // A step on every matching row reads and writes rows no param names, which neither a
        // fold nor the quotient of S follows: it is a T action, and S has none of the vars its
        // effect reads. Its guards read S as those of any T action do.
        for id in self.action_ids() {
            let i = id.index();
            let action = &self.actions[i];
            if action.each().is_some() && !writes[i].is_empty() {
                t_actions.insert(id);
                t.extend(writes[i].iter().copied());
                t.extend(
                    action
                        .effects
                        .iter()
                        .flat_map(|e| self.effect_value_reads(e)),
                );
            }
        }
        // A test or a `shadow` build may leave the side rule out (`dropped`), so that the
        // split's check fails (`split_faults`).
        let sides = !dropped("split_sides");
        loop {
            let mut grew = false;
            for i in 0..self.actions.len() {
                let id = ActId::at(i);
                if t_actions.contains(&id) || (writes[i].is_empty() && !keep.contains(&id)) {
                    continue;
                }
                let reads_t = reads[i]
                    .iter()
                    .any(|v| t.contains(v) && !monotone[v.index()]);
                if keep.contains(&id) || !writes[i].is_disjoint(&t) || reads_t {
                    t_actions.insert(id);
                    t.extend(writes[i].iter().copied());
                    grew = true;
                }
            }
            for v in self.var_ids().filter(|_| sides) {
                let Some(e) = own[v.index()] else { continue };
                grew |= (t.contains(&v) && t.insert(e)) || (t.contains(&e) && t.insert(v));
            }
            if !grew {
                return (t, t_actions);
            }
        }
    }

    /// The split of the cone for its targets' seeds and kept actions: of the splits anchored
    /// at each var the seeds read, the one with the largest S, the first on a tie. What the
    /// seeds read of S is observed, so every target's check reads T and `obs` only. With
    /// `inputs`, an S action may read monotone T vars, which become the inputs of S; without,
    /// every reader of a T var joins T.
    pub(in crate::lifecycle) fn split_with(&self, seeds: &[Seed], inputs: bool) -> Split {
        let (reads, writes, keep) = self.split_parts(seeds);
        let monotone: Vec<bool> = if inputs {
            self.monotone_vars()
        } else {
            vec![false; self.vars.len()]
        };
        let (t, t_actions) = self.least_t(seeds, &keep, &reads, &writes, &monotone);
        let s: VarSet = self.var_ids().filter(|v| !t.contains(v)).collect();
        let s_actions: BTreeSet<ActId> = self
            .action_ids()
            .filter(|id| !t_actions.contains(id) && !writes[id.index()].is_empty())
            .collect();
        let mut obs = VarSet::new();
        for id in &t_actions {
            obs.extend(reads[id.index()].intersection(&s).copied());
        }
        for (seed, _) in seeds {
            obs.extend(seed.intersection(&s).copied());
        }
        let mut folds: Vec<Fold> = s_actions
            .iter()
            .filter_map(|id| self.fold_of(*id, &t))
            .filter(|f| self.fold_initial(f).is_some())
            .collect();
        let inputs_of = |folds: &[Fold]| {
            let mut inputs = VarSet::new();
            for id in &s_actions {
                let fold = folds.iter().find(|f| f.act == *id);
                inputs.extend(self.raw_reads(*id, fold).intersection(&t).copied());
            }
            for v in inputs.clone() {
                inputs.extend(self.existences(v));
            }
            inputs.retain(|v| t.contains(v));
            inputs
        };
        let mut inputs = inputs_of(&folds);
        // A fold whose key `restrict_to(S ∪ inputs)` drops (a T param on an entity no var of
        // S or the inputs names) has no slot in the extended sub-lifecycle to read its bit
        // at, so its action stays unfolded and reads T raw (docs/theory/cones.md, Lemma 6,
        // "Parameters"). Unfolding adds inputs only, and a larger set keeps every entity a
        // smaller one keeps, so every fold left keeps its key in the new inputs too.
        let all: VarSet = s.union(&inputs).copied().collect();
        if !dropped("unfold_dropped_keys") && !folds.iter().all(|f| f.key_kept(self, &all)) {
            folds.retain(|f| f.key_kept(self, &all));
            inputs = inputs_of(&folds);
        }
        // Every input is monotone (Lemma 5d): `reduced_with` checks it with the rest of the
        // lemma (`split_faults`).
        Split {
            t,
            s,
            t_actions,
            s_actions,
            obs,
            inputs,
            folds,
        }
    }
}

impl TransitionSystem {
    /// What every split reads of the cone: each action's reads (a copy's included: an S action
    /// that copies from T keeps the copy's guard through its inputs, or joins T), its writes,
    /// and the actions the seeds keep.
    fn split_parts(&self, seeds: &[Seed]) -> (Vec<VarSet>, Vec<VarSet>, BTreeSet<ActId>) {
        let reads: Vec<VarSet> = self
            .actions
            .iter()
            .map(|a| {
                let mut r = self.action_reads(a);
                for (_, c) in self.copy_reads(a) {
                    r.extend(c);
                }
                r
            })
            .collect();
        let writes: Vec<VarSet> = self.actions.iter().map(|a| self.action_writes(a)).collect();
        let keep: BTreeSet<ActId> = seeds.iter().flat_map(|(_, k)| k.iter().copied()).collect();
        (reads, writes, keep)
    }

    /// Of the splits anchored at each var the seeds read, the one with the smallest T, the
    /// first on a tie.
    fn least_t(
        &self,
        seeds: &[Seed],
        keep: &BTreeSet<ActId>,
        reads: &[VarSet],
        writes: &[VarSet],
        monotone: &[bool],
    ) -> Seed {
        let mut anchors: Vec<Option<VarId>> = seeds
            .iter()
            .flat_map(|(s, _)| s.iter().copied().map(Some))
            .collect();
        anchors.dedup();
        if anchors.is_empty() {
            anchors.push(None);
        }
        anchors
            .into_iter()
            .map(|a| self.split_at(a, keep, reads, writes, monotone))
            .min_by_key(|(t, _)| t.len())
            .expect("an anchor")
    }

    /// The split of #682, for the report only: `split_at` as if every var were monotone, so
    /// that an action reading T stays in S and only writing T puts it in T. `None` when its T
    /// is no smaller than the reduction's (`split_with` with inputs). Otherwise the S it
    /// leaves would need T to be read as a free input it is not: `back` holds the T vars S
    /// reads that are not monotone, the vars a check of S against a havoc of T would free.
    pub(in crate::lifecycle) fn mutual_split(&self, seeds: &[Seed]) -> Option<MutualSplit> {
        let (reads, writes, keep) = self.split_parts(seeds);
        let monotone = self.monotone_vars();
        let (t_red, _) = self.least_t(seeds, &keep, &reads, &writes, &monotone);
        let all = vec![true; self.vars.len()];
        let (t, t_actions) = self.least_t(seeds, &keep, &reads, &writes, &all);
        if t.len() >= t_red.len() {
            return None;
        }
        let mut back = VarSet::new();
        for id in self.action_ids() {
            if t_actions.contains(&id) || writes[id.index()].is_empty() {
                continue;
            }
            back.extend(
                reads[id.index()]
                    .iter()
                    .filter(|v| t.contains(v) && !monotone[v.index()]),
            );
        }
        Some(MutualSplit {
            t_reduced: t_red.len(),
            t,
            back,
        })
    }
}

/// What `mutual_split` reports of a cone.
pub(in crate::lifecycle) struct MutualSplit {
    /// The size of T in the reduction's split.
    pub(in crate::lifecycle) t_reduced: usize,
    /// T when non-monotone reads of T do not pull a reader into T.
    pub(in crate::lifecycle) t: VarSet,
    /// The non-monotone T vars the actions of the remaining S read.
    pub(in crate::lifecycle) back: VarSet,
}

/// A topological order of a var's write graph, self-loops aside: every value an edge names,
/// once, each before the values its edges lead to; `None` when the edges form a cycle. The
/// order is the witness `respects` checks (claim A10 of docs/theory/claims.md).
pub(super) fn acyclic(edges: &BTreeSet<(u8, u8)>) -> Option<Vec<u8>> {
    // A test or a `shadow` build may read a value on the depth-first path as finished
    // (`dropped`), so that a cycle goes unseen and only the witness's check finds it.
    let planted = dropped("acyclic_cycles");
    fn visit(
        v: u8,
        edges: &BTreeSet<(u8, u8)>,
        done: &mut HashMap<u8, bool>,
        post: &mut Vec<u8>,
        planted: bool,
    ) -> bool {
        if let Some(finished) = done.get(&v) {
            return *finished || planted;
        }
        done.insert(v, false);
        for &(a, b) in edges.range((v, 0)..=(v, u8::MAX)) {
            if a == v && b != v && !visit(b, edges, done, post, planted) {
                return false;
            }
        }
        done.insert(v, true);
        post.push(v);
        true
    }
    let mut done = HashMap::new();
    let mut post = Vec::new();
    for v in edges.iter().flat_map(|(a, b)| [*a, *b]) {
        if !visit(v, edges, &mut done, &mut post, planted) {
            return None;
        }
    }
    post.reverse();
    Some(post)
}

/// Whether `order` is a topological order of `edges`, self-loops aside: it names each value
/// at most once, and every other edge goes from a value to one after it in `order`. A graph
/// with such an order holds no cycle but self-loops, so a cell that moves only along its
/// edges changes at most `order.len() - 1` times. Linear in the edges, and reads nothing of
/// how `acyclic` found the order.
pub(super) fn respects(order: &[u8], edges: &BTreeSet<(u8, u8)>) -> bool {
    let mut at = [usize::MAX; 256];
    for (i, v) in order.iter().enumerate() {
        if at[usize::from(*v)] != usize::MAX {
            return false;
        }
        at[usize::from(*v)] = i;
    }
    edges.iter().all(|&(a, b)| {
        let (i, j) = (at[usize::from(a)], at[usize::from(b)]);
        a == b || (i != usize::MAX && j != usize::MAX && i < j)
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{acyclic, respects};
    use crate::lifecycle::planted::dropping;

    /// `acyclic`'s order is a witness `respects` accepts on a chain with a self-loop, and
    /// there is none for a cycle. Planted orders fail: one that puts an edge backwards, one
    /// that names a value twice, and one that leaves out a value an edge names; and so does
    /// the order a depth-first search blind to a cycle (`acyclic_cycles`) gives.
    #[test]
    fn the_order_of_a_write_graph_is_a_witness_a_cycle_fails() {
        let chain = BTreeSet::from([(0, 1), (1, 2), (2, 2), (0, 2)]);
        let order = acyclic(&chain).expect("a chain is acyclic");
        assert!(respects(&order, &chain), "{order:?}");
        assert_eq!(order, [0, 1, 2]);
        assert!(acyclic(&BTreeSet::new()).is_some_and(|o| o.is_empty()));
        for planted in [&[1, 0, 2][..], &[0, 1, 1, 2], &[0, 1]] {
            assert!(!respects(planted, &chain), "{planted:?}");
        }
        let cycle = BTreeSet::from([(0, 1), (1, 2), (2, 1)]);
        assert_eq!(acyclic(&cycle), None);
        let blind = dropping("acyclic_cycles", || acyclic(&cycle)).expect("an order");
        assert!(!respects(&blind, &cycle), "{blind:?}");
    }
}
