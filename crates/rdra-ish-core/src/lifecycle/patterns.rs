//! The patterns of a set of actions, each enumerated on the cone its action reads and writes,
//! and a walk of the whole system that runs into every one of them
//! (docs/design/conformance-patterns.md).
//!
//! A pattern of an action is its binding, the cells a step of it at that binding reads and
//! writes as the state before holds them, and either the values it leaves in the cells it
//! writes or that the call is refused. Two states of the whole system that agree on those
//! cells run the action alike, so the walk takes one of them, where the whole system has one
//! state per combination of every cell. The cone of an action keeps every writer of what it
//! holds, so its reachable states are the projection of the whole system's.
//!
//! A run also meets, for each other column of a row the action binds, the value it holds: the
//! walk runs the action over each value of each of them once, though not over their
//! combinations, since a service that stores the whole row may lose one.
//!
//! The walk steps the whole system, never a cone: a cone only says where to go. Each pattern
//! is counted again from the states the walk took, and one it did not run into is a fault.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use super::cone::VarSet;
use super::explore::{Caps, Checks};
use super::expr::{State, StateSlice};
use super::narrow::id32;
use super::planted::dropped;
use super::types::{ActId, Action, Effect, VarId};
use super::TransitionSystem;
use crate::parallel::{in_parallel, jobs};

/// The most calls the varied traces make in all, and in one trace.
const VARIED_CALLS: usize = 16384;
const VARIED_LENGTH: usize = 32;
/// How many traces in a row may meet nothing new before the varied traces end.
const VARIED_STALE: usize = 32;

/// A pattern: its action, its binding, and the cells it reads and writes; or one other cell
/// of a row it binds, with its value.
pub(crate) type Key = (ActId, Box<[u8]>, Box<[u8]>);

/// The binding of a move, and the state it leaves.
type Move = (Box<[u8]>, State);

/// The first byte of a pattern's cells: what it is a pattern of.
const REFUSED: u8 = 0;
const RAN: u8 = 1;
const BESIDE: u8 = 2;

/// What the caller says of the system's actions.
pub trait CallRules: Sync {
    /// Whether the walk may take a move of `act`, and whether its patterns are to be covered.
    fn takes(&self, act: ActId) -> bool;
    fn covers(&self, act: ActId) -> bool;
    /// Whether the code that runs `act` makes this move of it from `pre` to `post`. The walk
    /// takes no other, has no pattern of one, and does not try the call as refused. The states
    /// are the whole system's, with what no cone of `act` holds as an initial state has it.
    fn makes(&self, act: ActId, params: &[u8], pre: &StateSlice, post: &StateSlice) -> bool {
        let _ = (act, params, pre, post);
        true
    }
    /// What [`CallRules::makes`] reads of a state for `act` that no step of `act` reads: every cone
    /// with `act` in it holds these.
    fn makes_by(&self, act: ActId) -> Vec<VarId> {
        let _ = act;
        Vec::new()
    }
    /// The columns of the rows `act` binds that code which runs it reads though the model does
    /// not, each with its param: a function taken by the state of a row, where the model runs
    /// the action from every state.
    fn also_reads(&self, act: ActId) -> Vec<(VarId, u8)>;
    /// The bindings of `act` whose call is to be tried as refused in `state`, a state of the
    /// whole system, where `moves` says whether `act` has a move at a binding. It may read
    /// only what a step of `act` at the binding reads and `also_reads`.
    fn refused(
        &self,
        act: ActId,
        state: &StateSlice,
        moves: &dyn Fn(&[u8]) -> bool,
    ) -> Vec<Box<[u8]>>;
}

/// A move of a cone the walk may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallEdge {
    pub from: u32,
    pub to: u32,
    binding: u32,
}

/// The cone of one or more actions, explored.
pub struct CallCone {
    vars: VarSet,
    /// The covered actions this cone enumerates.
    own: BTreeSet<ActId>,
    pub complete: bool,
    states: Vec<State>,
    bindings: Vec<(ActId, Box<[u8]>)>,
    edges: Vec<CallEdge>,
    /// Per state, where its edges start in `edges`.
    first: Vec<usize>,
    /// The moves the code does not make ([`CallRules::makes`]), by state.
    unmade: HashSet<(u32, ActId, Box<[u8]>)>,
    index: HashMap<State, u32>,
    /// Per state the taken moves reach: the edge that found it, `None` for an initial state.
    parent: Vec<Option<Option<usize>>>,
}

