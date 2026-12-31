//! The built system held to the semantic reference (`crate::semref`; claim I1 of
//! docs/theory/claims.md, points C20 and C28 of docs/design/certificate-plan.md).
//!
//! The reference reads the `SemanticModel` on its own and steps plain values; nothing here
//! reads the builder's tables. A native state is read through `Domain`'s documented encoding
//! (null first, then the declared values, an Int `k` as `k` or `k + 1` past a null) and the
//! names of its vars, never through the builder's maps. Three uses:
//!
//! - `probe_faults`, on every build at the whole scope whose model is in the subset: the
//!   initial states, and the steps from them and from up to `PROBE_STATES` of their
//!   successors (depth 2) while the moves compared stay under `PROBE_MOVES`, equal the
//!   reference's. The initial states are held to D4 by membership and count
//!   (`RefModel::admits_initial`, `RefModel::initial_count`), since owners that start at any
//!   parent slot multiply them, and a system of more than `PROBE_INITIAL`, or with a step of more
//!   than `PROBE_FORKS` choices, is not probed. A probe, not a certificate: a fault the
//!   probe does not reach within two steps passes it.
//! - `certify`, under `verify --certify`: the run of the whole system, and of every exact
//!   cone, of at most `CERTIFY_STATES` states, equals the reference's graph projected onto
//!   it: initial states, reachable states, labelled edges, the names of the rules and `after`
//!   assertions, and the violated set.
//! - `path_fault` and `violation_fault`, on every trace and lasso a run of a system that
//!   carries its reference prints: the first state is the reference's initial state, every
//!   step one the reference takes, and an invariant's last state breaks the reference's rule.
//!
//! A cone's state is a projection: a column the cone leaves out reads its base value, and an
//! entity it leaves out its initial rows. A cone's action reads only columns the cone holds
//! (the cone is closed, claim A1), so a reference step from a projected state, projected
//! again, is the cone's step.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use super::expr::{State, StateSlice};
use super::trace::ReplayError;
use super::types::{ActId, Action, Bounds, Domain, EntId, VarId, VarKind};
use super::{Caps, StateDiag, Target, TransitionSystem};
use crate::model::SemanticModel;
use crate::semref::{Ex, Explored, RState, RefModel, Row, Val};

/// The largest system `certify` compares: past it either side's run stops.
pub const CERTIFY_STATES: usize = 20_000;

/// The successors of the initial states whose steps the probe compares.
pub(crate) const PROBE_STATES: usize = 64;

/// The moves past which the probe expands no more successors of the initial states: two
/// `present` writes of a nullable Int at `--int-range-max 255` give 65,536 moves a state.
pub(crate) const PROBE_MOVES: usize = 4_096;

/// The initial states past which the probe compares nothing. Owners that start at any parent
/// slot multiply them (`n_Parent ^ n_Child` per key), and a run whose cones leave the owners
/// out never lists them, so the probe would cost what the run does not.
pub(crate) const PROBE_INITIAL: usize = 1_024;

/// The combinations of values a step's effects choose from past which the probe compares nothing.
/// The proof builds the system at `--int-range-max 255`, where three columns the caller picks
/// give 16,777,216 successors, and both sides would list them all. At Int `0..5` seven number
/// columns stay below it.
pub(crate) const PROBE_FORKS: usize = 1 << 20;

/// What a build read of its model into the reference, which a cone restricted from the built
/// system keeps. It is derived from the model, not part of the system: two systems are equal
/// whatever their references.
#[derive(Clone)]
pub(crate) struct Reference(Arc<RefModel>);

impl PartialEq for Reference {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Reference {}

impl std::fmt::Debug for Reference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reference")
    }
}

impl Reference {
    /// The reference of `model` at `bounds`; `Err` names the first construct outside the
    /// subset.
    pub(crate) fn read(model: &SemanticModel, bounds: &Bounds) -> Result<Reference, String> {
        let slots = |id: &str| usize::from(bounds.of(id).get());
        RefModel::read(model, slots, i64::from(bounds.int_max)).map(|r| Reference(Arc::new(r)))
    }

    pub(crate) fn model(&self) -> &RefModel {
        &self.0
    }
}

