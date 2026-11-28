//! The certificate of a liveness search up to symmetry that finds no counterexample (claim
//! A23 of docs/theory/claims.md, "The search" of Theorem A23 in docs/theory/cones.md), and
//! the part of (LiveEqui) a run checks.
//!
//! `Product::search` leaves, per (stored state, binding) pair, its component, the fair
//! components, the stops and the backward walk. This checker holds them to the search's
//! criterion on the recorded pairs in one pass over the pairs, one over the real edges times
//! the bindings, and one over the edges inside each component that has a cycle, with arrays
//! per component that it frees before the next. It reads each pair edge through the
//! permutation tables of `Product`, which it first recomputes from the permutations:
//!
//! - `Moved`: per permutation, the binding table and the fair-instance table are what the
//!   permutation does to each binding and each instance.
//! - `Order`: every pair edge of `N`, re-derived from the goal on both ends, goes to a
//!   component numbered no higher, so every strongly connected set of `N` lies inside one
//!   component.
//! - `Strong`: every component of more than one pair whose fair flag is off is strongly
//!   connected, by a walk forward and one backward from its first pair inside it. With
//!   `Order` such a component is a strongly connected component, not a coarser set: the
//!   criterion of the pieces is not monotone, since a set that also holds pairs of another
//!   component can hold a piece no edge covers.
//! - `FairComponent`: each component's fair flag is the one its pairs give, recomputed here:
//!   a cycle (two pairs, or a pair edge to itself), no pair at or past `expanded`, and every
//!   piece of its threads covered, the pieces by union-find over every thread of the
//!   component at once.
//! - `Stop`, `End`, `Closure` and `Start` as on a plain run (`liveness/certify.rs`), per pair.
//!
//! The checker shares the stored states and edges, `is_real`, the permutations, the property's
//! bindings, the fair instances and the per-state lists of enabled instances (`Product::new`),
//! `holds_bound`, `triggers` and `expanded` with the search. That each edge's permutation takes
//! its concrete successor to its target is not checked here: that needs the successor, so a
//! second expansion of every stored state.
//!
//! (LiveEqui) asks that the trigger read the same on `s` and `g(s)` under the moved binding,
//! the cause where the trigger holds, and the goal on `after(b)`. `initial_faults` checks it on
//! every initial state against its canonical form under the permutation `Canon::canonical`
//! gives, the goal where the trigger holds; `lasso_faults` on every state of a lifted lasso
//! from its start on, against the stored state of its pair, and that the concrete binding the
//! pairs stand for stays the same.

use crate::fasthash::FastMap;
use crate::lifecycle::expr::StateSlice;
use crate::lifecycle::lasso::Fairness;
use crate::lifecycle::narrow::id32;
use crate::lifecycle::types::{Ltl, Pred, Property};

use super::super::super::liveness::{EquiFault, EquiPart, Faults, SearchClause, SearchFault};
use super::super::super::symmetry::Canon;
use super::{Product, Search, NONE};

/// A property's cause and goal.
fn parts(p: &Property) -> (Option<&Pred>, &Pred) {
    match &p.formula {
        Ltl::Eventually(g) => (None, g),
        Ltl::LeadsTo(x, g) => (Some(x), g),
        other => panic!("decide_liveness on {:?}, not a liveness form", other.kind()),
    }
}

