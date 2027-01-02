//! Unbounded proofs: which state rules hold for any number of rows (docs/formal-verification.md,
//! "Proofs for any number of rows").
//!
//! Each rule is a candidate invariant over the encoding in `encode`. The prover keeps a set of
//! candidates that is inductive together (Houdini): every candidate holds in every initial
//! state, and no step from a state where all of them hold breaks one. A rule in that set is
//! proved for every slot count. Helper lemmas join the candidates and are kept only when they
//! survive too. Houdini over one fixed set of candidates, with every answer exact, keeps the
//! largest inductive subset of it; this one keeps an inductive set that may be smaller: an
//! `unknown` drops a candidate as a break does, a dropped candidate never returns, the lemmas
//! that wait join only once a rule falls, and each strengthening round starts Houdini over.
//! Only inductiveness matters for soundness; a smaller set costs proofs. A rule outside the set is unproved, with the step that breaks it
//! from a state where the set holds: a counterexample to induction, which need not be
//! reachable. The bounded engines, not this one, find counterexamples.

mod consecution;
mod encode;
#[cfg(not(kani))]
mod explored;
mod mine;
mod parts;
#[cfg(not(kani))]
mod refine;
mod smt;
mod solver;
mod strengthen;
#[cfg(not(kani))]
mod uniform;

use std::collections::{BTreeMap, BTreeSet};

#[cfg(not(kani))]
pub use refine::{prove_refinement, Obligation, Refinement, Spec, Target, Validated};
#[cfg(test)]
pub(crate) use solver::Plant;
pub use solver::{Sat, Solver, SolverError, SMT_DUMP_ENV, Z3};
#[cfg(not(kani))]
pub use uniform::same_up_to_bound;

use crate::lifecycle::cone::VarSet;
use crate::lifecycle::types::{ActId, CmpOp, Domain, EntId, Pred, Term, VarId, VarKind};
use crate::lifecycle::TransitionSystem;
use consecution::{groups, Implied, Unbroken};
use encode::{Enc, Formula, Frame, Unsupported};
use parts::Part;
use smt::{Command, Expr, Opt, Script, Sort};
use solver::Sexp;

/// What the prover says about each rule it was asked about.
#[derive(Clone, Debug)]
pub struct Proof {
    /// One per rule, in the order asked.
    pub rules: Vec<RuleProof>,
    /// The helper lemmas the proof kept, as text a reader can check.
    pub lemmas: Vec<String>,
    /// Guards and writes the encoding could not express: guards it dropped and writes it
    /// left free. Both only add steps, so a proof stays sound; a rule may fail to prove.
    pub loose: Vec<String>,
    /// The checks of the proof's own output that failed (`Proof::fault`): each is a tool bug,
    /// and with any of them no rule is proved.
    pub faults: Vec<String>,
    /// How the kept set was held to explored states (`certify`); `None` when no check ran,
    /// as on a proof that proves no rule and keeps no lemma.
    pub held: Option<Held>,
}

/// How a proof's kept set K, its proved rules and its kept lemmas, was held to the states the
/// explorer reached (`certify`): natively on the miner's stored states
/// (`explored::kept_faults`), and through the encoding by `eval_in` on the states the
/// one-instance check of the steps reaches (`encode::step_faults`). Only a proof whose checks
/// all passed has its `held` read: a failure is a fault (`Proof::fault`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    /// The formulas of K.
    pub formulas: usize,
    /// The formulas of K that no check read on any state, by text: no mining run holds every
    /// var they read, and neither check at one instance ran.
    pub unread: Vec<String>,
    /// The evaluations on the miner's states, and whether `explored::KEPT_EVALS` cut them.
    pub mined_evals: usize,
    pub mined_capped: bool,
    /// The most states at one instance a formula of K was read on; 0 when that check did not
    /// run.
    pub one_states: usize,
    /// K's inductiveness at one instance, by enumeration (`encode::inductive_faults`).
    pub inductive: Inductive,
}

impl Held {
    /// Every formula of K was read on at least one explored state.
    pub fn complete(&self) -> bool {
        self.unread.is_empty()
    }
}

/// What the check of K's inductiveness at one instance read (`encode::inductive_faults`,
/// docs/design/positive-verdicts.md, stage 4 (b)). A move it found that leaves K by a step of
/// the encoding is a fault, so only a proof without one has its `held` read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inductive {
    /// The check ran: a system at one instance, not reduced, whose initial states the cap
    /// admits, every one of which satisfies K.
    pub ran: bool,
    /// The initial states at one instance every formula of K was evaluated on.
    pub initial: usize,
    /// The slices K's inductiveness splits into (per action, the vars a move reads and those
    /// of the formulas it may break), and those that finished within their share of the cap.
    pub slices: usize,
    pub checked: usize,
    /// The assignments of the slices' cells under which the formulas of K within them hold,
    /// and the native moves taken from them.
    pub states: usize,
    pub moves: usize,
    /// Moves from a state of K that leave K by a step of the encoding: each a fault, and a
    /// slice stops at its first.
    pub broken: usize,
    /// Moves from a state of K that leave K and are no step of the encoding.
    pub escapes: usize,
    /// Candidate moves out of K neither confirmed nor ruled out: from the whole state of K
    /// found around one, no move leaves K, so the slicing missed a read.
    pub open: usize,
}

impl Inductive {
    /// Every slice was enumerated and no native move from a state of K left K: K, as the
    /// encoding reads it, is an inductive invariant of the system at one instance.
    pub fn closed(&self) -> bool {
        self.ran
            && self.checked == self.slices
            && self.broken == 0
            && self.escapes == 0
            && self.open == 0
    }
}

impl Proof {
    pub fn proved(&self) -> usize {
        self.rules
            .iter()
            .filter(|r| matches!(r.verdict, Verdict::Proved))
            .count()
    }

    pub fn unproved(&self) -> usize {
        self.rules
            .iter()
            .filter(|r| matches!(r.verdict, Verdict::Unproved(_)))
            .count()
    }

    /// Records a check of the proof that failed: a bug of the encoder, the builder, or the
    /// prover, never a finding about the model. No rule stays proved and no lemma kept: each
    /// proved rule is `Unproved::Uncertified`.
    pub fn fault(&mut self, why: String) {
        for r in &mut self.rules {
            if matches!(r.verdict, Verdict::Proved) {
                r.verdict = Verdict::Unproved(Unproved::Uncertified(why.clone()));
            }
        }
        self.lemmas.clear();
        self.faults.push(why);
    }

    pub fn out_of_scope(&self) -> usize {
        self.rules
            .iter()
            .filter(|r| matches!(r.verdict, Verdict::OutOfScope(_)))
            .count()
    }
}

#[derive(Clone, Debug)]
pub struct RuleProof {
    /// Index into `TransitionSystem::invariants`.
    pub inv: usize,
    pub verdict: Verdict,
}

#[derive(Clone, Debug)]
pub enum Verdict {
    /// Holds in every system the model builds at any instance counts and any Int range
    /// (docs/theory/z3.md, Theorem 1 over `Sc(M, β)`); the CLI prints that claim
    /// (`prove.rs::Claim`).
    Proved,
    Unproved(Unproved),
    /// The encoding cannot state the rule; the reason names the construct.
    OutOfScope(String),
    /// The caller's bounded engine reached a state that violates the rule, so no inductive
    /// set holds it: the prover did not try it.
    Refuted,
}

#[derive(Clone, Debug)]
pub enum Unproved {
    /// Some initial state of the encoding violates the rule. Those states hold any number of
    /// rows, and a column that starts at any value holds any Int value, so the violation may
    /// lie past the run's bounds, where the bounded engines do not see it; within them they
    /// report it with its trace.
    Initial,
    /// A step breaks the rule from a state where it and every kept candidate hold.
    NotInductive(Cti),
    /// The solver gave up on the step that `action` names.
    Unknown { action: String },
    /// The premise every check assumes, the declarations and the initial states, is
    /// inconsistent: the canary candidate `false` survived initiation (`premise`), so no rule
    /// is proved; the text says why.
    Premise(String),
    /// The proof found the rule, but a check of the proof's own output failed
    /// (`Proof::fault`): a tool bug, so it proves nothing. The text names the check.
    Uncertified(String),
}

/// The set a proof kept, for the next proof to offer first (`prove_offered`): which
/// candidates, by index, and the digest of the encoding they are indices into. It is a hint,
/// never a verdict: the next proof re-checks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certificate {
    /// The hash of what the proof sent z3 before its rounds: the options, the declarations,
    /// the initial states, the steps, and each candidate. Equal digests mean equal rounds.
    pub digest: String,
    /// The candidates the proof kept, in order.
    pub kept: Vec<usize>,
}

/// A proof, the certificate it leaves, and whether the one offered was reused.
#[derive(Clone, Debug)]
pub struct Certified {
    pub proof: Proof,
    pub certificate: Certificate,
    pub reused: bool,
}

/// A counterexample to induction: one step, the rows it reads and writes, and the rule's rows.
#[derive(Clone, Debug)]
pub struct Cti {
    /// The action's name and its rows, as `Ship(Order#1)`.
    pub step: String,
    /// One line per row: its values before, and what the step changed.
    pub rows: Vec<String>,
}

/// Per-query solver settings.
#[derive(Clone, Copy, Debug)]
pub struct ProveOptions {
    /// z3 resource units (`rlimit`) a check of a rule may spend before it counts as unknown.
    /// A unit counts solver work, not time, so the answer does not depend on the machine or
    /// its load; it does depend on the z3 version.
    pub rlimit: u32,
    /// The same for a lemma the prover adds (a helper, mined, or CTI lemma). A `.lemma()` rule
    /// of the model is a rule here and gets `rlimit`. A lemma that gives up leaves the set,
    /// which only costs proofs; a check that breaks a candidate is the slow kind, so a low
    /// limit saves the most.
    pub lemma_rlimit: u32,
}

/// The limits are set from `examples/prove_rlimit.rs` on every sample and engine-corpus case
/// under z3 5.1.0, on 1, 2, 3, and 8 solvers: no check that keeps a candidate spent more
/// than 42,000 units for a rule or 102,000 for a lemma, so the limits left about 480 and 20
/// times that. With the Houdini rounds run without MBQI, on every sample on 1 and 4
/// solvers, no such check spent more than 169,000 and 146,000 units: about 120 and 14 times
/// below the limits. With the set asserted through activation literals, on every sample
/// on 4 solvers, at most 158,000 and 144,000: about 120 and 14 times below. With the checks
/// and lemmas `consecution` leaves out, on the samples on 1, 2 and 3 solvers, at most 120,000
/// and 62,000: about 160 and 32 times below. Under z3 5.4.1, on the samples on 1 and 4 solvers
/// and the engine corpus on 2, at most 120,000 and 84,000 (5.1.0 on the same runs: 120,000 and
/// 110,000), with the same rules proved and the same lemmas kept. Only such a check
/// must fit: a lemma check past its limit drops the
/// lemma, as a step that breaks it does.
impl Default for ProveOptions {
    fn default() -> Self {
        ProveOptions {
            rlimit: 20_000_000,
            lemma_rlimit: 2_000_000,
        }
    }
}