/// One step of the walk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WalkStep {
    /// A new trace from an initial state.
    Start(State),
    Call {
        act: ActId,
        params: Box<[u8]>,
        to: State,
    },
    /// A call the current state refuses.
    Refused { act: ActId, params: Box<[u8]> },
}

/// The walk, and what it covers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Walk {
    pub steps: Vec<WalkStep>,
    /// Where the varied traces start in `steps`: they cover no new pattern.
    pub varied: usize,
    /// The patterns that run and those refused.
    pub ran: usize,
    pub refused: usize,
}

/// A fault of this module, never of the model: a cone's move the whole system does not have,
/// or a pattern the walk did not run into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WalkFault {
    NoSuchMove { action: String },
    Missed { patterns: usize },
}

impl std::fmt::Display for WalkFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WalkFault::NoSuchMove { action } => {
                write!(f, "the whole system lacks a move of {action} its cone has")
            }
            WalkFault::Missed { patterns } => write!(f, "the walk misses {patterns} patterns"),
        }
    }
}

impl CallCone {
    pub fn len(&self) -> usize {
        self.states.len()
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// The covered actions that run from some state of the cone.
    pub fn runs(&self) -> BTreeSet<ActId> {
        let ran = self.edges.iter().map(|e| self.call(e).0);
        ran.filter(|a| self.own.contains(a)).collect()
    }

    pub fn own(&self) -> impl Iterator<Item = ActId> + '_ {
        self.own.iter().copied()
    }

    /// The states the taken moves reach, in BFS order.
    pub fn reached(&self) -> impl Iterator<Item = u32> + '_ {
        (0..id32(self.states.len())).filter(|s| self.parent[*s as usize].is_some())
    }

    pub fn edges_from(&self, at: u32) -> &[CallEdge] {
        &self.edges[self.first[at as usize]..self.first[at as usize + 1]]
    }

    pub fn call(&self, edge: &CallEdge) -> (ActId, &[u8]) {
        let (act, params) = &self.bindings[edge.binding as usize];
        (*act, params)
    }

    /// Whether `act` has a move at `params` from the state, one the code does not make too.
    pub fn moves(&self, at: u32, act: ActId, params: &[u8]) -> bool {
        let made = (self.edges_from(at).iter()).any(|e| self.call(e) == (act, params));
        made || (!self.unmade.is_empty()) && self.unmade.contains(&(at, act, params.into()))
    }

    /// The initial state and the calls of a shortest path to `at`.
    fn path_to(&self, mut at: u32) -> (u32, Vec<CallEdge>) {
        let mut path = Vec::new();
        while let Some(Some(i)) = self.parent[at as usize] {
            path.push(self.edges[i]);
            at = self.edges[i].from;
        }
        path.reverse();
        (at, path)
    }
}

/// The cells of an action's step at one binding: those it reads or writes, and those it
/// writes.
struct Cells {
    footprint: Vec<usize>,
    written: Vec<usize>,
    /// The other columns of the rows it binds.
    beside: Vec<usize>,
}

/// The cells of each action and binding asked for, computed once.
struct Footprints<'r> {
    rules: &'r dyn CallRules,
    cells: HashMap<(ActId, Box<[u8]>), Cells>,
}

impl<'r> Footprints<'r> {
    fn new(rules: &'r dyn CallRules) -> Self {
        Footprints {
            rules,
            cells: HashMap::new(),
        }
    }

    fn cells(&mut self, ts: &TransitionSystem, act: ActId, params: &[u8]) -> &Cells {
        let rules = self.rules;
        self.cells.entry((act, params.into())).or_insert_with(|| {
            let action = &ts.actions()[act.index()];
            let written = ts.bound_writes(action, params);
            let mut footprint = ts.step_cells(action, params);
            footprint.extend(&written);
            footprint.extend(
                (rules.also_reads(act).into_iter())
                    .map(|(var, p)| ts.offset(var) + usize::from(params[usize::from(p)])),
            );
            footprint.sort_unstable();
            footprint.dedup();
            let beside: BTreeSet<usize> = (action.params.iter().zip(params))
                .flat_map(|(p, slot)| {
                    (ts.entity(p.entity).columns.iter())
                        .map(move |v| ts.offset(*v) + usize::from(*slot))
                })
                .filter(|c| footprint.binary_search(c).is_err())
                .collect();
            Cells {
                footprint,
                written,
                beside: beside.into_iter().collect(),
            }
        })
    }