impl Product<'_> {
    /// The faults of `search`, property `i` under `fairness` with no start, against the
    /// search's criterion: at most one per clause, in clause order. Empty when the witness
    /// shows that no triggered pair of `N` with the cause reaches an end inside `N`.
    pub(super) fn search_faults(
        &self,
        i: usize,
        fairness: Fairness,
        search: &Search,
    ) -> Vec<SearchFault> {
        let ts = self.run.system();
        let p = &ts.properties()[i];
        let (cause, goal) = parts(p);
        let mut faults = Faults::default();
        let inverse = self.table_faults(&mut faults);
        let states = &self.run.run.states;
        let (n, nb) = (states.len(), self.nb());
        let pairs = n * nb;
        if search.comp.len() != pairs || search.toward.len() != pairs || search.stops.len() != pairs
        {
            faults.add(SearchClause::Order, || {
                "the witness is not one entry per pair".into()
            });
            return faults.into_vec();
        }
        let (comp, toward) = (&search.comp, &search.toward);
        let count = search.fair_cycle.len();
        let expanded = self.run.run.expanded();
        let mut in_n = vec![false; pairs];
        let mut size = vec![0u32; count];
        let mut open = vec![false; count];
        for r in 0..n {
            let st = states.at(r);
            for (k, b) in self.bindings.iter().enumerate() {
                let u = r * nb + k;
                let failing = !ts.holds_bound(goal, &st, b);
                in_n[u] = failing;
                let reaches = toward[u] != NONE;
                if reaches
                    && ts.triggers(p, b, &st)
                    && cause.is_none_or(|x| ts.holds_bound(x, &st, b))
                {
                    faults.add(SearchClause::Start, || {
                        format!("pair {u} is triggered with the cause")
                    });
                }
                let stop = failing
                    && r < expanded
                    && match fairness {
                        Fairness::Plain => self.enabled(id32(r)).is_empty(),
                        Fairness::WfNext => !self.moves_on[r],
                    };
                if stop != search.stops[u] {
                    faults.add(SearchClause::Stop, || {
                        format!("pair {u} is marked {} but is {stop}", search.stops[u])
                    });
                }
                if !failing {
                    continue;
                }
                let c = comp[u] as usize;
                if c >= count {
                    faults.add(SearchClause::Order, || format!("pair {u} has no component"));
                    continue;
                }
                size[c] += 1;
                open[c] |= r >= expanded;
                if !reaches && (stop || search.fair_cycle[c]) {
                    faults.add(SearchClause::End, || {
                        format!("pair {u} is an end with no walk")
                    });
                }
            }
        }
        let edges = self.run.run.edges();
        let mut looped = vec![false; count];
        for r in 0..id32(n) {
            for (k, e) in edges.range_of(r).zip(edges.from_state(r)) {
                if !self.run.is_real(k, &e) {
                    continue;
                }
                for b in 0..id32(nb) {
                    let u = self.pair(r, b);
                    let v = self.target(u, k);
                    if !(in_n[u as usize] && in_n[v as usize]) {
                        continue;
                    }
                    let (cu, cv) = (comp[u as usize], comp[v as usize]);
                    if cu < cv {
                        faults.add(SearchClause::Order, || {
                            format!("pair edge {u} -> {v} goes from component {cu} to {cv}")
                        });
                    } else if u == v && (cu as usize) < count {
                        looped[cu as usize] = true;
                    }
                    if toward[v as usize] != NONE && toward[u as usize] == NONE {
                        faults.add(SearchClause::Closure, || {
                            format!("pair edge {u} -> {v} leaves the walk")
                        });
                    }
                }
            }
        }
        self.component_faults(
            &mut faults,
            &in_n,
            search,
            &size,
            &open,
            &looped,
            inverse.as_deref(),
        );
        faults.into_vec()
    }

    /// `Moved`: the binding and instance tables against the permutations. Returns, per
    /// permutation, the instance each instance comes from (`NONE` when none does), or `None`
    /// when the instance table is no injection.
    fn table_faults(&self, faults: &mut Faults) -> Option<Vec<u32>> {
        let ts = self.run.system();
        let g = &self.run.group;
        let binders = &ts.properties()[self.property].binders;
        let index: FastMap<&[u8], u32> = (self.bindings.iter().enumerate())
            .map(|(k, b)| (&b[..], id32(k)))
            .collect();
        let keys: FastMap<(_, &[u8]), u32> = (self.keys.iter().enumerate())
            .map(|(x, (act, slots))| ((*act, &slots[..]), id32(x)))
            .collect();
        let width = self.keys.len();
        let mut inverse = vec![NONE; self.perms.len() * width];
        let mut injective = true;
        for id in 0..id32(self.perms.len()) {
            let perm = self.perms.get(id);
            for (k, b) in self.bindings.iter().enumerate() {
                let to: Vec<u8> = (binders.iter().zip(b))
                    .map(|(&e, &slot)| g.map_slot(perm, e, slot))
                    .collect();
                let want = index.get(&to[..]).copied().unwrap_or(NONE);
                if self.bmap[id as usize].get(k) != Some(&want) {
                    faults.add(SearchClause::Moved, || {
                        format!("permutation {id} takes binding {k} to {want}, not as its table")
                    });
                }
            }
            for (x, (act, slots)) in self.keys.iter().enumerate() {
                let want = match ts.reduction().is_some_and(|r| r.skips(*act)) {
                    true => id32(x),
                    false => {
                        let ents = (ts.actions()[act.index()].params.iter())
                            .filter(|param| param.role.keys_fair_instance())
                            .map(|param| param.entity);
                        let to: Vec<u8> = (ents.zip(slots.iter()))
                            .map(|(e, &slot)| g.map_slot(perm, e, slot))
                            .collect();
                        keys.get(&(*act, &to[..])).copied().unwrap_or(NONE)
                    }
                };
                let got = self.imap[id as usize * width + x];
                if got != want {
                    faults.add(SearchClause::Moved, || {
                        format!("permutation {id} takes instance {x} to {want}, not as its table")
                    });
                }
                if got != NONE {
                    let back = &mut inverse[id as usize * width + got as usize];
                    injective &= *back == NONE;
                    *back = id32(x);
                }
            }
        }
        if !injective {
            faults.add(SearchClause::Moved, || {
                "a permutation's instance table takes two instances to one".into()
            });
            return None;
        }
        Some(inverse)
    }

    /// `Strong` and `FairComponent`, a component at a time, over the components with a cycle.
    #[allow(clippy::too_many_arguments)]
    fn component_faults(
        &self,
        faults: &mut Faults,
        in_n: &[bool],
        search: &Search,
        size: &[u32],
        open: &[bool],
        looped: &[bool],
        inverse: Option<&[u32]>,
    ) {
        let comp = &search.comp;
        let count = size.len();
        let cyclic = |c: usize| size[c] >= 2 || looped[c];
        // The members of each component with a cycle, ascending, by a counting sort.
        let mut start = vec![0u32; count + 1];
        let member = |u: usize| in_n[u] && (comp[u] as usize) < count && cyclic(comp[u] as usize);
        for u in (0..in_n.len()).filter(|&u| member(u)) {
            start[comp[u] as usize + 1] += 1;
        }
        for c in 0..count {
            start[c + 1] += start[c];
        }
        let mut fill = start.clone();
        let mut members = vec![0u32; start[count] as usize];
        for u in (0..in_n.len()).filter(|&u| member(u)) {
            let c = comp[u] as usize;
            members[fill[c] as usize] = id32(u);
            fill[c] += 1;
        }
        drop(fill);
        let edges = self.run.run.edges();
        let width = self.keys.len();
        for c in 0..count {
            if !cyclic(c) {
                if search.fair_cycle[c] {
                    faults.add(SearchClause::FairComponent, || {
                        format!("component {c} is marked true but is false")
                    });
                }
                continue;
            }
            let of = &members[start[c] as usize..start[c + 1] as usize];
            let local = |u: u32| of.binary_search(&u).ok().map(id32);
            // The pair edges inside the component, by local index, with the edge.
            let mut inner: Vec<(u32, u32, usize)> = Vec::new();
            for (lu, &u) in of.iter().enumerate() {
                let r = self.state_of(u);
                for (k, e) in edges.range_of(r).zip(edges.from_state(r)) {
                    if !self.run.is_real(k, &e) {
                        continue;
                    }
                    let v = self.target(u, k);
                    if in_n[v as usize] && comp[v as usize] as usize == c {
                        if let Some(lv) = local(v) {
                            inner.push((id32(lu), lv, k));
                        }
                    }
                }
            }
            if size[c] >= 2 && !search.fair_cycle[c] && !strongly_connected(of.len(), &inner) {
                faults.add(SearchClause::Strong, || {
                    format!(
                        "component {c} of {} pairs is not strongly connected",
                        of.len()
                    )
                });
            }
            // The threads: per member, its enabled instances, numbered from `base`.
            let mut base = Vec::with_capacity(of.len() + 1);
            base.push(0u32);
            for &u in of {
                let next = base[base.len() - 1] + id32(self.enabled(self.state_of(u)).len());
                base.push(next);
            }
            let threads = base[of.len()] as usize;
            let mut parent: Vec<u32> = (0..id32(threads)).collect();
            let mut covered = vec![false; threads];
            for &(lu, lv, k) in &inner {
                let (ru, rv) = (
                    self.state_of(of[lu as usize]),
                    self.state_of(of[lv as usize]),
                );
                let (eu, ev) = (self.enabled(ru), self.enabled(rv));
                let (bu, bv) = (base[lu as usize], base[lv as usize]);
                let taken = self.instance[edges.get(k).binding as usize];
                if let Ok(at) = eu.binary_search(&taken) {
                    covered[(bu + id32(at)) as usize] = true;
                }
                for (ix, &x) in eu.iter().enumerate() {
                    let y = self.moved(k, x);
                    match ev.binary_search(&y) {
                        Ok(iy) if y != NONE => {
                            join(&mut parent, bu + id32(ix), bv + id32(iy));
                        }
                        _ => covered[(bu + id32(ix)) as usize] = true,
                    }
                }
                // An instance enabled at the target that comes from one not enabled here.
                let id = self.perms.id(k) as usize;
                for (iy, &y) in ev.iter().enumerate() {
                    let from = inverse.map_or(NONE, |inv| inv[id * width + y as usize]);
                    if from == NONE || eu.binary_search(&from).is_err() {
                        covered[(bv + id32(iy)) as usize] = true;
                    }
                }
            }
            let mut root_covered = vec![false; threads];
            for t in 0..id32(threads) {
                if covered[t as usize] {
                    root_covered[root(&mut parent, t) as usize] = true;
                }
            }
            let fair =
                !open[c] && (0..id32(threads)).all(|t| root_covered[root(&mut parent, t) as usize]);
            if fair != search.fair_cycle[c] {
                faults.add(SearchClause::FairComponent, || {
                    format!(
                        "component {c} is marked {} but is {fair}",
                        search.fair_cycle[c]
                    )
                });
            }
        }
    }

    /// (LiveEqui) on every initial state `s`, against its canonical form `π(s)` with the
    /// binding moved by `π`: the trigger for every binding, and the cause and the goal where
    /// the trigger holds. The first fault, or `None`.
    pub(super) fn initial_faults(&self) -> Option<EquiFault> {
        let ts = self.run.system();
        let mut canon = Canon::default();
        let mut form = vec![0u8; ts.width];
        ts.initial_states().iter().find_map(|s| {
            canon.canonical(&self.run.group, &s.0, &mut form);
            self.image_faults(&s.0, &form, canon.perm())
        })
    }

    /// (LiveEqui) on state `s` and `form`, its image under `perm`, for every binding: the
    /// trigger, and the cause and the goal where the trigger holds.
    fn image_faults(&self, s: &[u8], form: &[u8], perm: &[u8]) -> Option<EquiFault> {
        let ts = self.run.system();
        let g = &self.run.group;
        let p = &ts.properties()[self.property];
        let (cause, goal) = parts(p);
        self.bindings.iter().find_map(|b| {
            let moved: Vec<u8> = (p.binders.iter().zip(b))
                .map(|(&e, &slot)| g.map_slot(perm, e, slot))
                .collect();
            equi_fault(
                ts,
                p,
                cause,
                goal,
                (StateSlice::new(s), b),
                (StateSlice::new(form), &moved),
                false,
            )
        })
    }

    /// (LiveEqui) along a lifted lasso from its start on: each position is a concrete state,
    /// the permutation `τ` that takes the stored state of its pair to it, and the pair. The
    /// trigger and the goal read the same on the pair and on the concrete state under `τ` of
    /// the pair's binding, the cause where the trigger holds, and that binding is the same at
    /// every position.
    pub(super) fn lasso_faults<'a>(
        &self,
        positions: impl Iterator<Item = (&'a [u8], &'a [u8], u32)>,
    ) -> Option<EquiFault> {
        let ts = self.run.system();
        let g = &self.run.group;
        let p = &ts.properties()[self.property];
        let (cause, goal) = parts(p);
        let mut first: Option<Vec<u8>> = None;
        for (at, (concrete, tau, u)) in positions.enumerate() {
            let b = &self.bindings[self.binding_of(u) as usize];
            let moved: Vec<u8> = (p.binders.iter().zip(b))
                .map(|(&e, &slot)| g.map_slot(tau, e, slot))
                .collect();
            match &first {
                None => first = Some(moved.clone()),
                Some(want) if *want != moved => {
                    return Some(EquiFault {
                        part: EquiPart::Binding,
                        what: format!(
                            "position {at} of the lasso stands for binding {moved:?}, not {want:?}"
                        ),
                    });
                }
                Some(_) => {}
            }
            let stored = self.run.run.states.at(self.state_of(u) as usize);
            let fault = equi_fault(
                ts,
                p,
                cause,
                goal,
                (&stored, b),
                (StateSlice::new(concrete), &moved),
                true,
            );
            if fault.is_some() {
                return fault;
            }
        }
        None
    }
}

