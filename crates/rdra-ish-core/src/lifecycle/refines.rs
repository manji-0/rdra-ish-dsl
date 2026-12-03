//! The refinement check of a model pair (#683, docs/theory/refinement.md, "What an
//! implementation must check", items 1 to 4 in their search form).
//!
//! `L` (the model with the `refines(...)` block) and `H` (the model it names) are built at the
//! same bounds, each entity of `H` at the slots of the entity of `L` it maps from. The state map
//! `π` is a variable projection (Definition P): each var of `H` reads one var of `L` with the
//! same domain, slot for slot, and `L`'s other vars are dropped. The label map `g` sends each
//! action of `L` to a use case of `H` or to a stutter. Then
//!
//! - (R-init) every initial state `s` of `L` has `π(s)` among `H`'s initial states, and
//! - (R-step) on a search of `L` (`I = Reach(L)`, Theorem R6a), every explored step `s →a t`
//!   has a step `π(s) →b π(t)` of `H` by an action of the use case `g(a) = b`, found among the
//!   moves `H`'s own successor function gives from `π(s)`, or `π(t) = π(s)` when `a` is a
//!   stutter.
//!
//! A stutter whose write set holds no var `π` reads meets its condition on every state
//! (Lemma P2): its steps are not compared, and the outcome counts it. The write set is the one
//! the successor is held to as it is written (`explore/successor.rs`), which is P2's frame.
//!
//! A failed step comes with the trace of `L` to its source and the step itself, and, per
//! Theorem R4, the image of that trace in `H` with the step it should have been.

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU8;

use super::diag::has_errors;
use super::explore::Caps;
use super::expr::{State, StateSlice};
use super::select::Scope;
use super::trace::{Change, Trace};
use super::types::{ActId, ActionOrigin, Bounds, Domain, EntId, VarId, VarKind};
use super::{Checks, TransitionSystem};
use crate::location::LocatedSpan;
use crate::model::{EntityKey, RefinesDecl, RefinesLow, SemanticModel, UseCaseKey};

/// A pair that cannot be checked as written: a name the high-level model does not have, a
/// var of it nothing maps, two mapped columns of different domains, a use case of the
/// low-level model left unmapped, a construct the check does not cover yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// `RefinesUnknownName`, `RefinesUnmapped`, `RefinesDomainMismatch`, `RefinesUnsupported`
    /// or `RefinesModel`.
    pub name: &'static str,
    pub message: String,
    /// The pair of the block it is about, in the low-level model.
    pub site: Option<LocatedSpan>,
}

/// What a step of `L` maps to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Label {
    /// A step of this use case of `H`.
    Step { high: UseCaseKey, name: String },
    /// A stutter: `π(t) = π(s)`. `discharged` when its write set holds no var `π` reads, so
    /// that holds on every state (Lemma P2) and its steps are not compared.
    Stutter { discharged: bool },
}

/// The two systems and the mapping between them.
pub struct Pair {
    pub low: TransitionSystem,
    pub high: TransitionSystem,
    /// Per var of `H`, by index, the var of `L` it reads.
    source: Vec<VarId>,
    /// Per action of `L`, by index.
    labels: Vec<Label>,
    /// Per use case of `H` a step maps to, its actions.
    high_acts: HashMap<UseCaseKey, Vec<ActId>>,
    /// Per entity of `H`, by index, the entity of `L` its rows are read from.
    pub entity_of: Vec<EntId>,
    /// Per key of `H` by its owner var, the owner var of `L` (also in `source`).
    pub owner_of: Vec<(VarId, VarId)>,
}

