//! Reduction of a cone by an independent sub-lifecycle (#74). A cone's vars split into a
//! target side T, which holds what the cone's verdicts read and every var an action writes
//! when it writes or reads T, and the rest S, written only by actions that read S and T vars
//! that only rise (#112, the inputs of S); an entity's vars share a side. T reads S through
//! the vars `obs`. S with its inputs is a transition system of its own, the extended
//! sub-lifecycle (`restrict_to` stubs a parent of its entities that is in T), in which the S
//! actions are silent and a T action that writes an input is a rise, kept with the guards it
//! has on S and the inputs. Its states are quotiented by the coarsest partition that is
//! divergence-blind stuttering stable under the silent edges with respect to `obs` and the
//! inputs, and strongly stable under the rises: two states are equivalent when they agree on
//! `obs` and the inputs, every class a silent path reaches from one is reached from the other,
//! and both rise into the same classes. The reduced cone keeps one representative per class in
//! the state, runs T-actions on it as they are, moves the class along a rise when a T step
//! changes the inputs, and replaces the S-actions by class moves: from a class, by the last
//! action of a path that leaves it, to the class the path enters. The reduced cone is
//! stuttering equivalent to the cone with respect to T and `obs`, so it reaches the same
//! T-side states, the same findings on T's entities, and the same verdicts of the checks that
//! read T and `obs`; a check that reads more of S is dropped and decided on its own cone
//! (docs/formal-verification.md, "Reduction by an independent sub-lifecycle").
//!
//! A reduced trace is lifted back to a real one: a class move becomes the path of S-actions
//! that realizes it from the concrete S state the trace holds, so a printed counterexample can
//! be longer than the reduced one and name another use case on an S step. S is explored with
//! the same reduction applied to it, so a reduction nests.

use crate::fasthash::FastMap;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use super::cone::{Cone, Seed, VarSet};
use super::explore::Caps;
use super::expr::{State, StateSlice};
#[cfg(test)]
use super::narrow::id8;
use super::types::{ActId, EntId, Pred, Value, VarId, VarKind};
use super::TransitionSystem;
use crate::lifecycle::planted::dropped;

mod basis;
mod bits;
mod cache;
pub(in crate::lifecycle) mod exact;
mod extended;
mod fold;
mod hypotheses;
mod lemma5;
#[cfg(test)]
pub(crate) mod lemma6;
mod lemma6hyp;
mod lift;
mod partition;
#[cfg(feature = "shadow")]
mod reference;
mod rises;
mod split;
mod table;
mod walk;

pub(crate) use bits::BitTables;
pub use cache::QuotientCache;
use extended::Extended;
pub use fold::{Fold, FoldKey};
#[cfg(test)]
pub(crate) use hypotheses::tests::{Checked, CHECKED};
#[cfg(test)]
pub(crate) use partition::dump as partition_dump;
pub use partition::Divergence;
use partition::{NoQuotient, Quotient};
use split::Split;
pub use table::{ClassTable, NoClassTable, CLASS_TABLE_CAP};

/// The most cells (`Reduction::tla_cells`) a reduced cone may print for TLC. A run that writes
/// modules (`Caps::cell_budget`: `export`, `verify -o`, `--with-tlc`) reduces under it, so the
/// native checker and TLC check the same cones; there a cone past it is explored through the
/// split without inputs, or unreduced. A `verify` that writes no module does not count the
/// tables against it (owner decision, 2026-12-06); the partition still stops building a
/// quotient whose classes times observed vars pass it (`Classified::TooLarge`), which bounds
/// the cost of the quotient, not of the tables.
///
/// TLC's 1 GB cone heap (`Heap::Cone`) holds the modules up to about 200,000 cells (#112):
/// the `ClaimCase` view's 104,832 (a 1.6 MB module) checks at a peak of 912 MB, and a random
/// model's 326,400 ran out of heap while the module was processed. The budget was 200,000
/// until #284 raised it past the largest module measured with a larger heap: food-permit-ops'
/// `AfterAssert_SuspendBusiness_0` cone at 3 instances, 520,704 cells (a 7.6 MB module) and
/// 7,167,444 states, which TLC checks in 98 s at `-Xmx4g` (4.1 GB peak) and not at `-Xmx1g`
/// (out of heap in semantic processing) or `-Xmx2g` (out of heap after 5 minutes). Under
/// `--with-tlc` a run's heap follows its module, 512 MiB per MiB of module text (#309), so
/// that cone gets `-Xmx4g` at the default `--memory`; a module past TLC's share of the memory
/// limit is a tool error with the hint to raise `--memory` or set `RDRA_TLC_HEAP`.
pub(crate) const TLA_CELL_BUDGET: usize = 530_000;

/// Why one attempt at `reduced` left the cone unreduced.
enum Unreduced {
    /// The printed tables would pass `TLA_CELL_BUDGET` under a split that had inputs, so the
    /// split without them is worth a try.
    OverBudgetWithInputs,
    /// Nothing reduces.
    Nothing,
    /// S has no classes because the symbolic engine stopped at its work budget on it.
    OverWork,
    /// The split failed the check every build makes on it (`split_faults`, Lemma 5), the
    /// extended sub-lifecycle failed its own (`StubCheck`, and `lemma6_faults` for Lemma 6's
    /// syntactic hypotheses), the sweeps' partition that replaces an uncertified one failed
    /// its certificate, or its quotient failed one of the
    /// checks of `hypotheses.rs` (the rise table and the stages, the loop marks, the inner
    /// split), so no quotient of it is trusted: a tool bug, and the cone is decided unreduced.
    Untrusted,
}

/// The raw inputs' bytes at the head of a reduction's input bytes: the widths of the vars of
/// `spans` outside S.
fn raw_width(spans: &[(usize, usize, bool)]) -> usize {
    (spans.iter())
        .filter(|(_, _, in_s)| !in_s)
        .map(|(_, w, _)| w)
        .sum()
}

/// A reduction's `spans` merged where they lie end to end, so that a state's key, its input
/// bytes and a representative's S part are copied a run of cells at a time rather than a var
/// at a time: in a cone whose S vars are adjacent, one copy each. `reduce/reference.rs` holds
/// the copies span by span, the twin a `shadow` build holds these to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Runs {
    /// Every span, as `(offset, width)` in the state: the head of `Reduction::key`.
    key: Box<[(usize, usize)]>,
    /// The spans outside S: the raw inputs, the head of `Reduction::input_bytes`.
    inputs: Box<[(usize, usize)]>,
    /// The spans in S, as `(offset in the state, offset in the extended state, width)`: what
    /// `Reduction::write` copies.
    s: Box<[(usize, usize, usize)]>,
}