/// The value `domain` stores as byte `v`, read as `Domain` documents its encoding; `None` for
/// a byte past the domain.
fn decode(domain: &Domain, v: u8) -> Option<Val> {
    let null = usize::from(domain.has_null());
    if null == 1 && v == 0 {
        return Some(Val::Null);
    }
    let i = usize::from(v).checked_sub(null)?;
    Some(match domain {
        Domain::Enum(names) | Domain::NullableEnum(names) => Val::Enum(names.get(i)?.clone()),
        Domain::Bool | Domain::NullableBool if i < 2 => Val::Bool(i == 1),
        Domain::Nullable if i == 0 => Val::Present,
        Domain::Int(ints) | Domain::NullableInt(ints) => Val::Int(ints.iter().nth(i)?),
        _ => return None,
    })
}

/// What a system holds of one reference entity.
struct Held {
    id: EntId,
    cols: Vec<Option<VarId>>,
    owners: Vec<Option<VarId>>,
    /// Per split use case (`RefModel::splits`), the entity's run mark (D10), when it has one.
    runs: Vec<Option<VarId>>,
}

/// The parent slot an owner's byte `v` names, read as `Domain::Instance` documents its
/// encoding (`None`, unlinked, first under `.optional()`); `Err` for a byte past the parent's
/// slots.
fn decode_owner(domain: &Domain, slots: usize, v: u8) -> Result<Option<usize>, ()> {
    let Domain::Instance { optional, .. } = domain else {
        return Err(());
    };
    match (optional, usize::from(v)) {
        (true, 0) => Ok(None),
        (true, i) if i <= slots => Ok(Some(i - 1)),
        (false, i) if i < slots => Ok(Some(i)),
        _ => Err(()),
    }
}

/// Reads a system's states in the reference's terms.
pub(crate) struct Decoder<'a> {
    ts: &'a TransitionSystem,
    r: &'a RefModel,
    /// Per reference entity: the system's entity, per column its var, and per key its owner;
    /// `None` for an entity the system leaves out.
    map: Vec<Option<Held>>,
    /// The system is a cone: a reference state is projected onto it.
    cone: bool,
}

impl<'a> Decoder<'a> {
    /// The decoder of `ts`, the whole system (`cone` false) or a cone of it. `Err` says why
    /// `ts` does not have the reference's shape: an entity or slot count it lacks (an entity
    /// only on the whole system), or a var that is no existence or column.
    pub(crate) fn new(
        ts: &'a TransitionSystem,
        r: &'a RefModel,
        cone: bool,
    ) -> Result<Self, String> {
        let mut map = Vec::new();
        for e in &r.ents {
            let Some(id) = ts.entity_ids().find(|x| ts.entity(*x).id == e.name) else {
                if cone {
                    map.push(None);
                    continue;
                }
                return Err(format!("the system has no entity {}", e.name));
            };
            if ts.slots(id) != e.slots {
                return Err(format!(
                    "{}: {} slots in the system, {} in the reference",
                    e.name,
                    ts.slots(id),
                    e.slots
                ));
            }
            let cols = (e.cols.iter())
                .map(|c| {
                    ts.var_ids().find(|v| {
                        matches!(&ts.var(*v).kind,
                            VarKind::Column { entity, column, .. } if *entity == id && *column == c.name)
                    })
                })
                .collect();
            let owners = (e.keys.iter())
                .map(|k| {
                    ts.var_ids().find(|v| {
                        matches!(&ts.var(*v).kind,
                            VarKind::Owner { child, fk, .. } if *child == id && fk.index() == k.fk)
                    })
                })
                .collect();
            let runs = (r.splits.iter())
                .map(|uc| {
                    ts.var_ids().find(|v| {
                        matches!(&ts.var(*v).kind,
                            VarKind::Run { entity, usecase } if *entity == id && usecase == uc)
                    })
                })
                .collect();
            map.push(Some(Held {
                id,
                cols,
                owners,
                runs,
            }));
        }
        let kept = map.iter().flatten().count();
        if ts.entity_ids().count() != kept {
            return Err("the system has entities the model does not".into());
        }
        for v in ts.var_ids() {
            if !matches!(
                ts.var(v).kind,
                VarKind::Exists(_)
                    | VarKind::Column { .. }
                    | VarKind::Owner { .. }
                    | VarKind::Run { .. }
            ) {
                return Err(format!("the system has the variable {}", ts.var_name(v)));
            }
        }
        Ok(Decoder { ts, r, map, cone })
    }

