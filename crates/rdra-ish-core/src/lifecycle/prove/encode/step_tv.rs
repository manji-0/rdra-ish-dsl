//! Translation validation of the encoding's states and steps against the native ones, on a
//! system at one instance per entity (claim B1 of docs/theory/claims.md, Proposition 2 of
//! docs/theory/z3.md).
//!
//! The encoding over-approximates the explorer: every state the explorer reaches is a model of
//! the declarations (F1), every initial state one of the initial states (F2), and every step
//! one of that action's step (F3). This check holds the commands the proof sent z3,
//! `Enc::declarations`, `Enc::initial` and `Enc::step` of the run's system, to the native
//! states and steps of `twin`, the same model built at one instance per entity
//! (`prove::mining_twin`, or the run's own system when it already has one). It explores
//! `twin` from its initial states on one thread, and expands no state once it has checked
//! `MOVE_CAP` moves, or `DEEP_MOVE_CAP` where `check_lemmas` is on (tests and CI). The graph at one instance is far larger than that on the large samples
//! (over a million states), so the order matters: the next state expanded is one found by the
//! action that had made the fewest moves when it was found, so the moves spread over the
//! actions, deep ones included, rather than over the states near the start. Which states are
//! expanded is not trusted: it decides only what is checked. Each state is read as the structure `𝔄(s)` of z3.md's Definition 1: an
//! entity's sort is its slots and `nil`, `zero` is slot 0, a var's function gives the domain
//! index of a slot (a key's gives the row of the slot it names, or `nil`) and the base value
//! on `nil`. A step `s →(a, b) t` adds the params (`p<i>` is the slot `b` binds), the
//! successor's functions read from `t`, and one value per fresh constant (`c<k>`).
//!
//! Then each assert of the declarations must hold in every expanded state, each assert of the
//! initial states in every initial state, and for every move the explorer makes, each
//! successor function `Enc::step` defines must give `t`'s value on every row, `nil` included,
//! and each assert of the step must hold. The terms are evaluated by `smt/eval.rs::eval_in`, not
//! by z3. A fresh constant is existential: the value `t` holds in the cell it is chosen for is
//! tried first, then every value of that var's domain, and the first that satisfies the
//! asserts naming it is kept. That search is not trusted: a wrong choice can only raise a false
//! alarm, since the asserts and successor functions are then checked with the value chosen.
//!
//! It shows over-approximation on the moves it checks only: at more instances, past the cap,
//! and for an action that makes no move there, it rests on the reading of Proposition 2. An
//! action of `twin` whose name or params differ from the run's action of the same index is
//! not checked, and neither is a twin whose `Start::Any` columns give more than the cap
//! initial states.
//!
//! With the proof's kept set K (its proved rules and kept lemmas), each formula of K, as
//! `Enc::holds` encodes it over the pre-state, must also hold, by `eval_in`, in every initial
//! state and in every state a checked move reaches (expanded or not), until the check has made
//! `KEPT_STEP_EVALS` such evaluations, and in the first initial state whatever the cap. Every
//! such state is reachable at one instance, and K is claimed for any number of rows, so a
//! formula that fails shows a wrong `proved`, or an encoding of K that disagrees with the
//! native states. That is K's inductiveness held to the native moves on the states in hand:
//! from a state where K holds, every native successor satisfies K. It is not a proof of
//! inductiveness, which quantifies over states no run reaches.

use std::cell::OnceCell;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

use super::compare_tv::ground;
use super::totals::{addends, Addend};
use super::{Enc, Formula, Frame, Unsupported};
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::prove::smt::eval::{eval_in, mentions, Structure, Val, NIL};
use crate::lifecycle::prove::smt::{Command, Expr, Fun, Sort};
use crate::lifecycle::types::{Birth, Domain, EntId, Start, VarId, VarKind};
use crate::lifecycle::TransitionSystem;

/// The check expands no state once it has checked this many moves, on users' runs. A move costs
/// about as much as the explorer's own expansion of it plus an evaluation of the step's terms:
/// 20,000 cost 25 to 55 ms on the large samples at `RDRA_JOBS=1`, about 1% of their `verify`.
pub(in crate::lifecycle::prove) const MOVE_CAP: usize = 20_000;

