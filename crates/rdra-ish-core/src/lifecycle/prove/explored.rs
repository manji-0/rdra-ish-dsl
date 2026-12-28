//! The kept set against explored states, on every proof (docs/theory/z3.md, "The kept lemmas
//! on explored states"; docs/design/positive-verdicts.md, stage 4).
//!
//! The set K a proof keeps, its proved rules and its kept lemmas, is inductive in the
//! encoding, so, the encoding over-approximating the explorer (claim B1), every formula of it
//! holds in every state the explorer reaches, at any number of rows. This check reads the
//! states the miner's runs stored (`mine.rs`: each entity's cone and each rule's, at the run's
//! bounds and on the twin at one instance, up to `STATE_CAP` states each), which `mine` hands
//! over, so no cone runs again. It evaluates each formula of K, with the native evaluator, on
//! the states of one run of each system whose cone holds every var it reads, once for the
//! states that agree on those vars. A state that breaks one shows the encoding, the solver or the reading of its answers let a false formula
//! survive Houdini. It sees only those states: a proof that is wrong past them, in states the
//! capped runs never reached, passes.
//!
//! A cone that leaves out a raised mark (`cone_leaves_marks`) runs a use case without its event
//! and may reach states no run of the whole system reaches, so `mine` keeps none of its states.
//! A cone that frees slots reaches states of the whole system at more instances, where K holds
//! too, so it is read.
//!
//! Past `KEPT_EVALS` evaluations of a formula on a state, each formula is read on the first
//! states of its runs only, in the order the run found them, as many as the cap shared out
//! evenly allows.

use crate::lifecycle::cone::{Target, VarSet};
use crate::lifecycle::distinct::Distinct;
use crate::lifecycle::expr::{Env, StateSlice};
use crate::lifecycle::types::{EntId, Pred};
use crate::lifecycle::TransitionSystem;
use crate::parallel::{in_parallel, jobs};

use super::encode::Formula;
use super::mine::Reached;

#[cfg(feature = "shadow")]
mod reference;

/// The most evaluations of a formula of K on a stored state one proof makes. One costs 100 to
/// 300 ns of CPU on the samples' formulas, so at the cap the check takes 65 to 280 ms on 4
/// threads, a fraction of the mining that stored the states (docs/design/positive-verdicts.md,
/// stage 4).
pub(super) const KEPT_EVALS: usize = 1 << 22;

/// What the check read and found.
#[derive(Debug, Default)]
pub(super) struct KeptCheck {
    /// One line per formula a state breaks, naming the formula, the run and the rows.
    pub faults: Vec<String>,
    /// Per formula of the kept set, in order: the states it was evaluated on.
    pub read: Vec<usize>,
    /// The evaluations made, and whether `KEPT_EVALS` cut the states read.
    pub evals: usize,
    pub capped: bool,
}

/// Each formula of `kept` (its text and formula, in `ts`'s ids) that a state of a run of
/// `reached` breaks (module doc).
pub(super) fn kept_faults(
    ts: &TransitionSystem,
    kept: &[(String, Formula)],
    reached: &[Reached],
) -> KeptCheck {
    let reads: Vec<VarSet> = kept.iter().map(|(_, f)| reads(ts, f)).collect();
    // Per run of `reached`, the formulas read on it: per system, each formula on one run.
    let mut held: Vec<Vec<usize>> = vec![Vec::new(); reached.len()];
    for twin in [false, true] {
        let runs: Vec<usize> = (0..reached.len())
            .filter(|&r| reached[r].twin == twin)
            .collect();
        choose(&reads, reached, &runs, &mut held);
    }
    let pairs: Vec<(usize, usize)> = (0..reached.len())
        .flat_map(|r| held[r].iter().map(move |&k| (r, k)))
        .collect();
    let wanted: usize = pairs.iter().map(|&(r, _)| reached[r].states.len()).sum();
    let capped = wanted > KEPT_EVALS;
    let limit = match capped {
        true => (KEPT_EVALS / pairs.len().max(1)).max(1),
        false => usize::MAX,
    };
    let work: Vec<(usize, &Vec<usize>)> = held
        .iter()
        .enumerate()
        .filter(|(_, h)| !h.is_empty())
        .collect();
    let ran = in_parallel(work, jobs(), |(r, held)| {
        let run = &reached[r];
        let map = &run.map;
        let mapped: Vec<OnRun> = held
            .iter()
            .map(|&k| {
                let f = &kept[k].1;
                let binders = f.binders.iter().map(|e| map.e(*e)).collect();
                (k, binders, map.pred(&f.body), f.all_rows)
            })
            .collect();
        let (states, breaks) = first_breaks(run, &mapped, limit);
        #[cfg(feature = "shadow")]
        reference::check(run, &mapped, limit, (states, &breaks));
        let mut broken: Vec<String> = Vec::new();
        let mut read: Vec<(usize, usize)> = Vec::new();
        let mut evals = 0usize;
        for ((k, ..), first) in mapped.iter().zip(&breaks) {
            if let Some((at, rows)) = first {
                broken.push(format!(
                    "the kept formula `{}` fails on state {at} the miner's BFS reached in the cone of {}{}, at rows {rows:?}",
                    kept[*k].0,
                    target_name(ts, run.target),
                    if run.twin { " at one instance per entity" } else { "" },
                ));
            }
            let n = first.as_ref().map_or(states, |(at, _)| at + 1);
            evals += n;
            read.push((*k, n));
        }
        (broken, read, evals)
    });
    let mut out = KeptCheck {
        read: vec![0; kept.len()],
        capped,
        ..KeptCheck::default()
    };
    for (broken, read, evals) in ran {
        out.faults.extend(broken);
        for (k, n) in read {
            out.read[k] += n;
        }
        out.evals += evals;
    }
    out
}