/// Whether `p` reads the same on `a` and `b` (a state and a binding each): the trigger, the
/// cause where the trigger holds, and the goal where the trigger holds or, with `goal_always`,
/// everywhere.
fn equi_fault(
    ts: &crate::lifecycle::TransitionSystem,
    p: &Property,
    cause: Option<&Pred>,
    goal: &Pred,
    a: (&StateSlice, &[u8]),
    b: (&StateSlice, &[u8]),
    goal_always: bool,
) -> Option<EquiFault> {
    let fault = |part, what: &str| {
        Some(EquiFault {
            part,
            what: format!(
                "{what} on {:?} for {:?} and on {:?} for {:?}",
                &a.0 .0, a.1, &b.0 .0, b.1
            ),
        })
    };
    let trigger = ts.triggers(p, a.1, a.0);
    if trigger != ts.triggers(p, b.1, b.0) {
        return fault(EquiPart::Trigger, "the trigger differs");
    }
    if trigger && cause.is_some_and(|x| ts.holds_bound(x, a.0, a.1) != ts.holds_bound(x, b.0, b.1))
    {
        return fault(EquiPart::Cause, "the cause differs");
    }
    if (trigger || goal_always) && ts.holds_bound(goal, a.0, a.1) != ts.holds_bound(goal, b.0, b.1)
    {
        return fault(EquiPart::Goal, "the goal differs");
    }
    None
}

