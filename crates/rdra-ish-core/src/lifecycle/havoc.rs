//! The havoc split of a safety cone (#682, docs/theory/cones.md, "The havoc split").
//!
//! For one check of a cone system `C`, `C` splits into a kept side `K` and the rest `D`. `K`
//! grows from one party's vars or from one var the check reads, and is closed under writers:
//! every action that writes `K`, or that the check keeps, is a `K` action, and its writes are
//! in `K`. The interface is what the `K` actions and the check read outside `K`; `W = K ∪
//! interface`, closed under existences. The havoc system is `restrict_to_mapped(W, ..)` of
//! `C`: a `K` action reads only `W`, so it keeps every guard, param and effect; a `D` action
//! that writes the interface keeps its effects on `W` and the guards that read only `W`, and
//! loses the rest. Every step of `C` projects to a step of the havoc system, so every
//! reachable state of `C` projects to one of the havoc system (Theorem A29,
//! `Havoc.lean::havoc_reach`), and a check whose reads are in `W` that holds there holds on
//! `C`. The havoc system over-approximates: a check it violates is decided on `C`
//! (`verify --havoc-split`).
//!
//! Each check takes the cut with the smallest `W`, and the checks of a cone with the same `K`
//! and `W` share one havoc system (a `HavocGroup`). A cone is split only when every check's
//! `W` leaves out some var of `C`: one that needs all of `C` makes the cone run whole anyway.
//!
//! `havoc_faults` checks every havoc system against that definition before a verdict reads
//! it, reading the actions' reads and writes afresh: the run-time certificate, in the style of
//! `split_faults`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::hash::Hash;

use super::cone::{Cone, Seed, Target, VarSet};
use super::explore::Caps;
use super::restrict::Remap;
use super::trace::Trace;
use super::types::{ActId, Action};
use super::TransitionSystem;
use crate::lifecycle::planted::dropped;
use crate::model::EntityKey;

/// Checks by name, each with its seed.
type NamedSeeds = Vec<(String, Seed)>;

/// How the kept side was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HavocCut {
    /// `K` grows from every var of one party's entities (#686).
    Parties,
    /// `K` grows from one var the check reads, as `mutual_split`'s `T` grows from its anchor:
    /// every writer of `K` joins it.
    Writers,
}

impl HavocCut {
    pub fn as_str(self) -> &'static str {
        match self {
            HavocCut::Parties => "party cut",
            HavocCut::Writers => "writer cut",
        }
    }
}

/// A cone's havoc split: one havoc system per group of its checks, and the cone system they
/// are cut from, which a refinement cuts again.
pub struct HavocSplit {
    cone: TransitionSystem,
    pub groups: Vec<HavocGroup>,
}

/// Checks of a cone that share a cut, and their havoc system.
pub struct HavocGroup {
    pub cut: HavocCut,
    /// The names of the checks the group decides.
    pub checks: BTreeSet<String>,
    /// The havoc system, over `W`.
    pub system: TransitionSystem,
    k: VarSet,
    w: VarSet,
    /// The checks with their seeds, in the cone system's ids, for a refinement.
    seeds: NamedSeeds,
}

impl HavocGroup {
    /// The havoc system reduced by its independent sub-lifecycle under `caps`
    /// (`TransitionSystem::reduced`, Lemma 5), with the seeds of the group's checks: it
    /// reaches the same verdicts of them as the havoc system.
    pub fn reduced(&self, caps: Caps) -> TransitionSystem {
        let seeds: Vec<Seed> = (self.system.named_seeds().into_iter())
            .filter(|(name, _)| self.checks.contains(name))
            .map(|(_, seed)| seed)
            .collect();
        self.system.reduced(&seeds, caps)
    }
}

impl HavocSplit {
    /// The vars of the cone.
    pub fn cone_vars(&self) -> usize {
        self.cone.vars.len()
    }

    /// `group` refined after its havoc system violated a check along `trace`: `W` grows by
    /// what the dropped side's actions the trace runs read, so the guards the havoc system
    /// dropped of them come back (refinement by the vars a spurious trace touched). `None`
    /// when `W` would not grow or would be the whole cone, or the refined system fails its
    /// certificate. `K` stays: a larger `W` with the same `K` meets Theorem A29's hypotheses
    /// as the first one does.
    pub fn refine(&self, group: &HavocGroup, trace: &Trace) -> Option<HavocGroup> {
        let c = &self.cone;
        let ran: BTreeSet<&str> = trace.steps.iter().map(|s| s.action.as_str()).collect();
        let mut w = group.w.clone();
        for a in c.actions.iter().filter(|a| ran.contains(a.name.as_str())) {
            if c.action_writes(a).is_disjoint(&group.k) {
                w.extend(c.havoc_reads(a));
            }
        }
        for v in w.clone() {
            w.extend(c.existences(v));
        }
        if w.len() == group.w.len() || w.len() >= c.vars.len() {
            return None;
        }
        let writes: Vec<VarSet> = c.actions.iter().map(|a| c.action_writes(a)).collect();
        let part = c.havoc_part(group.cut, group.k.clone(), w, group.seeds.clone(), &writes);
        c.certified_group(part)
    }
}