/// Why the check failed at a state or a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// An initial state of `L` whose image is not an initial state of `H`.
    Init,
    /// A step of `L` mapped to use case `high` that no step of `H` by it matches.
    Step { high: String },
    /// A stutter of `L` that changes the image.
    Stutter,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    /// The action of `L`; empty for `Init`.
    pub action: String,
    /// The trace of `L` from an initial state, its last step the failing one (none for
    /// `Init`).
    pub trace: Trace,
    /// The labels of `H` the trace before the failing step maps to (R4): the use cases of its
    /// mapped steps, in order.
    pub image_trace: Vec<String>,
    /// The image of the failing step's source (of the initial state, for `Init`), as rows.
    pub image: String,
    /// What the failing step changes in the image, in `H`'s terms.
    pub image_change: Vec<Change>,
    /// The steps of `H` by the mapped use case from the source's image: what each changes.
    /// Empty when the use case is not enabled there.
    pub offered: Vec<Vec<Change>>,
}

/// What the check found.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub initial: usize,
    /// The states of `L` the search reached.
    pub states: usize,
    /// The steps of `L` read, self-loops and repeats included.
    pub steps: u64,
    /// The steps of a mapped use case, each matched with a step of `H` (or found unmatched).
    pub mapped: u64,
    /// The steps of a stutter whose image was compared.
    pub compared: u64,
    /// The steps of a discharged stutter, not compared (Lemma P2).
    pub discharged_steps: u64,
    /// The actions of `L` discharged by their write set, by name.
    pub discharged: Vec<String>,
    /// The search reached every reachable state of `L`.
    pub complete: bool,
    /// Why the search stopped early, when it did.
    pub stopped: Option<String>,
    /// At most one per action of `L` (and one for the initial states), the first found.
    pub failures: Vec<Failure>,
}

impl Outcome {
    /// `L` refines `H` under the mapping, at these bounds.
    pub fn refines(&self) -> bool {
        self.complete && self.failures.is_empty()
    }
}

/// What `H`'s own search decided of one of its checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HighVerdict {
    /// It holds on every reachable state (every reachable step, for an `after`) of `H`.
    Holds,
    /// `H` breaks it: the violation, with its trace in `H`.
    Broken(Box<super::StateDiag>),
    /// The search of `H` stopped at a cap before it found a violation.
    Undecided,
}

/// The steps of `L` an `after` assertion of `H` lands on (Corollary R3a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AfterOn {
    /// The use case of `H` it is on.
    pub use_case: String,
    /// The actions of `L` mapped to that use case.
    pub low: Vec<String>,
}

/// A state rule (`after: None`) or an `after` assertion of `H`, and `H`'s verdict on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighCheck {
    pub name: String,
    pub after: Option<AfterOn>,
    pub verdict: HighVerdict,
}

/// Why a property of `H` is not transferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// `eventually` or `leads_to`: needs a variant (Theorems R12 to R15).
    Liveness,
    /// `always`, `stable`, `unchanged` or `precedes`: R2 and R3 cover the safety forms, but
    /// this check does not carry `H`'s properties yet.
    Property,
    /// `can_reach`: never transfers (`RefinementExample.lean::lost_canReach`).
    CanReach,
}

/// What `H`'s verdicts say of `L` (`Pair::transfer`).
#[derive(Clone, Debug)]
pub struct Transfer {
    /// `L ⊑ʳ_{π,g} H` at these bounds: the outcome of `check` passed.
    pub refines: bool,
    /// The states of `H` its search reached.
    pub states: usize,
    /// The search of `H` reached every reachable state.
    pub complete: bool,
    /// `H`'s state rules, then its `after` assertions, by name.
    pub checks: Vec<HighCheck>,
    /// `H`'s temporal properties and `can_reach` goals, which are decided on `L` itself.
    pub kept: Vec<(String, Kept)>,
}

impl Transfer {
    /// The checks of `H` that hold of `L` read through `π`: those `H` holds, when `L` refines
    /// `H`; none otherwise.
    pub fn transferred(&self) -> impl Iterator<Item = &HighCheck> {
        (self.checks.iter()).filter(move |c| self.refines && c.verdict == HighVerdict::Holds)
    }
}