/// The cap where `check_lemmas` is on: in tests, and in the CI step that sets
/// `RDRA_ISH_CHECK_LEMMAS=1`. At 1,000,000 moves oidc-auth still leaves 12 of its 61 actions
/// without a move (27 at `MOVE_CAP`), food-permit-ops the same 3 of 51; each run costs 1.5 to
/// 2.5 s at `RDRA_JOBS=1`.
pub(in crate::lifecycle::prove) const DEEP_MOVE_CAP: usize = 1_000_000;

/// The most evaluations of a formula of the kept set on a state one check makes (module doc).
/// One costs 0.3 to 0.7 µs at one instance on the samples' formulas, so at the cap the
/// evaluations add 80 to 190 ms to the check, on one thread (docs/design/positive-verdicts.md,
/// stage 4).
pub(in crate::lifecycle::prove) const KEPT_STEP_EVALS: usize = 1 << 18;

/// What the check saw, and the faults it found: each a line naming the state or step and the
/// command that does not hold of it.
#[derive(Debug, Default)]
pub(in crate::lifecycle::prove) struct StepCheck {
    pub faults: Vec<String>,
    /// The states expanded, and the initial states checked.
    pub states: usize,
    pub initial: usize,
    /// The moves checked, per action of the run's system.
    pub moves: Vec<usize>,
    /// Per formula of the kept set, in order: the states it was evaluated on.
    pub kept_read: Vec<usize>,
}

/// The kept set as the proof encodes it over the pre-state, and the evaluations made of it.
struct Kept<'k> {
    names: Vec<&'k str>,
    terms: Vec<Expr>,
    read: Vec<usize>,
    evals: usize,
}

impl Kept<'_> {
    /// Each formula in `s`, unless the cap is spent and `s` is not the `first` state read:
    /// `Err` names the first formula that does not hold there.
    fn check(
        &mut self,
        twin: &TransitionSystem,
        s: &StateSlice,
        first: bool,
    ) -> Result<(), String> {
        if !first && self.evals + self.terms.len() > KEPT_STEP_EVALS {
            return Ok(());
        }
        let at = Model::of(twin, s);
        for (k, term) in self.terms.iter().enumerate() {
            self.evals += 1;
            self.read[k] += 1;
            match eval_in(term, &at, &mut Vec::new()) {
                Ok(Val::Bool(true)) => {}
                Ok(v) => return Err(format!("`{}` is {v:?}", self.names[k])),
                Err(why) => return Err(format!("`{}` cannot be evaluated: {why}", self.names[k])),
            }
        }
        Ok(())
    }
}

/// One action's step as the proof sent it: its commands, read for the check.
pub(super) struct Prepared {
    /// The run's action of the same index, when `twin`'s matches it.
    pub(super) paired: bool,
    /// Each fresh constant's var and param (`c<k>` is entry `k`).
    fresh: Vec<(VarId, u8)>,
    /// Per fresh constant, the asserts that name it.
    own: Vec<Vec<usize>>,
    asserts: Vec<Expr>,
    /// The successor functions: a row var's body over `x`, or `now`'s (`None`). A function
    /// whose body is the var's own pre-state function (`(v<i> x)`, or `now`) is not here.
    defs: Vec<(Option<VarId>, Expr)>,
    /// The successors of the totals' addends (`totals.rs`), each a function of its rows.
    sums: Vec<(Fun, Vec<Expr>, Expr)>,
    /// The state bytes of the vars whose successor function is their pre-state function, as
    /// ranges: that function gives `t`'s value on every row exactly when `s` and `t` agree
    /// there (on `nil` both give the base value).
    same: Vec<std::ops::Range<usize>>,
}