/// The z3 versions the limits above were measured on, as `z3 --version` prints them; the
/// flake pins the first (`flake.nix`, `flake.lock`). A unit is z3's own count of solver work,
/// which a release may count differently or spend differently on the same query, a patch
/// release included, so a version is listed only once it has been measured. To add one: run
/// `examples/prove_rlimit.rs` under it on 1 and 4 solvers, check that no unsat check spends
/// more than a tenth of either limit and that every domain-sample rule is still proved (the
/// `proof_equivalence` tests assert the first on 1, 2, and 3 solvers, the second on 2), and
/// update the figures above.
pub const VERIFIED_Z3: &[&str] = &["5.4.1", "5.1.0"];

/// The note `verify --prove` prints when `version`, the line `z3 --version` printed (as
/// `Z3 version 5.4.1 - 64 bit`), names no version in `VERIFIED_Z3`; `None` when it names one.
/// The version must match exactly: see `VERIFIED_Z3`.
pub fn unverified_z3_note(version: &str) -> Option<String> {
    let mut words = version.split_whitespace();
    let number = words
        .by_ref()
        .find(|w| w.eq_ignore_ascii_case("version"))
        .and_then(|_| words.next());
    let verified = VERIFIED_Z3.join(", ");
    match number {
        Some(n) if VERIFIED_Z3.contains(&n) => None,
        Some(n) => Some(format!(
            "note: z3 {n} is not a version the proof's resource limits were measured on ({verified}); a check may give up, or settle, where it would not on those"
        )),
        None => Some(format!(
            "note: cannot read the z3 version (`z3 --version` printed {version:?}); the proof's resource limits were measured on z3 {verified}"
        )),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Origin {
    Rule(usize),
    Lemma(String),
}

#[derive(Clone)]
struct Candidate {
    origin: Origin,
    formula: Formula,
    reads: VarSet,
    /// The formula over the pre-state, asserted.
    pre: Script,
    /// The candidate's activation literal in the Houdini rounds, and the commands, sent once
    /// per solver, that declare it and assert it implies the formula over the pre-state.
    act: Expr,
    activation: Script,
    /// z3 resource units a check of it may spend.
    rlimit: u32,
}

/// Why a candidate left the set, and the step that showed it.
#[derive(Clone, Debug)]
enum Fall {
    Initial,
    Step(ActId),
    /// z3 could not answer, and the reason is final: the initial states do not encode.
    Unknown(String),
    /// z3 gave up on a check of the Houdini rounds, which run without MBQI: in the initial
    /// states (`None`) or on a step. The CTI stage asks again with MBQI on.
    GaveUp(Option<ActId>),
}

/// The candidate set: what each candidate fell for, and which of the mined lemmas that wait
/// are in. A lemma that waits (`mine::Mined::wait`) stays outside the set until a rule stays
/// unproved without it: those of wait 1 join first, then those of wait 2.
struct Set<'a> {
    fell: Vec<Option<Fall>>,
    wait: &'a [u8],
    joined: u8,
}

impl Set<'_> {
    fn contains(&self, k: usize) -> bool {
        self.fell[k].is_none() && self.wait[k] <= self.joined
    }

    fn fallen(&self) -> usize {
        self.fell.iter().filter(|f| f.is_some()).count()
    }
}

/// The invariants of `ts` that come from a rule the model marks `.lemma()`.
pub fn lemma_invariants(
    model: &crate::model::SemanticModel,
    ts: &TransitionSystem,
) -> BTreeSet<usize> {
    use crate::lifecycle::types::ModelRef;
    use crate::model::RuleRef;
    ts.invariants()
        .iter()
        .enumerate()
        .filter(|(_, inv)| {
            let rule = match inv.site.fact {
                ModelRef::Forbidden(i) => RuleRef::Forbidden(i),
                ModelRef::EntityInvariant(i) => RuleRef::Invariant(i),
                ModelRef::CrossForbidden(i) => RuleRef::CrossForbidden(i),
                ModelRef::CrossInvariant(i) => RuleRef::CrossInvariant(i),
                ModelRef::Quantifier(i) => RuleRef::Quantifier(i),
                _ => return false,
            };
            model.lemma_rules.contains(&rule)
        })
        .map(|(i, _)| i)
        .collect()
}

/// `ts`'s model built again at one instance per entity, for `prove` to mine lemmas from:
/// a cone that passes the mining cap at `ts`'s bounds often finishes there. `None` when `ts`
/// already has one instance, or when the build differs from `ts` in more than its bounds
/// (errors, or other entities, vars, or rules), so the twin's ids are always `ts`'s.
pub fn mining_twin(
    model: &crate::model::SemanticModel,
    scope: &crate::lifecycle::Scope,
    ts: &TransitionSystem,
) -> Option<TransitionSystem> {
    if ts.most_slots() == 1 {
        return None;
    }
    let bounds = ts.bounds.at(std::num::NonZeroU8::MIN);
    let built = TransitionSystem::build(model, bounds, scope);
    let twin = built.ts;
    let same = !crate::lifecycle::has_errors(&built.diags)
        && twin.entity_ids().count() == ts.entity_ids().count()
        && ts
            .entity_ids()
            .all(|e| twin.entity(e).id == ts.entity(e).id)
        && twin.var_ids().count() == ts.var_ids().count()
        && ts
            .var_ids()
            .all(|v| twin.var(v).kind == ts.var(v).kind && twin.var(v).domain == ts.var(v).domain)
        && twin.invariants().len() == ts.invariants().len()
        && ts
            .invariants()
            .iter()
            .zip(twin.invariants())
            .all(|(a, b)| a.name == b.name);
    same.then_some(twin)
}

/// Proves `rules` (indices into `ts.invariants()`) for any number of rows. Lemmas are mined
/// from `ts` and from `twin` (`mining_twin`), when given. The checks of one scope are shared
/// out over `solvers`, at least one; the proof does not depend on how many there are
/// (`violated_each`).
///
/// A rule in `refuted` has a reachable violation, found by a bounded engine: no inductive set
/// that holds in the initial states holds it, so it is no candidate and its verdict is
/// `Refuted`. Leaving it out spares its checks and the pass with the fine lemmas its fall would
/// start. The set Houdini keeps never holds it, so the rules proved are meant to be the same:
/// this holds when z3's answers are exact and the bounded engine's violation is real, and
/// `proof_equivalence` compares the kind of each verdict on the samples and the corpus. The
/// fine lemmas kept, and the CTIs, may differ: fewer of those lemmas may be kept. Its cone is
/// still mined, so the candidates do not change.
pub fn prove<S: Solver + Send>(
    ts: &TransitionSystem,
    twin: Option<&TransitionSystem>,
    rules: &[usize],
    refuted: &BTreeSet<usize>,
    solvers: &mut [S],
    options: ProveOptions,
) -> Result<Proof, SolverError> {
    prove_offered(ts, twin, rules, refuted, solvers, options, None).map(|c| c.proof)
}

/// `prove`, offered the certificate an earlier proof left. It is reused when its
/// digest is this proof's, it holds every rule that is a candidate, and one round finds it
/// inductive: every candidate in it holds in the initial states, and no step from a state
/// where all of them hold breaks one. Its rules are then proved by that round, not by the
/// earlier proof. Equal digests mean the earlier proof ran the same rounds, so it kept the
/// same set and the `Proof` is the one Houdini gives; a certificate that fails the round
/// costs only the round, and the proof then runs as without one.
pub fn prove_offered<S: Solver + Send>(
    ts: &TransitionSystem,
    twin: Option<&TransitionSystem>,
    rules: &[usize],
    refuted: &BTreeSet<usize>,
    solvers: &mut [S],
    options: ProveOptions,
    offer: Option<&Certificate>,
) -> Result<Certified, SolverError> {
    prove_kept(ts, twin, rules, refuted, solvers, options, offer, false).map(|(c, _)| c)
}

/// `prove_offered`, with the lemmas the proof kept, as formulas: with the proved rules, they
/// are the kept set K, which is inductive (`refine.rs` assumes it). With `helpers_only`, the
/// candidates are the rules and the helper lemmas every model gets (`lemmas`), with no mined
/// lemma and no lemma from a CTI: the rules must then be inductive as the user stated them,
/// up to those structural facts. The miner still runs, for the checks of the kept set.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn prove_kept<S: Solver + Send>(
    ts: &TransitionSystem,
    twin: Option<&TransitionSystem>,
    rules: &[usize],
    refuted: &BTreeSet<usize>,
    solvers: &mut [S],
    options: ProveOptions,
    offer: Option<&Certificate>,
    helpers_only: bool,
) -> Result<(Certified, Vec<(String, Formula)>), SolverError> {
    assert!(!solvers.is_empty(), "a proof needs a solver");
    if let Some(why) = premise(&mut solvers[0], &Enc::of(ts), options.rlimit)? {
        return Ok((unfounded(ts, rules, refuted, why), Vec::new()));
    }
    let (mined, reached) = mine::mine(ts, twin, rules);
    #[cfg(kani)]
    let _ = reached;
    let mined: Vec<(Origin, Formula, u8)> = mined
        .into_iter()
        .filter(|_| !helpers_only)
        .map(|m| (Origin::Lemma(m.text), m.formula, m.wait))
        .collect();
    let mut extra: Vec<(String, Formula)> = Vec::new();
    for round in 0.. {
        let offer = if round == 0 { offer } else { None };
        let (mut certified, found, kept) =
            prove_round(ts, rules, refuted, solvers, options, offer, &mined, &extra)?;
        let new: Vec<(String, Formula)> = found
            .into_iter()
            .filter(|(t, _)| !extra.iter().any(|(u, _)| u == t))
            .collect();
        if new.is_empty() || round == STRENGTHEN_ROUNDS || helpers_only {
            #[cfg(not(kani))]
            certify(
                ts,
                twin,
                rules,
                refuted,
                &mined,
                &extra,
                &kept,
                &reached,
                &mut certified.proof,
            );
            return Ok((certified, kept));
        }
        extra.extend(new);
    }
    unreachable!("the rounds are bounded")
}

/// The env variable that turns on the deeper bound of the step check (`encode::DEEP_MOVE_CAP`).
/// It is off on users' runs, which it would cost a second or two; the tests turn it on: every
/// core test build, `cli/tests/prove_cli.rs` for each run it makes, and CI's
/// `verify-samples.sh --with-tlc` step. The check of the kept set on explored states
/// (`explored::kept_faults`) runs on every proof, with or without it.
pub const CHECK_LEMMAS_ENV: &str = "RDRA_ISH_CHECK_LEMMAS";