/// The bounds `H` is built at: `low`'s, with each entity of `H` at the slots of the entity of
/// `L` it maps from.
fn high_bounds(low: &SemanticModel, decl: &RefinesDecl, bounds: &Bounds) -> Bounds {
    let mut per_entity = std::collections::BTreeMap::new();
    for m in &decl.maps {
        if let (RefinesLow::Entity(e), Some(h)) = (&m.low, &m.high) {
            let n: NonZeroU8 = bounds.of(&low.entities[*e].id);
            if n != bounds.instances {
                per_entity.insert(h.text(), n);
            }
        }
    }
    Bounds {
        instances: bounds.instances,
        int_max: bounds.int_max,
        per_entity,
    }
}

impl Pair {
    /// Builds both systems at `bounds` (the low-level model's) and the mapping between them.
    pub fn build(
        low: &SemanticModel,
        decl: &RefinesDecl,
        high: &SemanticModel,
        bounds: Bounds,
    ) -> Result<Pair, Vec<Problem>> {
        let at = |name: &'static str, message: String, site: &Option<LocatedSpan>| Problem {
            name,
            message,
            site: site.clone(),
        };
        let block = &decl.site;
        let hb = high_bounds(low, decl, &bounds);
        let built_low = TransitionSystem::build(low, bounds, &Scope::ALL);
        let built_high = TransitionSystem::build(high, hb, &Scope::ALL);
        let mut problems = Vec::new();
        for (built, which) in [
            (&built_low, "this model"),
            (&built_high, "the refined model"),
        ] {
            if let Some(d) = built
                .diags
                .iter()
                .find(|d| d.diag.severity() == super::Severity::Error)
            {
                problems.push(at(
                    "RefinesModel",
                    format!(
                        "the lifecycle of {which} does not build: {}; run `check` on it",
                        d.diag.name(&[])
                    ),
                    block,
                ));
            }
        }
        if has_errors(&built_low.diags) || has_errors(&built_high.diags) {
            return Err(problems);
        }
        let (l, h) = (built_low.ts, built_high.ts);
        for (ts, which) in [(&l, "this model"), (&h, "the refined model")] {
            if ts.now().is_some() {
                problems.push(at(
                    "RefinesUnsupported",
                    format!("{which} reads `now`, which `refines` does not map yet"),
                    block,
                ));
            }
        }

        // The entities: each of `H`'s from exactly one of `L`'s.
        let l_ent = |k: EntityKey| l.entity_ids().find(|e| l.entity(*e).key == k);
        let mut entity_of: Vec<Option<EntId>> = vec![None; h.entities().len()];
        for m in &decl.maps {
            let (RefinesLow::Entity(lk), Some(hn)) = (&m.low, &m.high) else {
                continue;
            };
            let name = hn.text();
            let Some(he) = h.entity_ids().find(|e| h.entity(*e).id == name) else {
                let what = match high.entities.values().any(|e| e.id == name) {
                    true => "an entity outside its lifecycle (published to other models)",
                    false => "no such entity",
                };
                problems.push(at(
                    "RefinesUnknownName",
                    format!("the refined model has {what}: `{name}`"),
                    &m.site,
                ));
                continue;
            };
            let Some(le) = l_ent(*lk) else {
                problems.push(at(
                    "RefinesUnsupported",
                    format!(
                        "`{}` of this model is outside its lifecycle (published to other models)",
                        low.entities[*lk].id
                    ),
                    &m.site,
                ));
                continue;
            };
            if entity_of[he.index()].replace(le).is_some() {
                problems.push(at(
                    "RefinesUnmapped",
                    format!("entity `{name}` of the refined model is mapped from two entities"),
                    &m.site,
                ));
            }
        }
        for he in h.entity_ids() {
            if entity_of[he.index()].is_none() {
                problems.push(at(
                    "RefinesUnmapped",
                    format!(
                        "entity `{}` of the refined model is not mapped: add `.maps(<entity of this model>, {})`",
                        h.entity(he).id,
                        h.entity(he).id
                    ),
                    block,
                ));
            }
        }