/// Checks the encoding of `ts` against the states and steps of `twin` (module doc).
pub(in crate::lifecycle::prove) fn step_faults(
    ts: &TransitionSystem,
    twin: &TransitionSystem,
    cap: usize,
    kept: &[(String, Formula)],
) -> StepCheck {
    let mut out = StepCheck {
        moves: vec![0; ts.actions().len()],
        kept_read: vec![0; kept.len()],
        ..StepCheck::default()
    };
    if twin.reduction().is_some() || start_choices(twin) > cap {
        return out;
    }
    let enc = Enc::of(ts);
    let mut terms = Vec::with_capacity(kept.len());
    for (name, f) in kept {
        match enc.holds(f, Frame::Pre) {
            Ok(term) => terms.push(term),
            Err(Unsupported(why)) => {
                out.faults.push(format!(
                    "the kept formula `{name}` does not encode, yet the proof kept it: {why}"
                ));
                return out;
            }
        }
    }
    let mut kept = Kept {
        names: kept.iter().map(|(n, _)| n.as_str()).collect(),
        terms,
        read: vec![0; kept.len()],
        evals: 0,
    };
    let decl = asserts(&enc.declaration_terms());
    let init = enc.initial_terms().ok().map(|c| asserts(&c));
    let steps = prepared(ts, twin);

    let initial = twin.initial_states();
    out.initial = initial.len();
    // The frontier, least first: a state comes after those whose action had made fewer
    // moves when they were found, then in the order found, so the moves spread over the
    // actions rather than over the states near the start.
    let mut seen: HashSet<State> = HashSet::new();
    let mut frontier: BinaryHeap<Reverse<(usize, usize, State)>> = BinaryHeap::new();
    let mut found = 0usize;
    for s in initial {
        if let Some(init) = &init {
            let at = Model::of(twin, &s);
            if let Some(f) = failing(init, &at) {
                out.faults.push(format!(
                    "an initial state is no model of `Enc::initial`: {f}"
                ));
                return out;
            }
        }
        if seen.insert(s.clone()) {
            if let Err(f) = kept.check(twin, &s, found == 0) {
                out.faults.push(format!(
                    "the kept formula {f} in an initial state at one instance"
                ));
                out.kept_read = kept.read;
                return out;
            }
            frontier.push(Reverse((0, found, s)));
            found += 1;
        }
    }
    let mut scratch = twin.base_state();
    while let Some(Reverse((_, _, s))) = frontier.pop() {
        if out.moves.iter().sum::<usize>() >= cap {
            break;
        }
        out.states += 1;
        if let Some(f) = failing(&decl, &Model::of(twin, &s)) {
            out.faults.push(format!(
                "a state the explorer reached at one instance is no model of `Enc::declarations`: {f}"
            ));
            return out;
        }
        let mut fault: Option<String> = None;
        twin.each_raw_move(
            &s,
            |_| false,
            &mut scratch,
            None,
            |act, params, t| {
                let a = act.index();
                if !steps[a].paired || fault.is_some() {
                    return;
                }
                if let Err(f) = check_move(twin, &steps[a], &s, params, t) {
                    let name = &ts.actions()[a].name;
                    fault = Some(format!(
                        "the step {name}{params:?} the explorer made at one instance is no model of `Enc::step`: {f}"
                    ));
                }
                if !seen.contains(&**t) {
                    if let Err(f) = kept.check(twin, t, false) {
                        let name = &ts.actions()[a].name;
                        fault.get_or_insert(format!(
                            "the kept formula {f} in the state the step {name}{params:?} reached at one instance"
                        ));
                    }
                    seen.insert(t.clone());
                    frontier.push(Reverse((out.moves[a], found, t.clone())));
                    found += 1;
                }
                out.moves[a] += 1;
            },
        );
        if let Some(f) = fault {
            out.faults.push(f);
            out.kept_read = kept.read;
            return out;
        }
    }
    out.kept_read = kept.read;
    out
}

/// Each action of `ts` as the proof sent it, read against `twin` (`Prepared`).
pub(super) fn prepared(ts: &TransitionSystem, twin: &TransitionSystem) -> Vec<Prepared> {
    let enc = Enc::of(ts);
    ts.actions()
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let terms = enc.step_terms(a);
            let paired = twin.actions().get(i).is_some_and(|b| {
                b.name == a.name
                    && b.params.len() == a.params.len()
                    && (b.params.iter().zip(&a.params))
                        .all(|(p, q)| p.entity == q.entity && p.role == q.role)
            });
            prepare(twin, paired, terms.commands, terms.fresh)
        })
        .collect()
}