impl Runs {
    fn of(spans: &[(usize, usize, bool)]) -> Self {
        fn push(runs: &mut Vec<(usize, usize)>, at: usize, w: usize) {
            match runs.last_mut() {
                Some((a, n)) if *a + *n == at => *n += w,
                _ => runs.push((at, w)),
            }
        }
        let (mut key, mut inputs, mut s) =
            (Vec::new(), Vec::new(), Vec::<(usize, usize, usize)>::new());
        let mut i = 0;
        for &(at, w, in_s) in spans {
            push(&mut key, at, w);
            if in_s {
                match s.last_mut() {
                    Some((a, b, n)) if *a + *n == at && *b + *n == i => *n += w,
                    _ => s.push((at, i, w)),
                }
            } else {
                push(&mut inputs, at, w);
            }
            i += w;
        }
        Runs {
            key: key.into(),
            inputs: inputs.into(),
            s: s.into(),
        }
    }
}

/// A step of a path: the action, its params, and the state it enters.
pub type Step = (ActId, Box<[u8]>, State);
/// A class move: the last action of a path that leaves the class, its params, and the class
/// it enters.
pub type ClassMove = (ActId, Box<[u8]>, u32);

/// The buffers a reduced step reuses from state to state (`moves_of_into`): the key of the
/// state's class, and its input bytes before and after a step.
#[derive(Default)]
pub(crate) struct StepBuffers {
    key: Vec<u8>,
    before: Vec<u8>,
    after: Vec<u8>,
}

/// A cone's S side quotiented, in the cone system's ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reduction {
    /// S, ascending.
    vars: Vec<VarId>,
    /// The inputs of S: T vars the S actions read, which only rise.
    inputs: Vec<VarId>,
    /// S ∪ inputs, ascending: the vars of the extended sub-lifecycle in its layout.
    all: Vec<VarId>,
    /// `(offset, width, in S)` of each var of `all` in the state.
    spans: Vec<(usize, usize, bool)>,
    /// `spans` merged where they lie end to end (`Runs`).
    runs: Runs,
    /// Per class and the input bytes a T step leaves, the class the representative is in
    /// under those inputs.
    rises: rises::Rises,
    /// The input bits: per group of S actions whose reads of T fold into one bit, the folds.
    /// A bit is a function of the T state (`push_bits`); in the extended sub-lifecycle it is
    /// a var that flips freely.
    bits: Vec<Vec<Fold>>,
    /// Per S action the extended sub-lifecycle keeps, the cone's actions it stands for: the
    /// variants of one use case step that differ only in what they read of T.
    variants: HashMap<ActId, Vec<ActId>>,
    /// The extended sub-lifecycle's bytes after its vars: the stubs `restrict_to` adds for
    /// parents outside it, which no action there writes.
    tail: Box<[u8]>,
    s_actions: BTreeSet<ActId>,
    skip: Vec<bool>,
    /// Per action of the cone: it writes no raw input and no var a bit reads, so no step of
    /// it changes the inputs and the class stays where it is.
    steady: Vec<bool>,
    s_entity: Vec<bool>,
    /// S vars the T-side actions read.
    obs: VarSet,
    /// The representative of each class: its bytes as the extended sub-lifecycle's state.
    reps: Vec<Box<[u8]>>,
    class_of: FastMap<Box<[u8]>, u32>,
    /// Each initial S state's class.
    init: HashMap<Box<[u8]>, u32>,
    /// Per class, the class moves: the last action, its params, and the class entered.
    moves: Vec<Vec<ClassMove>>,
    /// The reduction the extended sub-lifecycle was explored with, in its ids.
    inner: Option<Arc<Reduction>>,
    /// Extended S states explored.
    pub states: usize,
    /// Per class, whether a behavior can step inside it forever (`can_loop`).
    loops: Vec<bool>,
    /// The divergence marks, counted.
    pub divergence: Divergence,
    /// S was explored up to `H` (#212 phase 2), after its plain run stopped at the memory
    /// limit: the lift explores it so again.
    up_to_h: bool,
    /// The digest of the extended sub-lifecycle the classes were read off
    /// (`Extended::digest`), which a rebuild for a lift or a class table must reproduce.
    digest: u64,
    /// What the classes were read off, for a lift, as much as is left.
    basis: basis::Kept,
}

impl Reduction {
    pub fn classes(&self) -> usize {
        self.reps.len()
    }

    /// Whether a behavior of the cone may step inside `class` forever while T stands still
    /// (docs/formal-verification.md, "WF_vars(Next) on a reduced cone"). An over-approximation:
    /// a class this marks may hold no such loop among the states the cone reaches.
    pub fn can_loop(&self, class: u32) -> bool {
        self.loops[class as usize]
    }

    /// Whether this reduction, or one nested in it, has fewer classes than states. A quotient
    /// that is the identity at every level reduces nothing (#101), whatever its depth: an
    /// identity inner reduction does not make the outer one worthwhile.
    fn shrinks(&self) -> bool {
        self.reps.len() < self.states || self.inner.as_ref().is_some_and(|i| i.shrinks())
    }

    /// The cells the TLA+ printer writes for this reduction: one per class for each observed
    /// var and each S action, and one per rise. `TLA_CELL_BUDGET` bounds it.
    pub fn tla_cells(&self) -> usize {
        self.reps.len() * (self.obs.len() + self.s_actions.len()) + self.rises.len()
    }

    /// The S vars, ascending.
    pub fn vars(&self) -> &[VarId] {
        &self.vars
    }

    /// The raw inputs of S, ascending: T vars its actions read, each of which only rises.
    pub fn inputs(&self) -> &[VarId] {
        &self.inputs
    }

    /// Whether no step of `act` changes the inputs: it writes no raw input and no var a bit
    /// reads. Such a step leaves the class alone, so neither engine recomputes it.
    pub fn is_steady(&self, act: ActId) -> bool {
        self.steady[act.index()]
    }

    /// Whether a T step can move the class: S has raw inputs or input bits. Without either,
    /// every T step leaves the class where it is.
    pub(crate) fn rises(&self) -> bool {
        !self.inputs.is_empty() || !self.bits.is_empty()
    }

    /// The cells of a state its class depends on (`key`): those of S and the raw inputs, and
    /// every cell a bit's folds read. Ascending.
    pub(crate) fn key_cells(&self, ts: &TransitionSystem) -> Vec<usize> {
        let mut cells: Vec<usize> = (self.spans.iter())
            .flat_map(|&(at, w, _)| at..at + w)
            .collect();
        for fold in self.bits.iter().flatten() {
            for &v in fold.reads(ts).iter() {
                let at = ts.offset(v);
                cells.extend(at..at + ts.slots_of(&ts.var(v).kind));
            }
        }
        cells.sort_unstable();
        cells.dedup();
        cells
    }

    /// The cells of the S vars, ascending: those `write` sets to a representative.
    pub(crate) fn s_cells(&self) -> Vec<usize> {
        (self.spans.iter())
            .filter(|&&(_, _, in_s)| in_s)
            .flat_map(|&(at, w, _)| at..at + w)
            .collect()
    }

    /// The input bits: per group, the folds of the S actions that read it.
    pub fn bits(&self) -> &[Vec<Fold>] {
        &self.bits
    }

    /// Per bit group, the slots of its key's entity in `ts`, the cone: one bit per slot.
    pub fn bit_slots(&self, ts: &TransitionSystem) -> Vec<usize> {
        self.bits
            .iter()
            .map(|group| ts.slots(group[0].key_entity(ts)))
            .collect()
    }

