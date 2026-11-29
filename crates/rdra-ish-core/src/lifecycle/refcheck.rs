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
//!   reference's. A probe, not a certificate: a fault the
//!   probe does not reach within two steps passes it.
//! - `certify`, under `verify --certify`: the run of the whole system, and of every exact
//!   cone, of at most `CERTIFY_STATES` states, equals the reference's graph projected onto
//!   it: initial states, reachable states, labelled edges, rule names and the violated set.
//! - `path_fault` and `violation_fault`, on every trace and lasso a run of a system that
//!   carries its reference prints: the first state is the reference's initial state, every
//!   step one the reference takes, and an invariant's last state breaks the reference's rule.
//!
//! A cone's state is a projection: a column the cone leaves out reads its base value, and an
//! entity it leaves out its initial rows. A cone's action reads only columns the cone holds
//! (the cone is closed, claim A1), so a reference step from a projected state, projected
//! again, is the cone's step.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::expr::{State, StateSlice};
use super::trace::ReplayError;
use super::types::{ActId, Bounds, Domain, EntId, VarId, VarKind};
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
        Domain::Int | Domain::NullableInt => Val::Int(i64::try_from(i).ok()?),
        _ => return None,
    })
}

/// Reads a system's states in the reference's terms.
pub(crate) struct Decoder<'a> {
    ts: &'a TransitionSystem,
    r: &'a RefModel,
    /// Per reference entity: the system's entity, and per column its var; `None` for an
    /// entity the system leaves out.
    map: Vec<Option<(EntId, Vec<Option<VarId>>)>>,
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
            map.push(Some((id, cols)));
        }
        let kept = map.iter().flatten().count();
        if ts.entity_ids().count() != kept {
            return Err("the system has entities the model does not".into());
        }
        for v in ts.var_ids() {
            if !matches!(ts.var(v).kind, VarKind::Exists(_) | VarKind::Column { .. }) {
                return Err(format!("the system has the variable {}", ts.var_name(v)));
            }
        }
        Ok(Decoder { ts, r, map, cone })
    }

    /// `s` in the reference's terms. A column the system has no var for holds its base value,
    /// an entity it leaves out its initial rows. `Err` names a byte past its var's domain.
    pub(crate) fn state(&self, s: &StateSlice) -> Result<RState, String> {
        let ts = self.ts;
        let mut out = Vec::with_capacity(self.r.ents.len());
        for (e, (decl, at)) in self.r.ents.iter().zip(&self.map).enumerate() {
            let Some((id, cols)) = at else {
                out.push(self.r.initial_rows(e));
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
                rows.push(Row { ex, vals });
            }
            out.push(rows);
        }
        Ok(out)
    }

    /// A reference state projected onto a cone: what `state` reads of the cone's state that
    /// holds it. The identity on the whole system.
    pub(crate) fn project(&self, mut s: RState) -> RState {
        if !self.cone {
            return s;
        }
        for (e, ((decl, at), rows)) in self.r.ents.iter().zip(&self.map).zip(&mut s).enumerate() {
            match at {
                None => *rows = self.r.initial_rows(e),
                Some((_, cols)) => {
                    for row in rows.iter_mut() {
                        for ((c, var), v) in decl.cols.iter().zip(cols).zip(&mut row.vals) {
                            if var.is_none() {
                                *v = c.base.clone();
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
pub(crate) const PLANTS: [&str; 5] = [
    "semref_initial",
    "semref_guard",
    "semref_rule",
    "semref_rule_true",
    "semref_rule_name",
];

/// `why`, after a debug or `shadow` build has panicked on it with `shadow:` unless one of
/// `PLANTS` is planted.
fn shown(check: &str, why: String) -> String {
    let planted = PLANTS.iter().any(|p| super::explore::symmetry::dropped(p));
    if cfg!(any(debug_assertions, feature = "shadow")) && !planted {
        panic!("shadow: refcheck::{check}: {why}");
    }
    why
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
/// actions, and the rules it holds that some state breaks.
struct Want {
    initial: BTreeSet<RState>,
    states: BTreeSet<RState>,
    edges: BTreeSet<(RState, String, RState)>,
    violated: BTreeSet<String>,
}

impl Want {
    fn of(dec: &Decoder, x: &Explored, ts: &TransitionSystem) -> Want {
        let acts: BTreeSet<&str> = ts.actions().iter().map(|a| a.name.as_str()).collect();
        let rules: BTreeSet<&str> = ts.invariants().iter().map(|i| i.name.as_str()).collect();
        let project = |s: &RState| dec.project(s.clone());
        Want {
            initial: x.initial.iter().map(project).collect(),
            states: x.states.iter().map(project).collect(),
            edges: (x.edges.iter())
                .filter(|(_, a, _)| !dec.cone || acts.contains(a.as_str()))
                .map(|(s, a, t)| (project(s), a.clone(), project(t)))
                .collect(),
            violated: (x.violated.iter())
                .filter(|r| !dec.cone || rules.contains(r.as_str()))
                .cloned()
                .collect(),
        }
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
    /// difference is shown; empty when they agree or the system carries no reference.
    pub(crate) fn probe_faults(&self) -> Vec<String> {
        let Some(r) = self.referenced() else {
            return Vec::new();
        };
        let dec = match Decoder::new(self, r, false) {
            Ok(d) => d,
            Err(why) => return vec![why],
        };
        let mut faults = Vec::new();
        let initial = self.initial_states();
        let decoded: Result<BTreeSet<RState>, String> =
            initial.iter().map(|s| dec.state(s)).collect();
        let decoded = match decoded {
            Ok(d) => d,
            Err(why) => return vec![why],
        };
        let want = BTreeSet::from([r.initial()]);
        if decoded != want {
            let show = |s: &RState| r.show(s);
            faults.push(format!(
                "initial states: only the system's {}; only the reference's {}",
                missing(&decoded, &want, show),
                missing(&want, &decoded, show)
            ));
            return faults;
        }
        // The states one step from an initial state, each once, in the reference's order.
        let mut next: Vec<(RState, State)> = Vec::new();
        let mut seen = BTreeSet::new();
        let mut moves = 0;
        for s in &initial {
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
        match initial {
            Ok(initial) if initial != want.initial => wrong.push(format!(
                "initial states: only the system's {}; only the reference's {}",
                missing(&initial, &want.initial, show),
                missing(&want.initial, &initial, show)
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
        let got: BTreeSet<RState> = decoded.iter().cloned().collect();
        if got.len() != decoded.len() {
            wrong.push(format!(
                "{} states of the system decode to {} distinct states",
                decoded.len(),
                got.len()
            ));
        }
        if got != want.states {
            wrong.push(format!(
                "states: {} of the system, {} of the reference; only the system's: {}; only the reference's: {}",
                got.len(),
                want.states.len(),
                missing(&got, &want.states, show),
                missing(&want.states, &got, show)
            ));
        }
        let edges: BTreeSet<(RState, String, RState)> = (graph.edges())
            .map(|(from, to, act)| {
                (
                    decoded[from as usize].clone(),
                    self.actions()[act.index()].name.clone(),
                    decoded[to as usize].clone(),
                )
            })
            .collect();
        if edges != want.edges {
            let show = |x: &(RState, String, RState)| {
                format!("{} -{}-> {}", r.show(&x.0), x.1, r.show(&x.2))
            };
            wrong.push(format!(
                "edges: {} of the system, {} of the reference; only the system's: {}; only the reference's: {}",
                edges.len(),
                want.edges.len(),
                missing(&edges, &want.edges, show),
                missing(&want.edges, &edges, show)
            ));
        }
        let names: BTreeSet<String> = self.invariants().iter().map(|i| i.name.clone()).collect();
        let rule_names: BTreeSet<String> = r.rules.iter().map(|x| x.name.clone()).collect();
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
                StateDiag::ConstraintViolated { name, .. } => Some(name.clone()),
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
    /// decodes to the reference's initial state, projected; each step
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
        if *first != dec.project(r.initial()) {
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