/// Whether the graph of `nodes` nodes and `edges` (from, to, label) is strongly connected:
/// node 0 reaches every node, and every node reaches node 0.
fn strongly_connected(nodes: usize, edges: &[(u32, u32, usize)]) -> bool {
    let reach = |forward: bool| {
        let mut start = vec![0u32; nodes + 1];
        for &(a, b, _) in edges {
            let from = if forward { a } else { b };
            start[from as usize + 1] += 1;
        }
        for x in 0..nodes {
            start[x + 1] += start[x];
        }
        let mut fill = start.clone();
        let mut next = vec![0u32; edges.len()];
        for &(a, b, _) in edges {
            let (from, to) = if forward { (a, b) } else { (b, a) };
            next[fill[from as usize] as usize] = to;
            fill[from as usize] += 1;
        }
        let mut seen = vec![false; nodes];
        let mut stack = vec![0u32];
        seen[0] = true;
        let mut reached = 1;
        while let Some(x) = stack.pop() {
            for &y in &next[start[x as usize] as usize..start[x as usize + 1] as usize] {
                if !seen[y as usize] {
                    seen[y as usize] = true;
                    reached += 1;
                    stack.push(y);
                }
            }
        }
        reached == nodes
    };
    nodes == 0 || (reach(true) && reach(false))
}