    /// `s` in the reference's terms. A column or owner the system has no var for holds its
    /// base value, an entity it leaves out `RefModel::left_out_rows`. `Err` names a byte past its var's domain.
    pub(crate) fn state(&self, s: &StateSlice) -> Result<RState, String> {
        let ts = self.ts;
        let mut out = Vec::with_capacity(self.r.ents.len());
        for (e, (decl, at)) in self.r.ents.iter().zip(&self.map).enumerate() {
            let Some(Held {
                id,
                cols,
                owners,
                runs,
            }) = at
            else {
                out.push(self.r.left_out_rows(e));
                continue;
            };
            let mut rows = Vec::with_capacity(decl.slots);
            for k in 0..decl.slots {
                let ex = match s.get(ts, ts.entity(*id).exists, k).0 {
                    0 => Ex::Absent,
                    1 => Ex::Present,
                    2 => Ex::Deleted,
                    v => return Err(format!("{}#{} has existence {v}", decl.name, k + 1)),
                };
                let mut vals = Vec::with_capacity(decl.cols.len());
                for (c, var) in decl.cols.iter().zip(cols) {
                    vals.push(match var {
                        Some(v) => {
                            let byte = s.get(ts, *v, k).0;
                            decode(&ts.var(*v).domain, byte).ok_or_else(|| {
                                format!("{}#{}.{} holds byte {byte}", decl.name, k + 1, c.name)
                            })?
                        }
                        None => c.base.clone(),
                    });
                }
                let mut own = Vec::with_capacity(decl.keys.len());
                for (key, var) in decl.keys.iter().zip(owners) {
                    own.push(match var {
                        Some(v) => {
                            let byte = s.get(ts, *v, k).0;
                            let slots = self.r.ents[key.parent].slots;
                            decode_owner(&ts.var(*v).domain, slots, byte).map_err(|()| {
                                format!("{}#{}'s owner holds byte {byte}", decl.name, k + 1)
                            })?
                        }
                        None => key.base(),
                    });
                }
                // A mark's domain is `none`, `1`, .., so its byte is the step it records.
                let marks = (runs.iter())
                    .map(|var| var.map_or(0, |v| s.get(ts, v, k).0))
                    .collect();
                rows.push(Row {
                    ex,
                    vals,
                    owners: own,
                    runs: marks,
                });
            }
            out.push(rows);
        }
        Ok(out)
    }

    /// Whether the system holds owner `k` of reference entity `e`.
    pub(crate) fn holds_owner(&self, e: usize, k: usize) -> bool {
        self.map[e].as_ref().is_some_and(|h| h.owners[k].is_some())
    }

    /// A reference state projected onto a cone: what `state` reads of the cone's state that
    /// holds it. The identity on the whole system.
    pub(crate) fn project(&self, mut s: RState) -> RState {
        if !self.cone {
            return s;
        }
        for (e, ((decl, at), rows)) in self.r.ents.iter().zip(&self.map).zip(&mut s).enumerate() {
            match at {
                None => *rows = self.r.left_out_rows(e),
                Some(held) => {
                    for row in rows.iter_mut() {
                        for ((c, var), v) in decl.cols.iter().zip(&held.cols).zip(&mut row.vals) {
                            if var.is_none() {
                                *v = c.base.clone();
                            }
                        }
                        for ((k, var), o) in decl.keys.iter().zip(&held.owners).zip(&mut row.owners)
                        {
                            if var.is_none() {
                                *o = k.base();
                            }
                        }
                        for (var, mark) in held.runs.iter().zip(&mut row.runs) {
                            if var.is_none() {
                                *mark = 0;
                            }
                        }
                    }
                }
            }
        }
        s
    }
}

/// The names of the builder faults a test plants for the reference to catch
/// (`Builder::plant_reference_fault`).
pub(crate) const PLANTS: [&str; 11] = [
    "semref_initial",
    "semref_guard",
    "semref_rule",
    "semref_rule_true",
    "semref_rule_name",
    "semref_owner_start",
    "semref_owner_assign",
    "semref_owner_guard",
    "semref_restrict",
    "semref_count",
    "semref_quant_link",
];

/// `why`, after a debug or `shadow` build has panicked on it with `shadow:` unless one of
/// `PLANTS` is planted.
fn shown(check: &str, why: String) -> String {
    let planted = PLANTS.iter().any(|p| crate::lifecycle::planted::dropped(p));
    if cfg!(any(debug_assertions, feature = "shadow")) && !planted {
        panic!("shadow: refcheck::{check}: {why}");
    }
    why
}