    /// The patterns of a move from `pre` to `post`: the one of its footprint first.
    fn ran(
        &mut self,
        ts: &TransitionSystem,
        act: ActId,
        params: &[u8],
        pre: &StateSlice,
        post: &StateSlice,
    ) -> Vec<Key> {
        let cells = self.cells(ts, act, params);
        let value = |kind: u8, of: &mut dyn Iterator<Item = u8>| -> Key {
            (
                act,
                params.into(),
                std::iter::once(kind).chain(of).collect(),
            )
        };
        let before = cells.footprint.iter().map(|c| pre.0[*c]);
        let mut run = before.chain(cells.written.iter().map(|c| post.0[*c]));
        let mut out = vec![value(RAN, &mut run)];
        out.extend((cells.beside.iter()).map(|c| {
            let at = id32(*c).to_le_bytes();
            value(BESIDE, &mut at.into_iter().chain([pre.0[*c]]))
        }));
        out
    }

    /// The pattern of a call `pre` refuses.
    fn refused(
        &mut self,
        ts: &TransitionSystem,
        act: ActId,
        params: &[u8],
        pre: &StateSlice,
    ) -> Key {
        let cells = self.cells(ts, act, params);
        let before = cells.footprint.iter().map(|c| pre.0[*c]);
        let value = std::iter::once(REFUSED).chain(before).collect();
        (act, params.into(), value)
    }
}

/// Every cone of the covered actions, over one whole system.
pub struct CallCones<'a> {
    ts: &'a TransitionSystem,
    base: State,
    cones: Vec<CallCone>,
}

/// The actions a cone keeps, and the covered ones it enumerates.
type Shared = (BTreeSet<ActId>, BTreeSet<ActId>);

impl TransitionSystem {
    /// The cells a step of `action` writes under `binding`.
    fn bound_writes(&self, action: &Action, binding: &[u8]) -> Vec<usize> {
        let slot = |p: &u8| usize::from(binding[usize::from(*p)]);
        let mut out = BTreeSet::new();
        for eff in &action.effects {
            match eff {
                Effect::Create { param } | Effect::Delete { param } => {
                    for var in self.effect_writes(action, eff) {
                        out.insert(self.offset(var) + slot(param));
                    }
                }
                Effect::Assign { var, param, .. }
                | Effect::Transition { var, param, .. }
                | Effect::Choose { var, param, .. } => {
                    out.insert(self.offset(*var) + slot(param));
                }
                Effect::Tick => out.extend(self.now().map(|n| self.offset(n))),
                Effect::Each(e) => {
                    for var in e.writes() {
                        let at = self.offset(var);
                        out.extend(at..at + self.slots_of(&self.var(var).kind));
                    }
                }
            }
        }
        out.into_iter().collect()
    }

    /// The cone that decides every pattern of `act`: what a step of it reads and writes, with
    /// every action that writes into the cone kept, and the slots those create.
    fn call_cone(&self, act: ActId, rules: &dyn CallRules) -> (VarSet, BTreeSet<ActId>) {
        let action = &self.actions()[act.index()];
        let mut seed = self.step_reads(action);
        seed.extend(self.action_writes(action));
        seed.extend(rules.also_reads(act).into_iter().map(|(var, _)| var));
        for p in &action.params {
            let row = self.entity(p.entity);
            seed.insert(row.exists);
            seed.extend(&row.columns);
        }
        let own = BTreeSet::from([act]);
        let keep = if dropped("call_cone_writers") {
            own
        } else {
            let mut keep = own;
            loop {
                seed.extend(keep.iter().flat_map(|a| rules.makes_by(*a)));
                let held = seed.len();
                keep = self.keep_writers(&mut seed, keep, true);
                let asked = keep.iter().flat_map(|a| rules.makes_by(*a));
                if seed.len() == held && asked.into_iter().all(|v| seed.contains(&v)) {
                    break keep;
                }
            }
        };
        (self.cone(&seed, &keep), keep)
    }