    /// The vars of the extended sub-lifecycle in its layout: S and the inputs, ascending; a
    /// var of a nested reduction indexes them.
    pub fn sub_vars(&self) -> &[VarId] {
        &self.all
    }

    /// The reduction the extended sub-lifecycle was explored with, in its ids.
    pub fn inner(&self) -> Option<&Reduction> {
        self.inner.as_deref()
    }

    pub fn obs(&self) -> &VarSet {
        &self.obs
    }

    pub fn s_actions(&self) -> &BTreeSet<ActId> {
        &self.s_actions
    }

    pub(crate) fn skips(&self, act: ActId) -> bool {
        self.skip[act.index()]
    }

    /// The entity's existence is in S: its view is not this cone's to report.
    pub(crate) fn is_s_entity(&self, e: EntId) -> bool {
        self.s_entity[e.index()]
    }

    /// The entities of `ts`, this reduced cone, that a run up to instance symmetry leaves
    /// where they are (#212 phase 3, `G_T`), each with every reason found for it: the state
    /// holds a class representative for S, which a permutation of S rows does not map to a
    /// representative, and the class tables key on the inputs and the bits slot by slot. So
    /// every S entity stays; so does every entity that holds an S var or an input, and every
    /// parent such a key names; every entity a bit is kept per row of; and every entity a
    /// param of an S action binds, since a class move's params are stored with its class and
    /// do not follow the T rows. The reasons go to the stats line of `RDRA_ISH_G_T_STATS`, and
    /// the snapshot `explore/symmetry/snapshot.rs` pins them per cone.
    pub(crate) fn fixed_why(&self, ts: &TransitionSystem) -> BTreeMap<EntId, Vec<&'static str>> {
        let mut fixed: BTreeMap<EntId, Vec<&'static str>> = BTreeMap::new();
        let mut add = |e: EntId, why: &'static str| {
            let reasons = fixed.entry(e).or_default();
            if !reasons.contains(&why) {
                reasons.push(why);
            }
        };
        for e in (0..ts.entities.len()).map(EntId::at) {
            if self.is_s_entity(e) {
                add(e, "S");
            }
        }
        for v in &self.all {
            let d = ts.var(*v);
            let input = !self.is_s_var(*v);
            if let Some(e) = d.kind.entity() {
                add(e, if input { "input" } else { "S var" });
            }
            if let super::types::Domain::Instance { parent, .. } = d.domain {
                add(
                    parent,
                    if input {
                        "named by an input"
                    } else {
                        "named by S"
                    },
                );
            }
        }
        for f in self.bits.iter().flatten() {
            add(f.key_entity(ts), "bit key");
        }
        for a in (0..ts.actions.len())
            .map(ActId::at)
            .filter(|a| self.skips(*a))
        {
            for p in &ts.actions[a.index()].params {
                add(p.entity, "S action param");
            }
        }
        // "S" is implied by "S var": an S entity's existence mark is an S var. So no S
        // entity moves when one of the two reasons is dropped alone, and this keeps the
        // implication true (docs/design/instance-symmetry.md, "Always by default", the
        // per-rule gate, (c)).
        for (e, why) in &fixed {
            assert!(
                !why.contains(&"S") || why.contains(&"S var"),
                "symmetry: the S entity {} holds no S var",
                ts.entity(*e).id
            );
        }
        // A reason a test or a `shadow` build drops (`dropped`) is left out, and an entity
        // with no reason left moves.
        for why in fixed.values_mut() {
            why.retain(|w| !dropped(&format!("Reduced:{w}")));
        }
        fixed.retain(|_, why| !why.is_empty());
        fixed
    }

    /// The sub-lifecycle that a run of S up to `H` runs for `ts`, this reduced cone (#212
    /// phase 2), with no run of it: the extended sub-lifecycle of this reduction, or of the
    /// innermost nested one, which `Classes::of` explores unreduced and so may run up to `H`.
    /// Returns its depth (1 for this reduction's own), the system, and the entities `H`
    /// leaves where they are with their reasons (`Extended::fixed_why`), for the snapshot
    /// that pins them (`explore/symmetry/snapshot.rs`).
    #[cfg(test)]
    pub(crate) fn sub_lifecycle_up_to_h(
        &self,
        ts: &TransitionSystem,
    ) -> (usize, TransitionSystem, BTreeMap<EntId, Vec<&'static str>>) {
        let mut ext = Extended::rebuild(ts, self);
        let mut r = self;
        let mut depth = 1;
        while let Some(inner) = r.inner.as_deref() {
            let mut sub = ext.system.clone();
            sub.reduction = r.inner.clone();
            ext = Extended::rebuild(&sub, inner);
            r = inner;
            depth += 1;
        }
        (depth, ext.system, ext.fixed_why)
    }

    /// The S and input bytes of a state, as the extended sub-lifecycle's state: its vars in
    /// their layout, the stubs, then the input bits.
    pub(crate) fn key(&self, ts: &TransitionSystem, s: &StateSlice) -> Vec<u8> {
        let mut key = Vec::new();
        self.key_into(ts, s, &mut key);
        key
    }

    /// `key` written into `out`, which keeps its allocation.
    fn key_into(&self, ts: &TransitionSystem, s: &StateSlice, out: &mut Vec<u8>) {
        out.clear();
        for &(at, w) in &self.runs.key {
            out.extend_from_slice(&s.0[at..at + w]);
        }
        out.extend_from_slice(&self.tail);
        self.push_bits(ts, s, out);
        #[cfg(feature = "shadow")]
        reference::check_key(self, ts, s, out);
    }

    /// The input bytes of a state, in the extended sub-lifecycle's order: the raw inputs,
    /// then the bits.
    pub(crate) fn input_bytes(&self, ts: &TransitionSystem, s: &StateSlice) -> Vec<u8> {
        let mut out = Vec::new();
        self.input_bytes_into(ts, s, &mut out);
        out
    }

    /// `input_bytes` written into `out`, which keeps its allocation.
    pub(crate) fn input_bytes_into(
        &self,
        ts: &TransitionSystem,
        s: &StateSlice,
        out: &mut Vec<u8>,
    ) {
        out.clear();
        for &(at, w) in &self.runs.inputs {
            out.extend_from_slice(&s.0[at..at + w]);
        }
        self.push_bits(ts, s, out);
        #[cfg(feature = "shadow")]
        reference::check_input_bytes(self, ts, s, out);
    }

    /// Writes the S part of `bytes`, an extended sub-lifecycle state, into `s`.
    pub(crate) fn write(&self, s: &mut StateSlice, bytes: &[u8]) {
        #[cfg(feature = "shadow")]
        let want = reference::written(self, s, bytes);
        for &(at, i, w) in &self.runs.s {
            s.0[at..at + w].copy_from_slice(&bytes[i..i + w]);
        }
        #[cfg(feature = "shadow")]
        reference::check_written(s, &want);
    }

    /// The cells of a `ts` state that `class` reads: the key's spans and the vars the input
    /// bits' folds read (`push_bits`), which may lie outside the key.
    pub(in crate::lifecycle) fn class_cells(&self, ts: &TransitionSystem) -> Vec<usize> {
        let mut cells: Vec<usize> = (self.runs.key.iter())
            .flat_map(|&(at, w)| at..at + w)
            .collect();
        for fold in self.bits.iter().flatten() {
            for v in fold.reads(ts).iter() {
                let at = ts.offset(*v);
                cells.extend(at..at + ts.slots_of(&ts.var(*v).kind));
            }
        }
        cells.sort_unstable();
        cells.dedup();
        cells
    }

    /// The class of a state whose S part is a representative.
    pub fn class(&self, ts: &TransitionSystem, s: &StateSlice) -> Option<u32> {
        self.class_into(ts, s, &mut Vec::new())
    }

    /// `class`, with the key built in `key`, which keeps its allocation.
    fn class_into(&self, ts: &TransitionSystem, s: &StateSlice, key: &mut Vec<u8>) -> Option<u32> {
        self.key_into(ts, s, key);
        self.class_of.get(key.as_slice()).copied()
    }

    /// The representative's bytes, as the extended sub-lifecycle's state.
    pub fn rep(&self, class: u32) -> &[u8] {
        &self.reps[class as usize]
    }

    /// The value of a slot of a var of the extended sub-lifecycle in a class's
    /// representative; `None` for a var outside it.
    pub fn rep_value(&self, class: u32, var: VarId, slot: usize) -> Option<Value> {
        let k = self.all.iter().position(|v| *v == var)?;
        let at: usize = self.spans[..k].iter().map(|(_, w, _)| w).sum();
        Some(Value(self.reps[class as usize][at + slot]))
    }

    /// The class a T step moves `class` to when it leaves the inputs at `inputs`.
    pub fn rise(&self, class: u32, inputs: &[u8]) -> Option<u32> {
        self.rises.get(class, inputs)
    }

    /// The stages of a T step's change of the inputs from `before` to `after`: first the raw
    /// inputs, then each bit slot that flips, one at a time, each stage the input bytes after
    /// it. The extended sub-lifecycle changes the inputs by one action at a time (a restricted
    /// T action writes the raw inputs, a flip one bit slot), so a T step that changes several
    /// moves the class by one rise per stage, in this order in both engines.
    pub fn stages(&self, before: &[u8], after: &[u8]) -> Vec<Vec<u8>> {
        hypotheses::stages(self.raw_width(), before, after)
    }

    /// The raw inputs' bytes at the head of the input bytes, before the bits.
    fn raw_width(&self) -> usize {
        raw_width(&self.spans)
    }

    /// The class a T step moves `class` to when it changes the inputs from `before` to
    /// `after`, stage by stage.
    pub fn recanon(&self, class: u32, before: &[u8], after: &[u8]) -> Option<u32> {
        let raw = self.raw_width();
        let raw_moves = before[..raw] != after[..raw];
        let flips = (raw..after.len()).filter(|&k| before[k] != after[k]);
        let to = match usize::from(raw_moves) + flips.clone().count() {
            0 => Some(class),
            // The one stage ends at `after`.
            1 => self.rise(class, after),
            _ => {
                let mut cur = before.to_vec();
                let mut c = Some(class);
                if raw_moves {
                    cur[..raw].copy_from_slice(&after[..raw]);
                    c = self.rise(class, &cur);
                }
                for k in flips {
                    cur[k] = after[k];
                    c = c.and_then(|c| self.rise(c, &cur));
                }
                c
            }
        };
        #[cfg(feature = "shadow")]
        reference::check_recanon(self, class, (before, after), to);
        to
    }

    /// The rises from a class, sorted: the input bytes a T step leaves and the class they put
    /// the representative in.
    pub fn rises_from(&self, class: u32) -> Vec<(&[u8], u32)> {
        self.rises.from(class).collect()
    }

    /// Whether the var is in S.
    pub fn is_s_var(&self, var: VarId) -> bool {
        self.vars.contains(&var)
    }

    /// Classes of the initial S states, ascending.
    pub fn initial_classes(&self) -> Vec<u32> {
        let set: BTreeSet<u32> = self.init.values().copied().collect();
        set.into_iter().collect()
    }

    /// Each class's moves, by class.
    pub fn class_moves(&self) -> &[Vec<ClassMove>] {
        &self.moves
    }

    /// The state with its S part replaced by the representative of the class it starts in;
    /// `None` when the S part is no initial S state.
    pub(crate) fn canonical_initial(&self, ts: &TransitionSystem, s: &StateSlice) -> Option<State> {
        let class = *self.init.get(self.key(ts, s).as_slice())?;
        let mut out = s.to_owned();
        self.write(&mut out, &self.reps[class as usize]);
        Some(out)
    }

    /// Whether a class move's `params` bind the cone action `act` as it is: the extended
    /// sub-lifecycle kept its params and did not fold it.
    fn in_cone_params(&self, ts: &TransitionSystem, act: ActId, params: &[u8]) -> bool {
        !self.variants.contains_key(&act) && ts.actions[act.index()].params.len() == params.len()
    }

    /// Whether cone action `a2` realizes the extended sub-lifecycle's step of `act`.
    fn stands_for(&self, act: ActId, a2: ActId) -> bool {
        a2 == act || self.variants.get(&act).is_some_and(|v| v.contains(&a2))
    }

    /// The extended sub-lifecycle of this reduction of `ts`, the cone, built once, to read
    /// its silent steps from cone states (`SilentSteps::from`).
    #[cfg(test)]
    pub(crate) fn silent_steps(&self, ts: &TransitionSystem) -> SilentSteps {
        SilentSteps {
            ext: Extended::rebuild(ts, self),
        }
    }
}