/// `xs` joined, or `none`.
fn shown_or_none(xs: Vec<String>) -> String {
    match xs.is_empty() {
        true => "none".into(),
        false => xs.join(" | "),
    }
}

/// Up to three members of `a` not in `b`, shown.
fn missing<T: Ord>(a: &BTreeSet<T>, b: &BTreeSet<T>, show: impl Fn(&T) -> String) -> String {
    let xs: Vec<String> = a.difference(b).take(3).map(show).collect();
    match xs.is_empty() {
        true => "none".into(),
        false => xs.join(" | "),
    }
}

/// What a comparison of a system with the reference found.
#[derive(Debug)]
pub enum Certified {
    /// Outside what the comparison covers: the reason.
    Skipped(String),
    Compared {
        states: usize,
        edges: usize,
        rules: usize,
        violated: usize,
    },
    /// Each difference, shown.
    Differs(Vec<String>),
}

/// The reference's graph projected onto a system: the states, the edges of the system's
/// actions, and the rules it holds that some state breaks. A projected state's id is its
/// index in `states`.
struct Want {
    states: Vec<RState>,
    ids: HashMap<RState, usize>,
    initial: BTreeSet<usize>,
    /// The use cases the edges name, by id (`Explored::acts`).
    acts: Vec<String>,
    edges: BTreeSet<(usize, usize, usize)>,
    violated: BTreeSet<String>,
}

impl Want {
    fn of(dec: &Decoder, x: &Explored, ts: &TransitionSystem) -> Want {
        let acts: BTreeSet<&str> = ts.actions().iter().map(|a| a.name.as_str()).collect();
        let rules: BTreeSet<&str> = (ts.invariants().iter().map(|i| i.name.as_str()))
            .chain(ts.after_asserts().iter().map(|a| a.name.as_str()))
            .collect();
        let mut states = Vec::new();
        let mut ids: HashMap<RState, usize> = HashMap::new();
        // Each reference state's projected id, each state projected once.
        let proj: Vec<usize> = (x.states.iter())
            .map(|s| {
                let p = dec.project(s.clone());
                *ids.entry(p).or_insert_with_key(|p| {
                    states.push(p.clone());
                    states.len() - 1
                })
            })
            .collect();
        Want {
            initial: x.initial.iter().map(|&i| proj[i]).collect(),
            edges: (x.edges.iter())
                .filter(|(_, a, _)| !dec.cone || acts.contains(x.acts[*a].as_str()))
                .map(|&(s, a, t)| (proj[s], a, proj[t]))
                .collect(),
            violated: (x.violated.iter())
                .filter(|r| !dec.cone || rules.contains(r.as_str()))
                .cloned()
                .collect(),
            acts: x.acts.clone(),
            states,
            ids,
        }
    }

    fn show_edge(&self, r: &RefModel, &(s, a, t): &(usize, usize, usize)) -> String {
        format!(
            "{} -{}-> {}",
            r.show(&self.states[s]),
            self.acts[a],
            r.show(&self.states[t])
        )
    }
}

impl TransitionSystem {
    /// The reference this system was built with, when its model is in the subset and the
    /// build compared it (`Builder::finish`); a cone restricted from it keeps it.
    pub(crate) fn reference(&self) -> Option<&RefModel> {
        self.reference.as_ref().map(Reference::model)
    }

    pub(crate) fn set_reference(&mut self, r: Option<Reference>) {
        self.reference = r;
    }

    pub(crate) fn reference_handle(&self) -> Option<Reference> {
        self.reference.clone()
    }

    /// Whether the run of this system can be held to the reference: it carries one and is not
    /// reduced (a reduced run's states are representatives).
    fn referenced(&self) -> Option<&RefModel> {
        self.reference().filter(|_| self.reduction().is_none())
    }