/// One way a havoc system fails its definition.
#[derive(Debug)]
pub(crate) struct HavocFault {
    clause: &'static str,
    what: String,
}

impl fmt::Display for HavocFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.clause, self.what)
    }
}

/// One group before its certificate: its cut, `K`, `W`, its checks' seeds and names, and the
/// havoc system with its map from the cone system.
pub(crate) struct HavocParts {
    pub(crate) cut: HavocCut,
    pub(crate) k: VarSet,
    pub(crate) w: VarSet,
    seeds: NamedSeeds,
    pub(crate) names: BTreeSet<String>,
    pub(crate) system: TransitionSystem,
    map: Remap,
}

impl TransitionSystem {
    /// The havoc split of `cone`, when every check's havoc system keeps fewer vars than the
    /// cone and passes its certificate. `party` names the party of an entity, when the model
    /// declares one.
    pub fn havoc_cone<P: Eq + Hash + Copy>(
        &self,
        cone: &Cone,
        party: impl Fn(EntityKey) -> Option<P>,
    ) -> Option<HavocSplit> {
        self.restrict_to(&cone.vars, &cone.keep).havoc_split(party)
    }

    /// Each invariant and after-assert this system holds: its name and seed.
    fn named_seeds(&self) -> NamedSeeds {
        let invariants = (0..self.invariants.len())
            .map(|i| (self.invariants[i].name.clone(), Target::Invariant(i)));
        let after =
            (0..self.after.len()).map(|i| (self.after[i].name.clone(), Target::AfterAssert(i)));
        invariants
            .chain(after)
            .map(|(name, t)| (name, self.target_seed(t)))
            .collect()
    }

    /// `havoc_cone` on this system, a cone system: `havoc_parts`, each group certified.
    pub(crate) fn havoc_split<P: Eq + Hash + Copy>(
        &self,
        party: impl Fn(EntityKey) -> Option<P>,
    ) -> Option<HavocSplit> {
        let parts = self.havoc_parts(party)?;
        let groups = (parts.into_iter())
            .map(|part| self.certified_group(part))
            .collect::<Option<Vec<HavocGroup>>>()?;
        Some(HavocSplit {
            cone: self.clone(),
            groups,
        })
    }

    /// `part` as a group, when it passes its certificate. A fault is a tool bug: a debug or
    /// `shadow` build stops here unless a test planted it (`dropped`), and a release build
    /// warns and decides the cone without the split.
    pub(crate) fn certified_group(&self, part: HavocParts) -> Option<HavocGroup> {
        if let Some(fault) = self.havoc_faults(&part).first() {
            crate::shadow_assert!(dropped("havoc_writers"), "shadow: havoc_split: {fault}");
            eprintln!(
                "warning: the havoc split of a cone failed its check ({fault}); deciding the cone without it (a tool bug)"
            );
            return None;
        }
        Some(HavocGroup {
            cut: part.cut,
            checks: part.names,
            system: part.system,
            k: part.k,
            w: part.w,
            seeds: part.seeds,
        })
    }