    /// The cones of the actions `rules` covers, each explored to at most `cap` states.
    pub fn call_cones(&self, rules: &dyn CallRules, cap: usize) -> CallCones<'_> {
        let mut by_vars: BTreeMap<VarSet, Shared> = BTreeMap::new();
        for act in self.action_ids().filter(|a| rules.covers(*a)) {
            let (vars, keep) = self.call_cone(act, rules);
            let (kept, own) = by_vars.entry(vars).or_default();
            kept.extend(keep);
            own.insert(act);
        }
        self.explored_cones(by_vars, rules, cap)
    }

    /// The covered actions of `rules` on one cone that holds every var and action: the runs of
    /// the whole system, which the cones of [`Self::call_cones`] stand for.
    #[cfg(test)]
    pub(crate) fn whole_call_cone(&self, rules: &dyn CallRules, cap: usize) -> CallCones<'_> {
        let own = self.action_ids().filter(|a| rules.covers(*a)).collect();
        let all = (self.action_ids().collect(), own);
        let vars = self.var_ids().collect();
        self.explored_cones(BTreeMap::from([(vars, all)]), rules, cap)
    }

    /// `base` with what a state of the cone of `vars` holds.
    fn whole_state(&self, base: &State, vars: &VarSet, state: &State) -> State {
        let mut out = base.clone();
        let mut from = 0;
        for &v in vars {
            let width = self.slots_of(&self.var(v).kind);
            let to = self.offset(v);
            out.0[to..to + width].copy_from_slice(&state.0[from..from + width]);
            from += width;
        }
        out
    }

    fn explored_cones(
        &self,
        by_vars: BTreeMap<VarSet, Shared>,
        rules: &dyn CallRules,
        cap: usize,
    ) -> CallCones<'_> {
        let caps = Caps::new(1, cap).without_views();
        let base = self.initial_states().swap_remove(0);
        // Each cone is a run of its own, so they go side by side, as the cones of `check` do.
        let cones = in_parallel(
            by_vars.into_iter().collect(),
            jobs(),
            |(vars, (keep, own))| {
                let run = self
                    .restrict_to(&vars, &keep)
                    .run_checking(caps, Checks::none());
                let n = run.states.len();
                let states: Vec<State> = (0..n).map(|i| State(run.states.at(i).0.into())).collect();
                let mut interned: HashMap<(ActId, Box<[u8]>), u32> = HashMap::new();
                let mut bindings = Vec::new();
                let mut edges: Vec<CallEdge> = Vec::new();
                let mut unmade = HashSet::new();
                for edge in run.edges() {
                    let (act, params) = run.step(edge);
                    // The action in the whole system.
                    let act = run.system.actions()[act.index()].source;
                    if !rules.takes(act) {
                        continue;
                    }
                    let whole = |s: u32| self.whole_state(&base, &vars, &states[s as usize]);
                    if !rules.makes(act, params, &whole(edge.from), &whole(edge.to)) {
                        unmade.insert((edge.from, act, params.into()));
                        continue;
                    }
                    let binding = *interned.entry((act, params.into())).or_insert_with(|| {
                        bindings.push((act, params.into()));
                        id32(bindings.len() - 1)
                    });
                    edges.push(CallEdge {
                        from: edge.from,
                        to: edge.to,
                        binding,
                    });
                }
                edges.sort_by_key(|e| e.from);
                let first = (0..=n)
                    .map(|s| edges.partition_point(|e| (e.from as usize) < s))
                    .collect();
                let mut parent = vec![None; n];
                for s in (0..id32(n)).filter(|s| run.parent(*s).is_none()) {
                    parent[s as usize] = Some(None);
                }
                let index = (0..).zip(&states).map(|(i, s)| (s.clone(), i)).collect();
                let mut cone = CallCone {
                    vars,
                    own,
                    complete: run.complete,
                    states,
                    bindings,
                    edges,
                    first,
                    unmade,
                    index,
                    parent,
                };
                cone.reach();
                cone
            },
        );
        CallCones {
            ts: self,
            base,
            cones,
        }
    }
}

impl CallCone {
    /// Fills `parent` in from the initial states, along the moves the walk may take.
    fn reach(&mut self) {
        let mut queue: VecDeque<u32> = self.reached().collect();
        while let Some(s) = queue.pop_front() {
            for i in self.first[s as usize]..self.first[s as usize + 1] {
                let to = self.edges[i].to;
                if self.parent[to as usize].is_none() {
                    self.parent[to as usize] = Some(Some(i));
                    queue.push_back(to);
                }
            }
        }
    }
}