/// The env variable under which each proof prints one line on stderr with what the checks of
/// its kept set on explored states read and how long they took (`certify`).
pub const KEPT_STATS_ENV: &str = "RDRA_ISH_KEPT_STATS";

/// Whether the step check takes its deeper bound: in a test build of this crate, or with
/// `RDRA_ISH_CHECK_LEMMAS=1`.
#[cfg(not(kani))]
fn check_lemmas() -> bool {
    cfg!(test) || std::env::var(CHECK_LEMMAS_ENV).is_ok_and(|v| v == "1")
}

/// The faults a test may plant in the proof (`planted::dropped`): a wrong comparison, a false
/// lemma kept, a refuted rule kept as if proved, the kept lemmas left out of K, and the
/// encoding narrowed below the native step (`encode::step_faults`).
#[cfg(not(kani))]
const PLANTS: &[&str] = &[
    "prove_compare",
    "prove_arith",
    "prove_false_lemma",
    "prove_false_rule",
    "prove_drop_lemmas",
    "prove_domain",
    "prove_initial",
    "prove_delete",
    "prove_order",
    "prove_fork",
    "prove_one_of",
    "prove_havoc",
    "prove_each_rows",
    "prove_each_sum",
    "prove_sum_twice",
    "prove_sum_far",
];

/// The checks of a proof's own output, on every proof that proves a rule or keeps a lemma
/// (claims B1 and B16 of docs/theory/claims.md): each comparison the encoding states agrees
/// with the native one on every value at the run's bounds (`encode::compare_faults`); every
/// formula of the kept set K (each proved rule and each kept lemma) holds on the states the
/// miner's runs stored, `reached`, by the native evaluator (`explored::kept_faults`, under
/// `explored::KEPT_EVALS`); and the declarations, initial states and steps sent to z3 hold of
/// the native states and steps of the system at one instance, `twin` or `ts` itself, up to a
/// cap, deeper when `check_lemmas` is on, with K as encoded holding, by `eval_in`, on every
/// state those steps reach (`encode::step_faults`, under `encode::KEPT_STEP_EVALS`). A failure
/// is a tool bug, so the proof proves nothing (`Proof::fault`); a debug or `shadow` build
/// stops, unless a test planted the fault (`dropped`). What the checks of K read is
/// `proof.held`, which `verify` reads before it lets the proof decide a cone BFS left open
/// (`cli/verify/bfs.rs::decided_by_proof`).
#[cfg(not(kani))]
#[allow(clippy::too_many_arguments)]
fn certify(
    ts: &TransitionSystem,
    twin: Option<&TransitionSystem>,
    rules: &[usize],
    refuted: &BTreeSet<usize>,
    mined: &[(Origin, Formula, u8)],
    extra: &[(String, Formula)],
    kept: &[(String, Formula)],
    reached: &[mine::Reached],
    proof: &mut Proof,
) {
    use crate::lifecycle::planted::dropped;
    if proof.proved() == 0 && proof.lemmas.is_empty() {
        return;
    }
    // Every formula the proof encoded as a candidate, and every guard its steps assert.
    let invs: Vec<&crate::lifecycle::types::Invariant> = rules
        .iter()
        .filter(|i| !refuted.contains(i))
        .map(|&i| &ts.invariants()[i])
        .collect();
    let helpers = lemmas(ts);
    let mut preds: Vec<encode::Encoded> = Vec::new();
    for inv in &invs {
        preds.push(encode::Encoded {
            pred: &inv.body,
            params: &[],
            bound: &inv.binders,
        });
    }
    let formulas = helpers
        .iter()
        .map(|(_, f)| f)
        .chain(mined.iter().map(|(_, f, _)| f))
        .chain(extra.iter().map(|(_, f)| f));
    for f in formulas {
        preds.push(encode::Encoded {
            pred: &f.body,
            params: &[],
            bound: &f.binders,
        });
    }
    let params: Vec<Vec<EntId>> = ts
        .actions()
        .iter()
        .map(|a| a.params.iter().map(|p| p.entity).collect())
        .collect();
    for (a, params) in ts.actions().iter().zip(&params) {
        for g in a.guards.iter().filter(|g| !g.reads_bound()) {
            preds.push(encode::Encoded {
                pred: &g.pred,
                params,
                bound: &[],
            });
        }
    }
    let mut faults = encode::compare_faults(ts, &preds);
    // A planted false lemma, as if one had survived Houdini.
    let mut kept = kept.to_vec();
    if dropped("prove_false_lemma") {
        if let Some(e) = ts.entity_ids().next() {
            let planted = Formula {
                binders: vec![e],
                body: Pred::False,
                all_rows: false,
            };
            kept.push(("a planted false lemma".to_string(), planted));
        }
    }
    // K: the proved rules, then the kept lemmas. A planted wrong `proved`: each rule BFS
    // refuted, as if the proof had kept it.
    let rule = |i: usize| {
        let inv = &ts.invariants()[i];
        let f = Formula {
            binders: inv.binders.clone(),
            body: inv.body.clone(),
            all_rows: false,
        };
        (format!("rule {}", inv.name), f)
    };
    let mut set: Vec<(String, Formula)> = (proof.rules.iter())
        .filter(|r| matches!(r.verdict, Verdict::Proved))
        .map(|r| rule(r.inv))
        .collect();
    if dropped("prove_false_rule") {
        set.extend(refuted.iter().map(|&i| rule(i)));
    }
    // A planted K that is not inductive: the proved rules without the lemmas they need, true
    // on every reachable state, which only the enumeration at one instance reads past.
    if !dropped("prove_drop_lemmas") {
        set.extend(kept);
    }
    let started = std::time::Instant::now();
    let on_mined = explored::kept_faults(ts, &set, reached);
    let mined_ms = started.elapsed().as_millis();
    faults.extend(on_mined.faults);
    let mut one_states = 0;
    let mut inductive = Inductive::default();
    let mut inductive_ms = 0;
    let mut read = on_mined.read;
    if let Some(one) = twin.or((ts.most_slots() == 1).then_some(ts)) {
        // Deeper where the tests and CI turn it on: users' runs keep the cheap cap.
        let cap = match check_lemmas() {
            true => encode::DEEP_MOVE_CAP,
            false => encode::MOVE_CAP,
        };
        let check = encode::step_faults(ts, one, cap, &set);
        faults.extend(check.faults);
        one_states = check.kept_read.iter().copied().max().unwrap_or(0);
        read.iter_mut()
            .zip(&check.kept_read)
            .for_each(|(n, m)| *n += m);
        let begun = std::time::Instant::now();
        let check = encode::inductive_faults(ts, one, encode::INDUCTIVE_NODES, &set);
        inductive_ms = begun.elapsed().as_millis();
        faults.extend(check.faults);
        // Every formula of K was read on each initial state the check read in full.
        read.iter_mut().for_each(|n| *n += check.read.initial);
        inductive = check.read;
    }
    let held = Held {
        formulas: set.len(),
        unread: (set.iter().zip(&read))
            .filter(|(_, n)| **n == 0)
            .map(|((t, _), _)| t.clone())
            .collect(),
        mined_evals: on_mined.evals,
        mined_capped: on_mined.capped,
        one_states,
        inductive,
    };
    if std::env::var(KEPT_STATS_ENV).is_ok_and(|v| v == "1") {
        eprintln!(
            "kept set: {} formulas, {} unread; {} evaluations on the miner's states{} in {mined_ms} ms; read on up to {one_states} states at one instance; inductive at one instance: {}; {} ms in all",
            held.formulas,
            held.unread.len(),
            held.mined_evals,
            if held.mined_capped { " (capped)" } else { "" },
            inductive_stats(&held.inductive, inductive_ms),
            started.elapsed().as_millis()
        );
    }
    proof.held = Some(held);
    for fault in faults {
        crate::shadow_assert!(PLANTS.iter().any(|p| dropped(p)), "shadow: prove: {fault}");
        proof.fault(fault);
    }
}

/// `RDRA_ISH_KEPT_STATS`'s account of the check of K's inductiveness at one instance.
#[cfg(not(kani))]
fn inductive_stats(i: &Inductive, ms: u128) -> String {
    if !i.ran {
        return "not run".to_string();
    }
    let verdict = match i.closed() {
        true => "closed",
        false => "not shown",
    };
    format!(
        "{verdict}, {} of {} slices, {} states, {} moves, {} broken, {} escapes, {} open, in {ms} ms",
        i.checked, i.slices, i.states, i.moves, i.broken, i.escapes, i.open
    )
}

/// The canary of every proof: the candidate `false`, which must fall at initiation. It holds
/// in no state, so it survives initiation only when no initial state exists, when the
/// premise every check assumes, the declarations and the initial states, is inconsistent.
/// Then every check would be `unsat` and every candidate kept, a false rule too, so no rule is
/// proved, and the text says why. The encoding over-approximates the explorer, so the
/// explorer's initial state is one, and an inconsistent premise is a bug of the builder or the
/// encoder. The kept set needs nothing more: every candidate in it holds in every initial
/// state, so a state of the premise is one of the set too. A `.lemma()` rule is a candidate
/// like any other, not an assumption. Initial states the encoding cannot state are no
/// premise: they fail every candidate on their own (`initiation`).
///
/// The canary's initiation check is `check-sat` of the premise itself. It runs as the
/// Houdini rounds run, without MBQI, where z3 answers `unknown` for a premise with a state,
/// and `unknown` drops a candidate as `sat` does: only an `unsat` keeps the canary, so the
/// check cannot raise a false alarm. It runs on its own, under the rule limit, before the
/// rounds, and ends in a reset: a round starts with one too, so the rounds send and spend
/// what they would without it.
fn premise<S: Solver>(
    solver: &mut S,
    enc: &Enc,
    rlimit: u32,
) -> Result<Option<String>, SolverError> {
    let Ok(initial) = enc.initial() else {
        return Ok(None);
    };
    let mut s = Script::from([Command::Reset, Command::SetOption(Opt::Mbqi(false))]);
    s.append(&enc.declarations());
    s.append(&initial);
    solver.run(s.text())?;
    let sat = solver.check_sat(rlimit)?;
    solver.run(&Command::Reset.to_string())?;
    Ok(match sat {
        Sat::Sat | Sat::Unknown => None,
        Sat::Unsat => Some(
            "the canary `false` survived initiation: the encoding's declarations and initial states are inconsistent (they have no model), so every check would hold vacuously and no rule is proved; this is a bug in rdra-ish"
                .to_string(),
        ),
    })
}

