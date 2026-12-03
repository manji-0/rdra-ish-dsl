//! The refinement of a model pair by an inductive invariant, for any number of rows
//! (docs/theory/refinement.md, Theorems R6 and P1, "The implementation").
//!
//! `L` is the low-level system, its invariant `I` a set of its rules (`Spec::invariant`, the
//! conditions of `refines(..).invariant(..)`), and `H` the high-level system; `π` reads each var
//! of `H` from one var of `L` (`Spec::source`), slot for slot, each entity of `H` from one of
//! `L` (`Spec::entity_of`). The check is that of Theorem P1, each part an SMT query over the
//! encoding of `L` (`encode.rs`), with no bound on the rows:
//!
//! - `I` is inductive: the prover (`prove_kept`) proves its conditions as rules, with the helper
//!   lemmas every model gets (an absent row holds base values, and the like) and no mined
//!   lemma or lemma from a CTI, so that the invariant is the one the user stated; the kept set
//!   `K` (the proved conditions and the kept helper lemmas) is inductive, holds every initial
//!   state, and implies `I`. P1 is then applied with `K`.
//! - (R-init) `π(I_L) ⊆ I_H`: `Decl_L ∧ Init_L ∧ ¬Init_H∘π` is unsatisfiable, where `Init_H∘π`
//!   is `H`'s initial-state facts with each function of `H` read as the function of `L` it is
//!   read from (`lift`).
//! - (a) for each action `a` of `L` whose use case maps to `b`: `Decl_L ∧ K ∧ Step_L(a) ∧
//!   ⋀_{b', σ} ¬Match(b', σ)` is unsatisfiable, over the actions `b'` of `b` and the bindings
//!   `σ` of their params to `a`'s params of the entity they map from. `Match(b', σ)` is the
//!   step of `b'` from `π(s)`, lifted, with each of its fresh choices taken to be the value
//!   `a`'s successor holds in the cell (any choice that matches must be that one), and its
//!   successor functions equal to those of `a` on every row: the guard of `b'` holds on the
//!   image and `π(t) = eff_H(b')(π(s))`. A param of `b'` with no param of `a` of its entity is
//!   left to an `exists`.
//! - (b) for each stutter `a` whose write set holds a var `π` reads (Lemma P2 discharges the
//!   others): `Decl_L ∧ K ∧ Step_L(a) ∧ ¬(π(t) = π(s))` is unsatisfiable.
//!
//! Each query is sound for the encoding's states, which over-approximate `L`'s at every slot
//! count (z3.md, Proposition 2), so `unsat` for every one gives `L ⊑ʳ_{π,g} H` at every slot
//! count (Theorem P1 with `K`). The binding of params and the choice of fresh values make the
//! check incomplete, never unsound: a step of `H` they miss only fails the query.
//!
//! Translation validation (`validate`): the lifting is new code, so the lifted formulas are
//! held to the native semantics on the moves of a search of `L` at the run's bounds: where the
//! lifted match of a mapped action holds, `H`'s own successor function must have the step;
//! where the lifted "image unchanged" of a stutter holds, the images must be equal, and the
//! other way round; where the lifted initial facts of `H` hold on an initial state of `L`, its
//! image must be initial in `H`. A disagreement is a fault, and the refinement is not claimed.
//! `H`'s own encoding is held to its native steps as `prove` holds `L`'s (`step_faults`,
//! `compare_faults`).

use std::collections::{BTreeSet, HashSet, VecDeque};

use super::encode::{self, Enc, Formula, Frame, Unsupported};
use super::smt::{self, and, eq, not, or, Command, Expr, Opt, Script, Sort};
use super::{
    check_lemmas, prove_kept, read_cti, Cti, Proof, ProveOptions, Sat, Solver, SolverError, Verdict,
};
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::types::{ActId, EntId, GuardWhy, Pred, VarId};
use crate::lifecycle::TransitionSystem;

/// Calls its argument with each state of a set; `false` when the set is too large to read.
pub type Universe<'a> = dyn Fn(&mut dyn FnMut(&StateSlice)) -> bool + 'a;

/// What an action of `L` maps to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A step of the use case of `H` whose actions these are.
    Step(Vec<ActId>),
    /// A stutter whose write set holds a var `π` reads: condition (b) is checked.
    Stutter,
    /// A stutter Lemma P2 discharges: not checked.
    Discharged,
}