    /// The probe of the built system: its initial states, and the steps from each initial
    /// state and from up to `PROBE_STATES` of their successors, until `PROBE_MOVES` moves are
    /// compared, are the reference's. Each
    /// difference is shown; empty when they agree, the system carries no reference, or it has
    /// more than `PROBE_INITIAL` initial states or a step of more than `PROBE_FORKS` choices. The
    /// system's initial states equal the reference's when each is one of them and there are as
    /// many distinct ones: the reference's are never listed, since owners that start at any
    /// parent slot multiply them (`n_Parent ^ n_Child` per key).
    pub(crate) fn probe_faults(&self) -> Vec<String> {
        let Some(r) = self.referenced() else {
            return Vec::new();
        };
        let forks = |a: &Action| a.choices().is_none_or(|n| n > PROBE_FORKS);
        if r.initial_count() > PROBE_INITIAL || self.actions().iter().any(forks) {
            return Vec::new();
        }
        let dec = match Decoder::new(self, r, false) {
            Ok(d) => d,
            Err(why) => return vec![why],
        };
        let mut faults = Vec::new();
        let mut initial = self.initial_states();
        initial.sort();
        initial.dedup();
        for s in &initial {
            match dec.state(s) {
                Ok(d) if r.admits_initial(&d, |_, _| true) => {}
                Ok(d) => {
                    faults.push(format!("initial states: only the system's {}", r.show(&d)));
                    return faults;
                }
                Err(why) => return vec![why],
            }
        }
        if initial.len() != r.initial_count() {
            faults.push(format!(
                "initial states: the system has {} and the reference {}",
                initial.len(),
                r.initial_count()
            ));
            return faults;
        }
        // The states one step from an initial state, each once, in the reference's order.
        let mut next: Vec<(RState, State)> = Vec::new();
        let mut seen = BTreeSet::new();
        let mut moves = 0;
        for s in &initial {
            if moves >= PROBE_MOVES {
                break;
            }
            let found = self.probe_state(&dec, r, s, &mut faults);
            moves += found.len();
            for (t, native) in found {
                if seen.insert(t.clone()) {
                    next.push((t, native));
                }
            }
        }
        next.sort_by(|a, b| a.0.cmp(&b.0));
        for (_, s) in next.iter().take(PROBE_STATES) {
            if moves >= PROBE_MOVES {
                break;
            }
            moves += self.probe_state(&dec, r, s, &mut faults).len();
        }
        faults
    }

    /// Compares the steps from `s` with the reference's, adding each difference to `faults`;
    /// the system's successors, decoded and as states.
    fn probe_state(
        &self,
        dec: &Decoder,
        r: &RefModel,
        s: &StateSlice,
        faults: &mut Vec<String>,
    ) -> Vec<(RState, State)> {
        let from = match dec.state(s) {
            Ok(x) => x,
            Err(why) => {
                faults.push(why);
                return Vec::new();
            }
        };
        let mut got = BTreeSet::new();
        let mut out = Vec::new();
        for m in self.moves(s) {
            match dec.state(&m.next) {
                Ok(t) => {
                    got.insert((self.actions()[m.act.index()].name.clone(), t.clone()));
                    out.push((t, m.next));
                }
                Err(why) => faults.push(why),
            }
        }
        let want: BTreeSet<(String, RState)> = r.steps(&from).into_iter().collect();
        if got != want {
            let show = |(a, t): &(String, RState)| format!("-{a}-> {}", r.show(t));
            faults.push(format!(
                "steps from {}: only the system's {}; only the reference's {}",
                r.show(&from),
                missing(&got, &want, show),
                missing(&want, &got, show)
            ));
        }
        out
    }

    /// `verify --certify` on this system, the whole one (`cone` false) or a cone restricted
    /// from it: its plain run, up to `cap` states, equals the reference's graph projected
    /// onto it. `explored` is the reference's whole graph, explored once for every cone.
    pub fn certify(&self, explored: Option<&Explored>, cone: bool, cap: usize) -> Certified {
        let Some(r) = self.referenced() else {
            return Certified::Skipped(match self.reference() {
                Some(_) => "reduced".into(),
                None => "outside the reference's subset".into(),
            });
        };
        let Some(x) = explored else {
            return Certified::Skipped(format!("over {cap} states"));
        };
        let dec = match Decoder::new(self, r, cone) {
            Ok(d) => d,
            Err(why) => return Certified::Differs(vec![why]),
        };
        let want = Want::of(&dec, x, self);
        if want.states.len() > cap {
            return Certified::Skipped(format!("over {cap} states"));
        }
        self.compare_run(r, &dec, &want, cap)
    }

    /// Why this built system carries no reference; `None` when it does.
    pub fn unreferenced(&self, model: &SemanticModel, scope: &super::Scope) -> Option<String> {
        if self.reference.is_some() {
            return None;
        }
        Some(if !scope.is_whole() {
            "the run has a scope".into()
        } else if self.now().is_some() {
            "the model has a clock (`now`)".into()
        } else {
            match Reference::read(model, &self.bounds) {
                Err(why) => format!("outside the subset: {why}"),
                Ok(_) => "the build reports an error".into(),
            }
        })
    }

