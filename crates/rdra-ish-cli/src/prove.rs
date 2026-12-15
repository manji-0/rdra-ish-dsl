//! The proof `verify` runs unless `--no-prove`: the rules z3 proves for any number of rows,
//! printed before TLC runs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::Result;
use rdra_ish_core::lifecycle::prove::{self, ProveOptions, RuleProof, Unproved, Verdict, Z3};
use rdra_ish_core::lifecycle::{
    has_errors, label_prefix, Bounds, Diag, Scope, Selection, StateDiag, Target, TransitionSystem,
};
use rdra_ish_core::SemanticModel;

use crate::state_findings::Instances;
use rdra_ish_emit::sql::{unenforced_rules, Dialect};

/// `println!` onto the `String` `$text`.
macro_rules! out {
    ($text:expr, $($arg:tt)*) => {{
        $text.push_str(&format!($($arg)*));
        $text.push('\n');
    }};
}

/// The env variable that names the z3 binary when `--z3` is not given.
pub(crate) const Z3_ENV: &str = "RDRA_Z3";

/// What the closing lines say about the proof.
#[derive(Clone, Debug)]
pub(crate) struct ProofTally {
    pub proved: usize,
    pub rules: usize,
    pub unproved: usize,
    pub deny_unproved: bool,
    pub claim: Claim,
    /// Checks of the proof's output that failed (`Proof::faults`): tool bugs, which fail the
    /// run as a tool error.
    pub faults: usize,
}

impl ProofTally {
    /// The clause the OK line ends with.
    pub(crate) fn clause(&self) -> String {
        format!(
            "{} of {} rules proved {}",
            self.proved, self.rules, self.claim.0
        )
    }
}

/// What a proof claims, the one statement every line that says a rule or lemma is proved
/// prints (`for any number of rows and every --int-range-max from 4 to 254, in the whole
/// model`): the bounds `Sc(M, β)` of docs/theory/z3.md, Definition 3, over which Theorem 1
/// says each proved rule holds, and the scope `σ` the system was built under.
///
/// - Rows: the encoding has no bound on them.
/// - Int: every `--int-range-max` at which the build reports no error and the scope defers the
///   errors the run's build deferred, no more and no fewer. The build errors that depend on it
///   each hold on one side of the run's own: below the least one an Int literal of the model
///   is past the range (`IntLiteralOutOfBounds`), above the greatest a column holds more values
///   than a state does (`DomainTooLarge`, past 254 with a nullable Int). Under `--entity` such
///   an error outside every selected cone is deferred, and the action it alters is built
///   without what it altered: a bound that defers another set of errors builds another system,
///   so it is outside the range. A model with no Int column has no range to name.
/// - Scope: a scope flag drops use cases from the system the prover encodes, so a proof there
///   holds in that system, not in the whole model. A counterexample or a CTI under a scope is
///   one of the whole model too, so those lines name no scope.
///
/// Every build `int_range` makes without an error is compared with `ts` up to Lemma U of
/// docs/theory/z3.md (`prove::same_up_to_bound`), the two ends of the printed range among them.
/// A build that differs is a tool bug: the claim keeps the difference (`Claim::faults`), and
/// the proof then proves no rule.
#[derive(Clone, Debug)]
pub(crate) struct Claim(String, Vec<String>);

impl Claim {
    /// `deferred`: the errors the run's build deferred (`Selection::deferred`).
    pub(crate) fn of(
        model: &SemanticModel,
        scope: &Scope,
        ts: &TransitionSystem,
        deferred: &[Diag],
    ) -> Claim {
        let mut faults = Vec::new();
        let ints = match int_range(model, scope, ts, deferred, &mut faults) {
            Some((least, most)) => {
                format!(" and every --int-range-max from {least} to {most}")
            }
            None => String::new(),
        };
        let sigma = match scope.flags(model) {
            Some(flags) => format!("in the selected scope: {flags}"),
            None => "in the whole model".to_string(),
        };
        Claim(format!("for any number of rows{ints}, {sigma}"), faults)
    }

    /// A claim with no faults, for tests.
    #[cfg(test)]
    pub(crate) fn plain(text: &str) -> Claim {
        Claim(text.to_string(), Vec::new())
    }