fn root(parent: &mut [u32], x: u32) -> u32 {
    let mut x = x;
    while parent[x as usize] != x {
        parent[x as usize] = parent[parent[x as usize] as usize];
        x = parent[x as usize];
    }
    x
}

fn join(parent: &mut [u32], a: u32, b: u32) {
    let (a, b) = (root(parent, a), root(parent, b));
    if a != b {
        parent[a.max(b) as usize] = a.min(b);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::lifecycle::explore::symmetry::witnesses::dropping;
    use crate::lifecycle::explore::{Caps, OrbitRun, PropertyVerdict};
    use crate::lifecycle::tests::system_from;
    use crate::lifecycle::{Bounds, LassoFault};

    /// `liveness/certify.rs`'s orders, two of them, so that the run up to symmetry stores one
    /// pair per class of (state, order).
    const HOLD: &str = r#"
entity Order "注文" { id: Int @pk  status: Enum(pending, paid, held, shipped) @default(pending) }
usecase Place "注文"
usecase Pay "支払"
usecase Hold "保留"
usecase Release "保留解除"
usecase Ship "出荷"
creates(Place, Order)
transitions(Pay, Order.status, pending -> paid)
transitions(Hold, Order.status, paid -> held)
transitions(Release, Order.status, held -> paid)
transitions(Ship, Order.status, paid -> shipped)
transitions(Ship, Order.status, held -> shipped)
property Ships leads_to(Order.status == paid, Order.status == shipped).fair(Ship)
property Shipped eventually(Order.status == shipped)
property Unpaid leads_to(Order.status == pending, Order.status == shipped).fair(Ship)
"#;

    /// A shipped order waits for a goal it never meets while the other order is placed, which
    /// the run stores with the two orders swapped, so its lasso moves the binding.
    const STAYS: &str =
        "property Stays leads_to(Order.status == shipped, Order.status == pending)\n";

    /// Two tickets that go from open through `a` to `b` by fair steps. A stop has neither step
    /// enabled, so an open ticket lies two steps from the nearest end: the backward walk has
    /// to pass a pair that is no end.
    const CHAIN: &str = r#"
entity Ticket "票" { id: Int @pk  status: Enum(open, a, b, done) @default(open) }
usecase Open "起票"
usecase Go1 "一"
usecase Go2 "二"
usecase Finish "完了"
creates(Open, Ticket)
transitions(Go1, Ticket.status, open -> a)
transitions(Go2, Ticket.status, a -> b)
transitions(Finish, Ticket.status, b -> done)
property Done leads_to(Ticket.status == open, Ticket.status == done).fair(Go1, Go2)
"#;

    /// The models the tests decide every property of.
    fn models() -> [String; 3] {
        [
            HOLD.to_string() + STAYS,
            HOLD.replace(".fair(Ship)", "") + STAYS,
            CHAIN.to_string(),
        ]
    }

    fn run_of(src: &str) -> OrbitRun {
        let run = system_from(src, Bounds::VERIFY).run_annotated_orbits(Caps::VERIFY);
        assert!(run.complete());
        run
    }

    fn index(run: &OrbitRun, name: &str) -> usize {
        (run.system().properties().iter())
            .position(|p| p.name == name)
            .expect("a property of HOLD")
    }

    /// Property `name` of `HOLD` searched under `fairness`, and the clauses `plant`'s change to
    /// the tables or the witness breaks.
    fn planted(
        name: &str,
        fairness: Fairness,
        plant: impl FnOnce(&mut Product, &mut Search, &[bool]),
    ) -> BTreeSet<SearchClause> {
        let run = run_of(HOLD);
        let i = index(&run, name);
        let mut product = Product::new(&run, i);
        let mut search = product.search(i, fairness);
        let in_n = search.in_n.clone();
        plant(&mut product, &mut search, &in_n);
        (product.search_faults(i, fairness, &search).iter())
            .map(|f| f.clause)
            .collect()
    }

    /// The first pair edge inside `N` that `keep` accepts, as `(from, to)`.
    fn edge_in(product: &Product, in_n: &[bool], keep: impl Fn(u32, u32) -> bool) -> (u32, u32) {
        let pairs = in_n.len() as u32;
        (0..pairs)
            .filter(|&u| in_n[u as usize])
            .find_map(|u| {
                (product.real_edges(u))
                    .map(|(_, v)| v)
                    .find(|&v| in_n[v as usize] && keep(u, v))
                    .map(|v| (u, v))
            })
            .expect("a pair edge of N the plant needs")
    }

    /// The witness of every `ok` here passes; a search that finds a start fails `Start`.
    #[test]
    fn an_unplanted_witness_passes_and_a_start_fails_it() {
        for fairness in [Fairness::Plain, Fairness::WfNext] {
            assert_eq!(planted("Ships", fairness, |_, _, _| ()), BTreeSet::new());
        }
        let start = BTreeSet::from([SearchClause::Start]);
        assert_eq!(planted("Shipped", Fairness::Plain, |_, _, _| ()), start);
        assert_eq!(planted("Unpaid", Fairness::Plain, |_, _, _| ()), start);
    }

    /// Each clause fails on tables or a witness planted to break it.
    #[test]
    fn a_planted_witness_fails_the_clause_it_breaks() {
        // Two components joined by a pair edge swap numbers: the edge then climbs.
        let order = planted("Ships", Fairness::Plain, |product, search, in_n| {
            let comp = search.comp.clone();
            let (from, to) = edge_in(product, in_n, |f, t| comp[f as usize] != comp[t as usize]);
            let (a, b) = (comp[from as usize], comp[to as usize]);
            for c in search.comp.iter_mut() {
                *c = if *c == a {
                    b
                } else if *c == b {
                    a
                } else {
                    *c
                };
            }
            search.fair_cycle.swap(a as usize, b as usize);
        });
        assert!(order.contains(&SearchClause::Order), "{order:?}");
        // A pair joins the component of its successor, which it cannot be reached from.
        let strong = planted("Ships", Fairness::Plain, |product, search, in_n| {
            let comp = search.comp.clone();
            let (from, to) = edge_in(product, in_n, |f, t| {
                f != t && comp[f as usize] != comp[t as usize]
            });
            search.comp[from as usize] = comp[to as usize];
        });
        assert!(strong.contains(&SearchClause::Strong), "{strong:?}");
        // The hold cycle, a component of two pairs that is not fair, is marked fair.
        let fair = planted("Ships", Fairness::Plain, |product, search, in_n| {
            let comp = search.comp.clone();
            let (from, _) = edge_in(product, in_n, |f, t| {
                f != t && comp[f as usize] == comp[t as usize]
            });
            search.fair_cycle[comp[from as usize] as usize] = true;
        });
        assert!(fair.contains(&SearchClause::FairComponent), "{fair:?}");
        // A stop is marked as none.
        let stop = planted("Ships", Fairness::Plain, |_, search, _| {
            let u = search.stops.iter().position(|&s| s).expect("a stop");
            search.stops[u] = false;
        });
        assert_eq!(stop, BTreeSet::from([SearchClause::Stop]));
        // A stop loses its walk.
        let end = planted("Ships", Fairness::Plain, |_, search, _| {
            let u = search.stops.iter().position(|&s| s).expect("a stop");
            search.toward[u] = NONE;
        });
        assert!(end.contains(&SearchClause::End), "{end:?}");
        // A pair that is no end loses the walk its successor has.
        let closure = planted("Ships", Fairness::Plain, |product, search, in_n| {
            let (stops, toward) = (search.stops.clone(), search.toward.clone());
            let (from, _) = edge_in(product, in_n, |f, t| {
                f != t && !stops[f as usize] && toward[t as usize] != NONE
            });
            search.toward[from as usize] = NONE;
        });
        assert_eq!(closure, BTreeSet::from([SearchClause::Closure]));
        // A permutation's binding table keeps every binding where it is.
        let moved = planted("Ships", Fairness::Plain, |product, _, _| {
            let id = (0..product.perms.len())
                .find(|&id| {
                    product.bmap[id]
                        .iter()
                        .enumerate()
                        .any(|(k, &to)| to as usize != k)
                })
                .expect("a permutation that moves a binding");
            product.bmap[id] = (0..product.nb() as u32).collect();
        });
        assert!(moved.contains(&SearchClause::Moved), "{moved:?}");
    }

    /// A search that drops every fair component misses the hold cycle, the only end of
    /// `Ships` under `WfNext` without fairness, and finds no start: the certificate makes that
    /// a fault instead of an `ok`.
    #[test]
    fn a_search_that_drops_a_fair_cycle_is_a_fault_not_an_ok() {
        let run = run_of(&HOLD.replace(".fair(Ship)", ""));
        let i = index(&run, "Ships");
        assert!(matches!(
            run.decide_liveness(i, Fairness::WfNext),
            Ok(PropertyVerdict::Violated(_))
        ));
        match dropping("orbit_fair_components", || {
            run.decide_liveness(i, Fairness::WfNext)
        }) {
            Err(LassoFault::Search(fault)) => {
                assert_eq!(fault.clause, SearchClause::FairComponent)
            }
            other => panic!("{other:?}"),
        }
    }

    /// Every property of `HOLD`, with `Ship` fair and with nothing fair, and of `CHAIN`,
    /// decides up to symmetry under both fairnesses with no fault, the lasso of each
    /// counterexample included.
    #[test]
    fn every_property_of_hold_decides_without_a_fault() {
        for src in models() {
            let run = run_of(&src);
            for i in 0..run.system().properties().len() {
                for fairness in [Fairness::Plain, Fairness::WfNext] {
                    let name = &run.system().properties()[i].name;
                    match run.decide_liveness(i, fairness) {
                        Ok(PropertyVerdict::Holds | PropertyVerdict::Violated(_)) => {}
                        other => panic!("{name} under {fairness:?}: {other:?}"),
                    }
                }
            }
        }
    }

    /// For each part of (LiveEqui), some stored state passes against its image under a
    /// permutation that swaps the orders, and fails that part against itself in the image's
    /// place: the trigger of `Ships` with one order present, its cause with one order paid and
    /// the other present, and the goal of `Shipped` with one order shipped and the other
    /// present.
    #[test]
    fn a_state_that_is_not_the_image_fails_the_part_it_breaks() {
        let run = run_of(HOLD);
        let g = &run.group;
        let ts = run.system();
        for (name, part) in [
            ("Ships", EquiPart::Trigger),
            ("Ships", EquiPart::Cause),
            ("Shipped", EquiPart::Goal),
        ] {
            let product = Product::new(&run, index(&run, name));
            let perm = (0..product.perms.len() as u32)
                .map(|id| product.perms.get(id).to_vec())
                .find(|p| *p != g.identity())
                .expect("a permutation that moves the orders");
            let mut image = vec![0u8; ts.width];
            let found = run.run.states.iter().any(|s| {
                g.apply(&perm, &s.0, &mut image);
                product.image_faults(&s.0, &image, &perm).is_none()
                    && product
                        .image_faults(&s.0, &s.0, &perm)
                        .is_some_and(|f| f.part == part)
            });
            assert!(found, "{name}: no state fails {part:?}");
        }
    }

    /// A lift that loses track of `τ` gives a lasso whose pairs stand for another binding
    /// part way, or read the property otherwise: a fault, not a counterexample.
    #[test]
    fn a_lasso_lifted_through_the_wrong_permutation_is_a_fault() {
        let src = HOLD.replace(".fair(Ship)", "") + STAYS;
        let run = run_of(&src);
        let mut planted = 0;
        for i in 0..run.system().properties().len() {
            for fairness in [Fairness::Plain, Fairness::WfNext] {
                let found = run.decide_liveness(i, fairness);
                let Ok(PropertyVerdict::Violated(_)) = found else {
                    continue;
                };
                match dropping("orbit_lasso_tau", || run.decide_liveness(i, fairness)) {
                    Err(LassoFault::Equivariance(_)) => planted += 1,
                    Ok(PropertyVerdict::Violated(_)) | Err(_) => {}
                    other => panic!("{other:?}"),
                }
            }
        }
        assert!(planted > 0, "some lasso moves through a permutation");
    }
}