/// The extended sub-lifecycle of a reduction, for reading its silent steps in the cone.
#[cfg(test)]
pub(crate) struct SilentSteps {
    ext: Extended,
}

/// A silent step of the extended sub-lifecycle, from the state a cone state projects to
/// (`Reduction::key`: its S part, raw inputs, and bits), read back in the cone.
#[cfg(test)]
pub(crate) struct SilentStep {
    /// Each cone action the step stands for (its own, and the variants merged into it), with
    /// the params the step binds; a T param a fold dropped or binds freely is `None`.
    pub(crate) acts: Vec<(ActId, Vec<Option<u8>>)>,
    /// Whether the step reads a bit in place of some of its action's guards on T.
    pub(crate) folded: bool,
    /// The slots of the key each bit the step reads is read at.
    pub(crate) bit_slots: Vec<u8>,
    /// The cone state with its S part replaced by that of the step's successor.
    pub(crate) next: State,
}

#[cfg(test)]
impl SilentSteps {
    /// The silent steps of the extended sub-lifecycle from `s`'s projection, a state of
    /// `ts`, the cone `r` reduces.
    pub(crate) fn from(
        &self,
        r: &Reduction,
        ts: &TransitionSystem,
        s: &StateSlice,
    ) -> Vec<SilentStep> {
        let ext = &self.ext;
        let x = State(r.key(ts, s).into());
        let mut out = Vec::new();
        for (a, p, post) in ext.system.plain_moves(&x) {
            if ext.rise[a.index()] {
                continue;
            }
            let first = ext.acts[a.index()].expect("a silent step is a cone action's");
            let variants = ext.variants.get(&first).cloned();
            let folded = variants.is_some();
            let acts = variants
                .unwrap_or_else(|| vec![first])
                .into_iter()
                .map(|v| {
                    let n = ts.actions[v.index()].params.len();
                    let local = |i: usize| match &ext.params[v.index()] {
                        None => Some(i),
                        Some(index) => index[i].map(usize::from),
                    };
                    // A T param a fold binds freely reads no row the step names: the bit
                    // holds for some binding of it, which the cone's step picks.
                    let free = |i: usize| {
                        (ext.bits.iter().flatten()).any(|f| {
                            f.act == v
                                && f.key != FoldKey::Param(id8(i))
                                && f.t_params.iter().any(|(t, _)| usize::from(*t) == i)
                        })
                    };
                    let kept = (0..n)
                        .map(|i| local(i).filter(|_| !free(i)).map(|j| p[j]))
                        .collect();
                    (v, kept)
                })
                .collect();
            // A linked fold pushes its row's param past the action's kept ones, in the order
            // of the folds.
            let folds: Vec<&Fold> = ext
                .bits
                .iter()
                .flatten()
                .filter(|f| f.act == first)
                .collect();
            let linked = folds
                .iter()
                .filter(|f| matches!(f.key, FoldKey::Linked { .. }))
                .count();
            let mut pushed = p.len() - linked;
            let bit_slots = folds
                .iter()
                .map(|f| match f.key {
                    FoldKey::Param(key) => {
                        let local = ext.params[first.index()]
                            .as_ref()
                            .map_or(Some(key), |m| m[usize::from(key)])
                            .expect("a fold's key is kept");
                        p[usize::from(local)]
                    }
                    FoldKey::Linked { .. } => {
                        pushed += 1;
                        p[pushed - 1]
                    }
                })
                .collect();
            let mut next = s.to_owned();
            r.write(&mut next, &post.0);
            out.push(SilentStep {
                acts,
                folded,
                bit_slots,
                next,
            });
        }
        out
    }