    /// The builds in the range that are not the run's system up to Lemma U.
    pub(crate) fn faults(&self) -> &[String] {
        &self.1
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// The statement in parentheses, as a `proved:` or `lemma:` line ends with it.
    fn suffix(&self) -> String {
        format!(" ({})", self.0)
    }
}

/// The least and the greatest `--int-range-max` at which the model builds under `scope`, on
/// each side of the run's own, at which it built. A build that defers other errors than the
/// run's `deferred` counts as one with an error: the actions they alter differ. `None` when
/// the system has no Int-valued var. Each is first guessed, the least from the literals a
/// build at 0 reports past its range and the greatest as 255 or 254, and the guess is
/// confirmed by a build on each side of it; bisection decides only when a guess fails. So a
/// proof costs about five builds more. Each build without an error is compared with `ts`
/// (`prove::same_up_to_bound`), and each difference goes to `faults`; the system is dropped
/// once compared.
fn int_range(
    model: &SemanticModel,
    scope: &Scope,
    ts: &TransitionSystem,
    deferred: &[Diag],
    faults: &mut Vec<String>,
) -> Option<(u8, u8)> {
    if !ts.vars().iter().any(|v| v.domain.is_numeric()) {
        return None;
    }
    // A deferred error as the bound leaves it out: `IntLiteralOutOfBounds` holds the bound.
    let names = |ds: &[Diag]| {
        let mut names: Vec<_> = ds
            .iter()
            .map(|d| (d.entities.clone(), d.diag.name(&[])))
            .collect();
        names.sort();
        names
    };
    let run_deferred = names(deferred);
    let faults = std::cell::RefCell::new(faults);
    let build = |int_max: u8| {
        let bounds = Bounds {
            int_max,
            ..ts.bounds.clone()
        };
        let built = TransitionSystem::build(model, bounds, scope);
        let mut diags = built.diags;
        let same = names(&built.selection.deferred) == run_deferred;
        if !same {
            diags.extend(built.selection.deferred);
        }
        let ok = same && !has_errors(&diags);
        if ok {
            if let Err(why) = prove::same_up_to_bound(ts, &built.ts) {
                let fault = format!(
                    "the build at --int-range-max {int_max} is not the run's system at {} up to Lemma U: {why}",
                    ts.bounds.int_max
                );
                rdra_ish_core::shadow_assert!(false, "shadow: int_range: {fault}");
                faults.borrow_mut().push(fault);
            }
        }
        (diags, ok)
    };
    let builds = |int_max: u8| build(int_max).1;
    let m = ts.bounds.int_max;
    let past = build(0)
        .0
        .iter()
        .filter_map(|d| match d.diag {
            StateDiag::IntLiteralOutOfBounds { value, .. } => u8::try_from(value).ok(),
            _ => None,
        })
        .max();
    let guess = past.unwrap_or(1).clamp(1, m);
    if builds(guess) && (guess == 1 || !builds(guess - 1)) {
        let most = match (builds(u8::MAX), builds(u8::MAX - 1)) {
            (true, _) => Some(u8::MAX),
            (false, true) => Some(u8::MAX - 1),
            (false, false) => None,
        };
        if let Some(most) = most {
            return Some((guess, most));
        }
    }
    // The least: `builds` is false below it and true from it up to `m`.
    let (mut lo, mut hi) = (1u8, m);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if builds(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    let least = lo;
    // The greatest: `builds` is true from `m` up to it and false above.
    let (mut lo, mut hi) = (m, u8::MAX);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if builds(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    Some((least, lo))
}

/// No z3 binary where `find_z3` looked.
#[derive(Debug)]
pub(crate) enum Z3Missing {
    /// `--z3` or `RDRA_Z3` names no file.
    At(PathBuf),
    /// Neither is set and PATH holds no `z3`.
    NotOnPath,
}

impl Z3Missing {
    /// The one `note:` line of a run that skips the proof for want of z3.
    pub(crate) fn note(&self) -> String {
        let place = match self {
            Z3Missing::At(path) => format!("at {} (from --z3 or {Z3_ENV})", path.display()),
            Z3Missing::NotOnPath => "on PATH".to_string(),
        };
        format!(
            "note: z3 not found {place}: the proof was skipped (install z3, or pass --no-prove to run without it)"
        )
    }
}

/// The error of a run that asked for the proof (`--prove`, `--deny-unproved`).
impl std::fmt::Display for Z3Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Z3Missing::At(path) => write!(
                f,
                "z3 not found at {} (from --z3 or {Z3_ENV})",
                path.display()
            ),
            Z3Missing::NotOnPath => write!(
                f,
                "z3 not found on PATH (--prove and --deny-unproved need it)\n\
                 Get it one of these ways:\n  \
                 - Nix: `nix develop` (the dev shell has it) or `nix shell nixpkgs#z3`\n  \
                 - A package manager: `apt install z3`, `brew install z3`, or `pip install z3-solver`\n\
                 Then pass `--z3 <path>` or set {Z3_ENV}=<path> if it is not on PATH."
            ),
        }
    }
}