        // The columns: `(H entity id, H column) -> (L entity, L column, site)`.
        let mut column_of: HashMap<(String, String), (EntityKey, String, Option<LocatedSpan>)> =
            HashMap::new();
        for m in &decl.maps {
            let (RefinesLow::Column(lk, lc), Some(hn)) = (&m.low, &m.high) else {
                continue;
            };
            let [he, hc] = hn.parts.as_slice() else {
                continue;
            };
            let Some((_, hent)) = high.entities.iter().find(|(_, e)| &e.id == he) else {
                problems.push(at(
                    "RefinesUnknownName",
                    format!("the refined model has no entity `{he}`"),
                    &m.site,
                ));
                continue;
            };
            if !hent.columns.iter().any(|c| &c.name == hc) {
                problems.push(at(
                    "RefinesUnknownName",
                    format!("entity `{he}` of the refined model has no column `{hc}`"),
                    &m.site,
                ));
                continue;
            }
            let from = h.entity_ids().find(|e| &h.entity(*e).id == he);
            let ent_ok = from
                .and_then(|e| entity_of[e.index()])
                .is_none_or(|le| l.entity(le).key == *lk);
            if !ent_ok {
                problems.push(at(
                    "RefinesUnmapped",
                    format!(
                        "`{}.{lc}` maps to a column of `{he}`, which is mapped from another entity",
                        low.entities[*lk].id
                    ),
                    &m.site,
                ));
                continue;
            }
            if column_of
                .insert((he.clone(), hc.clone()), (*lk, lc.clone(), m.site.clone()))
                .is_some()
            {
                problems.push(at(
                    "RefinesUnmapped",
                    format!("column `{he}.{hc}` of the refined model is mapped from two columns"),
                    &m.site,
                ));
            }
        }