/// What the walk still has to do in one cone.
struct Todo {
    /// Per edge, the patterns it runs; none for an action the cone does not own.
    runs: Vec<Box<[u32]>>,
    /// Per state, the patterns refused there, with the call.
    refused: Vec<Vec<(u32, u32)>>,
    /// The calls `refused` names.
    calls: Vec<(ActId, Box<[u8]>)>,
    /// Per state, how many patterns not covered yet it has.
    open: Vec<u32>,
    /// How many patterns not covered yet the cone has.
    left: usize,
    /// Scratch of `nearest`: the search that saw each state last, and the edge it came by.
    seen: Vec<u32>,
    by: Vec<Option<usize>>,
}

/// Where a pattern can be met: its cone, and the states there.
struct Place {
    cone: usize,
    states: Vec<u32>,
}

/// Every pattern of the cones, numbered, and what a walk has to do to meet it.
struct Plan<'c> {
    ids: HashMap<Key, u32>,
    places: Vec<Place>,
    todo: Vec<Todo>,
    ran: usize,
    refused: usize,
    feet: Footprints<'c>,
}

struct Walker<'c, 'a> {
    cones: &'c CallCones<'a>,
    rules: &'c dyn CallRules,
    todo: Vec<Todo>,
    places: Vec<Place>,
    done: Vec<bool>,
    search: u32,
    feet: Footprints<'c>,
    /// The patterns met, counted from the whole system's states.
    met: HashSet<Key>,
    walk: Walk,
}

impl<'a> CallCones<'a> {
    pub fn cones(&self) -> &[CallCone] {
        &self.cones
    }

    /// A state of the whole system that holds what state `at` of `cone` holds, and elsewhere
    /// what an initial state does. It need not be reachable.
    pub fn whole(&self, cone: &CallCone, at: u32) -> State {
        (self.ts).whole_state(&self.base, &cone.vars, &cone.states[at as usize])
    }

    fn at(&self, cone: &CallCone, state: &StateSlice) -> Option<u32> {
        cone.index.get(&self.ts.project(state, &cone.vars)).copied()
    }

    /// The step of the whole system from `state` that `edge` of `cone` stands for.
    fn lift(
        &self,
        cone: &CallCone,
        edge: &CallEdge,
        state: &StateSlice,
    ) -> Result<State, WalkFault> {
        let (act, params) = cone.call(edge);
        self.ts
            .moves_of(state, act)
            .into_iter()
            .find(|(p, next)| **p == *params && self.at(cone, next) == Some(edge.to))
            .map(|(_, next)| next)
            .ok_or_else(|| WalkFault::NoSuchMove {
                action: self.ts.actions()[act.index()].name.clone(),
            })
    }

    fn initial(&self, cone: &CallCone, root: u32) -> State {
        self.ts
            .initial_states()
            .into_iter()
            .find(|s| self.at(cone, s) == Some(root))
            .expect("a cone's initial state is the projection of one")
    }

    /// A trace of the whole system into state `at` of `cone`.
    pub fn trace_to(&self, cone: &CallCone, at: u32) -> Result<Vec<WalkStep>, WalkFault> {
        let (root, path) = cone.path_to(at);
        let mut here = self.initial(cone, root);
        let mut out = vec![WalkStep::Start(here.clone())];
        for edge in &path {
            here = self.lift(cone, edge, &here)?;
            let (act, params) = cone.call(edge);
            out.push(WalkStep::Call {
                act,
                params: params.into(),
                to: here.clone(),
            });
        }
        Ok(out)
    }

    /// The step of the whole system from `state` that `edge` stands for.
    pub fn step(
        &self,
        cone: &CallCone,
        edge: &CallEdge,
        state: &StateSlice,
    ) -> Result<State, WalkFault> {
        self.lift(cone, edge, state)
    }