impl std::error::Error for Z3Missing {}

/// `--z3` first, then `RDRA_Z3`, then `z3` on PATH.
pub(crate) fn find_z3(z3: Option<PathBuf>) -> Result<PathBuf, Z3Missing> {
    let named = z3.or_else(|| {
        std::env::var_os(Z3_ENV)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    });
    match named {
        Some(path) if path.is_file() => Ok(path),
        Some(path) => Err(Z3Missing::At(path)),
        None => crate::verify::find_on_path("z3").ok_or(Z3Missing::NotOnPath),
    }
}

/// What the report says about a rule besides its verdict, by index into `ts.invariants()`.
pub(crate) struct Marks {
    /// The rules the model marks `.lemma()`: proved like any rule, printed as `lemma`, and not
    /// counted among the rules.
    pub lemmas: BTreeSet<usize>,
    /// The rules the SQL export's schema does not enforce, with why: the application keeps
    /// them, so a proof discharges that obligation.
    pub unenforced: BTreeMap<usize, &'static str>,
}

impl Marks {
    pub(crate) fn of(model: &SemanticModel, ts: &TransitionSystem) -> Marks {
        let sql: BTreeMap<String, &'static str> = unenforced_rules(model, Dialect::Postgres)
            .into_iter()
            .collect();
        Marks {
            lemmas: prove::lemma_invariants(model, ts),
            unenforced: ts
                .invariants()
                .iter()
                .enumerate()
                .filter_map(|(i, inv)| Some((i, *sql.get(&inv.name)?)))
                .collect(),
        }
    }
}

/// The z3 a proof runs, and the line its `--version` printed (empty when it printed none).
#[derive(Clone, Copy)]
pub(crate) struct Z3Tool<'a> {
    pub binary: &'a Path,
    pub version: &'a str,
}