    /// Whether the extended sub-lifecycle matches the cone's step `s → next` by the T action
    /// `act` through the stages of its change of the input bytes (Lemma 6 of
    /// docs/theory/cones.md): when the raw inputs change, a rise of `act` from `s`'s
    /// projection to the state with `next`'s raw inputs and `s`'s bits, then one flip per
    /// bit slot that changes, in `Reduction::stages` order.
    pub(crate) fn rises_through(
        &self,
        r: &Reduction,
        ts: &TransitionSystem,
        act: ActId,
        s: &StateSlice,
        next: &StateSlice,
    ) -> bool {
        let ext = &self.ext;
        let before = r.key(ts, s);
        let after = r.key(ts, next);
        let bits = r.input_bytes(ts, s).len()
            - (r.spans.iter().filter(|(_, _, in_s)| !in_s))
                .map(|(_, w, _)| w)
                .sum::<usize>();
        let head = after.len() - bits;
        let mut cur = after[..head].to_vec();
        cur.extend_from_slice(&before[head..]);
        let steps = |from: &[u8], to: &[u8], rise: &dyn Fn(Option<ActId>) -> bool| {
            ext.system
                .plain_moves(&State(from.into()))
                .into_iter()
                .any(|(a, _, post)| {
                    ext.rise[a.index()] && rise(ext.acts[a.index()]) && *post.0 == *to
                })
        };
        if cur != before && !steps(&before, &cur, &|a| a == Some(act)) {
            return false;
        }
        for k in head..after.len() {
            if cur[k] != after[k] {
                let mut flipped = cur.clone();
                flipped[k] = after[k];
                if !steps(&cur, &flipped, &|a| a.is_none()) {
                    return false;
                }
                cur = flipped;
            }
        }
        true
    }
}