/// The pair and its mapping, as `lifecycle/refines.rs::Pair` holds them.
pub struct Spec<'a> {
    pub low: &'a TransitionSystem,
    pub high: &'a TransitionSystem,
    /// `low` at one instance per entity, for the prover's mining and its checks; `None` when
    /// `low` already has one or none was built.
    pub low_twin: Option<&'a TransitionSystem>,
    /// `high` at one instance per entity, for the check of its encoding.
    pub high_twin: Option<&'a TransitionSystem>,
    /// Per var of `H`, by index, the var of `L` it reads.
    pub source: &'a [VarId],
    /// Per entity of `H`, by index, the entity of `L` its rows are read from.
    pub entity_of: &'a [EntId],
    /// Per action of `L`, by index.
    pub targets: &'a [Target],
    /// The invariant's conditions: indices into `low.invariants()`.
    pub invariant: &'a [usize],
    /// `π` on native states.
    pub project: &'a dyn Fn(&StateSlice) -> State,
    /// Calls its argument with every state of `L` at its bounds whose absent rows hold base
    /// values (`refines.rs::Pair::check_bounded`'s universe); `false` when there are too many
    /// to read.
    pub universe: &'a Universe<'a>,
}

/// The verdict of one query.
#[derive(Clone, Debug)]
pub enum Obligation {
    /// Unsatisfiable: the condition holds on every state of the invariant, any number of rows.
    Holds,
    /// A state of `K` (and a step) that breaks it, from the solver's model.
    Fails(Cti),
    /// z3 gave up.
    Unknown,
    /// The encoding cannot state it; the text says why.
    OutOfScope(String),
    /// Not asked: the invariant is not proved inductive, or the action is discharged (P2).
    Unchecked,
}

impl Obligation {
    pub fn holds(&self) -> bool {
        matches!(self, Obligation::Holds)
    }
}

/// What the translation validation read (`validate`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Validated {
    /// The states of `L` it reached and the moves it read, and whether it read every move
    /// from every reachable state.
    pub states: usize,
    pub moves: usize,
    pub complete: bool,
    /// Moves of a mapped action that `H` matches and the lifted match does not: not a fault
    /// (the binding of params is incomplete), but such a move would fail the query.
    pub missed: usize,
    /// The states of `L` at its bounds, reached or not, where the kept set holds, from which
    /// the moves were read as well; `None` when there were too many, or the queries were not
    /// asked.
    pub kept_states: Option<usize>,
}

/// What the check found.
#[derive(Clone, Debug)]
pub struct Refinement {
    /// The proof of the invariant's conditions, as rules of `L`, and the lemmas it kept.
    pub proof: Proof,
    /// (R-init).
    pub init: Obligation,
    /// Per action of `L`, by index: (a) or (b).
    pub actions: Vec<Obligation>,
    /// Checks of this check's own output that failed: tool bugs, with any of which the
    /// refinement is not claimed.
    pub faults: Vec<String>,
    pub validated: Validated,
}

impl Refinement {
    /// Every condition of the invariant proved inductive.
    pub fn inductive(&self) -> bool {
        self.proof
            .rules
            .iter()
            .all(|r| matches!(r.verdict, Verdict::Proved))
    }

    /// `L ⊑ʳ_{π,g} H` at every slot count: the invariant is inductive, every query holds, and
    /// no check of the output failed.
    pub fn refines(&self, targets: &[Target]) -> bool {
        self.inductive()
            && self.faults.is_empty()
            && self.init.holds()
            && (self.actions.iter().zip(targets))
                .all(|(o, t)| *t == Target::Discharged || o.holds())
    }
}

/// `H`'s sorts, as `L`'s.
fn lift_sort(entity_of: &[EntId]) -> impl Fn(Sort) -> Sort + '_ {
    move |s| match s {
        Sort::Ent(e) => Sort::Ent(entity_of[e.index()]),
        s => s,
    }
}