/// The proof when the premise is inconsistent (`premise`): no rule proved. A rule BFS refuted
/// stays `Refuted` and one the encoding cannot state `OutOfScope`, as in a proof that runs.
fn unfounded(
    ts: &TransitionSystem,
    rules: &[usize],
    refuted: &BTreeSet<usize>,
    why: String,
) -> Certified {
    let enc = Enc::of(ts);
    let rules = rules
        .iter()
        .map(|&i| {
            let inv = &ts.invariants()[i];
            let formula = Formula {
                binders: inv.binders.clone(),
                body: inv.body.clone(),
                all_rows: false,
            };
            let verdict = match enc.holds(&formula, Frame::Pre) {
                _ if refuted.contains(&i) => Verdict::Refuted,
                Ok(_) => Verdict::Unproved(Unproved::Premise(why.clone())),
                Err(Unsupported(why)) => Verdict::OutOfScope(why),
            };
            RuleProof { inv: i, verdict }
        })
        .collect();
    let mut loose: Vec<String> = ts
        .actions()
        .iter()
        .flat_map(|a| enc.step(a).loose)
        .collect();
    loose.dedup();
    Certified {
        proof: Proof {
            rules,
            lemmas: Vec::new(),
            loose,
            faults: Vec::new(),
            held: None,
        },
        certificate: Certificate {
            digest: String::new(),
            kept: Vec::new(),
        },
        reused: false,
    }
}

/// What one round gives: the proof, the lemmas its CTIs gave, and the lemmas it kept with
/// their formulas.
type Round = (Certified, Vec<(String, Formula)>, Vec<(String, Formula)>);

/// How many times a proof is run again with the lemmas its CTIs gave (`strengthen`).
const STRENGTHEN_ROUNDS: usize = 2;

/// One proof over the rules, the helper and mined lemmas, and `extra`, the lemmas earlier
/// rounds took from CTIs; with the lemmas this round's CTIs give.
#[allow(clippy::too_many_arguments)]
fn prove_round<S: Solver + Send>(
    ts: &TransitionSystem,
    rules: &[usize],
    refuted: &BTreeSet<usize>,
    solvers: &mut [S],
    options: ProveOptions,
    offer: Option<&Certificate>,
    mined: &[(Origin, Formula, u8)],
    extra: &[(String, Formula)],
) -> Result<Round, SolverError> {
    let enc = Enc::of(ts);
    let mut verdicts: BTreeMap<usize, Verdict> = BTreeMap::new();
    let mut cands = Vec::new();
    for &i in rules.iter().filter(|i| refuted.contains(i)) {
        verdicts.insert(i, Verdict::Refuted);
    }
    let formulas = rules
        .iter()
        .filter(|i| !refuted.contains(i))
        .map(|&i| {
            let inv = &ts.invariants()[i];
            let f = Formula {
                binders: inv.binders.clone(),
                body: inv.body.clone(),
                all_rows: false,
            };
            (Origin::Rule(i), f, 0)
        })
        .chain(lemmas(ts).into_iter().map(|(o, f)| (o, f, 0)))
        .chain(mined.iter().cloned())
        .chain(
            extra
                .iter()
                .map(|(t, f)| (Origin::Lemma(t.clone()), f.clone(), 0)),
        );
    let mut wait: Vec<u8> = Vec::new();
    for (origin, formula, waits) in formulas {
        match enc.holds(&formula, Frame::Pre) {
            Ok(holds) => {
                let act = Expr::sym(format!("act{}", cands.len()), Sort::Bool);
                let activation = Script::from([
                    Command::DeclareConst(act.clone()),
                    Command::Assert(smt::implies(act.clone(), holds.clone())),
                ]);
                let pre = Script::from([Command::Assert(holds)]);
                wait.push(waits);
                let mut reads = VarSet::new();
                ts.pred_reads(&formula.body, &mut reads);
                reads.extend(formula.binders.iter().map(|e| ts.entity(*e).exists));
                let rlimit = match origin {
                    Origin::Rule(_) => options.rlimit,
                    Origin::Lemma(_) => options.lemma_rlimit,
                };
                cands.push(Candidate {
                    origin,
                    formula,
                    reads,
                    pre,
                    act,
                    activation,
                    rlimit,
                });
            }
            Err(Unsupported(why)) => {
                if let Origin::Rule(i) = origin {
                    verdicts.insert(i, Verdict::OutOfScope(why));
                }
            }
        }
    }

    let steps: Vec<_> = ts.actions().iter().map(|a| enc.step(a)).collect();
    let writes: Vec<VarSet> = ts.actions().iter().map(|a| ts.action_writes(a)).collect();
    // A step that writes nothing a candidate reads cannot break it.
    let breaks = |a: usize, c: &Candidate| c.reads.iter().any(|v| writes[a].contains(v));
    let mut loose: Vec<String> = steps.iter().flat_map(|s| s.loose.clone()).collect();
    loose.dedup();
    let initial = enc.initial();
    let digest = digest(
        &enc,
        &cands,
        &wait,
        &enc.declarations(),
        &initial,
        &steps,
        options,
    );
    let offer = offer.filter(|o| o.digest == digest && o.kept.iter().all(|k| *k < cands.len()));

    // The set, a part at a time.
    let parts = parts::split(ts, &cands, &wait);
    let settled: Vec<Settled> = (parts.iter())
        .map(|part| settle(solvers, ts, part, &breaks, offer))
        .collect::<Result<_, _>>()?;
    let reused = offer.is_some() && settled.iter().all(|s| s.reused);
    #[cfg(all(feature = "shadow", not(kani)))]
    if parts.len() > 1 && !reused {
        parts::reference::check(
            solvers,
            (&enc, &steps, &initial),
            (&cands, &wait),
            &breaks,
            &parts,
            &settled,
        )?;
    }
    let mut fell: Vec<Option<Fall>> = vec![None; cands.len()];
    let mut kept: Vec<usize> = Vec::new();
    for (part, s) in parts.iter().zip(settled) {
        kept.extend(s.kept.iter().map(|k| part.ids[*k]));
        for (k, fall) in part.ids.iter().zip(s.fell) {
            fell[*k] = fall;
        }
    }
    kept.sort_unstable();

    // Each rule that fell: its step again from the kept set plus the rule, for the CTI. The
    // model z3 gives depends on what the solver has checked before, so the solver starts over
    // for each rule, with MBQI on, and the CTIs are the same however many solvers share the
    // rules. A rule z3 gave up on in the initial states is asked about them again. It is told
    // of the whole system, not of the rule's part: a model is harder to find than a refutation,
    // and on the part alone z3 spent its limit where the other entities led it to one
    // (engine_corpus/safety_self_key.rdra).
    let with_writes: Vec<(Script, VarSet)> = steps
        .iter()
        .zip(&writes)
        .map(|(s, w)| (s.commands.clone(), w.clone()))
        .collect();
    let mut fresh = restart(&enc, true);
    // `deal` closes a scope after a solver's last rule.
    fresh.push(Command::Push);
    let fallen: Vec<(usize, usize)> = (cands.iter().enumerate())
        .filter_map(|(k, c)| match c.origin {
            Origin::Rule(i) if fell[k].is_some() => Some((k, i)),
            Origin::Rule(i) => {
                verdicts.insert(i, Verdict::Proved);
                None
            }
            Origin::Lemma(_) => None,
        })
        .collect();
    let explain = |solver: &mut S, &(k, i): &(usize, usize)| {
        let c = &cands[k];
        let mut found: Vec<(String, Formula)> = Vec::new();
        if matches!(fell[k], Some(Fall::Step(_) | Fall::GaveUp(_))) {
            solver.run(fresh.text())?;
        }
        let verdict = match &fell[k] {
            None => unreachable!("only the rules that fell are asked about"),
            Some(Fall::Initial) => Verdict::Unproved(Unproved::Initial),
            Some(Fall::Unknown(action)) => Verdict::Unproved(Unproved::Unknown {
                action: action.clone(),
            }),
            Some(Fall::GaveUp(None)) => {
                let init = initial.as_ref().expect("an initial check ran");
                let mut s = Script::from([Command::Push]);
                s.append(init);
                s.append(&violation(&enc, c, Frame::Pre));
                solver.run(s.text())?;
                let sat = solver.check_sat(c.rlimit)?;
                solver.run(&Command::Pop.to_string())?;
                match sat {
                    Sat::Sat => Verdict::Unproved(Unproved::Initial),
                    Sat::Unsat | Sat::Unknown => Verdict::Unproved(Unproved::Unknown {
                        action: "the initial states".to_string(),
                    }),
                }
            }
            Some(Fall::Step(first) | Fall::GaveUp(Some(first))) => {
                let mut cti = None;
                let order = std::iter::once(first.index())
                    .chain((0..steps.len()).filter(|a| *a != first.index()));
                for a in order.filter(|a| breaks(*a, c)) {
                    let mut s = Script::from([Command::Push]);
                    s.append(&steps[a].commands);
                    s.append(&assume(&cands, &kept));
                    s.append(&c.pre);
                    s.push(Command::Push);
                    s.append(&violation(&enc, c, Frame::Post));
                    solver.run(s.text())?;
                    let mut seen = None;
                    if solver.check_sat(c.rlimit)? == Sat::Sat {
                        cti = Some(read_cti(solver, ts, ActId::at_index(a), &c.formula)?);
                        seen = strengthen::diagram(
                            &mut *solver,
                            ts,
                            &cti_rows(ts, ActId::at_index(a), &c.formula),
                        )?;
                    }
                    solver.run(Script::from([Command::Pop, Command::Pop]).line())?;
                    if let (Some((binders, lits)), Ok(init)) = (seen, &initial) {
                        let mut hyps = assume(&cands, &kept);
                        hyps.append(&c.pre);
                        let frame = strengthen::Frame0 {
                            hyps: &hyps,
                            steps: &with_writes,
                            initial: init,
                            rlimit: options.lemma_rlimit,
                        };
                        if let Some(f) =
                            strengthen::generalize(&mut *solver, ts, &frame, &binders, lits)?
                        {
                            let text = format!(
                                "from the CTI of {}: {}",
                                ts.invariants()[i].name,
                                strengthen::text(ts, &f)
                            );
                            found.push((text, f));
                        }
                    }
                    if cti.is_some() {
                        break;
                    }
                }
                match cti {
                    Some(cti) => Verdict::Unproved(Unproved::NotInductive(cti)),
                    None => Verdict::Unproved(Unproved::Unknown {
                        action: ts.actions()[first.index()].name.clone(),
                    }),
                }
            }
        };
        Ok((verdict, found))
    };
    let mut found: Vec<(String, Formula)> = Vec::new();
    let explained = deal(solvers, &fallen, &Script::default(), explain)?;
    for ((_, i), (verdict, seen)) in fallen.iter().zip(explained) {
        verdicts.insert(*i, verdict);
        found.extend(seen);
    }

    let kept_formulas: Vec<(String, Formula)> = kept
        .iter()
        .filter_map(|k| match &cands[*k].origin {
            Origin::Lemma(text) => Some((text.clone(), cands[*k].formula.clone())),
            Origin::Rule(_) => None,
        })
        .collect();
    let kept_lemmas = kept_formulas.iter().map(|(t, _)| t.clone()).collect();
    let proof = Proof {
        rules: rules
            .iter()
            .map(|i| RuleProof {
                inv: *i,
                verdict: verdicts.remove(i).expect("every rule has a verdict"),
            })
            .collect(),
        lemmas: kept_lemmas,
        loose,
        faults: Vec::new(),
        held: None,
    };
    Ok((
        Certified {
            proof,
            certificate: Certificate { digest, kept },
            reused,
        },
        found,
        kept_formulas,
    ))
}