    /// Per group of checks with the same cut, its havoc system; `None` when some check's
    /// smallest `W` is the whole cone, or the system holds no check.
    pub(crate) fn havoc_parts<P: Eq + Hash + Copy>(
        &self,
        party: impl Fn(EntityKey) -> Option<P>,
    ) -> Option<Vec<HavocParts>> {
        let seeds = self.named_seeds();
        if seeds.is_empty() {
            return None;
        }
        let reads: Vec<VarSet> = self.actions.iter().map(|a| self.havoc_reads(a)).collect();
        let writes: Vec<VarSet> = self.actions.iter().map(|a| self.action_writes(a)).collect();
        // A party's anchor: every var of its entities in the cone.
        let party_of = |v| self.var_entity(v).and_then(|e| party(self.entity(e).key));
        let mut parties: Vec<VarSet> = Vec::new();
        let mut seen: Vec<P> = Vec::new();
        for v in self.var_ids() {
            let Some(p) = party_of(v) else { continue };
            match seen.iter().position(|q| *q == p) {
                Some(at) => {
                    parties[at].insert(v);
                }
                None => {
                    seen.push(p);
                    parties.push(VarSet::from([v]));
                }
            }
        }
        // Per check, the cut with the smallest `W`, a party's first on a tie; the checks with
        // the same `K` and `W` share a group.
        let mut groups: BTreeMap<(VarSet, VarSet), (HavocCut, NamedSeeds)> = BTreeMap::new();
        for (name, (seed, keep)) in seeds {
            let anchors = (parties.iter().map(|a| (HavocCut::Parties, a.clone())))
                .chain(seed.iter().map(|v| (HavocCut::Writers, VarSet::from([*v]))));
            let (cut, k, w) = anchors
                .map(|(cut, anchor)| {
                    let k = kept_side(anchor, &keep, &writes);
                    let w = self.interface_closure(&k, &seed, &keep, &reads, &writes);
                    (cut, k, w)
                })
                .reduce(|best, next| match next.2.len() < best.2.len() {
                    true => next,
                    false => best,
                })?;
            if w.len() >= self.vars.len() {
                if havoc_stats() {
                    eprintln!(
                        "havoc-stats: cone of {} vars: {name} needs every var: not split",
                        self.vars.len()
                    );
                }
                return None;
            }
            let group = groups.entry((k, w)).or_insert((cut, Vec::new()));
            group.1.push((name, (seed, keep)));
        }
        // Groups are not merged further: a group whose `W` lies inside another's would join it
        // with the union of both `K`s, which on microblog-oidc grew a 20-var havoc system
        // that reaches more states than the cone it stands for.
        let parts: Vec<HavocParts> = groups
            .into_iter()
            .map(|((k, w), (cut, checks))| self.havoc_part(cut, k, w, checks, &writes))
            .collect();
        if havoc_stats() {
            let sizes: Vec<String> = (parts.iter())
                .map(|p| {
                    format!(
                        "{} ({} checks): K {}, W {}",
                        p.cut.as_str(),
                        p.names.len(),
                        p.k.len(),
                        p.w.len()
                    )
                })
                .collect();
            eprintln!(
                "havoc-stats: cone of {} vars: {}",
                self.vars.len(),
                sizes.join("; ")
            );
        }
        Some(parts)
    }

    /// The havoc system of one group: the cone system restricted to `W`, the group's kept
    /// actions kept.
    fn havoc_part(
        &self,
        cut: HavocCut,
        k: VarSet,
        w: VarSet,
        checks: NamedSeeds,
        writes: &[VarSet],
    ) -> HavocParts {
        let keep: BTreeSet<ActId> = checks
            .iter()
            .flat_map(|(_, (_, k))| k.iter().copied())
            .collect();
        let (mut system, map) = self.restrict_to_mapped(&w, &keep, false);
        // A test or a `shadow` build may drop the dropped side's writes of the interface
        // (`dropped`): the first `D` action that writes `W` loses its effects, so the havoc
        // system under-approximates and its check fails (`havoc_faults`).
        if dropped("havoc_writers") {
            let planted = self.action_ids().find(|id| {
                let i = id.index();
                !keep.contains(id) && writes[i].is_disjoint(&k) && !writes[i].is_disjoint(&w)
            });
            if let Some(j) = planted.and_then(|id| map.act[id.index()]) {
                system.actions[j.index()].effects.clear();
                system.layout();
            }
        }
        let names = checks.iter().map(|(name, _)| name.clone()).collect();
        HavocParts {
            cut,
            k,
            w,
            seeds: checks,
            names,
            system,
            map,
        }
    }

    /// What an action reads, a copy's guard included, as `split_with` counts it.
    fn havoc_reads(&self, a: &Action) -> VarSet {
        let mut r = self.action_reads(a);
        for (_, c) in self.copy_reads(a) {
            r.extend(c);
        }
        r
    }

    /// `W`: `K`, what its actions and the check read, and the existence of every var of it; and
    /// what each `.each()` step that writes it reads.
    fn interface_closure(
        &self,
        k: &VarSet,
        checked: &VarSet,
        keep: &BTreeSet<ActId>,
        reads: &[VarSet],
        writes: &[VarSet],
    ) -> VarSet {
        let mut w: VarSet = k.union(checked).copied().collect();
        for (i, r) in reads.iter().enumerate() {
            if keep.contains(&ActId::at(i)) || !writes[i].is_disjoint(k) {
                w.extend(r.iter().copied());
            }
        }
        // A step on every matching row (`Effect::Each`) has no form without its match, so one
        // that writes `W` brings all it reads. What it reads may be what another one writes.
        loop {
            let before = w.len();
            for v in w.clone() {
                w.extend(self.existences(v));
            }
            for (i, a) in self.actions.iter().enumerate() {
                if a.each().is_some() && !writes[i].is_disjoint(&w) {
                    w.extend(reads[i].iter().copied());
                }
            }
            if w.len() == before {
                return w;
            }
        }
    }