/// A cell of the parameter matrix of Lemma 6 of docs/theory/cones.md, read off the cone: the
/// kind of the action (`folded`, `unfolded`, `rise` for a T action that writes a raw input,
/// `bit` for one that writes none but writes a var a bit reads, `steady` for the rest, which
/// `Reduction::is_steady` names), the side of the param's
/// entity (`S`, `input`, `stub`, `dropped`), the param's role in the cone (`New`,
/// `Existing`, `Parent`, `Earlier`, `Triggered`, or `node row` for the row a node fold
/// adds), and whether it keys a fold's bit.
#[cfg(test)]
pub(crate) type ParamCell = (&'static str, &'static str, &'static str, bool);

#[cfg(test)]
impl Reduction {
    /// The cells of the parameter matrix that the actions `stepped` of the cone `ts` this
    /// reduces fill, each action's params by the cone's roles.
    pub(crate) fn param_cells(
        &self,
        ts: &TransitionSystem,
        stepped: &BTreeSet<ActId>,
    ) -> BTreeSet<ParamCell> {
        use super::types::{ParamRole, VarKind};
        use fold::FoldKey;
        let side =
            |e: EntId| {
                let exists = ts.entity(e).exists;
                if self.vars.contains(&exists) {
                    "S"
                } else if self.inputs.contains(&exists) {
                    "input"
                } else if self.all.iter().any(
                    |v| matches!(ts.var(*v).kind, VarKind::Owner { parent, .. } if parent == e),
                ) {
                    "stub"
                } else {
                    "dropped"
                }
            };
        let mut out = BTreeSet::new();
        for (i, a) in ts.actions.iter().enumerate() {
            let id = ActId::at(i);
            if !stepped.contains(&id) {
                continue;
            }
            let folds: Vec<&Fold> = self.bits.iter().flatten().filter(|f| f.act == id).collect();
            let kind = if self.s_actions.contains(&id) {
                if folds.is_empty() {
                    "unfolded"
                } else {
                    "folded"
                }
            } else if ts.action_writes(a).iter().any(|v| self.inputs.contains(v)) {
                "rise"
            } else if !self.is_steady(id) {
                "bit"
            } else {
                "steady"
            };
            for (p, param) in a.params.iter().enumerate() {
                let role = match param.role {
                    ParamRole::New => "New",
                    ParamRole::Existing => "Existing",
                    ParamRole::Parent { .. } => "Parent",
                    ParamRole::Earlier { .. } => "Earlier",
                    ParamRole::Triggered => "Triggered",
                };
                let key = folds.iter().any(|f| f.key == FoldKey::Param(id8(p)));
                out.insert((kind, side(param.entity), role, key));
            }
            for f in &folds {
                if let FoldKey::Linked { entity, .. } = f.key {
                    out.insert((kind, side(entity), "node row", true));
                }
            }
        }
        out
    }
}

impl TransitionSystem {
    pub fn reduction(&self) -> Option<&Reduction> {
        self.reduction.as_deref()
    }

    /// This cone system with its S side reduced, when it has one, its S side fits under
    /// `caps`, and the tables TLC would get fit under `TLA_CELL_BUDGET`; otherwise unchanged.
    /// `seeds` are what each target that shares the cone reads and keeps.
    pub fn reduced(&self, seeds: &[Seed], caps: Caps) -> TransitionSystem {
        self.reduced_in(seeds, caps, &QuotientCache::new()).0
    }

    /// `reduced`, with the quotients `cache` holds; the flag says whether no cap and no limit
    /// stopped a run of the reduction, nested ones included.
    pub(super) fn reduced_in(
        &self,
        seeds: &[Seed],
        caps: Caps,
        cache: &QuotientCache,
    ) -> (TransitionSystem, bool) {
        self.reduced_noting(seeds, caps, cache, &mut false)
    }

    /// `reduced_in`, which sets `over_cells` when a reduction it built, nested ones included,
    /// has more cells than `TLA_CELL_BUDGET`. While none has, it gives the same under
    /// `Caps::cell_budget` as without it.
    fn reduced_noting(
        &self,
        seeds: &[Seed],
        caps: Caps,
        cache: &QuotientCache,
        over_cells: &mut bool,
    ) -> (TransitionSystem, bool) {
        if split_stats() {
            self.report_mutual_split(seeds);
        }
        let mut clean = true;
        let out = match self.reduced_with(seeds, caps, true, cache, &mut clean, over_cells) {
            Ok(out) => out,
            Err(Unreduced::OverBudgetWithInputs) => self
                .reduced_with(seeds, caps, false, cache, &mut clean, over_cells)
                .unwrap_or_else(|why| self.unreduced(&why, caps)),
            Err(why) => self.unreduced(&why, caps),
        };
        (out, clean)
    }

    /// The work budget the symbolic engine stopped at on this cone's S, when the cone is left
    /// unreduced for it (`ComponentRun::after_engine`).
    pub fn s_over_work(&self) -> Option<u128> {
        self.s_over_work.0
    }

    /// This cone unreduced for `why`, with the work budget the engine stopped at on S noted
    /// for a run that stops (`WorkStop`).
    fn unreduced(&self, why: &Unreduced, caps: Caps) -> TransitionSystem {
        let mut out = self.clone();
        if matches!(why, Unreduced::OverWork) {
            out.s_over_work.0 = Some(super::symbolic::s_work_of(caps));
        }
        out
    }

    /// `RDRA_ISH_SPLIT_STATS`: one stderr line per cone whose reduction leaves out an S that
    /// reads T vars that are not monotone (#682): how small T would be if those reads were
    /// checked against a havoc of T, and which vars they are.
    fn report_mutual_split(&self, seeds: &[Seed]) {
        let Some(m) = self.mutual_split(seeds) else {
            return;
        };
        let back: Vec<String> = m.back.iter().map(|v| self.qualified_name(*v)).collect();
        eprintln!(
            "split-stats: cone of {} vars: T {} -> {} with S read against a havoc of T; back-reads: {}",
            self.vars.len(),
            m.t_reduced,
            m.t.len(),
            back.join(", ")
        );
    }

    /// A var's name with its entity: `var_name`, prefixed for a column.
    pub(in crate::lifecycle) fn qualified_name(&self, v: VarId) -> String {
        match &self.var(v).kind {
            VarKind::Column { entity, column, .. } => {
                format!("{}.{column}", self.entity(*entity).id)
            }
            _ => self.var_name(v),
        }
    }

    /// One attempt at `reduced`, with or without the inputs of S. `clean` turns false when a
    /// cap or a limit stopped a run of the quotient, and `over_cells` true as in
    /// `reduced_noting`.
    fn reduced_with(
        &self,
        seeds: &[Seed],
        caps: Caps,
        inputs: bool,
        cache: &QuotientCache,
        clean: &mut bool,
        over_cells: &mut bool,
    ) -> Result<TransitionSystem, Unreduced> {
        let split = self.split_with(seeds, inputs);
        // Lemma 5: the split is checked against the actions' reads and writes before anything
        // uses it. A split that fails is a tool bug; a debug or `shadow` build stops here
        // unless a test planted the fault (`dropped`).
        if let Some(fault) = self.split_faults(seeds, &split).first() {
            crate::shadow_assert!(
                dropped("split_sides") || dropped("acyclic_cycles"),
                "shadow: split_with: {fault}"
            );
            eprintln!(
                "warning: the split of a cone failed its check ({fault}); deciding the cone unreduced (a tool bug)"
            );
            return Err(Unreduced::Untrusted);
        }
        // Every S var observed by T makes the quotient the identity, whatever the inputs do.
        if split.s.is_empty() || split.s.is_subset(&split.obs) {
            return Err(Unreduced::Nothing);
        }
        let ext = Extended::of(self, &split);
        let stub_params = ext.stubs.shape;
        // Claim A8: a param on a stub that needs a present row never binds, so its action
        // never runs in the extended sub-lifecycle though it runs in the cone. No quotient is
        // run or cached for such a sub-lifecycle; a debug or `shadow` build stops here unless
        // a test planted the fault (`dropped`).
        if let Some(fault) = &ext.stubs.fault {
            crate::shadow_assert!(
                dropped("bind_stub_params") || dropped("unfold_dropped_keys"),
                "shadow: Extended::build: {fault}"
            );
            eprintln!(
                "warning: the extended sub-lifecycle of a cone failed its stub check ({fault}); deciding the cone unreduced (a tool bug)"
            );
            return Err(Unreduced::Untrusted);
        }
        // Lemma 6's syntactic hypotheses (`lemma6hyp.rs`): what `X` keeps, folds and starts
        // from, read afresh from the actions. A fault is a tool bug; a debug or `shadow` build
        // stops here unless a test planted it (`dropped`).
        if let Some(fault) = self.lemma6_faults(&split, &ext).0.first() {
            crate::shadow_assert!(dropped("bit_starts"), "shadow: lemma6_faults: {fault}");
            eprintln!(
                "warning: the extended sub-lifecycle of a cone failed its check of Lemma 6's hypotheses ({fault}); deciding the cone unreduced (a tool bug)"
            );
            return Err(Unreduced::Untrusted);
        }
        // Lemma 6's step (a) (`exact.rs`): each small `Param` fold's bit against the bit its
        // conditions define, at every point of its read projection. A fault is a tool bug; a
        // debug or `shadow` build stops here unless a test planted it (`dropped`).
        // The plant `fold_presence` drops the presence rule of every `T` param.
        let planted = dropped("fold_presence");
        let bit = |f: &Fold, s: &StateSlice, c: u8| match planted {
            true => Fold {
                t_params: f.t_params.iter().map(|(p, _)| (*p, false)).collect(),
                ..f.clone()
            }
            .holds_fast(self, s, c),
            false => f.holds_fast(self, s, c),
        };
        let (exact_faults, exact_seen) = self.exact_faults(&split, &ext, &bit);
        if let Some(fault) = exact_faults.first() {
            crate::shadow_assert!(dropped("fold_presence"), "shadow: exact_faults: {fault}");
            eprintln!(
                "warning: a fold's bit failed its check of Lemma 6's step (a) ({fault}); deciding the cone unreduced (a tool bug)"
            );
            return Err(Unreduced::Untrusted);
        }
        // Past the budget, the split without inputs is worth a try when this one had any.
        let over_budget = || match split.inputs.is_empty() && split.folds.is_empty() {
            true => Unreduced::Nothing,
            false => Unreduced::OverBudgetWithInputs,
        };
        let (quotient, quotient_clean) = Quotient::of(&ext, self, caps, cache, over_cells);
        *clean &= quotient_clean;
        let Quotient { classes, moves } = match quotient {
            Ok(quotient) => quotient,
            Err(NoQuotient::Nothing) => return Err(Unreduced::Nothing),
            Err(NoQuotient::OverWork) => return Err(Unreduced::OverWork),
            Err(NoQuotient::TooLarge) => return Err(over_budget()),
            Err(NoQuotient::Untrusted) => return Err(Unreduced::Untrusted),
        };
        let n = classes.states;
        let (reps, class_of, init) = (
            classes.reps.clone(),
            classes.class_of.clone(),
            classes.init.clone(),
        );
        let (rises, inner, loops, divergence) = (
            rises::Rises::of(&classes.rises, classes.reps.len()),
            classes.inner.clone(),
            classes.loops.clone(),
            classes.divergence,
        );
        let all: Vec<VarId> = split.s.union(&split.inputs).copied().collect();
        let spans: Vec<(usize, usize, bool)> = all
            .iter()
            .map(|&v| {
                let width = self.slots_of(&self.var(v).kind);
                (self.offset(v), width, split.s.contains(&v))
            })
            .collect();
        let width: usize = spans.iter().map(|(_, w, _)| w).sum();
        // After S and the raw inputs come the stubs, then the bit vars, whose values a
        // state's `key` computes.
        let first = &ext.system.initial_states()[0].0;
        let bits_width: usize = ext
            .bits
            .iter()
            .map(|group| self.slots(group[0].key_entity(self)))
            .sum();
        let tail = first[width..first.len() - bits_width].into();
        // `Lemma6Staged`: the engines' stages split the input bytes where the rises of the
        // extended sub-lifecycle do.
        let raw = raw_width(&spans);
        if let Some(fault) = hypotheses::layout_faults(&ext, raw, raw + bits_width).first() {
            crate::shadow_assert!(false, "shadow: Reduction::stages: {fault}");
            eprintln!(
                "warning: the input bytes of a reduced cone failed their check ({fault}); deciding the cone unreduced (a tool bug)"
            );
            #[cfg(test)]
            hypotheses::tests::count(|c| c.faults[fault.hypothesis as usize] += 1);
            return Err(Unreduced::Untrusted);
        }
        let mut skip = vec![false; self.actions.len()];
        for a in &split.s_actions {
            skip[a.index()] = true;
        }
        let s_entity = self
            .entities
            .iter()
            .map(|e| split.s.contains(&e.exists))
            .collect();
        let mut input_reads: VarSet = split.inputs.iter().copied().collect();
        for fold in ext.bits.iter().flatten() {
            input_reads.extend(fold.reads(self));
        }
        let steady = self
            .actions
            .iter()
            .map(|a| self.action_writes(a).is_disjoint(&input_reads))
            .collect();
        let digest = ext.digest();
        let reduction = Reduction {
            vars: split.s.iter().copied().collect(),
            inputs: split.inputs.iter().copied().collect(),
            all,
            runs: Runs::of(&spans),
            spans,
            rises,
            bits: ext.bits,
            variants: ext.variants,
            tail,
            s_actions: split.s_actions.clone(),
            skip,
            steady,
            s_entity,
            obs: split.obs.clone(),
            reps,
            class_of,
            init,
            moves,
            inner,
            states: n,
            loops,
            divergence,
            up_to_h: classes.up_to_h,
            digest,
            basis: basis::Kept::of(classes.basis.as_ref()),
        };
        if reduction.tla_cells() > TLA_CELL_BUDGET {
            *over_cells = true;
            if caps.cell_budget {
                return Err(over_budget());
            }
        }
        if std::env::var_os("RDRA_ISH_REDUCTION_SHAPE_STATS").is_some() {
            let chain = std::iter::successors(Some(&reduction), |r| r.inner.as_deref());
            let (depth, up_to_h) = chain.fold((0, false), |(d, h), r| (d + 1, h || r.up_to_h));
            eprintln!(
                "reduction-shape: depth={depth} up_to_h={up_to_h} {stub_params} {exact_seen}"
            );
        }
        let mut out = self.clone();
        out.reduction = Some(Arc::new(reduction));
        out.drop_unreadable_checks(&split);
        Ok(out)
    }

    /// The extended sub-lifecycle `reduced_with` builds for `seeds`, with or without the
    /// inputs of S, and its check (claim A8): `None` when that attempt builds none, else the
    /// params on a stub `bind_stub_params` bound to any slot, and the check's fault.
    #[cfg(test)]
    pub(crate) fn stub_check(
        &self,
        seeds: &[Seed],
        inputs: bool,
    ) -> Option<(usize, Option<String>)> {
        let split = self.split_with(seeds, inputs);
        if split.s.is_empty() || split.s.is_subset(&split.obs) {
            return None;
        }
        let ext = Extended::of(self, &split);
        let fault = ext.stubs.fault.as_ref().map(ToString::to_string);
        Some((ext.stubs.rebound, fault))
    }

    /// The check of Lemma 6's hypotheses (`lemma6hyp.rs`) on the extended sub-lifecycle
    /// `reduced_with` builds for `seeds`, with or without the inputs of S: `None` when that
    /// attempt builds none or its stub check fails, else what the check read and its faults.
    #[cfg(test)]
    pub(in crate::lifecycle) fn lemma6_check(
        &self,
        seeds: &[Seed],
        inputs: bool,
    ) -> Option<(lemma6hyp::Seen, Vec<String>)> {
        let split = self.split_with(seeds, inputs);
        if split.s.is_empty() || split.s.is_subset(&split.obs) {
            return None;
        }
        let ext = Extended::of(self, &split);
        if ext.stubs.fault.is_some() {
            return None;
        }
        let (faults, seen) = self.lemma6_faults(&split, &ext);
        Some((seen, faults.iter().map(ToString::to_string).collect()))
    }

    /// The check of Lemma 6's step (a) (`exact.rs`) on the extended sub-lifecycle
    /// `reduced_with` builds for `seeds`, with or without the inputs of S, on `holds_fast`:
    /// `None` when that attempt builds none or its stub check fails, else what the check read
    /// and its faults.
    #[cfg(test)]
    pub(in crate::lifecycle) fn exact_check(
        &self,
        seeds: &[Seed],
        inputs: bool,
    ) -> Option<(exact::Seen, Vec<String>)> {
        let split = self.split_with(seeds, inputs);
        if split.s.is_empty() || split.s.is_subset(&split.obs) {
            return None;
        }
        let ext = Extended::of(self, &split);
        if ext.stubs.fault.is_some() {
            return None;
        }
        let bit = |f: &Fold, s: &StateSlice, c: u8| f.holds_fast(self, s, c);
        let (faults, seen) = self.exact_faults(&split, &ext, &bit);
        Some((seen, faults.iter().map(ToString::to_string).collect()))
    }

    /// Drops the checks the reduced cone cannot evaluate: an invariant or after-assert that
    /// reads S outside `obs`, an after-assert on an S action, and a property whose fairness
    /// names an S action. Each has a cone of its own that decides it.
    fn drop_unreadable_checks(&mut self, split: &Split) {
        let readable: VarSet = split.t.union(&split.obs).copied().collect();
        let reads_ok = |ts: &TransitionSystem, binders: &[EntId], preds: &[&Pred]| {
            ts.check_reads(binders, preds.iter().copied())
                .is_subset(&readable)
        };
        let invariants = std::mem::take(&mut self.invariants);
        self.invariants = invariants
            .into_iter()
            .filter(|inv| reads_ok(self, &inv.binders, &[&inv.body]))
            .collect();
        let after = std::mem::take(&mut self.after);
        self.after = after
            .into_iter()
            .filter(|a| {
                a.steps.iter().all(|step| {
                    split.t_actions.contains(&step.act)
                        && reads_ok(self, &step.binders, &[&step.post])
                })
            })
            .collect();
        // A reduction keeps stuttering equivalence, which says nothing of `AG EF`, so a reduced
        // system decides no `can_reach` (`explore_targets_with` reduces no cone of one).
        self.reach.clear();
        let properties = std::mem::take(&mut self.properties);
        self.properties = properties
            .into_iter()
            .filter(|p| {
                self.property_reads(p).is_subset(&readable)
                    && self
                        .actions
                        .iter()
                        .enumerate()
                        .all(|(i, a)| !p.is_fair(a) || split.t_actions.contains(&ActId::at(i)))
            })
            .collect();
    }

    /// The cone as a system, reduced under `caps` by what its targets read and keep: the
    /// seeds and keeps of every target that shares the cone, united. With `RDRA_ISH_NO_REDUCE`
    /// set the cone stays unreduced, for the differential test `scripts/reduction-diff.py`,
    /// which runs `verify` both ways and compares the verdicts.
    pub fn reduced_cone(
        &self,
        cone: &Cone,
        seeds: impl IntoIterator<Item = Seed>,
        caps: Caps,
    ) -> TransitionSystem {
        self.reduced_cone_in(cone, seeds, caps, &QuotientCache::new())
    }

    /// `reduced_cone`, sharing quotients through `cache` with the other cones reduced in it.
    /// The cone's choices are cut to value classes first where `caps` ask for it
    /// (`Caps::class_cut`), so that the reduction runs the cut sub-lifecycle.
    pub fn reduced_cone_in(
        &self,
        cone: &Cone,
        seeds: impl IntoIterator<Item = Seed>,
        caps: Caps,
        cache: &QuotientCache,
    ) -> TransitionSystem {
        let (sys, local) = self.cone_system(cone, seeds);
        let sys = sys.cut_to_classes(caps.class_cut).0;
        if std::env::var_os("RDRA_ISH_NO_REDUCE").is_some() {
            return sys;
        }
        sys.reduced_in(&local, caps, cache).0
    }

    /// The cone as a system, and the seeds in its ids.
    pub(super) fn cone_system(
        &self,
        cone: &Cone,
        seeds: impl IntoIterator<Item = Seed>,
    ) -> (TransitionSystem, Vec<Seed>) {
        let sys = self.restrict_to(&cone.vars, &cone.keep);
        let local: Vec<Seed> = seeds
            .into_iter()
            .map(|(seed, keep)| {
                let seed_local: VarSet = seed
                    .iter()
                    .filter_map(|v| cone.vars.iter().position(|x| x == v))
                    .map(VarId::at)
                    .collect();
                let keep_local: BTreeSet<ActId> = sys
                    .action_ids()
                    .filter(|a| {
                        let source = sys.actions[a.index()].source;
                        keep.iter()
                            .any(|k| self.actions[k.index()].source == source)
                    })
                    .collect();
                (seed_local, keep_local)
            })
            .collect();
        (sys, local)
    }

    /// The moves of `s` without the reduction: the real step relation on a reduced state.
    pub(crate) fn plain_moves(&self, s: &StateSlice) -> Vec<Step> {
        let mut out = super::explore::Moves::default();
        self.moves_of_into(s, false, &mut s.to_owned(), None, &mut out);
        out.into_moves()
            .into_iter()
            .map(|m| (m.act, m.params, m.next))
            .collect()
    }

    /// The moves of `s`, with the reduction applied when the system has one and `reduced`: the
    /// S actions are left out, the class moves come last, and a T step that sets an input of
    /// S moves the representative to the class the inputs put it in. The class of `s` is
    /// looked up once, when a step or the class moves first need it, in buffers `out` keeps.
    /// The raw moves are taken from `cache` where it holds them (`each_raw_move`).
    pub(crate) fn moves_of_into(
        &self,
        s: &StateSlice,
        reduced: bool,
        scratch: &mut State,
        cache: Option<&mut super::explore::StepCache>,
        out: &mut super::explore::Moves,
    ) {
        let r = self.reduction().filter(|_| reduced);
        let mut buffers = std::mem::take(&mut out.reduced);
        let StepBuffers { key, before, after } = &mut buffers;
        let rises = r.filter(|r| r.rises());
        if let Some(r) = rises {
            r.input_bytes_into(self, s, before);
        }
        let mut class: Option<u32> = None;
        let class_of = |r: &Reduction, key: &mut Vec<u8>| {
            r.class_into(self, s, key)
                .expect("a reduced state holds a representative")
        };
        self.each_raw_move(
            s,
            |act| r.is_some_and(|r| r.skips(act)),
            scratch,
            cache,
            |act, params, next| {
                // A steady action's step leaves the inputs as they were, so the class too.
                crate::shadow_assert!(rises
                    .is_none_or(|r| !r.is_steady(act) || r.input_bytes(self, next) == *before));
                if let Some(r) = rises.filter(|r| !r.is_steady(act)) {
                    r.input_bytes_into(self, next, after);
                    if after != before {
                        let class = *class.get_or_insert_with(|| class_of(r, key));
                        let to = r.recanon(class, before, after).unwrap_or_else(|| {
                            panic!(
                                "a T step's rise is a rise of the extended sub-lifecycle: {} from class {class} inputs {before:?} to {after:?}, known {:?}",
                                self.actions[act.index()].name,
                                r.rises_from(class)
                            )
                        });
                        r.write(next, &r.reps[to as usize]);
                    }
                }
                out.push(act, params, next);
            },
        );
        if let Some(r) = r {
            #[cfg(feature = "shadow")]
            let from = out.len();
            let class = class.unwrap_or_else(|| class_of(r, key));
            // Each class move's successor is `s` with the S part of the class it enters,
            // written where `out` holds it.
            for (act, params, to) in &r.moves[class as usize] {
                r.write(out.push_mut(*act, params, s), &r.reps[*to as usize]);
            }
            #[cfg(feature = "shadow")]
            reference::check_class_moves(r, self, s, out, from);
        }
        out.reduced = buffers;
    }
}

/// Whether `RDRA_ISH_SPLIT_STATS` is set (`report_mutual_split`).
fn split_stats() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RDRA_ISH_SPLIT_STATS").is_some())
}