/// What `settle` decides of one part, each candidate by its place in the part.
struct Settled {
    fell: Vec<Option<Fall>>,
    /// The candidates in the set: the lemmas that still wait have not fallen, but are not.
    kept: Vec<usize>,
    /// Whether the offered certificate stood for the part.
    reused: bool,
    /// The candidates that were in the set at some time.
    #[cfg(all(feature = "shadow", not(kani)))]
    tried: Vec<usize>,
}

/// Houdini over the candidates of one part, on solvers that start over. z3 is told of the part's
/// entities and actions alone; what it is not told of shares no name with the part, so no
/// `unsat` turns on it (docs/theory/z3.md, "Parts").
fn settle<S: Solver + Send>(
    solvers: &mut [S],
    ts: &TransitionSystem,
    part: &Part,
    breaks: &dyn Fn(usize, &Candidate) -> bool,
    offer: Option<&Certificate>,
) -> Result<Settled, SolverError> {
    let Part {
        nodes,
        ids,
        cands,
        wait,
    } = part;
    let enc = Enc::within(ts, nodes);
    let steps = part.steps(&enc);
    let offer: Option<Vec<usize>> = offer.map(|o| {
        (0..ids.len())
            .filter(|k| o.kept.contains(&ids[*k]))
            .collect()
    });
    // The Houdini rounds run without model-based quantifier instantiation (MBQI). Without
    // it z3 proves an `unsat` check as before, far faster, but answers `unknown` where it
    // would find a model: the candidate falls either way. The CTI stage turns MBQI back on
    // to find the step that breaks each rule. On every sample on one solver: 150 s with MBQI
    // to 68 s without, and the same `Proof` (rules proved, CTIs, lemmas kept) on each.
    // The literals of the lemmas that wait are declared and asserted only when they join: a
    // proof that never needs them sends z3 the same commands whatever of them the model
    // offers, so a new kind of them changes no other proof's checks.
    let last = wait.iter().copied().max().unwrap_or(0);
    let members = |t: u8| -> Vec<usize> { (0..cands.len()).filter(|k| wait[*k] == t).collect() };
    let mut houdini = restart(&enc, false);
    for k in members(0) {
        houdini.append(&cands[k].activation);
    }
    // Per wait from 1: the commands that declare and assert its lemmas' literals.
    let joining: Vec<Script> = (1..=last)
        .map(|t| {
            let mut s = Script::default();
            for k in members(t) {
                s.append(&cands[k].activation);
            }
            s
        })
        .collect();
    run_each(solvers, houdini.text())?;

    let initial = enc.initial();
    let implied = Implied::of(
        &cands
            .iter()
            .map(|c| matches!(c.origin, Origin::Lemma(_)).then_some(&c.formula))
            .collect::<Vec<_>>(),
    );
    let offered = match (&offer, &initial) {
        (Some(offer), Ok(init)) => {
            // A certificate that keeps a lemma that waits needs its literal.
            for (t, script) in (1..=last).zip(&joining) {
                if offer.iter().any(|k| wait.get(*k) == Some(&t)) {
                    run_each(solvers, script.text())?;
                }
            }
            reusable(solvers, &enc, cands, offer, init, &steps, breaks, &implied)?
        }
        _ => None,
    };
    let reused = offered.is_some();
    if offer.is_some() && !reused {
        // The proof runs as without a certificate, on solvers as they were.
        run_each(solvers, houdini.text())?;
    }
    let mut unbroken = Unbroken::default();
    let mut set = Set {
        fell: offered.unwrap_or_else(|| vec![None; cands.len()]),
        wait,
        joined: if reused { last } else { 0 },
    };
    if !reused {
        // Houdini's special cases, each kept for a reason:
        // - Initiation is checked once per candidate, before the rounds it joins: no round adds
        //   a candidate the initial states have not been checked against.
        // - The mined lemmas that wait stay outside the set, and join (`Set::joined`) only when a
        //   rule fell after initiation: most models prove every rule without them, and they are
        //   many, so most proofs never check them. Until then z3 sees nothing of them, neither
        //   their literals nor their initiation checks. The fine ones join first; the ∀∃ ones
        //   only when a rule falls with the fine ones in.
        // - When some join, the rules that fell after initiation come back: the set that broke
        //   them lacked those lemmas, so its counterexamples may no longer stand.
        // - A step is checked only against the candidates that read what it writes (`breaks`):
        //   a step that writes none of a candidate's vars cannot break it.
        // - Every candidate a step may break is checked under the set as it stood when the step
        //   came up; one that falls still stands for that step's other checks, so the answers
        //   do not depend on the order of the checks or on how many solvers share them.
        // - A lemma another member implies is neither asserted nor checked while that member
        //   stands (`consecution::Implied`). It stays in the set, and is checked once every
        //   member that implies it has fallen.
        // - A check z3 answered `unsat` is not made again while the members its unsat core names
        //   are in the set (`consecution::Unbroken`): most falls touch no other check.
        // - Each candidate is asserted once per solver behind an activation literal, and a check
        //   assumes the literals of the set (`Asked::Under`), so its core names members: the
        //   same `Proof` on every sample as asserting the candidates in each step, with about
        //   a seventh of the text. The CTI stage starts over without the literals, and asserts
        //   the set itself.
        // - `unknown` counts as a fall: the kept set stays inductive, and a rule z3 gave up on is
        //   never proved. Without MBQI every `sat` is `unknown` (see above).
        // - The CTIs come from a solver that starts over, with MBQI on: the model z3 gives
        //   depends on what the solver checked before.
        // - Rules and lemmas have their own rlimits (`ProveOptions`): a lemma that gives up only
        //   costs proofs, so its limit is lower.
        //
        // Initiation: every candidate but the lemmas that wait holds in every initial state.
        initiation(solvers, &enc, cands, &members(0), &initial, &mut set.fell)?;

        // The lemmas that wait: most models prove every rule without them, and they are many.
        let at_start: BTreeSet<usize> = (0..cands.len())
            .filter(|k| set.fell[*k].is_some())
            .collect();
        // Consecution, until a round removes nothing: the kept set is then inductive. When a rule
        // fell after initiation, the next lemmas that wait join, the rules that fell come back
        // (the set that broke one lacked them), and it runs once more.
        loop {
            loop {
                let before = set.fallen();
                for (a, step) in steps.iter().enumerate() {
                    let member = |k: usize| set.contains(k);
                    let asserted: Vec<usize> = (0..cands.len())
                        .filter(|k| member(*k) && !implied.covers(*k, member))
                        .collect();
                    let hit: Vec<usize> = (asserted.iter().copied())
                        .filter(|k| breaks(a, &cands[*k]) && !unbroken.stands(a, *k, member))
                        .collect();
                    if hit.is_empty() {
                        continue;
                    }
                    // Every check of the step is asked under the set as it stands here, so a
                    // candidate that falls still stands for the step's other checks, on one
                    // solver or on several.
                    let answers = violated_each(
                        solvers,
                        &enc,
                        cands,
                        &hit,
                        step,
                        Asked::Under(&asserted),
                        Frame::Post,
                    )?;
                    for (k, (sat, core)) in hit.into_iter().zip(answers) {
                        let fall = match sat {
                            Sat::Unsat => {
                                unbroken.record(a, k, core);
                                continue;
                            }
                            Sat::Sat => Fall::Step(ActId::at_index(a)),
                            Sat::Unknown => Fall::GaveUp(Some(ActId::at_index(a))),
                        };
                        set.fell[k] = Some(fall);
                    }
                }
                if set.fallen() == before {
                    break;
                }
            }
            let open = cands.iter().enumerate().any(|(k, c)| {
                matches!(c.origin, Origin::Rule(_))
                    && set.fell[k].is_some()
                    && !at_start.contains(&k)
            });
            // The next wait with a lemma that holds initially joins; none left ends the proof.
            let mut joins = false;
            while open && !joins && set.joined < last {
                set.joined += 1;
                let these = members(set.joined);
                if these.is_empty() {
                    continue;
                }
                run_each(solvers, joining[usize::from(set.joined) - 1].text())?;
                initiation(solvers, &enc, cands, &these, &initial, &mut set.fell)?;
                joins = these.iter().any(|k| set.fell[*k].is_none());
            }
            if !joins {
                break;
            }
            for (k, c) in cands.iter().enumerate() {
                if matches!(c.origin, Origin::Rule(_)) && !at_start.contains(&k) {
                    set.fell[k] = None;
                }
            }
        }
        #[cfg(all(feature = "shadow", not(kani)))]
        consecution::reference::check(
            solvers,
            &houdini,
            &consecution::reference::Rounds {
                enc: &enc,
                cands,
                wait,
                initial: &initial,
                steps: &steps,
                joining: &joining,
                breaks,
            },
            &set,
        )?;
    }

    Ok(Settled {
        kept: (0..cands.len()).filter(|k| set.contains(*k)).collect(),
        #[cfg(all(feature = "shadow", not(kani)))]
        tried: (0..cands.len())
            .filter(|k| wait[*k] <= set.joined)
            .collect(),
        fell: set.fell,
        reused,
    })
}

/// The commands a solver starts over with: the options and the declarations of `enc`.
fn restart(enc: &Enc, mbqi: bool) -> Script {
    // The rounds read unsat cores (`Asked::Under`); the option outlives a reset.
    let mut s = Script::from([
        Command::Reset,
        Command::SetOption(Opt::Mbqi(mbqi)),
        Command::SetOption(Opt::UnsatCores(!mbqi)),
    ]);
    s.append(&enc.declarations());
    s
}

/// The rows a CTI shows: the action's params, then the rule's binders.
fn cti_rows(ts: &TransitionSystem, act: ActId, formula: &Formula) -> Vec<(Expr, EntId)> {
    let action = &ts.actions()[act.index()];
    let mut rows: Vec<(Expr, EntId)> = action
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| (encode::param(i, p.entity), p.entity))
        .collect();
    rows.extend(
        formula
            .binders
            .iter()
            .enumerate()
            .map(|(i, e)| (encode::bound(i, *e), *e)),
    );
    rows
}