/// Proves the selected state rules of `ts` and writes one line per rule. Lemmas are mined
/// from `twin` too (`prove::mining_twin`). A rule in `refuted`, which BFS violated at the
/// instances it maps to, is not tried: it reads `refuted:`, and is an error of BFS's, not an
/// unproved rule. Returns what `ProofRun` holds; the caller prints its lines where the proof's
/// place in the report is, whenever the proof ran.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_proof(
    ts: &TransitionSystem,
    twin: Option<&TransitionSystem>,
    selection: &Selection,
    marks: &Marks,
    refuted: &BTreeMap<usize, Instances>,
    z3: Z3Tool<'_>,
    deny_unproved: bool,
    claim: Claim,
) -> Result<ProofRun> {
    let within = claim.suffix();
    let scoped = claim.0.contains("in the selected scope");
    let lemmas = &marks.lemmas;
    let mut text = String::new();
    let (binary, version) = (z3.binary, z3.version.to_string());
    let rules: Vec<usize> = selection
        .targets
        .iter()
        .filter_map(|t| match t {
            Target::Invariant(i) => Some(*i),
            _ => None,
        })
        .collect();
    // One z3 per thread `RDRA_JOBS` allows; the proof is the same on any number.
    let mut solvers = (0..rdra_ish_core::jobs())
        .map(|_| Z3::start(binary))
        .collect::<Result<Vec<_>, _>>()?;
    let skip: BTreeSet<usize> = refuted.keys().copied().collect();
    let cache = certificate::file(ts, &rules);
    let offer = cache
        .as_deref()
        .and_then(|file| certificate::read(file, &version));
    let certified = prove::prove_offered(
        ts,
        twin,
        &rules,
        &skip,
        &mut solvers,
        ProveOptions::default(),
        offer.as_ref(),
    )
    .map_err(|e| anyhow::anyhow!("z3 failed: {e}"))?;
    let mut proof = certified.proof;
    for fault in claim.faults() {
        proof.fault(fault.clone());
    }
    // A proof whose output failed a check leaves no certificate for the next run.
    let wanted = proof.faults.is_empty() && offer.as_ref() != Some(&certified.certificate);
    if let (Some(file), true) = (&cache, wanted) {
        certificate::write(file, &version, &certified.certificate);
    }
    let (yours, rules): (Vec<&RuleProof>, Vec<&RuleProof>) =
        proof.rules.iter().partition(|r| lemmas.contains(&r.inv));
    let count =
        |rs: &[&RuleProof], f: fn(&Verdict) -> bool| rs.iter().filter(|r| f(&r.verdict)).count();
    let proved = |v: &Verdict| matches!(v, Verdict::Proved);
    let unproved = |v: &Verdict| matches!(v, Verdict::Unproved(_));
    let out_of_scope = |v: &Verdict| matches!(v, Verdict::OutOfScope(_));
    // The counts, and the rules BFS refuted when there are any.
    let counts = |rs: &[&RuleProof]| {
        let in_scope = if scoped { " in the selected scope" } else { "" };
        let refuted = match count(rs, |v| matches!(v, Verdict::Refuted)) {
            0 => String::new(),
            n => format!(", {n} refuted"),
        };
        format!(
            "{} proved{in_scope}, {} unproved, {} out of scope{refuted}",
            count(rs, proved),
            count(rs, unproved),
            count(rs, out_of_scope)
        )
    };

    let solver = match version.as_str() {
        "" => String::new(),
        v => format!(" ({v})"),
    };
    let with_lemmas = match yours.len() {
        0 => String::new(),
        n => format!(" and {n} of your lemmas"),
    };
    out!(
        text,
        "proof{solver}: {} state rules{with_lemmas}, {}",
        rules.len(),
        claim.0
    );
    for r in yours.iter().chain(&rules) {
        print_verdict(&mut text, ts, r, marks, refuted, &within);
    }
    for lemma in &proof.lemmas {
        out!(text, "lemma: {lemma}{within}");
    }
    for fault in &proof.faults {
        out!(
            text,
            "fault: a check of the proof failed, so it proves no rule (a tool bug): {fault}"
        );
    }
    let unchecked = unchecked(&proof);
    if let (Some(why), true, true) = (&unchecked, proof.faults.is_empty(), proof.proved() > 0) {
        out!(
            text,
            "note: {why}, so the proof decides no cone BFS left open at the memory limit"
        );
    }
    for loose in &proof.loose {
        out!(
            text,
            "note: not encoded, so the proof allows any value or step there: {loose}"
        );
    }
    out!(text, "proof: {}", counts(&rules));
    if !yours.is_empty() {
        out!(text, "proof: your lemmas: {}", counts(&yours));
    }
    let app: Vec<&RuleProof> = rules
        .iter()
        .copied()
        .filter(|r| marks.unenforced.contains_key(&r.inv))
        .collect();
    if !app.is_empty() {
        out!(
            text,
            "proof: the SQL schema leaves {} rules to the application: {}",
            app.len(),
            counts(&app)
        );
    }
    let tally = ProofTally {
        proved: count(&rules, proved),
        rules: rules.len(),
        unproved: count(&rules, unproved),
        deny_unproved,
        claim,
        faults: proof.faults.len(),
    };
    let with = |f: fn(&Verdict) -> bool| -> BTreeSet<usize> {
        proof
            .rules
            .iter()
            .filter(|r| f(&r.verdict))
            .map(|r| r.inv)
            .collect()
    };
    let unproved_rules = with(unproved)
        .into_iter()
        .filter(|i| !lemmas.contains(i))
        .collect();
    let lemmas_not_proved = (proof.rules.iter())
        .filter(|r| lemmas.contains(&r.inv))
        .filter_map(|r| match r.verdict {
            Verdict::Unproved(_) => Some((r.inv, ProofStatus::Unproved)),
            Verdict::OutOfScope(_) => Some((r.inv, ProofStatus::OutOfScope)),
            Verdict::Proved | Verdict::Refuted => None,
        })
        .collect();
    Ok(ProofRun {
        tally,
        proved: with(proved),
        unproved: unproved_rules,
        lemmas_not_proved,
        unchecked,
        text,
        solver: version,
        rule_results: rules
            .into_iter()
            .map(|r| (r.inv, RuleResult::of(ts, r, refuted)))
            .collect(),
    })
}