        // Every var of `H` reads one of `L`.
        let mut source: Vec<Option<VarId>> = vec![None; h.vars().len()];
        let mut owner_of = Vec::new();
        for hv in h.var_ids() {
            let decl_h = h.var(hv);
            let mapped = |e: EntId| entity_of[e.index()];
            match &decl_h.kind {
                VarKind::Exists(e) => {
                    if let Some(le) = mapped(*e) {
                        source[hv.index()] = Some(l.entity(le).exists);
                    }
                }
                VarKind::Column { entity, column, .. } => {
                    let he = &h.entity(*entity).id;
                    let Some((lk, lc, site)) = column_of.get(&(he.clone(), column.clone())) else {
                        problems.push(at(
                            "RefinesUnmapped",
                            format!(
                                "column `{he}.{column}` of the refined model is not mapped: add `.maps(<entity>.<column> of this model, {he}.{column})`"
                            ),
                            block,
                        ));
                        continue;
                    };
                    let found = l.var_ids().find(|v| {
                        matches!(&l.var(*v).kind, VarKind::Column { entity: le, column: c, .. }
                            if l.entity(*le).key == *lk && c == lc)
                    });
                    let lid = &low.entities[*lk].id;
                    let Some(lv) = found else {
                        problems.push(at(
                            "RefinesDomainMismatch",
                            format!(
                                "`{lid}.{lc}` has no state variable in this model (no use case or rule reads or writes it), and `{he}.{column}` has one in the refined model"
                            ),
                            site,
                        ));
                        continue;
                    };
                    let decl_l = l.var(lv);
                    if decl_l.domain != decl_h.domain || decl_l.base != decl_h.base {
                        problems.push(at(
                            "RefinesDomainMismatch",
                            format!(
                                "`{lid}.{lc}` ({}) and `{he}.{column}` ({}) have different domains or defaults",
                                domain_text(&decl_l.domain, &l, decl_l.base),
                                domain_text(&decl_h.domain, &h, decl_h.base)
                            ),
                            site,
                        ));
                        continue;
                    }
                    source[hv.index()] = Some(lv);
                }
                VarKind::Owner {
                    child,
                    parent,
                    role,
                    ..
                } => {
                    let (Some(lc), Some(lp)) = (mapped(*child), mapped(*parent)) else {
                        continue;
                    };
                    let found: Vec<VarId> = (l.var_ids())
                        .filter(|v| {
                            matches!(&l.var(*v).kind, VarKind::Owner { child: c, parent: p, role: r, .. }
                                if *c == lc && *p == lp && r == role)
                        })
                        .collect();
                    let name = format!(
                        "the key of `{}` to `{}`{}",
                        h.entity(*child).id,
                        h.entity(*parent).id,
                        role.as_ref().map_or(String::new(), |r| format!(" (role {r})"))
                    );
                    let [lv] = found.as_slice() else {
                        problems.push(at(
                            "RefinesUnmapped",
                            format!(
                                "{name} in the refined model has {} matching key in this model, between the entities they map from",
                                if found.is_empty() { "no" } else { "more than one" }
                            ),
                            block,
                        ));
                        continue;
                    };
                    let same = match (&decl_h.domain, &l.var(*lv).domain) {
                        (
                            Domain::Instance { optional: a, .. },
                            Domain::Instance { optional: b, .. },
                        ) => a == b,
                        _ => false,
                    };
                    if !same {
                        problems.push(at(
                            "RefinesDomainMismatch",
                            format!("{name} is `.optional()` on one side only"),
                            block,
                        ));
                        continue;
                    }
                    source[hv.index()] = Some(*lv);
                    owner_of.push((hv, *lv));
                }
                VarKind::Prop { entity, key } => problems.push(at(
                    "RefinesUnsupported",
                    format!(
                        "the refined model drives the comparison `{key}` of `{}`, which `refines` does not map yet",
                        h.entity(*entity).id
                    ),
                    block,
                )),
                VarKind::Run { usecase, .. } => problems.push(at(
                    "RefinesUnsupported",
                    format!("the refined model splits use case `{usecase}` into transactions, which `refines` does not map yet"),
                    block,
                )),
                VarKind::Raised { event, .. } => problems.push(at(
                    "RefinesUnsupported",
                    format!("the refined model tracks event `{event}`, which `refines` does not map yet"),
                    block,
                )),
                VarKind::Now => {}
            }
        }