/// The digest of a proof's rounds (`Certificate::digest`): every command a round may send.
fn digest(
    enc: &Enc,
    cands: &[Candidate],
    wait: &[u8],
    declarations: &Script,
    initial: &Result<Script, Unsupported>,
    steps: &[encode::Step],
    options: ProveOptions,
) -> String {
    let mut h = crate::fingerprint::Fnv::default();
    let mut add = |text: &str| {
        h.add(text.as_bytes());
        h.add(&[0]);
    };
    // Bump the tag with any change to which set the rounds keep that the text hashed here
    // does not show (the order of the checks, how a fall is decided): a certificate of the
    // older rounds then misses instead of standing for a set they no longer keep.
    add("rdra-ish proof certificate 5");
    add(env!("CARGO_PKG_VERSION"));
    add(&format!("{options:?}"));
    add(declarations.text());
    match initial {
        Ok(init) => add(init.text()),
        Err(Unsupported(why)) => add(&format!("unsupported: {why}")),
    }
    for step in steps {
        add(step.commands.text());
    }
    for (k, c) in cands.iter().enumerate() {
        add(&format!("{:?} {} {}", c.origin, c.rlimit, wait[k]));
        add(c.pre.text());
        add(violation(enc, c, Frame::Pre).text());
        add(violation(enc, c, Frame::Post).text());
    }
    h.hex()
}

/// Initiation for the candidates `which`: each that some initial state breaks, or that z3
/// gives up on there, falls.
fn initiation<S: Solver + Send>(
    solvers: &mut [S],
    enc: &Enc,
    cands: &[Candidate],
    which: &[usize],
    initial: &Result<Script, Unsupported>,
    fell: &mut [Option<Fall>],
) -> Result<(), SolverError> {
    match initial {
        Ok(init) => {
            let answers =
                violated_each(solvers, enc, cands, which, init, Asked::Whole, Frame::Pre)?;
            for (k, (sat, _)) in which.iter().zip(answers) {
                let fall = match sat {
                    Sat::Unsat => continue,
                    Sat::Sat => Fall::Initial,
                    Sat::Unknown => Fall::GaveUp(None),
                };
                fell[*k] = Some(fall);
            }
        }
        Err(Unsupported(why)) => {
            for k in which {
                fell[*k] = Some(Fall::Unknown(format!("the initial states ({why})")));
            }
        }
    }
    Ok(())
}

/// The candidates' falls with `offer`'s set kept, when it is one that holds every rule and one
/// round finds it inductive: initiation over it, then each step against the candidates in it
/// the step may break, under the set. `None` when it fails, which only costs the round.
#[allow(clippy::too_many_arguments)]
fn reusable<S: Solver + Send>(
    solvers: &mut [S],
    enc: &Enc,
    cands: &[Candidate],
    offer: &[usize],
    initial: &Script,
    steps: &[Script],
    breaks: &dyn Fn(usize, &Candidate) -> bool,
    implied: &Implied,
) -> Result<Option<Vec<Option<Fall>>>, SolverError> {
    let kept: BTreeSet<usize> = offer.iter().copied().collect();
    let holds_every_rule = (cands.iter().enumerate())
        .all(|(k, c)| !matches!(c.origin, Origin::Rule(_)) || kept.contains(&k));
    if !holds_every_rule {
        return Ok(None);
    }
    // A candidate outside the certificate is out of the set. None of them is a rule, so the
    // CTI stage, the only reader of why a candidate fell, never reads this `Fall`.
    let fell: Vec<Option<Fall>> = (0..cands.len())
        .map(|k| (!kept.contains(&k)).then_some(Fall::Initial))
        .collect();
    // A lemma another one of the set implies needs no check of its own, and is not asserted.
    let all: Vec<usize> = (kept.iter().copied())
        .filter(|k| !implied.covers(*k, |a| kept.contains(&a)))
        .collect();
    let answers = violated_each(solvers, enc, cands, &all, initial, Asked::Whole, Frame::Pre)?;
    if answers.iter().any(|(sat, _)| *sat != Sat::Unsat) {
        return Ok(None);
    }
    for (a, step) in steps.iter().enumerate() {
        let hit: Vec<usize> = (all.iter().copied())
            .filter(|k| breaks(a, &cands[*k]))
            .collect();
        if hit.is_empty() {
            continue;
        }
        let mut scope = step.clone();
        scope.append(&activate(cands, &all));
        if !none_violated(
            solvers,
            enc,
            cands,
            groups(cands, &hit),
            &scope,
            Frame::Post,
        )? {
            return Ok(None);
        }
    }
    Ok(Some(fell))
}

/// Asserts the activation literals of the candidates `ks`: where each candidate was asserted
/// once behind its literal, the same as asserting the candidates themselves, in a fraction
/// of the text.
fn activate(cands: &[Candidate], ks: &[usize]) -> Script {
    let mut s = Script::default();
    for k in ks {
        s.push(Command::Assert(cands[*k].act.clone()));
    }
    s
}

/// What a check assumes beside its scope.
#[derive(Clone, Copy)]
enum Asked<'a> {
    /// Nothing: the scope asserts all of it.
    Whole,
    /// The candidates, through their activation literals: an `unsat` comes with the ones z3
    /// used (its unsat core).
    Under(&'a [usize]),
}

/// Asserts the candidates `kept` over the pre-state.
fn assume(cands: &[Candidate], kept: &[usize]) -> Script {
    let mut s = Script::default();
    for k in kept {
        s.append(&cands[*k].pre);
    }
    s
}

/// The commands that assert some rows violate `c` in `frame`.
fn violation(enc: &Enc, c: &Candidate, frame: Frame) -> Script {
    enc.violation(&c.formula, frame)
        .expect("a candidate that encodes has a violation that encodes")
}

/// Whether some state of `scope` violates each of `cands[ks]` in `frame`: one answer per
/// candidate, in the order of `ks`, with the candidates its unsat core names (none unless
/// `asked` is `Under`). The candidates are dealt out to the solvers, each of which opens
/// `scope` for itself. A check leaves nothing in its solver that another reads, so the answers
/// are those one solver gives.
fn violated_each<S: Solver + Send>(
    solvers: &mut [S],
    enc: &Enc,
    cands: &[Candidate],
    ks: &[usize],
    scope: &Script,
    asked: Asked,
    frame: Frame,
) -> Result<Vec<(Sat, Vec<usize>)>, SolverError> {
    let under: Vec<String> = match asked {
        Asked::Whole => Vec::new(),
        Asked::Under(set) => set.iter().map(|k| cands[*k].act.to_string()).collect(),
    };
    deal(solvers, ks, scope, |solver, k| {
        let mut s = Script::from([Command::Push]);
        s.append(&violation(enc, &cands[*k], frame));
        solver.run(s.text())?;
        let sat = solver.check_sat_under(&under, cands[*k].rlimit)?;
        let core = match (asked, sat) {
            (Asked::Under(set), Sat::Unsat) => {
                (solver.unsat_core(&under)?.into_iter().map(|i| set[i])).collect()
            }
            _ => Vec::new(),
        };
        solver.run(&Command::Pop.to_string())?;
        Ok((sat, core))
    })
}

/// Whether z3 finds that no state of `scope` violates a candidate of any of `groups` in
/// `frame`: each group in one check, and one that z3 does not refute whole candidate by
/// candidate.
fn none_violated<S: Solver + Send>(
    solvers: &mut [S],
    enc: &Enc,
    cands: &[Candidate],
    groups: Vec<Vec<usize>>,
    scope: &Script,
    frame: Frame,
) -> Result<bool, SolverError> {
    let answers = deal(solvers, &groups, scope, |solver, group| {
        let formulas: Vec<&Formula> = group.iter().map(|k| &cands[*k].formula).collect();
        let any = enc
            .violates_any(&formulas, frame)
            .expect("candidates that encode have a violation that encodes");
        let mut s = Script::from([Command::Push]);
        s.append(&any);
        solver.run(s.text())?;
        let sat = solver.check_sat(cands[group[0]].rlimit)?;
        solver.run(&Command::Pop.to_string())?;
        if sat == Sat::Unsat || group.len() == 1 {
            return Ok(sat == Sat::Unsat);
        }
        for k in group {
            if violated(solver, enc, &cands[*k], frame)? != Sat::Unsat {
                return Ok(false);
            }
        }
        Ok(true)
    })?;
    Ok(answers.into_iter().all(|held| held))
}

/// `ask` of each of `items`, in order: they are dealt out to the solvers, each of which opens
/// `scope` for itself and closes it after its last.
fn deal<S: Solver + Send, T: Sync, A: Send>(
    solvers: &mut [S],
    items: &[T],
    scope: &Script,
    ask: impl Fn(&mut S, &T) -> Result<A, SolverError> + Sync,
) -> Result<Vec<A>, SolverError> {
    let hands = solvers.len().min(items.len()).max(1);
    let mut open = Script::from([Command::Push]);
    open.append(scope);
    let (open, pop) = (open.text(), Command::Pop.to_string());
    let hand = |solver: &mut S, hand: usize| -> Result<Vec<(usize, A)>, SolverError> {
        solver.run(open)?;
        let mut answers = Vec::new();
        for (at, item) in items.iter().enumerate().skip(hand).step_by(hands) {
            answers.push((at, ask(solver, item)?));
        }
        solver.run(&pop)?;
        Ok(answers)
    };
    let dealt: Vec<_> = if hands == 1 {
        vec![hand(&mut solvers[0], 0)]
    } else {
        let hand = &hand;
        std::thread::scope(|threads| {
            let running: Vec<_> = solvers
                .iter_mut()
                .take(hands)
                .enumerate()
                .map(|(h, solver)| crate::stack::spawn_scoped(threads, move || hand(solver, h)))
                .collect();
            running
                .into_iter()
                .map(|thread| match thread.join() {
                    Ok(answers) => answers,
                    Err(panic) => std::panic::resume_unwind(panic),
                })
                .collect()
        })
    };
    let mut all = Vec::with_capacity(items.len());
    for answers in dealt {
        all.extend(answers?);
    }
    all.sort_by_key(|(at, _)| *at);
    Ok(all.into_iter().map(|(_, a)| a).collect())
}

/// Runs `commands` on every solver, side by side: each gets the one batch it would get were
/// they sent one solver after the other, so each session's transcript is the same. A round's
/// preamble is some 300 KB that z3 parses before it answers, so sending it to one solver after
/// another costs that parse once per solver. On a failure the error is the first solver's
/// in order, as a serial send reports it; the solvers after it got the batch too.
fn run_each<S: Solver + Send>(solvers: &mut [S], commands: &str) -> Result<(), SolverError> {
    if let [solver] = solvers {
        return solver.run(commands);
    }
    std::thread::scope(|threads| {
        let running: Vec<_> = solvers
            .iter_mut()
            .map(|solver| crate::stack::spawn_scoped(threads, move || solver.run(commands)))
            .collect();
        running
            .into_iter()
            .try_for_each(|thread| match thread.join() {
                Ok(done) => done,
                Err(panic) => std::panic::resume_unwind(panic),
            })
    })
}