/// How many initial states the `Start::Any` columns of pre-existing entities give, saturating.
pub(super) fn start_choices(ts: &TransitionSystem) -> usize {
    let mut n: usize = 1;
    for e in ts.entity_ids() {
        let decl = ts.entity(e);
        if decl.birth != Birth::PreExisting {
            continue;
        }
        for &v in decl.columns.iter().chain(&decl.owners) {
            if ts.var(v).start == Start::Any {
                let size = ts.var(v).domain.size(ts).max(1);
                let slots = u32::try_from(ts.slots(e)).unwrap_or(u32::MAX);
                n = n.saturating_mul(size.saturating_pow(slots));
            }
        }
    }
    n
}

fn asserts(commands: &[Command]) -> Vec<Expr> {
    commands
        .iter()
        .filter_map(|c| match c {
            Command::Assert(p) => Some(p.clone()),
            _ => None,
        })
        .collect()
}

fn prepare(
    twin: &TransitionSystem,
    paired: bool,
    commands: Vec<Command>,
    fresh: Vec<(VarId, u8)>,
) -> Prepared {
    let mut asserts = Vec::new();
    let mut defs = Vec::new();
    let mut same: Vec<std::ops::Range<usize>> = Vec::new();
    let mut sums = Vec::new();
    for c in commands {
        match c {
            Command::DefineFun(f, rows, body)
                if f.name
                    .strip_suffix("_n")
                    .is_some_and(|f| numbered(f, "t").is_some()) =>
            {
                sums.push((f, rows, body));
            }
            Command::Assert(p) => asserts.push(p),
            Command::DefineFun(f, _, body) => {
                let var = f
                    .name
                    .strip_prefix('v')
                    .and_then(|r| r.strip_suffix("_n"))
                    .and_then(|i| i.parse::<usize>().ok())
                    .map(VarId::at);
                let (own, var_id) = match var {
                    Some(v) => (format!("(v{} x)", v.index()), Some(v)),
                    None => ("now".to_string(), twin.now()),
                };
                match var_id.filter(|v| v.index() < twin.vars().len()) {
                    Some(v) if body.to_string() == own => {
                        let at = twin.offset(v);
                        let bytes = at..at + twin.slots_of(&twin.var(v).kind);
                        match same.last_mut() {
                            Some(last) if last.end == bytes.start => last.end = bytes.end,
                            _ => same.push(bytes),
                        }
                    }
                    _ => defs.push((var, body)),
                }
            }
            _ => {}
        }
    }
    let own = (0..fresh.len())
        .map(|k| {
            let name = format!("c{k}");
            (0..asserts.len())
                .filter(|&i| mentions(&asserts[i], &name))
                .collect()
        })
        .collect();
    Prepared {
        paired,
        fresh,
        own,
        asserts,
        defs,
        sums,
        same,
    }
}

/// The first of `asserts` that does not hold in `at`, printed with why.
fn failing(asserts: &[Expr], at: &Model) -> Option<String> {
    asserts
        .iter()
        .find_map(|p| match eval_in(p, at, &mut Vec::new()) {
            Ok(Val::Bool(true)) => None,
            Ok(v) => Some(format!("{} is {v:?}", short(p))),
            Err(why) => Some(format!("{} cannot be evaluated: {why}", short(p))),
        })
}

/// A term's text, cut to a line.
fn short(e: &Expr) -> String {
    let text = e.to_string();
    match text.char_indices().nth(300) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text,
    }
}