    /// The patterns the cones hold, and where a walk can meet each. A cone that is not complete
    /// has no refused pattern: a state past its cap may have the move.
    fn plan<'c>(&'c self, rules: &'c dyn CallRules) -> Plan<'c> {
        let mut feet = Footprints::new(rules);
        let mut ids: HashMap<Key, u32> = HashMap::new();
        let mut places: Vec<Place> = Vec::new();
        let mut todo = Vec::new();
        let (mut ran, mut refused) = (0, 0);
        for (ci, cone) in self.cones.iter().enumerate() {
            let n = cone.states.len();
            let mut t = Todo {
                runs: vec![Box::default(); cone.edges.len()],
                refused: vec![Vec::new(); n],
                calls: Vec::new(),
                open: vec![0; n],
                left: 0,
                seen: vec![0; n],
                by: vec![None; n],
            };
            // An action is owned by one cone, so a pattern is met in one.
            let mut pattern = |key: Key, s: u32, t: &mut Todo| -> (u32, bool) {
                let fresh = !ids.contains_key(&key);
                let id = *ids.entry(key).or_insert_with(|| {
                    places.push(Place {
                        cone: ci,
                        states: Vec::new(),
                    });
                    t.left += 1;
                    id32(places.len() - 1)
                });
                let states = &mut places[id as usize].states;
                if states.last() != Some(&s) {
                    states.push(s);
                    t.open[s as usize] += 1;
                }
                (id, fresh)
            };
            let mut calls: HashMap<(ActId, Box<[u8]>), u32> = HashMap::new();
            for s in cone.reached() {
                let pre = self.whole(cone, s);
                let start = cone.first[s as usize];
                for (i, edge) in cone.edges_from(s).iter().enumerate() {
                    let (act, params) = cone.call(edge);
                    if !cone.own.contains(&act) {
                        continue;
                    }
                    let post = self.whole(cone, edge.to);
                    let keys = feet.ran(self.ts, act, params, &pre, &post);
                    let mut runs = Vec::with_capacity(keys.len());
                    for (k, key) in keys.into_iter().enumerate() {
                        let (id, fresh) = pattern(key, s, &mut t);
                        ran += usize::from(fresh && k == 0);
                        runs.push(id);
                    }
                    t.runs[start + i] = runs.into();
                }
                if !cone.complete {
                    continue;
                }
                for &act in &cone.own {
                    for params in rules.refused(act, &pre, &|p| cone.moves(s, act, p)) {
                        let key = feet.refused(self.ts, act, &params, &pre);
                        let (id, fresh) = pattern(key, s, &mut t);
                        refused += usize::from(fresh);
                        let call = *calls.entry((act, params)).or_insert_with_key(|k| {
                            t.calls.push(k.clone());
                            id32(t.calls.len() - 1)
                        });
                        t.refused[s as usize].push((id, call));
                    }
                }
            }
            todo.push(t);
        }
        Plan {
            ids,
            places,
            todo,
            ran,
            refused,
            feet,
        }
    }

    /// Every pattern the cones hold.
    #[cfg(test)]
    pub(crate) fn patterns(&self, rules: &dyn CallRules) -> BTreeSet<Key> {
        self.plan(rules).ids.into_keys().collect()
    }

    /// A walk that runs every pattern the cones hold and tries every one refused, then varied
    /// traces.
    pub fn walk<'c>(&'c self, rules: &'c dyn CallRules) -> Result<Walk, WalkFault> {
        let Plan {
            ids,
            places,
            todo,
            ran,
            refused,
            feet,
        } = self.plan(rules);
        let mut walker = Walker {
            cones: self,
            rules,
            todo,
            done: vec![false; places.len()],
            places,
            search: 0,
            feet,
            met: HashSet::new(),
            walk: Walk {
                ran,
                refused,
                ..Walk::default()
            },
        };
        walker.cover()?;
        let missed = ids.keys().filter(|k| !walker.met.contains(*k)).count();
        if missed > 0 {
            return Err(WalkFault::Missed { patterns: missed });
        }
        walker.vary();
        Ok(walker.walk)
    }
}

impl Walker<'_, '_> {
    fn finish(&mut self, id: u32) -> bool {
        if std::mem::replace(&mut self.done[id as usize], true) {
            return false;
        }
        let place = &self.places[id as usize];
        let t = &mut self.todo[place.cone];
        t.left -= 1;
        for s in &place.states {
            t.open[*s as usize] -= 1;
        }
        true
    }