    /// Every way `part` fails the havoc split's definition, read afresh from the cone
    /// system's actions and the havoc system: empty when it passes.
    ///
    /// - every check of the group is in the havoc system, and reads only `W`;
    /// - `W` holds the existence of each of its vars, and the havoc system has no other var;
    /// - a `K` action (kept, or writing `K`) reads only `W` (every var of `D` it reads is at
    ///   the interface) and writes only `K`, and the havoc system keeps it whole;
    /// - a `D` action that writes `W` is in the havoc system with every effect it has on `W`
    ///   and no guard of its own added: the havoc covers every write `D` makes to the
    ///   interface.
    pub(crate) fn havoc_faults(&self, part: &HavocParts) -> Vec<HavocFault> {
        let HavocParts {
            k,
            w,
            seeds,
            names,
            system: h,
            map,
            ..
        } = part;
        let mut out = Vec::new();
        let mut fault = |clause, what: String| out.push(HavocFault { clause, what });
        let name = |v| self.qualified_name(v);
        let held: BTreeSet<&String> = (h.invariants.iter().map(|i| &i.name))
            .chain(h.after.iter().map(|a| &a.name))
            .collect();
        for check in names.iter().filter(|n| !held.contains(n)) {
            fault("checks", format!("{check} is not in the havoc system"));
        }
        for (_, (seed, _)) in seeds {
            if let Some(v) = seed.iter().find(|v| !w.contains(v)) {
                fault("checks", format!("a check reads {} outside W", name(*v)));
            }
        }
        for v in w {
            if let Some(e) = self.existences(*v).into_iter().find(|e| !w.contains(e)) {
                fault("existences", format!("{} without {}", name(*v), name(e)));
            }
        }
        if h.vars.len() != w.len() {
            fault(
                "vars",
                format!("{} vars for the {} of W", h.vars.len(), w.len()),
            );
        }
        let keep: BTreeSet<ActId> = (seeds.iter())
            .flat_map(|(_, (_, k))| k.iter().copied())
            .collect();
        for (i, a) in self.actions.iter().enumerate() {
            let writes = self.action_writes(a);
            let kept = map.act[i].map(|j| &h.actions[j.index()]);
            if keep.contains(&ActId::at(i)) || !writes.is_disjoint(k) {
                if let Some(v) = self.havoc_reads(a).into_iter().find(|v| !w.contains(v)) {
                    fault(
                        "kept side",
                        format!(
                            "{} reads {}, of D and not at the interface",
                            a.name,
                            name(v)
                        ),
                    );
                }
                if let Some(v) = writes.iter().find(|v| !k.contains(v)) {
                    fault("kept side", format!("{} writes {}, of D", a.name, name(*v)));
                }
                let whole = kept.is_some_and(|b| {
                    b.source == a.source
                        && b.guards.len() == a.guards.len()
                        && b.params.len() == a.params.len()
                        && b.effects.len() == a.effects.len()
                });
                if !whole {
                    fault("kept side", format!("{} is not kept whole", a.name));
                }
            } else if !writes.is_disjoint(w) {
                let on_w = (a.effects.iter())
                    .filter(|e| self.effect_writes(a, e).iter().any(|v| w.contains(v)))
                    .count();
                let covered = kept.is_some_and(|b| {
                    b.source == a.source
                        && b.effects.len() == on_w
                        && b.guards.len() <= a.guards.len()
                });
                if !covered {
                    let v = writes.iter().find(|v| w.contains(v)).expect("a write on W");
                    fault(
                        "interface",
                        format!(
                            "{} writes {} and the havoc system drops the write",
                            a.name,
                            name(*v)
                        ),
                    );
                }
            }
        }
        out
    }
}

/// `K` from `anchor`: every action that the check keeps or that writes `K` is a `K` action,
/// and its writes are in `K`.
fn kept_side(mut k: VarSet, keep: &BTreeSet<ActId>, writes: &[VarSet]) -> VarSet {
    let mut taken = vec![false; writes.len()];
    loop {
        let mut grew = false;
        for (i, wr) in writes.iter().enumerate() {
            if !taken[i] && (keep.contains(&ActId::at(i)) || !wr.is_disjoint(&k)) {
                taken[i] = true;
                k.extend(wr.iter().copied());
                grew = true;
            }
        }
        if !grew {
            return k;
        }
    }
}

/// Whether `RDRA_ISH_HAVOC_STATS` is set: one stderr line per cone `havoc_parts` splits, or
/// per check that keeps it whole.
fn havoc_stats() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RDRA_ISH_HAVOC_STATS").is_some())
}