    /// `verify --certify` on this built system: `certify` on the whole system, then on the
    /// exact cone of each target (`target_cone`; one per set of vars, a cone that frees slots
    /// or leaves marks out skipped), each against the one reference graph of up to `cap`
    /// states. Per system its name and what the comparison found.
    pub fn certify_all(&self, cap: usize) -> Vec<(String, Certified)> {
        let explored = self.reference_graph(cap);
        let mut out = vec![(
            "the whole system".to_string(),
            self.certify(explored.as_ref(), false, cap),
        )];
        if self.reference().is_none() {
            return out;
        }
        let mut seen = BTreeSet::new();
        for target in self.targets() {
            let name = match target {
                Target::Entity(e) => format!("the cone of entity {}", self.entity(e).id),
                Target::Invariant(i) => format!("the cone of {}", self.invariants()[i].name),
                Target::AfterAssert(i) => format!("the cone of {}", self.after_asserts()[i].name),
                Target::Reach(_) => continue,
            };
            let cone = self.target_cone(target);
            if !seen.insert(cone.vars.clone()) {
                continue;
            }
            let found = match self.cone_frees_slots(&cone) || self.cone_leaves_marks(&cone) {
                true => Certified::Skipped("not an exact cone".into()),
                false => {
                    let sub = self.restrict_to(&cone.vars, &cone.keep);
                    sub.certify(explored.as_ref(), true, cap)
                }
            };
            out.push((name, found));
        }
        out
    }

    /// The reference's whole graph, up to `cap` states, for `certify`; `None` past the cap or
    /// without a reference.
    pub fn reference_graph(&self, cap: usize) -> Option<Explored> {
        self.referenced()?.explore(cap)
    }