        // The use cases: each action of `L` maps to a use case of `H` or is a stutter.
        let mut map_of: HashMap<UseCaseKey, (Option<String>, Option<LocatedSpan>)> = HashMap::new();
        for m in &decl.maps {
            if let RefinesLow::UseCase(u) = &m.low {
                map_of.insert(*u, (m.high.as_ref().map(|h| h.text()), m.site.clone()));
            }
        }
        // The vars `π` reads, for Lemma P2.
        let read: HashSet<VarId> = source.iter().flatten().copied().collect();
        let mut labels = Vec::new();
        let mut high_acts: HashMap<UseCaseKey, Vec<ActId>> = HashMap::new();
        let mut unmapped: Vec<UseCaseKey> = Vec::new();
        for action in l.actions() {
            let ActionOrigin::UseCase { uc, step, .. } = &action.origin else {
                // The clock, refused above.
                labels.push(Label::Stutter { discharged: false });
                continue;
            };
            let Some((target, site)) = map_of.get(uc) else {
                if !unmapped.contains(uc) {
                    unmapped.push(*uc);
                    let id = &low.use_cases[*uc].id;
                    problems.push(at(
                        "RefinesUnmapped",
                        format!(
                            "use case `{id}` of this model is not mapped: add `.maps({id}, <use case of the refined model>)` or `.stutter({id})`"
                        ),
                        block,
                    ));
                }
                labels.push(Label::Stutter { discharged: false });
                continue;
            };
            let Some(target) = target else {
                let writes = l.action_writes(action);
                let discharged = !read.iter().any(|v| writes.contains(v));
                labels.push(Label::Stutter { discharged });
                continue;
            };
            let Some((hk, _)) = high.use_cases.iter().find(|(_, u)| &u.id == target) else {
                problems.push(at(
                    "RefinesUnknownName",
                    format!("the refined model has no use case `{target}`"),
                    site,
                ));
                labels.push(Label::Stutter { discharged: false });
                continue;
            };
            if step.is_some() {
                problems.push(at(
                    "RefinesUnsupported",
                    format!(
                        "use case `{}` of this model runs as several transactions; `refines` maps such a use case only to `.stutter(...)` yet",
                        low.use_cases[*uc].id
                    ),
                    site,
                ));
            }
            let acts = high_acts.entry(hk).or_insert_with(|| {
                (h.action_ids())
                    .filter(|a| matches!(&h.actions()[a.index()].origin, ActionOrigin::UseCase { uc, .. } if *uc == hk))
                    .collect()
            });
            if acts.is_empty() {
                problems.push(at(
                    "RefinesUnknownName",
                    format!(
                        "use case `{target}` of the refined model writes no state, so no step of it can match"
                    ),
                    site,
                ));
            }
            labels.push(Label::Step {
                high: hk,
                name: target.clone(),
            });
        }
        // A mapping of a use case `L` has no action for maps nothing: only the name is checked.
        for m in &decl.maps {
            if let (RefinesLow::UseCase(_), Some(hn)) = (&m.low, &m.high) {
                let t = hn.text();
                if !high.use_cases.values().any(|u| u.id == t)
                    && !problems.iter().any(|p| p.site == m.site)
                {
                    problems.push(at(
                        "RefinesUnknownName",
                        format!("the refined model has no use case `{t}`"),
                        &m.site,
                    ));
                }
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        Ok(Pair {
            source: source
                .into_iter()
                .map(|v| v.expect("every var is mapped"))
                .collect(),
            labels,
            high_acts,
            entity_of: entity_of
                .into_iter()
                .map(|e| e.expect("every entity is mapped"))
                .collect(),
            owner_of,
            low: l,
            high: h,
        })
    }

    /// The label of each action of `L`.
    pub fn labels(&self) -> &[Label] {
        &self.labels
    }

    /// `π(s)`: the state of `H` whose every var holds, slot for slot, the var of `L` it reads.
    pub fn project(&self, s: &StateSlice) -> State {
        let (l, h) = (&self.low, &self.high);
        h.state_from(|v, slot| Some(s.get(l, self.source[v.index()], slot)))
            .expect("every var of H reads one of L")
    }

    /// The actions of `L` whose steps are not compared, by Lemma P2.
    pub fn discharged(&self) -> Vec<String> {
        (self.low.actions().iter().zip(&self.labels))
            .filter(|(_, l)| matches!(l, Label::Stutter { discharged: true }))
            .map(|(a, _)| a.name.clone())
            .collect()
    }

    /// Checks (R-init) and, on a search of `L` under `caps`, (R-step).
    pub fn check(&self, caps: Caps) -> Outcome {
        let (l, h) = (&self.low, &self.high);
        let mut out = Outcome {
            discharged: self.discharged(),
            ..Outcome::default()
        };
        let high_init: HashSet<State> = h.initial_states().into_iter().collect();
        let low_init = l.initial_states();
        out.initial = low_init.len();
        if let Some(s) = low_init
            .iter()
            .find(|s| !high_init.contains(&self.project(s)))
        {
            out.failures.push(Failure {
                kind: FailureKind::Init,
                action: String::new(),
                trace: l.trace_from(s, &[]),
                image_trace: Vec::new(),
                image: self.show_high(&self.project(s)),
                image_change: Vec::new(),
                offered: Vec::new(),
            });
        }

        let run = l.clone().run_checking(caps.without_views(), Checks::none());
        out.states = run.states.len();
        out.complete = run.complete;
        if !run.complete {
            out.stopped = run
                .diags
                .iter()
                .find(|d| d.diag.severity() == super::Severity::Error)
                .map(|d| d.diag.name(&[]));
        }
        let mut offered: HashMap<State, Vec<(ActId, State)>> = HashMap::new();
        let mut failed: HashSet<ActId> = HashSet::new();
        for (from, to, act, params) in run.graph().bound_edges() {
            out.steps += 1;
            let label = &self.labels[act.index()];
            if matches!(label, Label::Stutter { discharged: true }) {
                out.discharged_steps += 1;
                continue;
            }
            let s = run.states.at(from as usize);
            let t = run.states.at(to as usize);
            let (ps, pt) = (self.project(&s), self.project(&t));
            let kind = match label {
                Label::Stutter { .. } => {
                    out.compared += 1;
                    if ps == pt {
                        continue;
                    }
                    FailureKind::Stutter
                }
                Label::Step { high, name } => {
                    out.mapped += 1;
                    let acts = &self.high_acts[high];
                    let moves = offered
                        .entry(ps.clone())
                        .or_insert_with(|| h.moves(&ps).map(|m| (m.act, m.next)).collect());
                    if moves.iter().any(|(a, n)| acts.contains(a) && *n == pt) {
                        continue;
                    }
                    FailureKind::Step { high: name.clone() }
                }
            };
            if !failed.insert(act) {
                continue;
            }
            // The trace of `L` to `s`, then the step.
            let path = run.path_to(from);
            let first = path.first().map_or(from, |e| e.from);
            let mut steps: Vec<super::reduce::Step> = (path.iter())
                .map(|e| {
                    let (a, p) = run.step(e);
                    (a, p.into(), run.states.at(e.to as usize).into())
                })
                .collect();
            let image_trace = (steps.iter())
                .filter_map(|(a, ..)| match &self.labels[a.index()] {
                    Label::Step { name, .. } => Some(name.clone()),
                    Label::Stutter { .. } => None,
                })
                .collect();
            steps.push((act, params.into(), t.into()));
            let start: State = run.states.at(first as usize).into();
            let offered_here = match &kind {
                FailureKind::Step { .. } => {
                    let acts = match label {
                        Label::Step { high, .. } => &self.high_acts[high],
                        Label::Stutter { .. } => unreachable!("a step failure has a mapped label"),
                    };
                    (offered[&ps].iter())
                        .filter(|(a, _)| acts.contains(a))
                        .map(|(_, n)| h.changes(&ps, n, |_, _| None))
                        .collect()
                }
                _ => Vec::new(),
            };
            out.failures.push(Failure {
                kind,
                action: l.actions()[act.index()].name.clone(),
                trace: l.trace_from(&start, &steps),
                image_trace,
                image: self.show_high(&ps),
                image_change: h.changes(&ps, &pt, |_, _| None),
                offered: offered_here,
            });
        }
        out
    }

    /// Decides `H`'s state rules and `after` assertions by its own search under `caps`, at
    /// the bounds the pair was built at, and says which of them hold of `L` read through `π`
    /// given `out`, the outcome of `check` (docs/theory/refinement.md, "What transfers and
    /// what does not"): with `L ⊑ʳ_{π,g} H`, a state rule `P` of `H` that holds on `Reach(H)`
    /// holds as `P ∘ π` on `Reach(L)` (Theorem R2), and an `after(b).assert(ψ)` that holds on
    /// `H` holds after every step of `L` mapped to `b` that changes the image (Corollary R3a).
    /// `H`'s temporal properties and `can_reach` goals are listed as not transferred.
    pub fn transfer(&self, out: &Outcome, caps: Caps) -> Transfer {
        let h = &self.high;
        let run = h.clone().run_checking(caps.without_views(), Checks::All);
        let broken: HashMap<&str, &super::StateDiag> = (run.diags.iter())
            .filter_map(|d| match &d.diag {
                super::StateDiag::ConstraintViolated { name, .. }
                | super::StateDiag::AfterAssertViolated { name, .. } => {
                    Some((name.as_str(), &d.diag))
                }
                _ => None,
            })
            .collect();
        let verdict = |name: &str| match broken.get(name) {
            Some(d) => HighVerdict::Broken(Box::new((*d).clone())),
            None if run.complete => HighVerdict::Holds,
            None => HighVerdict::Undecided,
        };
        let mut checks: Vec<HighCheck> = Vec::new();
        for inv in h.invariants() {
            if checks.iter().any(|c| c.name == inv.name) {
                continue;
            }
            checks.push(HighCheck {
                name: inv.name.clone(),
                after: None,
                verdict: verdict(&inv.name),
            });
        }
        for a in h.after_asserts() {
            if checks.iter().any(|c| c.name == a.name) {
                continue;
            }
            // The actions of `L` whose steps the assertion lands on: those mapped to its use
            // case.
            let mut low: Vec<String> = Vec::new();
            for (act, label) in self.low.actions().iter().zip(&self.labels) {
                if matches!(label, Label::Step { name, .. } if *name == a.anchor)
                    && !low.contains(&act.name)
                {
                    low.push(act.name.clone());
                }
            }
            checks.push(HighCheck {
                name: a.name.clone(),
                after: Some(AfterOn {
                    use_case: a.anchor.clone(),
                    low,
                }),
                verdict: verdict(&a.name),
            });
        }
        let mut kept: Vec<(String, Kept)> = (h.properties().iter())
            .map(|p| {
                let why = match p.formula.kind().is_liveness() {
                    true => Kept::Liveness,
                    false => Kept::Property,
                };
                (p.name.clone(), why)
            })
            .collect();
        kept.extend((h.reach_properties().iter()).map(|r| (r.name.clone(), Kept::CanReach)));
        Transfer {
            refines: out.refines(),
            states: run.states.len(),
            complete: run.complete,
            checks,
            kept,
        }
    }

    /// The present rows of a state of `H`, each with its columns and owners.
    pub fn show_high(&self, s: &StateSlice) -> String {
        show(&self.high, s)
    }
}

/// The present rows of `s`: `Order#1 {status=placed}`, comma-separated; `no row` when none.
pub fn show(ts: &TransitionSystem, s: &StateSlice) -> String {
    let mut rows = Vec::new();
    for e in ts.entity_ids() {
        let decl = ts.entity(e);
        for slot in 0..ts.slots(e) {
            if !s.is_present(ts, e, slot) {
                continue;
            }
            let fields: Vec<String> = (decl.columns.iter().chain(&decl.owners))
                .map(|v| {
                    format!(
                        "{}={}",
                        ts.field_name(*v),
                        ts.value_text(*v, s.get(ts, *v, slot))
                    )
                })
                .collect();
            rows.push(format!("{} {{{}}}", ts.inst(e, slot), fields.join(", ")));
        }
    }
    match rows.is_empty() {
        true => "no row".into(),
        false => rows.join(", "),
    }
}

fn domain_text(d: &Domain, ts: &TransitionSystem, base: super::types::Value) -> String {
    let values = match d {
        Domain::Enum(vs) => vs.join(" | "),
        Domain::NullableEnum(vs) => format!("null | {}", vs.join(" | ")),
        Domain::Bool => "false | true".into(),
        Domain::NullableBool => "null | false | true".into(),
        Domain::Nullable => "null | present".into(),
        Domain::Int => format!("0..{}", ts.bounds.int_max),
        Domain::NullableInt => format!("null | 0..{}", ts.bounds.int_max),
        Domain::Existence => "existence".into(),
        Domain::Instance { .. } => "a key".into(),
    };
    let base = super::view::AbstractValue::of(d, base).display();
    format!("{values}, default {base}")
}