    /// The shortest path in any cone from where `from` puts it to an open pattern, the call
    /// that runs the pattern included: the cone, the state the path starts at, and its edges.
    fn nearest(&mut self, from: &dyn Fn(usize) -> Vec<u32>) -> Option<(usize, u32, Vec<CallEdge>)> {
        let cones = self.cones;
        let mut best: Option<(usize, u32, Vec<CallEdge>)> = None;
        for (ci, cone) in cones.cones.iter().enumerate() {
            if self.todo[ci].left == 0 {
                continue;
            }
            self.search += 1;
            let search = self.search;
            let t = &mut self.todo[ci];
            let most = best.as_ref().map_or(usize::MAX, |b| b.2.len());
            let mut layer = from(ci);
            for s in &layer {
                t.seen[*s as usize] = search;
                t.by[*s as usize] = None;
            }
            let mut depth = 0;
            while !layer.is_empty() && depth < most {
                if let Some(&s) = layer.iter().find(|s| t.open[**s as usize] > 0) {
                    let start = cone.first[s as usize];
                    let mut path: Vec<CallEdge> = (t.runs[start..cone.first[s as usize + 1]])
                        .iter()
                        .position(|r| r.iter().any(|id| !self.done[*id as usize]))
                        .map(|i| cone.edges[start + i])
                        .into_iter()
                        .collect();
                    let mut at = s;
                    while let Some(i) = t.by[at as usize] {
                        path.push(cone.edges[i]);
                        at = cone.edges[i].from;
                    }
                    path.reverse();
                    if path.len() < most {
                        best = Some((ci, at, path));
                    }
                    break;
                }
                let mut next = Vec::new();
                for s in layer {
                    for (i, edge) in (cone.first[s as usize]..).zip(cone.edges_from(s)) {
                        let to = edge.to;
                        if t.seen[to as usize] != search {
                            t.seen[to as usize] = search;
                            t.by[to as usize] = Some(i);
                            next.push(to);
                        }
                    }
                }
                layer = next;
                depth += 1;
            }
        }
        best
    }

    /// Where each cone is in `state`; `None` past the cap of a cone that is not complete.
    fn places_of(&self, state: &StateSlice) -> Vec<Option<u32>> {
        (self.cones.cones.iter())
            .map(|c| {
                let at = self.cones.at(c, state);
                debug_assert!(
                    at.is_some() || !c.complete,
                    "a complete cone holds the projection of every state its moves reach"
                );
                at
            })
            .collect()
    }

    /// Tries the open refusals of `state`.
    fn arrive(&mut self, state: &StateSlice, at: &[Option<u32>]) {
        for (ci, s) in at.iter().enumerate() {
            let Some(s) = s.filter(|s| self.todo[ci].open[*s as usize] > 0) else {
                continue;
            };
            for (id, call) in self.todo[ci].refused[s as usize].clone() {
                if !self.finish(id) || dropped("walk_refusals") {
                    continue;
                }
                let (act, params) = self.todo[ci].calls[call as usize].clone();
                // The whole system must refuse it too.
                let refused =
                    !(self.cones.ts.moves_of(state, act).iter()).any(|(p, _)| *p == params);
                if refused {
                    let key = self.feet.refused(self.cones.ts, act, &params, state);
                    self.met.insert(key);
                }
                self.walk.steps.push(WalkStep::Refused { act, params });
            }
        }
    }

    fn cover(&mut self) -> Result<(), WalkFault> {
        let cones = self.cones;
        let roots: Vec<Vec<u32>> = (cones.cones.iter())
            .map(|cone| {
                cone.reached()
                    .filter(|s| cone.parent[*s as usize] == Some(None))
                    .collect()
            })
            .collect();
        let mut here: Option<(State, Vec<Option<u32>>)> = None;
        loop {
            let plan = match &here {
                Some((_, at)) => {
                    let at = at.clone();
                    self.nearest(&|c| at[c].into_iter().collect())
                }
                None => None,
            };
            let Some((ci, _, path)) = plan else {
                let Some((ci, root, _)) = self.nearest(&|c| roots[c].clone()) else {
                    return Ok(());
                };
                let state = cones.initial(&cones.cones[ci], root);
                let at = self.places_of(&state);
                self.walk.steps.push(WalkStep::Start(state.clone()));
                self.arrive(&state, &at);
                here = Some((state, at));
                continue;
            };
            let (mut state, mut at) = here.take().expect("a path starts somewhere");
            for edge in path {
                let next = cones.lift(&cones.cones[ci], &edge, &state)?;
                let (act, params) = cones.cones[ci].call(&edge);
                debug_assert!(
                    self.rules.makes(act, params, &state, &next),
                    "a cone holds what tells whether the code makes a move of an action in it"
                );
                let to = self.places_of(&next);
                for (c, cone) in cones.cones.iter().enumerate() {
                    let (Some(from), Some(to)) = (at[c], to[c]) else {
                        continue;
                    };
                    let start = cone.first[from as usize];
                    for (i, e) in cone.edges_from(from).iter().enumerate() {
                        if e.to == to && cone.call(e) == (act, params) {
                            for id in self.todo[c].runs[start + i].clone() {
                                self.finish(id);
                            }
                        }
                    }
                }
                let keys = self.feet.ran(cones.ts, act, params, &state, &next);
                self.met.extend(keys);
                self.walk.steps.push(WalkStep::Call {
                    act,
                    params: params.into(),
                    to: next.clone(),
                });
                (state, at) = (next, to);
                self.arrive(&state, &at);
            }
            here = Some((state, at));
        }
    }