/// Whether some state of the open scope violates `c` in `frame`.
fn violated(
    solver: &mut dyn Solver,
    enc: &Enc,
    c: &Candidate,
    frame: Frame,
) -> Result<Sat, SolverError> {
    let mut s = Script::from([Command::Push]);
    s.append(&violation(enc, c, frame));
    solver.run(s.text())?;
    let sat = solver.check_sat(c.rlimit)?;
    solver.run(&Command::Pop.to_string())?;
    Ok(sat)
}

/// The helper lemmas every model gets as candidates: an absent row holds base values, since
/// no step writes a row before it is created; no row of an entity that nothing deletes is
/// deleted; and a present row's key never names a parent row that does not exist yet.
fn lemmas(ts: &TransitionSystem) -> Vec<(Origin, Formula)> {
    use crate::lifecycle::types::{At, Value};
    let slot = |var: VarId, b: u8| Term::Slot {
        var,
        at: At::Bound(b),
    };
    let mut out = Vec::new();
    for e in ts.entity_ids() {
        let decl = ts.entity(e);
        let row_vars: Vec<VarId> = ts
            .var_ids()
            .filter(|v| *v != decl.exists && ts.var_entity(*v) == Some(e))
            .collect();
        let body = Pred::Or(vec![
            Pred::Cmp(slot(decl.exists, 0), CmpOp::Ne, Term::Lit(Value::ABSENT)),
            Pred::And(
                row_vars
                    .iter()
                    .map(|v| Pred::Cmp(slot(*v, 0), CmpOp::Eq, Term::Lit(ts.var(*v).base)))
                    .collect(),
            ),
        ]);
        out.push((
            Origin::Lemma(format!("an absent {} row holds base values", decl.id)),
            Formula {
                binders: vec![e],
                body,
                all_rows: true,
            },
        ));
    }
    // No step deletes a row of an entity no action deletes.
    for e in ts.entity_ids() {
        let deleted = ts.actions().iter().any(|a| {
            a.effects.iter().any(|eff| {
                matches!(eff, crate::lifecycle::types::Effect::Delete { param }
                    if a.params[usize::from(*param)].entity == e)
            })
        });
        if deleted {
            continue;
        }
        let decl = ts.entity(e);
        out.push((
            Origin::Lemma(format!("no {} row is ever deleted", decl.id)),
            Formula {
                binders: vec![e],
                body: Pred::Cmp(slot(decl.exists, 0), CmpOp::Ne, Term::Lit(Value::DELETED)),
                all_rows: true,
            },
        ));
    }
    for v in ts.var_ids() {
        let VarKind::Owner { child, parent, .. } = ts.var(v).kind else {
            continue;
        };
        let body = Pred::Or(vec![
            Pred::Cmp(
                slot(ts.entity(child).exists, 0),
                CmpOp::Ne,
                Term::Lit(Value::PRESENT),
            ),
            Pred::Cmp(slot(v, 0), CmpOp::Ne, Term::Index(At::Bound(1))),
            Pred::Cmp(
                slot(ts.entity(parent).exists, 1),
                CmpOp::Ne,
                Term::Lit(Value::ABSENT),
            ),
        ]);
        out.push((
            Origin::Lemma(format!(
                "a present {} row's {} never names an absent {} row",
                ts.entity(child).id,
                ts.var_name(v),
                ts.entity(parent).id
            )),
            Formula {
                binders: vec![child, parent],
                body,
                all_rows: true,
            },
        ));
    }
    out
}

/// The model of an open sat scope, as a CTI: the action's rows and the rule's rows, before and
/// after the step.
fn read_cti(
    solver: &mut dyn Solver,
    ts: &TransitionSystem,
    act: ActId,
    formula: &Formula,
) -> Result<Cti, SolverError> {
    let action = &ts.actions()[act.index()];
    let mut rows: Vec<(smt::Expr, EntId)> = action
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| (encode::param(i, p.entity), p.entity))
        .collect();
    rows.extend(
        formula
            .binders
            .iter()
            .enumerate()
            .map(|(i, e)| (encode::bound(i, *e), *e)),
    );
    let enc = Enc::of(ts);
    let mut marks_read = VarSet::new();
    for g in &action.guards {
        ts.pred_reads(&g.pred, &mut marks_read);
    }
    ts.pred_reads(&formula.body, &mut marks_read);
    // Per row: its id, then each var before and after.
    let mut terms: Vec<smt::Expr> = Vec::new();
    for (row, e) in &rows {
        terms.push(row.clone());
        for v in ts.var_ids().filter(|v| enc.owner(*v) == Some(*e)) {
            terms.push(enc.read(v, Frame::Pre, row));
            terms.push(enc.read(v, Frame::Post, row));
        }
    }
    for e in ts.entity_ids() {
        terms.push(encode::nil(e));
    }
    let out = solver
        .exec(&Command::GetValue(terms).to_string())?
        .join(" ");
    let parsed =
        Sexp::parse(&out).ok_or_else(|| SolverError(format!("cannot read the model: {out}")))?;
    let Sexp::List(pairs) = parsed else {
        return Err(SolverError(format!("cannot read the model: {out}")));
    };
    let values: Vec<Sexp> = pairs
        .into_iter()
        .map(|p| match p {
            Sexp::List(mut kv) if kv.len() == 2 => Ok(kv.remove(1)),
            other => Err(SolverError(format!("cannot read a model value: {other:?}"))),
        })
        .collect::<Result<_, _>>()?;
    let mut names = RowNames::default();
    let nils: Vec<(EntId, Sexp)> = ts
        .entity_ids()
        .zip(values[values.len() - ts.entities().len()..].iter().cloned())
        .collect();
    names.nils = nils;
    let mut at = 0;
    let mut lines = Vec::new();
    let mut seen = BTreeSet::new();
    let mut row_names = Vec::new();
    for (_, e) in &rows {
        let id = values[at].clone();
        at += 1;
        let name = names.name(ts, *e, &id);
        row_names.push(name.clone());
        let mut before = Vec::new();
        let mut changed = Vec::new();
        let mut state = String::new();
        for v in ts.var_ids().filter(|v| enc.owner(*v) == Some(*e)) {
            let (pre, post) = (values[at].clone(), values[at + 1].clone());
            at += 2;
            let decl = ts.var(v);
            let show = |s: &Sexp, names: &mut RowNames| show(ts, &decl.domain, s, names);
            let (pre_s, post_s) = (show(&pre, &mut names), show(&post, &mut names));
            if let VarKind::Exists(_) = decl.kind {
                state = if pre_s == post_s {
                    pre_s
                } else {
                    format!("{pre_s} -> {post_s}")
                };
                continue;
            }
            let label = var_label(ts, v);
            // A run or raised mark is no view column; it shows when the step or the rule
            // reads it, since the CTI may turn on it.
            let in_view = match decl.kind {
                VarKind::Column { .. } | VarKind::Owner { .. } => true,
                VarKind::Run { .. } | VarKind::Raised { .. } => marks_read.contains(&v),
                _ => false,
            };
            if in_view {
                before.push(format!("{label}={pre_s}"));
            }
            if pre_s != post_s {
                changed.push(format!("{label}={post_s}"));
            }
        }
        if !seen.insert(name.clone()) {
            continue;
        }
        let mut line = format!("{name} ({state})");
        if !before.is_empty() {
            line += &format!(" {}", before.join(", "));
        }
        if !changed.is_empty() {
            line += &format!(" -> {}", changed.join(", "));
        }
        lines.push(line);
    }
    let params: Vec<&str> = row_names[..action.params.len()]
        .iter()
        .map(String::as_str)
        .collect();
    Ok(Cti {
        step: format!("{}({})", action.name, params.join(", ")),
        rows: lines,
    })
}

/// Names the solver's row elements `Entity#1`, `Entity#2`, .. in order of first mention.
#[derive(Default)]
struct RowNames {
    seen: BTreeMap<(usize, String), usize>,
    nils: Vec<(EntId, Sexp)>,
}

impl RowNames {
    fn name(&mut self, ts: &TransitionSystem, e: EntId, id: &Sexp) -> String {
        if self.nils.iter().any(|(n, s)| *n == e && s == id) {
            return "null".to_string();
        }
        let key = (e.index(), format!("{id:?}"));
        let next = self.seen.keys().filter(|(k, _)| *k == e.index()).count() + 1;
        let n = *self.seen.entry(key).or_insert(next);
        format!("{}#{n}", ts.entity(e).id)
    }
}

fn show(ts: &TransitionSystem, domain: &Domain, value: &Sexp, names: &mut RowNames) -> String {
    if let Domain::Instance { parent, .. } = domain {
        return names.name(ts, *parent, value);
    }
    match value.int() {
        Some(i) => value_name(domain, i),
        // Z3 leaves a term with a quantifier it did not evaluate, as an `.each()` step's may be.
        None => "?".to_string(),
    }
}

/// A value as the model writes it, from what a proof writes for it (`Domain::code`).
pub(super) fn value_name(domain: &Domain, i: i64) -> String {
    let idx = usize::try_from(i).unwrap_or(usize::MAX);
    let named = |names: &[&str]| names.get(idx).map_or(i.to_string(), |s| s.to_string());
    match domain {
        Domain::Existence => named(&["absent", "present", "deleted"]),
        Domain::Enum(values) => values.get(idx).cloned().unwrap_or(i.to_string()),
        Domain::NullableEnum(values) => match idx {
            0 => "null".to_string(),
            n => values.get(n - 1).cloned().unwrap_or(i.to_string()),
        },
        Domain::Bool => named(&["false", "true"]),
        Domain::NullableBool => named(&["null", "false", "true"]),
        Domain::Nullable => named(&["null", "present"]),
        Domain::Int(_) | Domain::Instance { .. } => i.to_string(),
        Domain::NullableInt(_) => match i {
            0 => "null".to_string(),
            n => (n - 1).to_string(),
        },
    }
}