/// One move `s →(a, params) t` against the action's step: a value for each fresh constant,
/// then every successor function and every assert.
pub(super) fn check_move(
    twin: &TransitionSystem,
    step: &Prepared,
    s: &StateSlice,
    params: &[u8],
    t: &StateSlice,
) -> Result<(), String> {
    let mut at = Model {
        twin,
        s,
        t: Some(t),
        params,
        fresh: Vec::with_capacity(step.fresh.len()),
        addends: OnceCell::new(),
    };
    // Each fresh constant starts at the value the successor holds in its cell.
    for &(var, p) in &step.fresh {
        let row = i64::from(params[usize::from(p)]);
        at.fresh
            .push(at.value(t, var, row).unwrap_or(Val::Row(NIL)));
    }
    for (k, &(var, _)) in step.fresh.iter().enumerate() {
        let holds = |at: &Model| {
            step.own[k].iter().all(|&i| {
                matches!(
                    eval_in(&step.asserts[i], at, &mut Vec::new()),
                    Ok(Val::Bool(true))
                )
            })
        };
        if holds(&at) {
            continue;
        }
        let found = domain_values(twin, var).into_iter().find(|v| {
            at.fresh[k] = *v;
            holds(&at)
        });
        if found.is_none() {
            let p = &step.asserts[step.own[k][0]];
            return Err(format!(
                "no value of c{k} ({}) satisfies {}",
                twin.var_name(var),
                short(p)
            ));
        }
    }
    if let Some(r) = step
        .same
        .iter()
        .find(|r| s.0[(*r).clone()] != t.0[(*r).clone()])
    {
        return Err(format!(
            "a var the step leaves alone changed, in state bytes {r:?}"
        ));
    }
    for (var, body) in &step.defs {
        match var {
            None => {
                let want = at.now(t);
                let got = eval_in(body, &at, &mut Vec::new())?;
                if Some(got) != want {
                    return Err(format!(
                        "now_n is {got:?}, the native successor has {want:?}"
                    ));
                }
            }
            Some(v) => {
                let e = twin.var_entity(*v).expect("a row var has an entity");
                for row in std::iter::once(NIL).chain(0..twin.slots(e) as i64) {
                    let mut env = vec![("x", Val::Row(row))];
                    let got = eval_in(body, &at, &mut env)?;
                    let want = at.value(t, *v, row);
                    if Some(got) != want {
                        return Err(format!(
                            "v{}_n ({}) at row {row} is {got:?}, the native successor has {want:?}",
                            v.index(),
                            twin.var_name(*v)
                        ));
                    }
                }
            }
        }
    }
    for (f, rows, body) in &step.sums {
        let sizes: Vec<usize> = (f.args.iter())
            .map(|sort| match sort {
                Sort::Ent(e) => twin.slots(*e),
                _ => unreachable!("a total is about rows"),
            })
            .collect();
        for mut n in 0..sizes.iter().product::<usize>() {
            let mut args = Vec::with_capacity(sizes.len());
            for size in &sizes {
                args.push(Val::Row((n % size) as i64));
                n /= size;
            }
            let mut env: Vec<(&str, Val)> = (rows.iter().map(Expr::name))
                .zip(args.iter().copied())
                .collect();
            let (got, want) = (eval_in(body, &at, &mut env)?, at.apply(&f.name, &args));
            if Some(got) != want {
                return Err(format!(
                    "{} at {args:?} is {got:?}, the native sum is {want:?}",
                    f.name
                ));
            }
        }
    }
    match failing(&step.asserts, &at) {
        None => Ok(()),
        Some(f) => Err(f),
    }
}

/// Every value of `var`'s domain as its function gives it: a key's rows and `nil`, else the
/// indices at `ts`'s bounds.
fn domain_values(ts: &TransitionSystem, var: VarId) -> Vec<Val> {
    match ts.var(var).domain {
        Domain::Instance { parent, .. } => std::iter::once(NIL)
            .chain(0..ts.slots(parent) as i64)
            .map(Val::Row)
            .collect(),
        ref d => (0..d.size(ts) as i64).map(Val::Int).collect(),
    }
}

/// The structure of a state, or of a step (z3.md, Definition 1).
pub(in crate::lifecycle::prove) struct Model<'a> {
    twin: &'a TransitionSystem,
    s: &'a StateSlice,
    t: Option<&'a StateSlice>,
    params: &'a [u8],
    fresh: Vec<Val>,
    /// `totals::addends` of `twin`, once a term reads one.
    addends: OnceCell<Vec<Addend>>,
}