/// Why `proof`'s kept set was not held to explored states (`prove::Held`), as a cone's line
/// and the proof's note say it; `None` when every formula of it was read on some state.
pub(crate) fn unchecked(proof: &prove::Proof) -> Option<String> {
    match &proof.held {
        Some(held) if held.complete() => None,
        Some(held) => Some(format!(
            "no explored state was read for {} of the {} formulas of the proof's kept set ({})",
            held.unread.len(),
            held.formulas,
            held.unread.join("; ")
        )),
        None => Some("the proof's kept set was not checked on explored states".to_string()),
    }
}

/// What `run_proof` found.
pub(crate) struct ProofRun {
    pub tally: ProofTally,
    /// The rules proved, lemmas included, by index into `ts.invariants()`.
    pub proved: BTreeSet<usize>,
    /// The rules left unproved, lemmas left out, by index into `ts.invariants()`.
    pub unproved: BTreeSet<usize>,
    /// The lemmas the model marks that the proof tried and did not prove, with their status
    /// (`Unproved` or `OutOfScope`), by index into `ts.invariants()`. Apart from `unproved`,
    /// which `escalate` reads: a lemma is never escalated.
    pub lemmas_not_proved: BTreeMap<usize, ProofStatus>,
    /// Why the proof's kept set was not held to explored states (`unchecked`), so that it
    /// decides no cone BFS left open (`verify/bfs.rs::decide_by_proof`); `None` when it was.
    pub unchecked: Option<String>,
    /// The lines to print.
    pub text: String,
    pub solver: String,
    pub rule_results: BTreeMap<usize, RuleResult>,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProofStatus {
    Proved,
    Unproved,
    Refuted,
    OutOfScope,
}

#[derive(Clone, serde::Serialize)]
pub(crate) struct RuleResult {
    pub name: String,
    pub status: ProofStatus,
    detail: Option<String>,
}

impl RuleResult {
    fn of(ts: &TransitionSystem, rule: &RuleProof, refuted: &BTreeMap<usize, Instances>) -> Self {
        let (status, detail) = match &rule.verdict {
            Verdict::Proved => (ProofStatus::Proved, None),
            Verdict::Refuted => (
                ProofStatus::Refuted,
                Some(format!(
                    "BFS counterexample at {}",
                    refuted[&rule.inv].noun()
                )),
            ),
            Verdict::Unproved(why) => (ProofStatus::Unproved, Some(unproved_detail(why))),
            Verdict::OutOfScope(why) => (ProofStatus::OutOfScope, Some(why.to_string())),
        };
        Self {
            name: ts.invariants()[rule.inv].name.clone(),
            status,
            detail,
        }
    }
}

/// One rule's line, and the CTI under an unproved one, onto `text`. A lemma the model marks reads
/// `lemma <name>`; a rule the SQL schema does not enforce ends its name with why.
fn print_verdict(
    text: &mut String,
    ts: &TransitionSystem,
    r: &RuleProof,
    marks: &Marks,
    refuted: &BTreeMap<usize, Instances>,
    within: &str,
) {
    let inv = &ts.invariants()[r.inv];
    let sql = match marks.unenforced.get(&r.inv) {
        Some(why) => format!(" [not enforced by the SQL schema: {why}]"),
        None => String::new(),
    };
    let name = format!(
        "{}{}{}{sql}",
        if marks.lemmas.contains(&r.inv) {
            "lemma "
        } else {
            ""
        },
        label_prefix(&inv.label),
        inv.name
    );
    match &r.verdict {
        Verdict::Proved => out!(text, "proved: {name}{within}"),
        Verdict::OutOfScope(why) => out!(text, "out of scope: {name}: {why}"),
        Verdict::Refuted => {
            let n = refuted[&r.inv].noun();
            out!(text, "refuted: {name} (BFS counterexample at {n})")
        }
        Verdict::Unproved(why) => {
            out!(text, "unproved: {name}: {}", unproved_detail(why));
            if let Unproved::NotInductive(cti) = why {
                for row in &cti.rows {
                    out!(text, "  {row}");
                }
            }
        }
    }
}

fn unproved_detail(why: &Unproved) -> String {
    match why {
        Unproved::Initial => "an initial state violates it".to_string(),
        Unproved::Premise(why) => why.to_string(),
        Unproved::Uncertified(_) => "a check of the proof failed (see the fault line)".to_string(),
        Unproved::Unknown { action } => format!("z3 gave up on {action}"),
        Unproved::NotInductive(cti) => format!(
            "not inductive; {} breaks it from a state where it, every proved rule, and every kept lemma hold (not necessarily reachable)",
            cti.step
        ),
    }
}

/// Where the proof keeps its certificate between runs (`prove::Certificate`): one file
/// per model and rule selection, under the user's cache directory, never in the project. A
/// missing, damaged, or stale file only costs the round that re-checks it; the proof's lines
/// are the same with it or without. `RDRA_ISH_NO_PROOF_CACHE` set turns it off.
mod certificate {
    use std::path::{Path, PathBuf};

