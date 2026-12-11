use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::narrow::id32;
use super::{
    view, AbstractValue, ActId, ActionOrigin, AxisKind, Caps, ComponentRun, EntId, LassoFault,
    Scope, StateDiag, StateSlice, Trace, TransitionSystem, Value, VarId, VarKind, VarSet,
};
use crate::access::actors_for_usecase;
use crate::model::{EntityKey, NodeRef, RelKind, ScreenKey, SemanticModel, UseCaseKey};
use crate::screen_flow::{screen_navigations, Navigation};

mod blockers;
pub use blockers::ActionBlocker;

#[derive(Debug, Clone)]
pub struct ScreenStateView {
    pub screen_id: String,
    pub screen_label: String,
    pub entities: Vec<String>,
    pub fields: Vec<ScreenFieldInfo>,
    pub navigations: Vec<ScreenNavInfo>,
    pub axes: Vec<ScreenAxis>,
    pub states: Vec<ReachableScreenState>,
    pub truncated: bool,
    pub diagnostics: Vec<StateDiag>,
}

#[derive(Debug, Clone)]
pub struct ScreenFieldInfo {
    pub id: String,
    pub label: String,
    pub access: Option<String>,
    pub required: Option<bool>,
    pub source: Option<String>,
    pub mapped_entity: Option<String>,
    pub mapped_column: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ScreenNavInfo {
    pub to_screen: String,
    pub to_label: String,
    pub via_usecase: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ScreenAxis {
    pub key: String,
    pub entity: String,
    pub slot: usize,
    pub source: ScreenAxisSource,
    pub kind: AxisKind,
}

#[derive(Debug, Clone)]
pub enum ScreenAxisSource {
    Existence,
    Column {
        column: String,
    },
    RunMark {
        usecase: String,
        step: usize,
    },
    Event {
        event: String,
        handler: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub struct ReachableScreenState {
    pub idx: usize,
    pub values: BTreeMap<String, AbstractValue>,
    pub is_initial: bool,
    pub is_terminal: bool,
    pub witness: Option<Trace>,
    pub actions: Vec<ScreenActionState>,
}

#[derive(Debug, Clone)]
pub struct ScreenActionState {
    pub usecase_id: String,
    pub usecase_label: String,
    pub actors: Vec<String>,
    pub read_only: bool,
    pub enabled: bool,
    pub active_steps: Vec<String>,
    pub navigates_to: Vec<String>,
    pub blocked_by: Vec<ActionBlocker>,
}

/// Project the built lifecycle onto each requested screen, independently, in the supplied order.
pub fn derive_screen_states(
    model: &SemanticModel,
    ts: &TransitionSystem,
    scope: &Scope,
    screens: &[ScreenKey],
    caps: Caps,
) -> Vec<ScreenStateView> {
    let reachable =
        (!scope.bucs.is_empty()).then(|| crate::resolver::reachable_from_bucs(model, &scope.bucs));
    let in_scope = |uc| {
        !scope.without.contains(&uc)
            && reachable
                .as_ref()
                .is_none_or(|nodes| nodes.contains(&NodeRef::UseCase(uc)))
    };
    let navs = screen_navigations(model);
    screens
        .iter()
        .map(|&screen| {
            let navs: Vec<_> = navs.iter().filter(|n| n.from == screen).copied().collect();
            let spec = ScreenSpec::new(model, ts, screen, &navs, in_scope);
            spec.project(model, ts, caps)
        })
        .collect()
}

struct ScreenSpec {
    screen: ScreenKey,
    entities: BTreeSet<EntityKey>,
    fields: Vec<ScreenFieldInfo>,
    navs: Vec<Navigation>,
    usecases: BTreeMap<UseCaseKey, UseCaseSpec>,
}

struct UseCaseSpec {
    reads: BTreeSet<EntityKey>,
    actors: Vec<String>,
    navigates_to: BTreeSet<String>,
}

impl ScreenSpec {
    fn new(
        model: &SemanticModel,
        ts: &TransitionSystem,
        screen: ScreenKey,
        navs: &[Navigation],
        in_scope: impl Fn(UseCaseKey) -> bool,
    ) -> Self {
        let node = NodeRef::Screen(screen);
        let mut fields = Vec::new();
        let mut entities = BTreeSet::new();
        let mut bound = BTreeSet::new();
        for r in &model.relations {
            match (&r.kind, &r.from, &r.to) {
                (RelKind::Shows, from, NodeRef::Entity(entity)) if *from == node => {
                    entities.insert(*entity);
                }
                (RelKind::Displays, NodeRef::UseCase(uc), to) if *to == node => {
                    bound.insert(*uc);
                }
                (RelKind::Contains, from, NodeRef::Field(field)) if *from == node => {
                    let mapping = model.field_mappings.iter().find(|m| m.field == *field);
                    if let Some(m) = mapping {
                        entities.insert(m.entity);
                    }
                    let f = &model.fields[*field];
                    fields.push(ScreenFieldInfo {
                        id: f.id.clone(),
                        label: f.label.clone(),
                        access: f.access.clone(),
                        required: f.required,
                        source: f.source.clone(),
                        mapped_entity: mapping.map(|m| model.entities[m.entity].id.clone()),
                        mapped_column: mapping.map(|m| m.column.clone()),
                    });
                }
                _ => {}
            }
        }
        bound.extend(navs.iter().filter_map(|n| n.via));
        let fallback = entities.is_empty();
        let mut usecases = BTreeMap::new();
        for uc in bound.into_iter().filter(|&uc| in_scope(uc)) {
            let mut reads = BTreeSet::new();
            let node = NodeRef::UseCase(uc);
            let apis: HashSet<_> = model
                .relations
                .iter()
                .filter(|r| r.from == node && r.kind == RelKind::Invokes)
                .map(|r| &r.to)
                .collect();
            for r in &model.relations {
                let NodeRef::Entity(e) = r.to else { continue };
                if r.from != node && !apis.contains(&r.from) {
                    continue;
                }
                match r.kind {
                    RelKind::Reads => {
                        reads.insert(e);
                        if fallback {
                            entities.insert(e);
                        }
                    }
                    RelKind::Creates | RelKind::Updates | RelKind::Deletes if fallback => {
                        entities.insert(e);
                    }
                    _ => {}
                }
            }
            let navigates_to = navs
                .iter()
                .filter(|n| n.via == Some(uc))
                .map(|n| model.screens[n.to].id.clone())
                .collect();
            let mut actors: Vec<_> = actors_for_usecase(model, uc)
                .into_iter()
                .map(|a| model.actors[a].id.clone())
                .collect();
            actors.sort();
            usecases.insert(
                uc,
                UseCaseSpec {
                    reads,
                    actors,
                    navigates_to,
                },
            );
        }
        if fallback {
            for action in ts.actions() {
                if let ActionOrigin::UseCase { uc, .. } = action.origin {
                    if usecases.contains_key(&uc) {
                        entities.extend(action.params.iter().filter_map(|p| {
                            p.role.is_written().then_some(ts.entity(p.entity).key)
                        }));
                    }
                }
            }
        }
        Self {
            screen,
            entities,
            fields,
            navs: navs.to_vec(),
            usecases,
        }
    }

    fn bound(&self, ts: &TransitionSystem, act: ActId) -> Option<UseCaseKey> {
        match ts.actions()[act.index()].origin {
            ActionOrigin::UseCase { uc, .. } if self.usecases.contains_key(&uc) => Some(uc),
            _ => None,
        }
    }

    fn project(self, model: &SemanticModel, ts: &TransitionSystem, caps: Caps) -> ScreenStateView {
        let screen = &model.screens[self.screen];
        let mut seed = VarSet::new();
        for e in ts.entities() {
            if self.entities.contains(&e.key) {
                seed.insert(e.exists);
                seed.extend(&e.columns);
            } else if self.usecases.values().any(|uc| uc.reads.contains(&e.key)) {
                seed.insert(e.exists);
            }
        }
        let keep = ts
            .action_ids()
            .filter(|&a| self.bound(ts, a).is_some())
            .collect();
        let cone = ts.screen_cone(seed, keep);
        let local = ts.restrict_to(&cone.vars, &cone.keep);
        let mut acts: BTreeMap<UseCaseKey, Vec<ActId>> = BTreeMap::new();
        for a in local.action_ids() {
            if let Some(uc) = self.bound(&local, a) {
                acts.entry(uc).or_default().push(a);
            }
        }
        let layout = Layout::new(&local, &self.entities, acts.values().flatten().copied());
        let mut patterns = Patterns::default();
        let theoretical_bound = layout.bound(&local);
        let run = local.run_projecting(caps, &mut |s| {
            matches!(
                patterns.admit(layout.key(s), caps.patterns),
                Admission::CapReached
            )
            .then_some(StateDiag::PatternCapReached {
                cap: caps.patterns,
                bound: theoretical_bound,
            })
        });
        let mut diagnostics: Vec<_> = run.diags.iter().map(|d| d.diag.clone()).collect();
        let mut usecases: Vec<_> = self.usecases.into_iter().collect();
        usecases.sort_by_key(|(uc, _)| &model.use_cases[*uc].id);
        let navigations = self
            .navs
            .iter()
            .map(|n| ScreenNavInfo {
                to_screen: model.screens[n.to].id.clone(),
                to_label: model.screens[n.to].label.clone(),
                via_usecase: n.via.map(|uc| model.use_cases[uc].id.clone()),
            })
            .collect::<Vec<_>>();
        let mut entities: Vec<_> = self
            .entities
            .iter()
            .map(|k| model.entities[*k].id.clone())
            .collect();
        entities.sort();
        patterns.read_moves(&run, &acts);
        let states = patterns
            .reached
            .into_iter()
            .enumerate()
            .map(|(idx, pattern)| {
                let actions = usecases
                    .iter()
                    .map(|(uc, spec)| {
                        spec.state(
                            model,
                            *uc,
                            &run,
                            &pattern,
                            acts.get(uc).map_or(&[], Vec::as_slice),
                        )
                    })
                    .collect::<Vec<_>>();
                let at = id32(pattern.members[0]);
                let witness = match run.trace_to(at) {
                    Ok(trace) => Some(trace),
                    Err(error) => {
                        diagnostics.push(StateDiag::TraceFault {
                            name: format!("Witness_{}_{}", screen.id, idx),
                            fault: LassoFault::Replay(error),
                        });
                        None
                    }
                };
                let can_navigate = |to: &str| to != screen.id;
                let leaves_screen = self
                    .navs
                    .iter()
                    .any(|n| n.via.is_none() && n.to != self.screen)
                    || actions
                        .iter()
                        .any(|a| a.enabled && a.navigates_to.iter().any(|to| can_navigate(to)));
                let first = run.states.at(pattern.members[0]);
                let at_end = layout.at_end(&run.system, &first);
                ReachableScreenState {
                    idx,
                    values: layout.values(&run.system, &first),
                    is_initial: run.parent(at).is_none(),
                    is_terminal: !leaves_screen && (at_end || run.complete && !pattern.changes),
                    witness,
                    actions,
                }
            })
            .collect();
        ScreenStateView {
            screen_id: screen.id.clone(),
            screen_label: screen.label.clone(),
            entities,
            fields: self.fields,
            navigations,
            axes: layout.cells.into_iter().map(|cell| cell.axis).collect(),
            states,
            truncated: !run.complete,
            diagnostics,
        }
    }
}

#[derive(Default)]
struct Patterns {
    ids: HashMap<Vec<Value>, usize>,
    reached: Vec<Pattern>,
    at_pattern: Vec<usize>,
}

struct Pattern {
    members: Vec<usize>,
    enabled: HashSet<ActId>,
    changes: bool,
}

enum Admission {
    Admitted,
    CapReached,
}

impl Patterns {
    fn admit(&mut self, key: Vec<Value>, limit: usize) -> Admission {
        let next = self.reached.len();
        let idx = match self.ids.entry(key) {
            std::collections::hash_map::Entry::Occupied(e) => *e.get(),
            std::collections::hash_map::Entry::Vacant(e) if next < limit => {
                self.reached.push(Pattern {
                    members: Vec::new(),
                    enabled: HashSet::new(),
                    changes: false,
                });
                e.insert(next);
                next
            }
            std::collections::hash_map::Entry::Vacant(_) => return Admission::CapReached,
        };
        self.reached[idx].members.push(self.at_pattern.len());
        self.at_pattern.push(idx);
        Admission::Admitted
    }

    fn read_moves(&mut self, run: &ComponentRun, acts: &BTreeMap<UseCaseKey, Vec<ActId>>) {
        let bound: HashSet<_> = acts.values().flatten().copied().collect();
        for edge in run.edges() {
            let from = self.at_pattern[edge.from as usize];
            let to = self.at_pattern[edge.to as usize];
            let (act, _) = run.step(edge);
            let pattern = &mut self.reached[from];
            pattern.changes |= from != to;
            if bound.contains(&act) {
                pattern.enabled.insert(act);
            }
        }
    }
}

impl UseCaseSpec {
    fn state(
        &self,
        model: &SemanticModel,
        uc: UseCaseKey,
        run: &ComponentRun,
        pattern: &Pattern,
        acts: &[ActId],
    ) -> ScreenActionState {
        let ts = &run.system;
        let read_only = acts.is_empty();
        let active_steps: BTreeSet<_> = acts
            .iter()
            .filter(|&&a| {
                pattern.enabled.contains(&a)
                    || !run.complete
                        && pattern
                            .members
                            .iter()
                            .any(|&at| !ts.moves_of(&run.states.at(at), a).is_empty())
            })
            .map(|a| ts.actions()[a.index()].name.clone())
            .collect();
        let reads: Vec<_> = ts
            .entity_ids()
            .filter(|&e| self.reads.contains(&ts.entity(e).key))
            .collect();
        let enabled = if read_only {
            reads.is_empty()
                || pattern.members.iter().any(|&at| {
                    let s = run.states.at(at);
                    reads
                        .iter()
                        .any(|&e| (0..ts.slots(e)).any(|slot| s.is_present(ts, e, slot)))
                })
        } else {
            !active_steps.is_empty()
        };
        let blocked_by = if enabled {
            Vec::new()
        } else if read_only {
            reads
                .iter()
                .map(|&e| ActionBlocker::EntityAbsent {
                    entity: ts.entity(e).id.clone(),
                })
                .collect()
        } else {
            blockers::explain(model, ts, &run.states.at(pattern.members[0]), acts)
        };
        ScreenActionState {
            usecase_id: model.use_cases[uc].id.clone(),
            usecase_label: model.use_cases[uc].label.clone(),
            actors: self.actors.clone(),
            read_only,
            enabled,
            active_steps: active_steps.into_iter().collect(),
            navigates_to: self.navigates_to.iter().cloned().collect(),
            blocked_by,
        }
    }
}

struct Layout {
    cells: Vec<Cell>,
    entities: Vec<EntId>,
}

struct Cell {
    axis: ScreenAxis,
    var: VarId,
    offset: usize,
    exists_at: Option<usize>,
}

const EXISTENCE: [&str; 3] = ["absent", "present", "deleted"];

impl Layout {
    fn new(
        ts: &TransitionSystem,
        entities: &BTreeSet<EntityKey>,
        acts: impl Iterator<Item = ActId>,
    ) -> Self {
        let mut visible: Vec<_> = ts
            .entity_ids()
            .filter(|&e| entities.contains(&ts.entity(e).key))
            .collect();
        visible.sort_by_key(|&e| &ts.entity(e).id);
        let mut cells = Vec::new();
        for &e in &visible {
            let decl = ts.entity(e);
            for slot in 0..ts.slots(e) {
                let prefix = slot_name(ts, e, slot);
                cells.push(Cell::new(
                    ts,
                    decl.exists,
                    slot,
                    format!("{prefix}.@exists"),
                    ScreenAxisSource::Existence,
                ));
                for &var in &decl.columns {
                    let column = ts.var_name(var);
                    cells.push(Cell::new(
                        ts,
                        var,
                        slot,
                        format!("{prefix}.{column}"),
                        ScreenAxisSource::Column { column },
                    ));
                }
            }
        }
        let mut workflows = Vec::new();
        let mut counts = BTreeMap::<String, usize>::new();
        let mut marks = VarSet::new();
        for a in acts {
            let a = &ts.actions()[a.index()];
            marks.extend(ts.step_reads(a));
            marks.extend(ts.action_writes(a));
        }
        for var in marks {
            let (e, axes): (_, Vec<_>) = match &ts.var(var).kind {
                VarKind::Run { entity, usecase } => (
                    *entity,
                    (1..ts.var(var).domain.size(ts))
                        .map(|step| {
                            (
                                format!("run_mark:{usecase}:{step}"),
                                ScreenAxisSource::RunMark {
                                    usecase: usecase.clone(),
                                    step,
                                },
                            )
                        })
                        .collect(),
                ),
                VarKind::Raised {
                    entity,
                    event,
                    handler,
                } => (
                    *entity,
                    vec![(
                        format!("event:{event}"),
                        ScreenAxisSource::Event {
                            event: event.clone(),
                            handler: handler.clone(),
                        },
                    )],
                ),
                _ => continue,
            };
            for (key, source) in axes {
                *counts.entry(key.clone()).or_default() += ts.slots(e);
                workflows.push((var, e, key, source));
            }
        }
        for (var, e, key, source) in workflows {
            for slot in 0..ts.slots(e) {
                let mut key = key.clone();
                if counts[&key] > 1 {
                    key.push_str(&format!("@{}", slot_name(ts, e, slot)));
                    if let ScreenAxisSource::Event {
                        handler: Some(uc), ..
                    } = &source
                    {
                        key.push_str(&format!(":{uc}"));
                    }
                }
                cells.push(Cell::new(ts, var, slot, key, source.clone()));
            }
        }
        Self {
            cells,
            entities: visible,
        }
    }

    fn key(&self, s: &StateSlice) -> Vec<Value> {
        self.cells.iter().map(|c| c.read(s)).collect()
    }

    fn bound(&self, ts: &TransitionSystem) -> usize {
        self.cells
            .iter()
            .map(|c| match c.axis.source {
                ScreenAxisSource::RunMark { .. } => 2,
                _ => ts.var(c.var).domain.size(ts),
            })
            .fold(1usize, usize::saturating_mul)
    }

    fn values(&self, ts: &TransitionSystem, first: &StateSlice) -> BTreeMap<String, AbstractValue> {
        self.cells
            .iter()
            .map(|c| {
                let v = c.read(first);
                let value = match c.axis.source {
                    ScreenAxisSource::Existence => {
                        AbstractValue::Enum(EXISTENCE[usize::from(v.0)].into())
                    }
                    ScreenAxisSource::RunMark { .. } => AbstractValue::Bool(v == Value::TRUE),
                    _ if !c.row_present(first) => AbstractValue::Null,
                    _ => AbstractValue::of(&ts.var(c.var).domain, v),
                };
                (c.axis.key.clone(), value)
            })
            .collect()
    }

    fn at_end(&self, ts: &TransitionSystem, s: &StateSlice) -> bool {
        let ended = |e| {
            (0..ts.slots(e)).all(|slot| {
                let decl = ts.entity(e);
                match s.get(ts, decl.exists, slot) {
                    Value::DELETED => true,
                    Value::PRESENT => {
                        let ends = || decl.columns.iter().filter(|&&v| !ts.var(v).ends.is_empty());
                        ends().next().is_some()
                            && ends().all(|&v| ts.var(v).ends.contains(&s.get(ts, v, slot)))
                    }
                    _ => false,
                }
            })
        };
        !self.entities.is_empty()
            && self.entities.iter().copied().all(ended)
            && !self.cells.iter().any(|c| {
                matches!(c.axis.source, ScreenAxisSource::RunMark { .. })
                    && c.read(s) == Value::TRUE
            })
    }
}

impl Cell {
    fn new(
        ts: &TransitionSystem,
        var: VarId,
        slot: usize,
        key: String,
        source: ScreenAxisSource,
    ) -> Self {
        let ent = ts.var(var).kind.entity().expect("screen axis has a row");
        let exists_at = matches!(source, ScreenAxisSource::Column { .. })
            .then(|| ts.offset(ts.entity(ent).exists) + slot);
        let kind = match source {
            ScreenAxisSource::Existence => AxisKind::Enum(EXISTENCE.map(str::to_string).to_vec()),
            ScreenAxisSource::RunMark { .. } => AxisKind::Bool,
            _ => view::axis(ts, var).kind,
        };
        Self {
            axis: ScreenAxis {
                key,
                entity: ts.entity(ent).id.clone(),
                slot: slot + 1,
                source,
                kind,
            },
            var,
            offset: ts.offset(var) + slot,
            exists_at,
        }
    }

    fn read(&self, s: &StateSlice) -> Value {
        let raw = Value(s.0[self.offset]);
        match self.axis.source {
            ScreenAxisSource::RunMark { step, .. } => {
                if usize::from(raw.0) == step {
                    Value::TRUE
                } else {
                    Value::FALSE
                }
            }
            _ if !self.row_present(s) => Value::NULL,
            _ => raw,
        }
    }

    fn row_present(&self, s: &StateSlice) -> bool {
        self.exists_at.is_none_or(|at| s.0[at] == Value::PRESENT.0)
    }
}

fn slot_name(ts: &TransitionSystem, e: EntId, slot: usize) -> String {
    let entity = &ts.entity(e).id;
    if ts.slots(e) == 1 {
        entity.clone()
    } else {
        format!("{entity}[{}]", slot + 1)
    }
}