impl<'a> Model<'a> {
    pub(in crate::lifecycle::prove) fn of(
        twin: &'a TransitionSystem,
        s: &'a StateSlice,
    ) -> Model<'a> {
        Model {
            twin,
            s,
            t: None,
            params: &[],
            fresh: Vec::new(),
            addends: OnceCell::new(),
        }
    }

    /// The structure of the move `s →params t`, with no fresh constants: for terms that read
    /// the pre-state, the successor and the params only (`refine.rs`).
    pub(in crate::lifecycle::prove) fn step(
        twin: &'a TransitionSystem,
        s: &'a StateSlice,
        params: &'a [u8],
        t: &'a StateSlice,
    ) -> Model<'a> {
        Model {
            twin,
            s,
            t: Some(t),
            params,
            fresh: Vec::new(),
            addends: OnceCell::new(),
        }
    }

    /// `var` of `row` in `state`: its value, or its base on `nil`.
    fn value(&self, state: &StateSlice, var: VarId, row: i64) -> Option<Val> {
        let decl = self.twin.var(var);
        let e = self.twin.var_entity(var)?;
        let v = match row {
            NIL => decl.base,
            r => {
                let slot = usize::try_from(r).ok()?;
                if slot >= self.twin.slots(e) {
                    return None;
                }
                state.get(self.twin, var, slot)
            }
        };
        Some(ground(&decl.domain, v))
    }

    fn now(&self, state: &StateSlice) -> Option<Val> {
        let now = self.twin.now()?;
        Some(Val::Int(i64::from(state.get(self.twin, now, 0).0)))
    }
}