/// A var as a CTI line names it: the column, or the key's role or parent.
fn var_label(ts: &TransitionSystem, v: VarId) -> String {
    match &ts.var(v).kind {
        VarKind::Column { column, .. } => column.clone(),
        VarKind::Owner { parent, role, .. } => role
            .clone()
            .unwrap_or_else(|| ts.entity(*parent).id.clone()),
        _ => {
            let name = ts.var_name(v);
            match name.split_once('.') {
                Some((_, rest)) => rest.to_string(),
                None => name,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{unverified_z3_note, VERIFIED_Z3};

    /// The checks of a proof's kept set on explored states (`certify`), without z3: a proof
    /// is built by hand, as Houdini would leave it, and handed to `certify`.
    mod kept {
        use std::collections::BTreeSet;

        use super::super::*;
        use crate::lifecycle::planted::dropping;
        use crate::lifecycle::tests::model_from;
        use crate::lifecycle::types::Bounds;
        use crate::lifecycle::Scope;

        /// `ShippedPaid` holds: only a paid order ships. `NeverApproved` fails two steps in.
        const ORDER: &str = r#"
entity Order "注文" {
  id: Int @pk
  status: Enum(draft, approved, shipped) @default(draft)
  paid: Bool @default(false)
}
usecase Place "注文"
usecase Approve "承認"
usecase Pay "支払"
usecase Ship "出荷"
creates(Place, Order)
transitions(Approve, Order.status, draft -> approved)
sets(Pay, Order.paid == true)
transitions(Ship, Order.status, approved -> shipped)
condition Paid "支払済"
holds(Paid, Order.paid == true)
applies_to(Paid, Ship)
forbidden(Order, status == shipped, paid == false).label("ShippedPaid")
forbidden(Order, status == approved).label("NeverApproved")
"#;

        /// The system at two instances, its twin at one, and the index of each rule by label
        /// text in its name.
        fn order() -> (TransitionSystem, TransitionSystem, usize, usize) {
            let model = model_from(ORDER);
            let bounds = Bounds::uniform(std::num::NonZeroU8::new(2).unwrap(), 2);
            let ts = TransitionSystem::build(&model, bounds, &Scope::ALL).ts;
            let twin = mining_twin(&model, &Scope::ALL, &ts).expect("a twin at one instance");
            let at = |label: &str| {
                (ts.invariants().iter())
                    .position(|inv| inv.label.as_deref() == Some(label))
                    .unwrap_or_else(|| panic!("no rule {label}"))
            };
            let (good, bad) = (at("ShippedPaid"), at("NeverApproved"));
            (ts, twin, good, bad)
        }

        /// A proof that proves `proved` and keeps `kept`, checked by `certify` as `prove`
        /// checks one.
        fn certified(
            ts: &TransitionSystem,
            twin: &TransitionSystem,
            rules: &[usize],
            proved: &[usize],
            refuted: &BTreeSet<usize>,
            kept: &[(String, Formula)],
        ) -> Proof {
            let (mined, reached) = mine::mine(ts, Some(twin), rules);
            let mined: Vec<(Origin, Formula, u8)> = mined
                .into_iter()
                .map(|m| (Origin::Lemma(m.text), m.formula, m.wait))
                .collect();
            let mut proof = Proof {
                rules: rules
                    .iter()
                    .map(|&inv| RuleProof {
                        inv,
                        verdict: match proved.contains(&inv) {
                            true => Verdict::Proved,
                            false if refuted.contains(&inv) => Verdict::Refuted,
                            false => Verdict::Unproved(Unproved::Initial),
                        },
                    })
                    .collect(),
                lemmas: kept.iter().map(|(t, _)| t.clone()).collect(),
                loose: Vec::new(),
                faults: Vec::new(),
                held: None,
            };
            certify(
                ts,
                Some(twin),
                rules,
                refuted,
                &mined,
                &[],
                kept,
                &reached,
                &mut proof,
            );
            proof
        }

        /// A true rule and a true helper lemma pass both checks, and every formula of the
        /// kept set is read: the proof keeps its verdicts and may decide a capped cone.
        #[test]
        fn a_true_kept_set_passes_and_is_read_in_full() {
            let (ts, twin, good, bad) = order();
            let helper = absent_rows(&ts);
            let proof = certified(
                &ts,
                &twin,
                &[good, bad],
                &[good],
                &BTreeSet::from([bad]),
                &[helper],
            );
            assert!(proof.faults.is_empty(), "{:?}", proof.faults);
            assert!(matches!(proof.rules[0].verdict, Verdict::Proved));
            let held = proof.held.expect("the kept set was checked");
            assert_eq!(held.formulas, 2);
            assert!(held.complete(), "{held:?}");
            assert!(held.mined_evals > 0 && held.one_states > 0, "{held:?}");
            // Stage 4 (b): every state at one instance where K holds, reached or not, steps
            // into K.
            let i = held.inductive;
            assert!(i.closed(), "{i:?}");
            assert!(i.slices > 0 && i.states > 0 && i.moves > 0, "{i:?}");
        }

        /// The helper lemma for the true rule.
        fn absent_rows(ts: &TransitionSystem) -> (String, Formula) {
            lemmas(ts)
                .into_iter()
                .map(|(o, f)| match o {
                    Origin::Lemma(t) => (t, f),
                    Origin::Rule(_) => unreachable!(),
                })
                .next()
                .expect("a helper lemma")
        }

        /// A K true on every reachable state but not inductive: `ShippedPaid` without the
        /// lemma that absent rows hold base values (`prove_drop_lemmas`). An absent order
        /// that holds `shipped` and is unpaid satisfies K, and `Place` makes it a present one
        /// that breaks the rule. No run reaches that state, so the checks of reached states
        /// pass, and only the enumeration at one instance finds it: the proof proves nothing.
        #[test]
        fn a_kept_set_true_but_not_inductive_proves_nothing() {
            let (ts, twin, good, bad) = order();
            let helper = absent_rows(&ts);
            let proof = dropping("prove_drop_lemmas", || {
                certified(
                    &ts,
                    &twin,
                    &[good, bad],
                    &[good],
                    &BTreeSet::from([bad]),
                    &[helper],
                )
            });
            let name = format!("rule {}", ts.invariants()[good].name);
            assert_eq!(proof.faults.len(), 1, "{:?}", proof.faults);
            let fault = &proof.faults[0];
            assert!(
                fault.contains(&name) && fault.contains("after the step Place"),
                "{fault}"
            );
            assert!(
                !fault.contains("Order._exists[0]"),
                "absent is base: {fault}"
            );
            assert!(fault.contains("Order.status[0]=2"), "{fault}");
            assert!(matches!(
                proof.rules[0].verdict,
                Verdict::Unproved(Unproved::Uncertified(_))
            ));
            let held = proof.held.expect("the kept set was checked");
            assert_eq!(held.formulas, 1);
            assert!(!held.inductive.closed(), "{:?}", held.inductive);
        }

        /// Past the cap the slices are skipped, recorded, and fail nothing: the K of
        /// `a_kept_set_true_but_not_inductive_proves_nothing` passes with no slice read.
        #[test]
        fn slices_past_the_cap_are_skipped_and_recorded() {
            let (ts, twin, good, _) = order();
            let rule = &ts.invariants()[good];
            let f = Formula {
                binders: rule.binders.clone(),
                body: rule.body.clone(),
                all_rows: false,
            };
            let set = [("rule".to_string(), f)];
            let check = encode::inductive_faults(&ts, &twin, 1, &set);
            assert!(check.faults.is_empty(), "{:?}", check.faults);
            let i = check.read;
            assert!(i.ran && i.slices > 0, "{i:?}");
            assert_eq!((i.checked, i.states, i.moves), (0, 0, 0), "{i:?}");
            assert!(!i.closed());
            // Under the cap the same K is caught.
            let check = encode::inductive_faults(&ts, &twin, encode::INDUCTIVE_NODES, &set);
            assert_eq!(check.faults.len(), 1, "{:?}", check.faults);
        }

        /// A wrong `proved`: a rule BFS refutes, kept as if the proof had proved it. The
        /// miner's states and the states at one instance both break it, so the proof proves
        /// nothing, the true rule included.
        #[test]
        fn a_planted_wrong_proved_proves_nothing() {
            let (ts, twin, good, bad) = order();
            let proof = dropping("prove_false_rule", || {
                certified(
                    &ts,
                    &twin,
                    &[good, bad],
                    &[good],
                    &BTreeSet::from([bad]),
                    &[],
                )
            });
            let name = format!("rule {}", ts.invariants()[bad].name);
            let found =
                |what: &str| (proof.faults.iter()).any(|f| f.contains(&name) && f.contains(what));
            assert!(found("the miner's BFS reached"), "{:?}", proof.faults);
            assert!(found("reached at one instance"), "{:?}", proof.faults);
            assert!(matches!(
                proof.rules[0].verdict,
                Verdict::Unproved(Unproved::Uncertified(_))
            ));
        }

        /// A false lemma kept beside a true rule (`prove_false_lemma`) makes the proof prove
        /// nothing, on users' runs too: the check no longer waits for `RDRA_ISH_CHECK_LEMMAS`.
        #[test]
        fn a_planted_false_lemma_proves_nothing() {
            let (ts, twin, good, _) = order();
            let proof = dropping("prove_false_lemma", || {
                certified(&ts, &twin, &[good], &[good], &BTreeSet::new(), &[])
            });
            assert!(
                (proof.faults.iter()).any(|f| f.contains("a planted false lemma")),
                "{:?}",
                proof.faults
            );
            assert!(!matches!(proof.rules[0].verdict, Verdict::Proved));
        }

        /// A formula no mining run holds, with no system at one instance to read it on, is
        /// unread: `Held::complete` is false, which keeps the proof from deciding a cone.
        #[test]
        fn a_formula_no_run_holds_is_unread() {
            let (ts, _, good, _) = order();
            let rule = &ts.invariants()[good];
            let f = Formula {
                binders: rule.binders.clone(),
                body: rule.body.clone(),
                all_rows: false,
            };
            let check = explored::kept_faults(&ts, &[("rule".to_string(), f)], &[]);
            assert!(check.faults.is_empty());
            assert_eq!(check.read, vec![0]);
        }
    }

    #[test]
    fn a_verified_z3_prints_no_note() {
        for version in VERIFIED_Z3 {
            let line = format!("Z3 version {version} - 64 bit");
            assert_eq!(unverified_z3_note(&line), None, "{line}");
        }
    }

    #[test]
    fn any_other_z3_version_prints_a_note() {
        for (line, number) in [
            ("Z3 version 5.1.1 - 64 bit", "5.1.1"),
            ("Z3 version 5.2.0 - 64 bit", "5.2.0"),
            ("Z3 version 4.13.0 - 64 bit", "4.13.0"),
            ("Z3 version 5.1.0.1 - 64 bit", "5.1.0.1"),
        ] {
            assert_eq!(
                unverified_z3_note(line).as_deref(),
                Some(format!("note: z3 {number} is not a version the proof's resource limits were measured on (5.4.1, 5.1.0); a check may give up, or settle, where it would not on those").as_str()),
                "{line}"
            );
        }
    }

    #[test]
    fn an_unreadable_z3_version_prints_a_note() {
        for line in ["", "z3", "Z3 version"] {
            let note = unverified_z3_note(line).unwrap_or_else(|| panic!("{line:?}"));
            assert!(
                note.starts_with("note: cannot read the z3 version"),
                "{note}"
            );
        }
    }
}