/// The number after `prefix` in `name`, when the rest is all digits.
fn numbered(name: &str, prefix: &str) -> Option<usize> {
    let rest = name.strip_prefix(prefix)?;
    (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
        .then(|| rest.parse().ok())
        .flatten()
}

/// A term of `H`'s encoding read over `L`'s symbols: each function of `H` as the function of
/// `L` its var is read from, in the same frame; `nil` and `zero` of `H`'s entity as those of the
/// entity it is read from; the params `p<i>` as `params[i]` and the fresh constants `c<k>` as
/// `fresh[k]`.
fn lift(spec: &Spec, e: &Expr, params: &[Expr], fresh: &[Expr]) -> Expr {
    let low = Enc { ts: spec.low };
    let sort = lift_sort(spec.entity_of);
    let sym = |head: &str, args: &[Expr]| -> Option<Expr> {
        if let [row] = args {
            let (pre, frame) = match head.strip_suffix("_n") {
                Some(pre) => (pre, Frame::Post),
                None => (head, Frame::Pre),
            };
            let k = numbered(pre, "v")?;
            return Some(low.read(spec.source[k], frame, row));
        }
        if !args.is_empty() {
            return None;
        }
        if let Some(e) = numbered(head, "nil") {
            return Some(encode::nil(spec.entity_of[e]));
        }
        if let Some(e) = numbered(head, "zero") {
            return Some(encode::zero(spec.entity_of[e]));
        }
        if let Some(i) = numbered(head, "p") {
            return params.get(i).cloned();
        }
        numbered(head, "c").and_then(|k| fresh.get(k).cloned())
    };
    e.rewrite(&sort, &sym)
}

/// The step of `H`'s action `b` from `π(s)` to `π(t)`, lifted over `L`'s symbols for the
/// action `a` of `L`, for every binding of `b`'s params to `a`'s: one formula per binding.
fn matches(spec: &Spec, a: ActId, b: ActId) -> Result<Vec<Expr>, Unsupported> {
    let (l, h) = (spec.low, spec.high);
    let low = Enc { ts: l };
    let la = &l.actions()[a.index()];
    let hb = &h.actions()[b.index()];
    let terms = Enc { ts: h }.step_terms(hb);
    // Per param of `b`: the params of `a` of the entity it maps from.
    let cands: Vec<Vec<usize>> = (hb.params.iter())
        .map(|p| {
            let want = spec.entity_of[p.entity.index()];
            (la.params.iter().enumerate())
                .filter(|(_, q)| q.entity == want)
                .map(|(j, _)| j)
                .collect()
        })
        .collect();
    let mut bindings: Vec<Vec<Option<usize>>> = vec![Vec::new()];
    for c in &cands {
        bindings = match c.is_empty() {
            true => bindings
                .into_iter()
                .map(|mut b| {
                    b.push(None);
                    b
                })
                .collect(),
            false => (bindings.into_iter())
                .flat_map(|b| {
                    c.iter().map(move |j| {
                        let mut b = b.clone();
                        b.push(Some(*j));
                        b
                    })
                })
                .collect(),
        };
        if bindings.len() > 256 {
            return Err(Unsupported(format!(
                "more than 256 bindings of the params of {}",
                hb.name
            )));
        }
    }
    let planted_guards = crate::lifecycle::explore::symmetry::dropped("refines_lift_guards");
    let mut out = Vec::new();
    for binding in bindings {
        let mut quantified = Vec::new();
        let params: Vec<Expr> = (binding.iter().zip(&hb.params).enumerate())
            .map(|(i, (j, p))| match j {
                Some(j) => encode::param(*j, la.params[*j].entity),
                None => {
                    let v = Expr::sym(
                        format!("hp{i}"),
                        Sort::Ent(spec.entity_of[p.entity.index()]),
                    );
                    quantified.push(v.clone());
                    v
                }
            })
            .collect();
        // A fresh choice of `b` is the value `a`'s successor holds in its cell.
        let fresh: Vec<Expr> = (terms.fresh.iter())
            .map(|(v, p)| {
                low.read(
                    spec.source[v.index()],
                    Frame::Post,
                    &params[usize::from(*p)],
                )
            })
            .collect();
        let mut parts = Vec::new();
        for c in &terms.commands {
            match c {
                // A planted fault for the tests: the refined model's guards dropped.
                Command::Assert(_) if planted_guards => {}
                Command::Assert(e) => parts.push(lift(spec, e, &params, &fresh)),
                Command::DefineFun(f, xs, body) if f.name != "now_n" => {
                    let k = numbered(f.name.strip_suffix("_n").unwrap_or(""), "v")
                        .ok_or_else(|| Unsupported(format!("a function {} of H", f.name)))?;
                    let [x] = xs.as_slice() else {
                        return Err(Unsupported(format!("a function {} of H", f.name)));
                    };
                    let x = lift(spec, x, &params, &fresh);
                    let body = lift(spec, body, &params, &fresh);
                    let theirs = low.read(spec.source[k], Frame::Post, &x);
                    parts.push(smt::forall(vec![x], eq(body, theirs)));
                }
                Command::DefineFun(..) | Command::DeclareConst(_) => {}
                _ => return Err(Unsupported("a command of H's step".to_string())),
            }
        }
        if let Some(why) = terms.loose.first() {
            // A dropped guard or a havocked write of `H` would let the match admit a step `H`
            // does not take: refuse it.
            return Err(Unsupported(format!("the refined model's step {why}")));
        }
        let m = match parts.is_empty() {
            true => Expr::bool(true),
            false => and(parts),
        };
        out.push(match quantified.is_empty() {
            true => m,
            false => smt::exists(quantified, m),
        });
    }
    Ok(out)
}

/// `π(t) = π(s)`: every var of `L` that `π` reads keeps its value on every row.
fn image_kept(spec: &Spec) -> Expr {
    let low = Enc { ts: spec.low };
    let read: BTreeSet<VarId> = spec.source.iter().copied().collect();
    let parts: Vec<Expr> = read
        .into_iter()
        .map(|v| {
            let e = spec.low.var_entity(v).expect("a row var");
            let x = Expr::sym("x", Sort::Ent(e));
            smt::forall(
                vec![x.clone()],
                eq(low.read(v, Frame::Post, &x), low.read(v, Frame::Pre, &x)),
            )
        })
        .collect();
    match parts.is_empty() {
        true => Expr::bool(true),
        false => and(parts),
    }
}

/// `H`'s initial-state facts, lifted.
fn initial_high(spec: &Spec) -> Result<Expr, Unsupported> {
    let terms = Enc { ts: spec.high }.initial_terms()?;
    let parts: Vec<Expr> = (terms.iter())
        .filter_map(|c| match c {
            Command::Assert(e) => Some(lift(spec, e, &[], &[])),
            _ => None,
        })
        .collect();
    Ok(match parts.is_empty() {
        true => Expr::bool(true),
        false => and(parts),
    })
}

/// The goal of each action of `L`: the formula whose negation the query asserts; `None` for
/// a discharged stutter.
fn goals(spec: &Spec) -> Vec<Option<Result<Expr, Unsupported>>> {
    (spec.targets.iter().enumerate())
        .map(|(a, t)| match t {
            Target::Discharged => None,
            Target::Stutter => Some(Ok(image_kept(spec))),
            Target::Step(bs) => {
                let mut all = Vec::new();
                for b in bs {
                    match matches(spec, ActId::at_index(a), *b) {
                        Ok(ms) => all.extend(ms),
                        Err(why) => return Some(Err(why)),
                    }
                }
                Some(Ok(match all.is_empty() {
                    true => Expr::bool(false),
                    false => or(all),
                }))
            }
        })
        .collect()
}

/// Checks `L ⊑ʳ_{π,g} H` by Theorem P1 with the invariant's kept set, for any number of rows
/// (module doc).
pub fn prove_refinement<S: Solver + Send>(
    spec: &Spec,
    solvers: &mut [S],
    options: ProveOptions,
) -> Result<Refinement, SolverError> {
    let (l, h) = (spec.low, spec.high);
    let (certified, lemmas) = prove_kept(
        l,
        spec.low_twin,
        spec.invariant,
        &BTreeSet::new(),
        solvers,
        options,
        None,
        true,
    )?;
    let proof = certified.proof;
    let mut faults = proof.faults.clone();
    let enc = Enc { ts: l };
    let goals = goals(spec);
    let init_goal = initial_high(spec);
    let mut out = Refinement {
        init: Obligation::Unchecked,
        actions: vec![Obligation::Unchecked; spec.targets.len()],
        faults: Vec::new(),
        validated: Validated::default(),
        proof,
    };

    // (R-init) needs no invariant.
    let solver = &mut solvers[0];
    let mut base = Script::from([Command::Reset, Command::SetOption(Opt::Mbqi(true))]);
    base.append(&enc.declarations());
    solver.run(base.text())?;
    out.init = match (&init_goal, &enc.initial()) {
        (Err(Unsupported(why)), _) | (_, Err(Unsupported(why))) => {
            Obligation::OutOfScope(why.clone())
        }
        (Ok(goal), Ok(init)) => {
            let mut s = Script::from([Command::Push]);
            s.append(init);
            s.push(Command::Assert(not(goal.clone())));
            solver.run(s.text())?;
            let sat = solver.check_sat(options.rlimit)?;
            solver.run(&Command::Pop.to_string())?;
            match sat {
                Sat::Unsat => Obligation::Holds,
                Sat::Sat => Obligation::Fails(Cti {
                    step: "an initial state".to_string(),
                    rows: Vec::new(),
                }),
                Sat::Unknown => Obligation::Unknown,
            }
        }
    };

    // (a) and (b), under the kept set, once the invariant is proved inductive.
    let mut kept: Vec<Expr> = Vec::new();
    let asked = out.inductive() && proof_ok(&out.proof);
    if asked {
        let mut hyps = Script::default();
        let proved = (out.proof.rules.iter()).map(|r| {
            let inv = &l.invariants()[r.inv];
            Formula {
                binders: inv.binders.clone(),
                body: inv.body.clone(),
                all_rows: false,
            }
        });
        for f in proved.chain(lemmas.iter().map(|(_, f)| f.clone())) {
            match enc.holds(&f, Frame::Pre) {
                Ok(e) => {
                    hyps.push(Command::Assert(e.clone()));
                    kept.push(e);
                }
                Err(_) => unreachable!("a kept formula encodes"),
            }
        }
        let none = Formula {
            binders: Vec::new(),
            body: Pred::True,
            all_rows: false,
        };
        for (a, goal) in goals.iter().enumerate() {
            let Some(goal) = goal else { continue };
            let goal = match goal {
                Ok(g) => g,
                Err(Unsupported(why)) => {
                    out.actions[a] = Obligation::OutOfScope(why.clone());
                    continue;
                }
            };
            let step = enc.step(&l.actions()[a]);
            let mut s = Script::from([Command::Push]);
            s.append(&step.commands);
            s.append(&hyps);
            s.push(Command::Assert(not(goal.clone())));
            solver.run(s.text())?;
            out.actions[a] = match solver.check_sat(options.rlimit)? {
                Sat::Unsat => Obligation::Holds,
                Sat::Sat => {
                    Obligation::Fails(read_cti(&mut *solver, l, ActId::at_index(a), &none)?)
                }
                Sat::Unknown => Obligation::Unknown,
            };
            solver.run(&Command::Pop.to_string())?;
        }
    }

    // The checks of the output: `H`'s encoding against its native steps, and the lifted
    // formulas against the native moves of `L`.
    let cap = match check_lemmas() {
        true => encode::DEEP_MOVE_CAP,
        false => encode::MOVE_CAP,
    };
    if let Some(one) = spec.high_twin.or((h.most_slots() == 1).then_some(h)) {
        faults.extend(encode::step_faults(h, one, cap, &[]).faults);
    }
    let params: Vec<Vec<EntId>> = (h.actions().iter())
        .map(|a| a.params.iter().map(|p| p.entity).collect())
        .collect();
    let guards: Vec<encode::Encoded> = (h.actions().iter().zip(&params))
        .flat_map(|(a, params)| {
            (a.guards.iter())
                .filter(|g| g.why != GuardWhy::Clock)
                .map(move |g| encode::Encoded {
                    pred: &g.pred,
                    params,
                    bound: &[],
                })
        })
        .collect();
    faults.extend(encode::compare_faults(h, &guards));
    let kept = asked.then_some(kept.as_slice());
    let (validated, found) = validate(spec, &goals, init_goal.as_ref().ok(), kept, cap);
    faults.extend(found);
    out.validated = validated;
    out.faults = faults;
    Ok(out)
}

/// The proof of the invariant has no fault of its own.
fn proof_ok(p: &Proof) -> bool {
    p.faults.is_empty()
}

/// Holds the lifted goals to the native moves of a search of `L` at its bounds, up to `cap`
/// moves (module doc): the faults found.
///
/// Where the queries were asked under the kept set `kept`, the same is read on the moves from
/// every state of `L` at its bounds where `kept` holds, reached or not (`Spec::universe`): the
/// states the queries range over at these bounds. So a lifted condition that holds of a move
/// `H` does not match is a fault there too, not only on the moves a search reaches.
fn validate(
    spec: &Spec,
    goals: &[Option<Result<Expr, Unsupported>>],
    init: Option<&Expr>,
    kept: Option<&[Expr]>,
    cap: usize,
) -> (Validated, Vec<String>) {
    use super::smt::eval::{eval_in, Val};
    let (l, h) = (spec.low, spec.high);
    let mut out = Validated::default();
    let mut faults = Vec::new();
    let high_init: HashSet<State> = h.initial_states().into_iter().collect();
    let eval = |e: &Expr, m: &encode::Model| match eval_in(e, m, &mut Vec::new()) {
        Ok(Val::Bool(b)) => Ok(b),
        Ok(v) => Err(format!("{v:?}, not a Boolean")),
        Err(why) => Err(why),
    };
    let mut seen: HashSet<State> = HashSet::new();
    let mut queue: VecDeque<State> = VecDeque::new();
    for s in l.initial_states() {
        if let Some(init) = init {
            let native = high_init.contains(&(spec.project)(&s));
            match eval(init, &encode::Model::of(l, &s)) {
                Ok(true) if !native => faults.push(
                    "the lifted initial facts of the refined model hold on an initial state whose image is not initial there".to_string(),
                ),
                Ok(_) => {}
                Err(why) => faults.push(format!("the lifted initial facts: {why}")),
            }
        }
        if seen.insert(s.clone()) {
            queue.push_back(s);
        }
    }
    // Each move from `s` held to the lifted goal of its action; the moves, for the search.
    let moves_from = |s: &StateSlice, out: &mut Validated, faults: &mut Vec<String>| {
        let ps = (spec.project)(s);
        let high_moves: Vec<(ActId, State)> = h.moves(&ps).map(|m| (m.act, m.next)).collect();
        let moves: Vec<_> = l.moves(s).collect();
        for m in &moves {
            out.moves += 1;
            let a = m.act.index();
            let Some(Ok(goal)) = &goals[a] else { continue };
            let pt = (spec.project)(&m.next);
            let native = match &spec.targets[a] {
                Target::Step(bs) => high_moves.iter().any(|(b, n)| bs.contains(b) && *n == pt),
                _ => pt == ps,
            };
            let model = encode::Model::step(l, s, &m.params, &m.next);
            let name = &l.actions()[a].name;
            match (eval(goal, &model), &spec.targets[a]) {
                (Ok(true), _) if !native => faults.push(format!(
                    "the lifted condition of {name} holds of a move the refined model does not match"
                )),
                (Ok(false), Target::Step(_)) if native => out.missed += 1,
                (Ok(false), _) if native => faults.push(format!(
                    "the lifted condition of the stutter {name} fails on a move that leaves the image"
                )),
                (Ok(_), _) => {}
                (Err(why), _) => faults.push(format!("the lifted condition of {name}: {why}")),
            }
        }
        moves
    };
    out.complete = true;
    while let Some(s) = queue.pop_front() {
        if out.moves >= cap {
            out.complete = false;
            break;
        }
        out.states += 1;
        for m in moves_from(&s, &mut out, &mut faults) {
            if seen.insert(m.next.clone()) {
                queue.push_back(m.next);
            }
        }
    }
    // Every state of the bounds where the kept set holds.
    if let Some(kept) = kept {
        let mut n = 0;
        let read = (spec.universe)(&mut |s: &StateSlice| {
            let holds = kept
                .iter()
                .all(|k| eval(k, &encode::Model::of(l, s)) == Ok(true));
            if holds {
                n += 1;
                moves_from(s, &mut out, &mut faults);
            }
        });
        out.kept_states = read.then_some(n);
    }
    faults.sort();
    faults.dedup();
    (out, faults)
}