/// The number a name has after `prefix`, when it is all digits.
fn numbered(name: &str, prefix: &str) -> Option<usize> {
    let rest = name.strip_prefix(prefix)?;
    (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
        .then(|| rest.parse().ok())
        .flatten()
}

impl Structure for Model<'_> {
    fn constant(&self, name: &str) -> Option<Val> {
        match name {
            "now" => self.now(self.s),
            "now_n" => self.now(self.t?),
            _ if numbered(name, "nil").is_some() => Some(Val::Row(NIL)),
            _ if numbered(name, "zero").is_some() => Some(Val::Row(0)),
            _ => {
                if let Some(p) = numbered(name, "p") {
                    return self.params.get(p).map(|s| Val::Row(i64::from(*s)));
                }
                numbered(name, "c").and_then(|k| self.fresh.get(k).copied())
            }
        }
    }

    fn apply(&self, name: &str, args: &[Val]) -> Option<Val> {
        // A total's addend: what the explorer adds up. Nothing speaks of one about `nil`.
        let (pre, state) = match name.strip_suffix("_n") {
            Some(pre) => (pre, self.t),
            None => (name, Some(self.s)),
        };
        if let Some(k) = numbered(pre, "t") {
            let rows = (args.iter())
                .map(|v| match v {
                    Val::Row(r) => u8::try_from(*r).ok(),
                    _ => None,
                })
                .collect::<Option<Vec<u8>>>()?;
            let addends = self.addends.get_or_init(|| addends(self.twin));
            let sum = addends.get(k)?.sum(self.twin, state?, rows);
            return Some(Val::Int(sum));
        }
        let [Val::Row(row)] = args else { return None };
        // What a row gains from every matching one (`Enc::each`): what the successor holds.
        if let Some(var) = numbered(name, "g") {
            return self.value(self.t?, VarId::at(var), *row);
        }
        // The child that makes a row gain: the one slot there is, which the step's assert reads.
        if numbered(name, "w").is_some() {
            return Some(Val::Row(0));
        }
        let (state, var) = match name.strip_suffix("_n") {
            Some(pre) => (self.t?, numbered(pre, "v")?),
            None => (self.s, numbered(name, "v")?),
        };
        let var = VarId::at(var);
        if var.index() >= self.twin.vars().len() || matches!(self.twin.var(var).kind, VarKind::Now)
        {
            return None;
        }
        self.value(state, var, *row)
    }

    fn slots(&self, e: EntId) -> Option<usize> {
        Some(self.twin.slots(e))
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;

    use super::*;
    use crate::lifecycle::planted::dropping;
    use crate::lifecycle::tests::{model_from, system_from};
    use crate::lifecycle::types::{Bounds, Effect, ModelRef, Rhs, Site, Value};
    use crate::lifecycle::Scope;

    /// Every clause the check holds the encoding to, each reached at one instance: a
    /// pre-existing `Box` whose variation starts at any value; an `Item` created with a choice
    /// of its kind, chosen again (`Pick`), given any number (`Bump`), moved by two arms from one
    /// state (`Move`), and deleted (`Drop`). A step that also writes the row it deletes is
    /// `ConflictingEffects` in a model, so `drop_writing` builds one by hand.
    const ALL: &str = r#"
variation Kind "種別" { a "A"  b "B"  c "C" }
entity Box "箱" { id: Int @pk  tag: Kind }
entity Item "品" { id: Int @pk  kind: Kind  state: Enum(open, mid, done) @default(open)  n: Int @null }
relate(Item, Box, 0..*:1).optional()
usecase Add "追加"
usecase Pick "選ぶ"
usecase Bump "数える"
usecase Move "動かす"
usecase Drop "消す"
usecase Look "見る"
creates(Add, Item)
chooses(Pick, Item.kind)
sets(Bump, Item.n == present)
transitions(Move, Item.state, open -> mid)
transitions(Move, Item.state, open -> done)
deletes(Drop, Item)
updates(Look, Box)
condition Tagged "印"
holds(Tagged, Box.tag != c)
applies_to(Tagged, Look)
condition Kinded "種"
holds(Kinded, Item.kind != c)
applies_to(Kinded, Move)
condition Small "小"
holds(Small, Item.n < 2)
applies_to(Small, Drop)
"#;

    fn one() -> Bounds {
        Bounds::uniform(NonZeroU8::MIN, 2)
    }

    fn act(ts: &TransitionSystem, name: &str) -> usize {
        (ts.actions().iter())
            .position(|a| a.name == name)
            .unwrap_or_else(|| panic!("no action {name}"))
    }

    /// `ALL` at one instance with `Drop` also setting `Item.state` to `done`: a write beside a
    /// delete of its row, which the native step resets to base after the other effects.
    fn drop_writing() -> TransitionSystem {
        let mut ts = system_from(ALL, one());
        let item = ts
            .entity_ids()
            .find(|e| ts.entity(*e).id == "Item")
            .unwrap();
        let state = *(ts.entity(item).columns.iter())
            .find(|v| ts.var_name(**v) == "state")
            .unwrap();
        let done = ts.vars[state.index()].domain.of_name("done").unwrap();
        let drop = act(&ts, "Drop");
        let param = (ts.actions[drop].params.iter())
            .position(|p| p.entity == item)
            .unwrap();
        ts.actions[drop].effects.push(Effect::Assign {
            var: state,
            param: u8::try_from(param).unwrap(),
            rhs: Rhs::Lit(done),
            site: Site {
                fact: ModelRef::ColumnEffect(0),
                span: None,
            },
        });
        ts.plans = Default::default();
        ts
    }

    #[test]
    fn every_initial_state_and_step_at_one_instance_is_a_model_of_the_encoding() {
        let ts = system_from(ALL, one());
        let check = step_faults(&ts, &ts, MOVE_CAP, &[]);
        assert!(check.faults.is_empty(), "{:?}", check.faults);
        assert_eq!(check.initial, 3, "the three starts of `Box.tag`");
        for (a, n) in ts.actions().iter().zip(&check.moves) {
            assert!(*n > 0, "{} made no move", a.name);
        }
        // The run's system at more instances, against its twin at one: the encoding the proof
        // sends is the run's.
        let model = model_from(ALL);
        let big = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
        let twin = crate::lifecycle::prove::mining_twin(&model, &Scope::ALL, &big)
            .expect("the model builds at one instance");
        let check = step_faults(&big, &twin, MOVE_CAP, &[]);
        assert!(check.faults.is_empty(), "{:?}", check.faults);
        assert!(check.moves.iter().all(|n| *n > 0), "{:?}", check.moves);
    }

    /// Each planted fault narrows one clause of the encoding below the native step, and the
    /// check names the clause it breaks.
    #[test]
    fn a_planted_narrowing_fails_the_clause_it_breaks() {
        let ts = system_from(ALL, one());
        for (plant, says) in [
            ("prove_domain", "no model of `Enc::declarations`"),
            ("prove_initial", "no model of `Enc::initial`"),
            ("prove_delete", "the step Drop"),
            ("prove_fork", "the step Move"),
            ("prove_one_of", "the step "),
        ] {
            let check = dropping(plant, || step_faults(&ts, &ts, MOVE_CAP, &[]));
            assert_eq!(check.faults.len(), 1, "{plant}: {:?}", check.faults);
            assert!(
                check.faults[0].contains(says),
                "{plant}: {:?}",
                check.faults
            );
        }
        // Deletes applied before the other effects: only a write of the deleted row tells.
        let ts = drop_writing();
        let check = step_faults(&ts, &ts, MOVE_CAP, &[]);
        assert!(check.faults.is_empty(), "{:?}", check.faults);
        assert!(check.moves[act(&ts, "Drop")] > 0);
        let check = dropping("prove_order", || step_faults(&ts, &ts, MOVE_CAP, &[]));
        assert_eq!(check.faults.len(), 1, "prove_order: {:?}", check.faults);
        assert!(
            check.faults[0].contains("the step Drop"),
            "prove_order: {:?}",
            check.faults
        );
        // The numbers of a choice alone: `Bump` is the only choice of every number, and the
        // other choices are dropped.
        let mut bump = ts.clone();
        bump.actions.retain(|a| a.name == "Bump" || a.name == "Add");
        for a in &mut bump.actions {
            a.effects
                .retain(|e| !matches!(e, Effect::Choose { numbers: None, .. }));
        }
        bump.plans = Default::default();
        let check = dropping("prove_one_of", || step_faults(&bump, &bump, MOVE_CAP, &[]));
        assert!(
            check.faults.iter().any(|f| f.contains("the step Bump")),
            "{:?}",
            check.faults
        );
    }

    /// A step on every matching row: the rows it changes, and that what is added never lowers a
    /// total and what is taken never raises one.
    #[test]
    fn a_planted_narrowing_of_an_each_step_fails_it() {
        let src = r#"
entity Account "口座" { id: Int @pk  bal: Int @default(1) }
entity Entry "伝票" { id: Int @pk  status: Enum(draft, posted) @default(draft) }
entity Line "明細" { id: Int @pk  amount: Int  state: Enum(open, done) @default(open) }
relate(Line, Entry, N:1)
relate(Line, Account, N:1)
usecase Open "開設"
usecase Write "起票"
usecase Add "追加"
usecase Post "転記"
creates(Open, Account)
creates(Write, Entry)
creates(Add, Line)
sets(Add, Line.amount == 1)
transitions(Post, Entry.status, draft -> posted)
transitions(Post, Line.state, open -> done)
updates(Post, Line).each(Entry)
updates(Post, Account)
sets(Post, Account.bal == Account.bal + Line.amount)
"#;
        for src in [src.to_string(), src.replace("bal + Line", "bal - Line")] {
            let ts = system_from(&src, one());
            let check = step_faults(&ts, &ts, MOVE_CAP, &[]);
            assert!(check.faults.is_empty(), "{:?}", check.faults);
            assert!(check.moves[act(&ts, "Post")] > 0);
            for plant in ["prove_each_rows", "prove_each_sum"] {
                let check = dropping(plant, || step_faults(&ts, &ts, MOVE_CAP, &[]));
                assert!(
                    check.faults.iter().any(|f| f.contains("the step Post")),
                    "{plant}: {:?}",
                    check.faults
                );
            }
        }
    }

    /// A write the encoding cannot state is havocked: any value of the var's domain. Here an
    /// optional key set to a fixed slot, which `value_term` does not name; the havoc must admit
    /// the slot the native step writes, and one held to the base value does not.
    #[test]
    fn a_havocked_write_admits_what_the_native_step_writes() {
        let mut ts = system_from(ALL, one());
        let item = ts
            .entity_ids()
            .find(|e| ts.entity(*e).id == "Item")
            .unwrap();
        let key = ts.entity(item).owners[0];
        let pick = act(&ts, "Pick");
        ts.actions[pick].effects.push(Effect::Assign {
            var: key,
            param: 0,
            rhs: Rhs::Lit(Value(1)),
            site: Site {
                fact: ModelRef::ColumnEffect(0),
                span: None,
            },
        });
        ts.plans = Default::default();
        let terms = Enc::of(&ts).step_terms(&ts.actions()[pick]);
        assert!(!terms.loose.is_empty(), "the write is not encoded");
        let check = step_faults(&ts, &ts, MOVE_CAP, &[]);
        assert!(check.faults.is_empty(), "{:?}", check.faults);
        assert!(check.moves[pick] > 0);
        let check = dropping("prove_havoc", || step_faults(&ts, &ts, MOVE_CAP, &[]));
        assert!(
            check.faults.iter().any(|f| f.contains("the step Pick")),
            "{:?}",
            check.faults
        );
    }
}