    fn compare_run(&self, r: &RefModel, dec: &Decoder, want: &Want, cap: usize) -> Certified {
        let show = |s: &RState| r.show(s);
        let mut wrong = Vec::new();
        let initial: Result<BTreeSet<RState>, String> =
            self.initial_states().iter().map(|s| dec.state(s)).collect();
        let want_initial: BTreeSet<RState> = (want.initial.iter())
            .map(|&i| want.states[i].clone())
            .collect();
        match initial {
            Ok(initial) if initial != want_initial => wrong.push(format!(
                "initial states: only the system's {}; only the reference's {}",
                missing(&initial, &want_initial, show),
                missing(&want_initial, &initial, show)
            )),
            Ok(_) => {}
            Err(why) => wrong.push(why),
        }
        let run = self.clone().run(Caps::new(usize::MAX, cap + 1));
        if !run.complete {
            wrong.push(format!(
                "the system's run stopped past {cap} states; the reference reached {}",
                want.states.len()
            ));
            return Certified::Differs(wrong);
        }
        let graph = run.graph();
        let decoded: Result<Vec<RState>, String> = (0..graph.states.len())
            .map(|i| dec.state(&graph.states.at(i)))
            .collect();
        let decoded = match decoded {
            Ok(d) => d,
            Err(why) => {
                wrong.push(why);
                return Certified::Differs(wrong);
            }
        };
        // Each system state's id among the reference's, `None` for one the reference lacks.
        let at: Vec<Option<usize>> = decoded.iter().map(|s| want.ids.get(s).copied()).collect();
        let distinct: HashSet<&RState> = decoded.iter().collect();
        if distinct.len() != decoded.len() {
            wrong.push(format!(
                "{} states of the system decode to {} distinct states",
                decoded.len(),
                distinct.len()
            ));
        }
        let got: BTreeSet<usize> = at.iter().flatten().copied().collect();
        let extra: BTreeSet<RState> = (decoded.iter().zip(&at))
            .filter(|(_, id)| id.is_none())
            .map(|(s, _)| s.clone())
            .collect();
        if !extra.is_empty() || got.len() != want.states.len() {
            let only_ref: Vec<String> = ((0..want.states.len()).filter(|i| !got.contains(i)))
                .take(3)
                .map(|i| show(&want.states[i]))
                .collect();
            wrong.push(format!(
                "states: {} of the system, {} of the reference; only the system's: {}; only the reference's: {}",
                distinct.len(),
                want.states.len(),
                missing(&extra, &BTreeSet::new(), show),
                shown_or_none(only_ref)
            ));
        }
        let act_id: HashMap<&str, usize> = (want.acts.iter().enumerate())
            .map(|(i, a)| (a.as_str(), i))
            .collect();
        let mut edges = BTreeSet::new();
        let mut extra_edges = BTreeSet::new();
        for (from, to, act) in graph.edges() {
            let name = &self.actions()[act.index()].name;
            let (f, t) = (at[from as usize], at[to as usize]);
            match (f, act_id.get(name.as_str()), t) {
                (Some(f), Some(&a), Some(t)) => {
                    edges.insert((f, a, t));
                }
                _ => {
                    extra_edges.insert(format!(
                        "{} -{name}-> {}",
                        show(&decoded[from as usize]),
                        show(&decoded[to as usize])
                    ));
                }
            }
        }
        let only_sys: Vec<String> = (edges.difference(&want.edges))
            .map(|e| want.show_edge(r, e))
            .chain(extra_edges.iter().cloned())
            .take(3)
            .collect();
        let only_ref: Vec<String> = (want.edges.difference(&edges))
            .take(3)
            .map(|e| want.show_edge(r, e))
            .collect();
        if !only_sys.is_empty() || !only_ref.is_empty() {
            wrong.push(format!(
                "edges: {} of the system, {} of the reference; only the system's: {}; only the reference's: {}",
                edges.len() + extra_edges.len(),
                want.edges.len(),
                shown_or_none(only_sys),
                shown_or_none(only_ref)
            ));
        }
        let names: BTreeSet<String> = (self.invariants().iter().map(|i| i.name.clone()))
            .chain(self.after_asserts().iter().map(|a| a.name.clone()))
            .collect();
        let rule_names: BTreeSet<String> = (r.rules.iter().map(|x| x.name.clone()))
            .chain(r.afters.iter().map(|a| a.name.clone()))
            .collect();
        let rules_agree = match dec.cone {
            false => names == rule_names,
            true => names.is_subset(&rule_names),
        };
        if !rules_agree {
            wrong.push(format!(
                "rules: the system's {names:?}, the reference's {rule_names:?}"
            ));
        }
        // A trace of the run that fails its own check, C20's included, is a difference too.
        for d in &run.diags {
            if let StateDiag::TraceFault { name, fault }
            | StateDiag::LiftFault { name, fault, .. } = &d.diag
            {
                wrong.push(format!("the trace of {name} fails its check: {fault:?}"));
            }
        }
        let violated: BTreeSet<String> = (run.diags.iter())
            .filter_map(|d| match &d.diag {
                StateDiag::ConstraintViolated { name, .. }
                | StateDiag::AfterAssertViolated { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect();
        if violated != want.violated {
            wrong.push(format!(
                "violated: the system's {violated:?}, the reference's {:?}",
                want.violated
            ));
        }
        if !wrong.is_empty() {
            return Certified::Differs(wrong);
        }
        Certified::Compared {
            states: want.states.len(),
            edges: want.edges.len(),
            rules: names.len(),
            violated: want.violated.len(),
        }
    }

    /// C20 on a path of this system about to print, as `replay` holds it: `states[0]`
    /// decodes to one of the reference's initial states, projected; each step
    /// `states[k] -acts[k]-> states[k + 1]`, and a lasso's `back` edge from the last state to
    /// `states[to]`, is one the reference takes, projected. `None` when they are, or the system
    /// carries no reference; else the first step that is not, shown.
    pub(crate) fn path_fault(
        &self,
        states: &[State],
        acts: &[ActId],
        back: Option<(ActId, usize)>,
    ) -> Option<String> {
        let r = self.referenced()?;
        let dec = match Decoder::new(self, r, true) {
            Ok(d) => d,
            Err(why) => return Some(why),
        };
        let decoded: Result<Vec<RState>, String> = states.iter().map(|s| dec.state(s)).collect();
        let decoded = match decoded {
            Ok(d) => d,
            Err(why) => return Some(why),
        };
        let first = decoded.first()?;
        if !r.admits_initial(first, |e, k| dec.holds_owner(e, k)) {
            return Some(format!(
                "the first state {} is not the reference's initial state",
                r.show(first)
            ));
        }
        // Each step: what it is called, the state it leaves, its action and the state it
        // reaches.
        let last = decoded.len() - 1;
        let mut steps: Vec<(String, usize, ActId, Option<usize>)> = (acts.iter().enumerate())
            .map(|(k, act)| (format!("step {}", k + 1), k, *act, Some(k + 1)))
            .collect();
        if let Some((act, to)) = back {
            steps.push((
                format!("the back edge to state {}", to + 1),
                last,
                act,
                Some(to),
            ));
        }
        for (what, from, act, to) in steps {
            let Some(next) = to.and_then(|t| decoded.get(t)) else {
                return Some(format!("{what}: the path has no state it reaches"));
            };
            let name = &self.actions()[act.index()].name;
            let Some(posts) = r.steps_of(name, &decoded[from]) else {
                return Some(format!("{what}: the reference has no use case {name}"));
            };
            if !posts.into_iter().any(|t| dec.project(t) == *next) {
                return Some(format!(
                    "{what}: the reference takes no step {name} from {} to {}",
                    r.show(&decoded[from]),
                    r.show(next)
                ));
            }
        }
        None
    }

    /// `path_fault` as a replay's error (`ReplayError::Reference`), so the path is a fault of
    /// its check, never a counterexample. A debug or `shadow` build panics first, unless a test
    /// planted the fault.
    pub(crate) fn reference_path(
        &self,
        states: &[State],
        acts: &[ActId],
        back: Option<(ActId, usize)>,
    ) -> Result<(), ReplayError> {
        match self.path_fault(states, acts, back) {
            None => Ok(()),
            Some(why) => Err(ReplayError::Reference(shown("path_fault", why))),
        }
    }

    /// `violation_fault` as a replay's error, as `reference_path` gives one.
    pub(crate) fn reference_violation(&self, inv: usize, last: &StateSlice) -> Option<ReplayError> {
        let why = self.violation_fault(inv, last)?;
        Some(ReplayError::Reference(shown("violation_fault", why)))
    }

    /// C20 on a violation's last state: it breaks the reference's rule of the same name.
    /// `None` when it does, or the system carries no reference.
    pub(crate) fn violation_fault(&self, inv: usize, last: &StateSlice) -> Option<String> {
        let r = self.referenced()?;
        let dec = match Decoder::new(self, r, true) {
            Ok(d) => d,
            Err(why) => return Some(why),
        };
        let name = &self.invariants()[inv].name;
        let s = match dec.state(last) {
            Ok(s) => s,
            Err(why) => return Some(why),
        };
        match r.breaks(name, &s) {
            Some(true) => None,
            Some(false) => Some(format!(
                "{name}: the reference's rule holds on the last state {}",
                r.show(&s)
            )),
            None => Some(format!("{name}: the reference has no rule of that name")),
        }
    }
}

#[cfg(test)]
/// The whole run of a system in the reference's terms, for the Lean comparison
/// (`TransitionSystem::decoded_run`).
pub(crate) struct DecodedRun {
    pub(crate) initial: Vec<RState>,
    pub(crate) states: Vec<RState>,
    /// `(from, use case, to)`, by index in `states`.
    pub(crate) edges: BTreeSet<(usize, String, usize)>,
    pub(crate) violated: BTreeSet<String>,
}

#[cfg(test)]
impl TransitionSystem {
    /// The run of this whole system, up to `cap` states, decoded through the reference it
    /// carries: `Err` without a reference, past the cap, or on a state that does not decode.
    pub(crate) fn decoded_run(&self, cap: usize) -> Result<DecodedRun, String> {
        let r = self.referenced().ok_or("no reference")?;
        let dec = Decoder::new(self, r, false)?;
        let initial = (self.initial_states().iter())
            .map(|s| dec.state(s))
            .collect::<Result<_, _>>()?;
        let run = self.clone().run(Caps::new(usize::MAX, cap + 1));
        if !run.complete {
            return Err(format!("the run stopped past {cap} states"));
        }
        let graph = run.graph();
        let states = (0..graph.states.len())
            .map(|i| dec.state(&graph.states.at(i)))
            .collect::<Result<_, _>>()?;
        let edges = (graph.edges())
            .map(|(f, t, a)| {
                let name = self.actions()[a.index()].name.clone();
                (f as usize, name, t as usize)
            })
            .collect();
        let violated = (run.diags.iter())
            .filter_map(|d| match &d.diag {
                StateDiag::ConstraintViolated { name, .. }
                | StateDiag::AfterAssertViolated { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect();
        Ok(DecodedRun {
            initial,
            states,
            edges,
            violated,
        })
    }
}