    use rdra_ish_core::fingerprint;
    use rdra_ish_core::lifecycle::prove::Certificate;
    use rdra_ish_core::lifecycle::TransitionSystem;

    const HEADER: &str = "rdra-ish proof certificate 1";

    /// `$XDG_CACHE_HOME/rdra-ish/proofs`, else the platform's cache directory, with a file
    /// named by the hash of the model's rule names and the rules asked. Two models with the
    /// same names share it; the digest inside tells them apart.
    pub(super) fn file(ts: &TransitionSystem, rules: &[usize]) -> Option<PathBuf> {
        if std::env::var_os("RDRA_ISH_NO_PROOF_CACHE").is_some() {
            return None;
        }
        let xdg = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        let home = || std::env::var_os("HOME").map(PathBuf::from);
        let root = match xdg {
            Some(dir) => dir,
            None if cfg!(target_os = "macos") => home()?.join("Library/Caches"),
            None => home()?.join(".cache"),
        };
        let mut key = String::new();
        for inv in ts.invariants() {
            key.push_str(&inv.name);
            key.push('\n');
        }
        for i in rules {
            key.push_str(&format!("{i} "));
        }
        let name = format!("{}.txt", fingerprint::hash(key.as_bytes()));
        Some(root.join("rdra-ish").join("proofs").join(name))
    }

    /// The certificate in `file`, when it is whole and from this z3.
    pub(super) fn read(file: &Path, z3: &str) -> Option<Certificate> {
        let text = std::fs::read_to_string(file).ok()?;
        let (body, check) = text.rsplit_once("check ")?;
        if fingerprint::hash(body.as_bytes()) != check.trim_end() {
            return None;
        }
        let mut lines = body.lines();
        (lines.next()? == HEADER).then_some(())?;
        (lines.next()?.strip_prefix("z3 ")? == z3).then_some(())?;
        let digest = lines.next()?.strip_prefix("digest ")?.to_string();
        let kept = lines.next()?.strip_prefix("kept")?;
        let kept = kept
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<Vec<usize>, _>>()
            .ok()?;
        lines
            .next()
            .is_none()
            .then_some(Certificate { digest, kept })
    }

    /// Writes `cert` to `file` whole or not at all: a run beside this one reads the old file
    /// or the new. A failure is ignored; the next run only proves without it.
    pub(super) fn write(file: &Path, z3: &str, cert: &Certificate) {
        let kept: String = cert.kept.iter().map(|k| format!(" {k}")).collect();
        let body = format!("{HEADER}\nz3 {z3}\ndigest {}\nkept{kept}\n", cert.digest);
        let text = format!("{body}check {}\n", fingerprint::hash(body.as_bytes()));
        let Some(dir) = file.parent() else { return };
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        let written = std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(&tmp, text))
            .and_then(|()| std::fs::rename(&tmp, file));
        if written.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}