/// A formula of the kept set by its number there, in the ids of a run's system: its binders,
/// its body, and whether it is over every row.
type OnRun = (usize, Vec<EntId>, Pred, bool);

/// The first state read that breaks a formula, by its place in the run, with the rows.
type Break = Option<(usize, Vec<u8>)>;

/// How many states of `run` were read, `limit` at most, and per formula of `formulas` the first
/// of them that breaks it, with the rows.
fn first_breaks(run: &Reached, formulas: &[OnRun], limit: usize) -> (usize, Vec<Break>) {
    let sub = &run.system;
    // The formulas that read the same cells, and whether a state shows them new values: a
    // formula has one answer on all the states that agree there, so it is evaluated on the
    // first of them.
    let mut groups: Vec<(VarSet, Vec<usize>)> = Vec::new();
    for (j, (_, binders, body, all_rows)) in formulas.iter().enumerate() {
        let mut vars = VarSet::new();
        sub.pred_reads(body, &mut vars);
        if !all_rows {
            vars.extend(binders.iter().map(|e| sub.entity(*e).exists));
        }
        match groups.iter_mut().find(|(v, _)| *v == vars) {
            Some((_, of)) => of.push(j),
            None => groups.push((vars, vec![j])),
        }
    }
    let mut groups: Vec<(Distinct, Vec<usize>)> = (groups.into_iter())
        .map(|(vars, of)| {
            let cells = (vars.iter())
                .flat_map(|v| {
                    let at = sub.offset(*v);
                    at..at + sub.slots_of(&sub.var(*v).kind)
                })
                .collect();
            (Distinct::on(cells), of)
        })
        .collect();
    let mut breaks: Vec<Break> = vec![None; formulas.len()];
    let mut states = 0;
    for s in run.states.iter().take(limit) {
        for (new, of) in &mut groups {
            if !new.is_new(&s) {
                continue;
            }
            for &j in of.iter() {
                if breaks[j].is_none() {
                    let (_, binders, body, all_rows) = &formulas[j];
                    breaks[j] =
                        violation(sub, binders, body, &s, *all_rows).map(|rows| (states, rows));
                }
            }
        }
        states += 1;
    }
    (states, breaks)
}

/// Each formula (by what it `reads`) onto one of `runs` whose cone holds every var it reads,
/// in `held`. A complete run of an exact cone reaches every reachable state's projection onto
/// its vars, so a second cone would show the formula nothing new. A run's states are unpacked
/// once for all its formulas, so a formula goes to a run already chosen when one holds it,
/// and otherwise to the one of the smallest cone that does; the formulas with the fewest such
/// runs choose first. A formula no run holds is read on none.
fn choose(reads: &[VarSet], reached: &[Reached], runs: &[usize], held: &mut [Vec<usize>]) {
    let holders: Vec<Vec<usize>> = reads
        .iter()
        .map(|r| {
            runs.iter()
                .copied()
                .filter(|&c| r.is_subset(&reached[c].cone.vars))
                .collect()
        })
        .collect();
    let mut order: Vec<usize> = (0..reads.len()).collect();
    order.sort_by_key(|&k| holders[k].len());
    let size = |c: &usize| reached[*c].cone.vars.len();
    for k in order {
        let chosen = holders[k]
            .iter()
            .filter(|c| !held[**c].is_empty())
            .min_by_key(|c| size(c));
        if let Some(&c) = chosen.or_else(|| holders[k].iter().min_by_key(|c| size(c))) {
            held[c].push(k);
        }
    }
}

/// What a formula reads: its vars and the existence of every entity it binds or quantifies.
fn reads(ts: &TransitionSystem, f: &Formula) -> VarSet {
    let mut out = VarSet::new();
    ts.pred_reads(&f.body, &mut out);
    out.extend(f.binders.iter().map(|e| ts.entity(*e).exists));
    out
}

fn target_name(ts: &TransitionSystem, target: Target) -> String {
    match target {
        Target::Entity(e) => ts.entity(e).id.clone(),
        Target::Invariant(i) => ts.invariants()[i].name.clone(),
        _ => unreachable!("the miner explores entity and rule cones only"),
    }
}

/// The first rows of `binders` under which `body` fails in `state`: present rows, or with
/// `all_rows` every slot, as `Enc::holds` reads the formula.
fn violation(
    ts: &TransitionSystem,
    binders: &[EntId],
    body: &Pred,
    state: &StateSlice,
    all_rows: bool,
) -> Option<Vec<u8>> {
    let mut env = Env::new(&[]);
    search(ts, binders, body, state, all_rows, &mut env)
}

fn search(
    ts: &TransitionSystem,
    binders: &[EntId],
    body: &Pred,
    state: &StateSlice,
    all_rows: bool,
    env: &mut Env,
) -> Option<Vec<u8>> {
    let Some((&first, rest)) = binders.split_first() else {
        return (!ts.eval(body, state, env)).then(|| env.bound.clone());
    };
    for slot in 0..ts.slots(first) {
        if !all_rows && !state.is_present(ts, first, slot) {
            continue;
        }
        env.bound
            .push(u8::try_from(slot).expect("at most 255 slots"));
        let found = search(ts, rest, body, state, all_rows, env);
        env.bound.pop();
        if found.is_some() {
            return found;
        }
    }
    None
}