    /// Traces that vary the cells a call neither reads nor writes around it: the cones say
    /// they do not matter to the model, and a service may still read them. Each step takes the
    /// move that meets the most values not yet seen beside its action, over every cell of the
    /// state, and one at random, the same each time, where none meets any. They end after
    /// `VARIED_CALLS` calls, or `VARIED_STALE` traces in a row that meet nothing new. There are
    /// none where every cone holds the whole system.
    fn vary(&mut self) {
        let ts = self.cones.ts;
        self.walk.varied = self.walk.steps.len();
        if (self.cones.cones.iter()).all(|c| c.vars.len() == ts.vars().len()) {
            return;
        }
        let mut seen: HashSet<(ActId, u32, u8)> = HashSet::new();
        let beside = |act: ActId, state: &State| -> Vec<(ActId, u32, u8)> {
            (0..).zip(&state.0).map(|(c, v)| (act, c, *v)).collect()
        };
        let mut here: Option<&State> = None;
        for step in &self.walk.steps {
            match step {
                WalkStep::Start(state) => here = Some(state),
                WalkStep::Call { act, to, .. } => {
                    seen.extend(beside(*act, here.expect("a trace starts before its calls")));
                    here = Some(to);
                }
                WalkStep::Refused { .. } => {}
            }
        }
        let mut random = SplitMix(0);
        let initial = ts.initial_states();
        let (mut calls, mut stale) = (0, 0);
        while calls < VARIED_CALLS && stale < VARIED_STALE {
            let mut state = initial[random.below(initial.len())].clone();
            let mut trace = vec![WalkStep::Start(state.clone())];
            let mut met = 0;
            for _ in 0..VARIED_LENGTH {
                let mut by_act: BTreeMap<ActId, Vec<Move>> = BTreeMap::new();
                let mut unmade = Vec::new();
                for m in ts.moves(&state).filter(|m| self.rules.takes(m.act)) {
                    if !self.rules.makes(m.act, &m.params, &state, &m.next) {
                        unmade.push((m.act, m.params));
                        continue;
                    }
                    by_act.entry(m.act).or_default().push((m.params, m.next));
                }
                let mut refused = Vec::new();
                for cone in self.cones.cones.iter().filter(|c| c.complete) {
                    for &act in &cone.own {
                        let moves = |p: &[u8]| {
                            (by_act.get(&act)).is_some_and(|m| m.iter().any(|(q, _)| **q == *p))
                                || unmade.iter().any(|(a, q)| *a == act && **q == *p)
                        };
                        let calls = self.rules.refused(act, &state, &moves);
                        refused.extend(calls.into_iter().map(|p| (act, p)));
                    }
                }
                if !refused.is_empty() {
                    let (act, params) = refused.swap_remove(random.below(refused.len()));
                    trace.push(WalkStep::Refused { act, params });
                }
                if by_act.is_empty() {
                    break;
                }
                let fresh = |act: ActId| {
                    (beside(act, &state).iter())
                        .filter(|b| !seen.contains(*b))
                        .count()
                };
                let news: Vec<(usize, ActId)> = by_act.keys().map(|a| (fresh(*a), *a)).collect();
                let most = news.iter().map(|(n, _)| *n).max().unwrap_or(0);
                let best: Vec<ActId> = (news.into_iter())
                    .filter(|(n, _)| *n == most)
                    .map(|(_, a)| a)
                    .collect();
                let act = best[random.below(best.len())];
                let mut moves = by_act.remove(&act).expect("an action with a move");
                let (params, to) = moves.swap_remove(random.below(moves.len()));
                met += most;
                seen.extend(beside(act, &state));
                state = to.clone();
                trace.push(WalkStep::Call { act, params, to });
                calls += 1;
            }
            if met == 0 {
                stale += 1;
            } else {
                stale = 0;
                self.walk.steps.append(&mut trace);
            }
        }
    }
}

/// The SplitMix64 generator.
struct SplitMix(u64);

impl SplitMix {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        usize::try_from((z ^ (z >> 31)) % (n as u64)).expect("below a usize")
    }
}
