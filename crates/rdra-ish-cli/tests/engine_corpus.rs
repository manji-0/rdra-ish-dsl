//! The adversarial corpus: small models, each built around one way the native checker, TLC,
//! and z3 could disagree, with the verdict every engine must give written in the model's
//! header. `docs/engine-agreement.md` states the agreement rules, the header grammar, and
//! how to add a case.
//!
//! Every case under `tests/engine_corpus/` runs `verify --with-tlc --prove` (without TLC or
//! z3 when they are missing, which `RDRA_REQUIRE_TLC=1` and `RDRA_REQUIRE_Z3=1` turn into
//! failures), and `verify --instance-count 1` and `3` when the header names BFS verdicts per
//! bound, with TLC beside BFS there too. A case passes when every engine gives the verdict its header states and the
//! engines agree with each other by the rules below, whatever the header says. A known
//! disagreement is a `// known` line with its issue: the case stays green while the engine
//! keeps giving the recorded wrong verdict, and fails once it stops, so the line goes with
//! the fix.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::num::NonZeroU8;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use rdra_ish_cli::tlc_env::{tlc_env, Heap};
use rdra_ish_core::lifecycle::{
    Bounds, Caps, Fairness, NoClassTable, PropertyVerdict, Scope, Target, TransitionSystem,
};
use rdra_ish_core::load_project;
use rdra_ish_emit::tla::{print, print_refinement, PrintMode, RefinementBundle, TlaBundle};

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/engine_corpus")
}

/// A check's verdict from one engine. `None` is "the engine printed no verdict for it":
/// TLC checks no `stable`, `unchanged`, `precedes`, or `can_reach`, nor a state-model
/// finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum V {
    Ok,
    Counterexample,
    NotDecided,
    None,
}

impl V {
    fn parse(s: &str) -> Option<V> {
        Some(match s {
            "ok" => V::Ok,
            "counterexample" => V::Counterexample,
            "not_decided" => V::NotDecided,
            "none" => V::None,
            _ => return None,
        })
    }

    fn decided(self) -> bool {
        matches!(self, V::Ok | V::Counterexample)
    }
}

impl fmt::Display for V {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            V::Ok => "ok",
            V::Counterexample => "counterexample",
            V::NotDecided => "not_decided",
            V::None => "none",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Z3 {
    Proved,
    Unproved,
    OutOfScope,
    /// BFS violated the rule at the run's bounds, so the proof did not try it.
    Refuted,
}

impl Z3 {
    fn parse(s: &str) -> Option<Z3> {
        Some(match s {
            "proved" => Z3::Proved,
            "unproved" => Z3::Unproved,
            "out_of_scope" => Z3::OutOfScope,
            "refuted" => Z3::Refuted,
            _ => return None,
        })
    }
}

impl fmt::Display for Z3 {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Z3::Proved => "proved",
            Z3::Unproved => "unproved",
            Z3::OutOfScope => "out_of_scope",
            Z3::Refuted => "refuted",
        })
    }
}

/// What one header line `// expect <Check>: ...` states.
#[derive(Clone, Debug)]
struct Expect {
    native: V,
    tlc: V,
    z3: Option<Z3>,
    /// The native verdict at 1, 2, and 3 instances per entity, and at 4 when it has four.
    bfs: Option<Vec<V>>,
}

/// The engines a `// known` line may name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Engine {
    Native,
    Tlc,
    Z3,
    Bfs(u8),
}

impl Engine {
    fn parse(s: &str) -> Option<Engine> {
        Some(match s {
            "native" => Engine::Native,
            "tlc" => Engine::Tlc,
            "z3" => Engine::Z3,
            "bfs1" => Engine::Bfs(1),
            "bfs2" => Engine::Bfs(2),
            "bfs3" => Engine::Bfs(3),
            "bfs4" => Engine::Bfs(4),
            _ => return None,
        })
    }
}

impl fmt::Display for Engine {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Engine::Native => f.write_str("native"),
            Engine::Tlc => f.write_str("tlc"),
            Engine::Z3 => f.write_str("z3"),
            Engine::Bfs(n) => write!(f, "bfs{n}"),
        }
    }
}

/// `// known <Check>: <engine>=<observed> <issue URL>`: the engine gives `observed` where the
/// `expect` line states the right verdict, and the issue tracks it.
#[derive(Clone, Debug)]
struct Known {
    check: String,
    engine: Engine,
    observed: String,
    issue: String,
}

#[derive(Debug)]
struct Case {
    path: PathBuf,
    name: String,
    flags: Vec<String>,
    /// `// tlc: skip, <why>`: the case never runs TLC.
    tlc_skip: bool,
    expects: BTreeMap<String, Expect>,
    known: Vec<Known>,
    /// `// rejects: <text>`: the model fails to load with an `error:` line that contains
    /// `text`, so no engine runs.
    rejects: Vec<String>,
    /// The `can_reach` properties of the model, which print a line only when they fail.
    can_reach: BTreeSet<String>,
}

impl Case {
    fn bounds(&self) -> Bounds {
        let flag = |name: &str| {
            self.flags.iter().position(|f| f == name).map(|i| {
                self.flags[i + 1]
                    .parse::<u8>()
                    .expect("a number after the flag")
            })
        };
        let mut bounds = Bounds::uniform(
            NonZeroU8::new(flag("--instance-count").unwrap_or(2)).unwrap(),
            flag("--int-range-max").unwrap_or(Bounds::VERIFY.int_max),
        );
        // `--instances <Entity>=<n>`, each.
        for (i, f) in self.flags.iter().enumerate() {
            if f == "--instances" {
                let (entity, n) = self.flags[i + 1]
                    .split_once('=')
                    .expect("<Entity>=<n> after --instances");
                let n = NonZeroU8::new(n.parse().expect("a count")).expect("not zero");
                bounds.per_entity.insert(entity.to_string(), n);
            }
        }
        bounds
    }
}

/// Parses the header: the `//` lines before the first line that is not a comment. Every
/// header line must be one of the forms the grammar names.
fn parse_case(path: &Path) -> Result<Case, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let name = path.file_stem().unwrap().to_string_lossy().to_string();
    let mut case = Case {
        path: path.to_path_buf(),
        name,
        flags: Vec::new(),
        tlc_skip: false,
        expects: BTreeMap::new(),
        known: Vec::new(),
        rejects: Vec::new(),
        can_reach: can_reach_properties(&text),
    };
    let mut trap = false;
    for line in text.lines() {
        let Some(body) = line.strip_prefix("//") else {
            break;
        };
        let body = body.trim();
        if body.starts_with("trap: ") {
            if trap {
                return Err("two `// trap:` lines".to_string());
            }
            trap = true;
        } else if let Some(flags) = body.strip_prefix("flags: ") {
            case.flags = flags.split_whitespace().map(str::to_string).collect();
            if case
                .flags
                .iter()
                .any(|f| f == "--with-tlc" || f == "--prove")
            {
                return Err(
                    "`// flags:` names --with-tlc or --prove, which the harness adds".into(),
                );
            }
        } else if body.starts_with("tlc: skip, ") {
            case.tlc_skip = true;
        } else if let Some(rest) = body.strip_prefix("expect ") {
            let (check, exp) = parse_expect(rest).ok_or(format!("malformed: {line}"))?;
            if case.expects.insert(check.clone(), exp).is_some() {
                return Err(format!("two `expect` lines for {check}"));
            }
        } else if let Some(rest) = body.strip_prefix("known ") {
            case.known
                .push(parse_known(rest).ok_or(format!("malformed: {line}"))?);
        } else if let Some(text) = body.strip_prefix("rejects: ") {
            case.rejects.push(text.to_string());
        } else if ["expect", "known", "flags", "tlc", "trap", "rejects"]
            .iter()
            .any(|k| body.starts_with(&format!("{k}:")) || body.starts_with(&format!("{k} ")))
        {
            return Err(format!("malformed: {line}"));
        }
    }
    if !trap {
        return Err("no `// trap:` line naming the trap".to_string());
    }
    if case.expects.is_empty() {
        return Err("no `// expect` line".to_string());
    }
    for k in &case.known {
        if !case.expects.contains_key(&k.check) {
            return Err(format!(
                "`known` names {}, which no `expect` line states",
                k.check
            ));
        }
    }
    for (check, e) in &case.expects {
        if !case.rejects.is_empty() && (e.native != V::None || e.tlc != V::None) {
            return Err(format!(
                "{check}: a model that `rejects` runs no engine, so native=none tlc=none"
            ));
        }
        if case.tlc_skip && e.tlc != V::None {
            return Err(format!("{check}: tlc={} on a case that skips TLC", e.tlc));
        }
        if e.bfs.as_ref().is_some_and(|b| b[1] != e.native) {
            return Err(format!("{check}: bfs at 2 instances differs from native"));
        }
        // The proof leaves out each rule BFS refutes at the run's bounds, and only those.
        if e.z3
            .is_some_and(|z| (z == Z3::Refuted) != (e.native == V::Counterexample))
        {
            return Err(format!(
                "{check}: z3=refuted goes with native=counterexample, and only with it"
            ));
        }
        if e.z3 == Some(Z3::Proved) && e.bfs.is_none() {
            return Err(format!(
                "{check}: z3=proved needs bfs=, the verdicts a proof must not contradict"
            ));
        }
    }
    Ok(case)
}

/// The names of the `property` declarations whose formula is a `can_reach`: the
/// declaration's line and the indented lines under it.
fn can_reach_properties(text: &str) -> BTreeSet<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = BTreeSet::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(rest) = line.strip_prefix("property ") else {
            continue;
        };
        let body = lines[i + 1..]
            .iter()
            .take_while(|l| l.starts_with(' '))
            .fold(rest.to_string(), |acc, l| acc + l);
        if body.contains("can_reach(") {
            out.extend(rest.split_whitespace().next().map(str::to_string));
        }
    }
    out
}

/// `<Check>: native=V tlc=V [z3=Z] [bfs=V,V,V[,V]]`
fn parse_expect(rest: &str) -> Option<(String, Expect)> {
    let (check, fields) = rest.split_once(": ")?;
    let mut map: BTreeMap<&str, &str> = BTreeMap::new();
    for field in fields.split_whitespace() {
        let (k, v) = field.split_once('=')?;
        if map.insert(k, v).is_some() {
            return None;
        }
    }
    let native = V::parse(map.remove("native")?)?;
    let tlc = V::parse(map.remove("tlc")?)?;
    let z3 = match map.remove("z3") {
        Some(z) => Some(Z3::parse(z)?),
        None => None,
    };
    let bfs = match map.remove("bfs") {
        Some(b) => {
            let v: Vec<V> = b.split(',').map(V::parse).collect::<Option<_>>()?;
            if !(3..=4).contains(&v.len()) {
                return None;
            }
            Some(v)
        }
        None => None,
    };
    (map.is_empty() && valid_name(check)).then(|| {
        (
            check.to_string(),
            Expect {
                native,
                tlc,
                z3,
                bfs,
            },
        )
    })
}

/// `<Check>: <engine>=<observed> <issue URL>`
fn parse_known(rest: &str) -> Option<Known> {
    let (check, fields) = rest.split_once(": ")?;
    let mut words = fields.split_whitespace();
    let (engine, observed) = words.next()?.split_once('=')?;
    let issue = words.next()?;
    let engine = Engine::parse(engine)?;
    (words.next().is_none() && issue.starts_with("https://github.com/") && valid_name(check)).then(
        || Known {
            check: check.to_string(),
            engine,
            observed: observed.to_string(),
            issue: issue.to_string(),
        },
    )
}

fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn cases() -> Vec<Case> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(corpus_dir())
        .expect("tests/engine_corpus")
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "rdra"))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|p| parse_case(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
        .collect()
}

/// A verdict line of `verify`: `Cone_P [P, Q]: ok (13 states, Cone_P_WF: ok, ...)`, from the
/// native checker or, after `tlc: `, from TLC.
#[derive(Clone, Debug)]
struct RunLine {
    module: String,
    checks: Vec<String>,
    verdict: V,
    /// The other runs the line names, `Cone_P_WF: ok`, by module. A run no module prints,
    /// `WF_vars(Next) on the reduced cone (native only): ok`, is left out: TLC runs no system
    /// to pair it with (claim T3 of docs/theory/claims.md).
    notes: BTreeMap<String, V>,
}

fn line_verdict(text: &str) -> Option<V> {
    Some(if text.starts_with("ok") {
        V::Ok
    } else if text.starts_with("counterexample") || text.starts_with("violated") {
        V::Counterexample
    } else if text.starts_with("not decided") {
        V::NotDecided
    } else {
        return None;
    })
}

fn parse_run_line(line: &str) -> Option<RunLine> {
    if !(line.starts_with("Cone_") || line.starts_with("RdraSpec_")) {
        return None;
    }
    let (module, rest) = line.split_once(" [")?;
    let (checks, rest) = rest.split_once("]: ")?;
    let verdict = line_verdict(rest)?;
    let notes = rest
        .split_once('(')
        .map(|(_, n)| n.trim_end_matches(')'))
        .unwrap_or("")
        .split(", ")
        .filter_map(|note| {
            let (m, v) = note.split_once(": ")?;
            (m.starts_with("Cone_") || m.starts_with("RdraSpec_"))
                .then(|| Some((m.to_string(), line_verdict(v)?)))
                .flatten()
        })
        .collect();
    Some(RunLine {
        module: module.to_string(),
        checks: checks.split(", ").map(str::to_string).collect(),
        verdict,
        notes,
    })
}

/// What one `verify` run printed, per engine.
#[derive(Default, Debug)]
struct Observed {
    native_lines: Vec<RunLine>,
    tlc_lines: Vec<RunLine>,
    /// `property P (BFS on its cone): ...` lines: `stable`, `unchanged`, `precedes`.
    order_lines: BTreeMap<String, V>,
    native_errors: BTreeSet<String>,
    tlc_errors: BTreeSet<String>,
    z3: BTreeMap<String, Z3>,
    /// `escalated: <Check>: ok at 3 instances, ...` lines: BFS's verdict per bound past the
    /// run's, for a rule `--prove` left unproved. The count is `None` where the cone's
    /// entities have different counts (`--instances E=k`), printed `ok at Loan=3 Member=2
    /// instances`.
    escalated: BTreeMap<String, Vec<(Option<u8>, V)>>,
    /// Errors found by the escalation: their trace header says `at <n> instances`.
    escalated_errors: BTreeSet<String>,
    /// `error[EngineDisagreement]`, `error[LassoFault]` and `error[TlaPrintFault]` lines.
    faults: Vec<String>,
    /// The `M` of `can_reach (BFS on N cones): N checked, M violated`, which may end in
    /// `, K not decided`.
    can_reach_violated: Option<usize>,
    /// Errors without a name: a load or build error.
    unnamed: Vec<String>,
    /// A panic's line: a tool bug, such as a lifted counterexample that does not replay.
    panics: Vec<String>,
    /// In a `shadow` build, each twin that let a call over its cap pass unchecked, as
    /// `name=compared/skipped/stopped` from the line the process prints whenever a call
    /// passed unchecked (`rdra_ish_core::shadow::report`). A call `stopped` at a limit of the
    /// run, as the capped cases' are, leaves nothing to compare and is not listed.
    shadow_skips: Vec<String>,
    tlc_ran: bool,
}

impl Observed {
    fn parse(stdout: &str, stderr: &str) -> Observed {
        let mut out = Observed::default();
        for line in stdout.lines() {
            if let Some(rest) = line.strip_prefix("tlc: StateModel_") {
                // `StateModel_<E> (<n> states): <checks>; found <A>, <B>`: each named
                // deadlock or state without a witness is TLC's counterexample to that check.
                // A deadlock TLC does not report has no verdict, since a TLC pass proves no
                // deadlock away; a state it witnesses needs no line.
                out.tlc_ran = true;
                match rest.rsplit_once("; ") {
                    Some((_, said)) if said.starts_with("tool_error") => {
                        out.faults.push(line.to_string());
                    }
                    Some((_, said)) => {
                        let found = said.strip_prefix("found ").unwrap_or("none");
                        if found != "none" {
                            out.tlc_errors.extend(found.split(", ").map(str::to_string));
                        }
                    }
                    None => {}
                }
            } else if let Some(rest) = line.strip_prefix("tlc: ") {
                out.tlc_ran = true;
                out.tlc_lines.extend(parse_run_line(rest));
            } else if let Some(run) = parse_run_line(line) {
                out.native_lines.push(run);
            } else if let Some(rest) = line.strip_prefix("property ") {
                if let Some((name, v)) = rest.split_once(" (BFS on its cone): ") {
                    out.order_lines
                        .insert(name.to_string(), line_verdict(v).unwrap_or(V::None));
                }
            } else if let Some(rest) = line.strip_prefix("can_reach (BFS on ") {
                out.can_reach_violated = rest
                    .split(", ")
                    .find_map(|v| v.strip_suffix(" violated"))
                    .and_then(|n| n.parse().ok());
            } else if let Some(rest) = line.strip_prefix("proved: ") {
                out.z3.insert(rule_name(rest), Z3::Proved);
            } else if let Some(rest) = line.strip_prefix("unproved: ") {
                out.z3.insert(rule_name(rest), Z3::Unproved);
            } else if let Some(rest) = line.strip_prefix("out of scope: ") {
                out.z3.insert(rule_name(rest), Z3::OutOfScope);
            } else if let Some(rest) = line.strip_prefix("refuted: ") {
                out.z3.insert(rule_name(rest), Z3::Refuted);
            } else if let Some(rest) = line.strip_prefix("escalated: ") {
                let (said, _) = rest.rsplit_once(" (BFS on its cone").unwrap_or((rest, ""));
                let (_, said) = said.split_once(": ").unwrap_or(("", said));
                let at = said
                    .split(", ")
                    .filter_map(|v| {
                        let (v, n) = v.strip_suffix(" instances")?.rsplit_once(" at ")?;
                        Some((n.parse().ok(), V::parse(&v.replace(' ', "_"))?))
                    })
                    .collect();
                out.escalated.insert(rule_name(rest), at);
            }
        }
        out.panics = stderr
            .lines()
            .filter(|l| l.contains("panicked at"))
            .map(str::to_string)
            .collect();
        out.shadow_skips = stderr
            .lines()
            .filter_map(|l| l.strip_prefix("shadow: compared/skipped/stopped "))
            .flat_map(str::split_whitespace)
            .filter(|count| count.split('/').nth(1).is_some_and(|n| n != "0"))
            .map(str::to_string)
            .collect();
        // An error block is its `error[Name]:` line and the indented lines under it; TLC's
        // counterexamples say `from TLC`.
        for text in [stdout, stderr] {
            let mut lines = text.lines().peekable();
            while let Some(line) = lines.next() {
                if line.starts_with("error: ") || line.starts_with("Error: model has errors") {
                    out.unnamed.push(line.to_string());
                    continue;
                }
                let Some(rest) = line.strip_prefix("error[") else {
                    continue;
                };
                let name = rest.split(']').next().unwrap_or("").to_string();
                let (mut from_tlc, mut escalated) = (false, false);
                while let Some(next) = lines.peek() {
                    if !next.starts_with(' ') {
                        break;
                    }
                    from_tlc |= next.contains(", from TLC)");
                    escalated |=
                        next.starts_with("  counterexample (") && next.contains(" instances):");
                    lines.next();
                }
                if escalated {
                    out.escalated_errors.insert(name);
                } else if ["EngineDisagreement", "LassoFault", "TlaPrintFault"]
                    .contains(&name.as_str())
                {
                    if !out.faults.iter().any(|f| f == line) {
                        out.faults.push(line.to_string());
                    }
                } else if from_tlc {
                    out.tlc_errors.insert(name);
                } else {
                    out.native_errors.insert(name);
                }
            }
        }
        out
    }

    /// Every check the run names.
    fn checks(&self) -> BTreeSet<String> {
        self.native_lines
            .iter()
            .chain(&self.tlc_lines)
            .flat_map(|l| l.checks.iter().cloned())
            .chain(self.order_lines.keys().cloned())
            .chain(self.native_errors.iter().cloned())
            .chain(self.tlc_errors.iter().cloned())
            .chain(self.z3.keys().cloned())
            .collect()
    }

    /// `check`'s verdict from one side: a counterexample when the side printed its error,
    /// otherwise the whole-model line's verdict, else the cone line's, where a counterexample
    /// of a cone that holds several checks breaks only the ones it names.
    fn verdict(&self, tlc: bool, check: &str, can_reach: bool) -> V {
        let (lines, errors) = match tlc {
            true => (&self.tlc_lines, &self.tlc_errors),
            false => (&self.native_lines, &self.native_errors),
        };
        if errors.contains(check) {
            return V::Counterexample;
        }
        if !tlc {
            if let Some(v) = self.order_lines.get(check) {
                return *v;
            }
        }
        let mine = |l: &&RunLine| l.checks.iter().any(|c| c == check);
        let line = lines
            .iter()
            .filter(mine)
            .find(|l| l.module.starts_with("RdraSpec_"))
            .or_else(|| lines.iter().find(mine));
        match line.map(|l| (l.verdict, l.checks.len())) {
            // A cone of several checks fails only those its errors name.
            Some((V::Counterexample, n)) if n > 1 => V::Ok,
            Some((v, _)) => v,
            // A `can_reach` prints a line only when it fails.
            None if can_reach && !tlc => V::Ok,
            None => V::None,
        }
    }
}

/// The rule's name after `proved: ` and the like: `lemma X [note]: why` names `X`.
fn rule_name(rest: &str) -> String {
    let rest = rest.strip_prefix("lemma ").unwrap_or(rest);
    rest.split([' ', ':']).next().unwrap_or("").to_string()
}

struct Tools {
    tlc: bool,
    z3: bool,
}

fn on_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
}

fn tools() -> Tools {
    let require = |var: &str, found: bool, what: &str| {
        if !found {
            assert!(
                std::env::var(var).as_deref() != Ok("1"),
                "{var}=1 but {what} is not on PATH (run inside `nix develop`)"
            );
            println!("{what} not on PATH: its verdicts are not compared");
        }
        found
    };
    Tools {
        tlc: require("RDRA_REQUIRE_TLC", on_path("tlc") || on_path("tlc2"), "tlc"),
        z3: require(
            "RDRA_REQUIRE_Z3",
            std::env::var_os("RDRA_Z3").is_some() || on_path("z3"),
            "z3",
        ),
    }
}

fn verify(case: &Case, extra: &[&str]) -> Observed {
    verify_with(case, extra, &[])
}

fn verify_with(case: &Case, extra: &[&str], env: &[(&str, &str)]) -> Observed {
    // Every proof runs its Houdini rounds: no certificate from an earlier run, or build. A run
    // the harness gives no `--prove` runs no proof.
    let no_prove: &[&str] = match extra.contains(&"--prove") {
        true => &[],
        false => &["--no-prove"],
    };
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .env("RDRA_ISH_NO_PROOF_CACHE", "1")
        .envs(env.iter().copied())
        .arg("verify")
        .arg(&case.path)
        .args(extra)
        .args(no_prove)
        .args(&case.flags)
        .output()
        .expect("rdra-ish runs");
    Observed::parse(
        &String::from_utf8_lossy(&out.stdout),
        &String::from_utf8_lossy(&out.stderr),
    )
}

/// Everything one case found wrong, and the known disagreements it reproduced.
#[derive(Default)]
struct Report {
    failures: Vec<String>,
    known: Vec<String>,
}

/// The runs of a corpus case whose input is past a twin's cap, and those twins: the harness
/// lets them skip calls there and fails a case on any other skip (claim T14). Each entry says
/// how far past the cap the run is.
const PAST_A_TWIN_CAP: &[(&str, &str, &[&str])] = &[
    // The unreduced cone at 3 instances holds 670,896 states, past the 200,000 at which the
    // orbit twins' plain run stops; the run up to symmetry completes.
    (
        "cone_reduced_class_loops",
        "rule 8, --symmetry always at 3 instances, unreduced",
        &["orbit_run", "orbit_liveness", "orbit_state_models"],
    ),
];

fn check_case(case: &Case, tools: &Tools) -> Report {
    let mut report = Report::default();
    let run_tlc = tools.tlc && !case.tlc_skip;
    let mut args = vec![];
    if run_tlc {
        args.push("--with-tlc");
    }
    if tools.z3 {
        args.push("--prove");
    }
    let main = verify(case, &args);
    let needs_bounds = case.expects.values().any(|e| e.bfs.is_some());
    let needs_four = case
        .expects
        .values()
        .any(|e| e.bfs.as_ref().is_some_and(|b| b.len() == 4));
    let bounded: BTreeMap<u8, Observed> = match needs_bounds {
        true => [1u8, 3]
            .into_iter()
            .chain(needs_four.then_some(4))
            .map(|n| {
                let count = n.to_string();
                let mut args = vec!["--instance-count", count.as_str()];
                if run_tlc {
                    args.push("--with-tlc");
                }
                (n, verify(case, &args))
            })
            .collect(),
        false => BTreeMap::new(),
    };
    let fail = |report: &mut Report, msg: String| report.failures.push(msg);
    // Every corpus case is small enough for every twin to hold every call, but for the runs
    // `PAST_A_TWIN_CAP` names: a skip elsewhere is a twin that stopped checking.
    let skips = |report: &mut Report, run: &str, observed: &Observed| {
        let allowed: &[&str] = PAST_A_TWIN_CAP
            .iter()
            .find(|(name, at, _)| *name == case.name && *at == run)
            .map_or(&[], |(_, _, twins)| twins);
        let unchecked: Vec<&str> = (observed.shadow_skips.iter())
            .filter(|count| !allowed.iter().any(|t| count.starts_with(&format!("{t}="))))
            .map(String::as_str)
            .collect();
        if !unchecked.is_empty() {
            fail(
                report,
                format!(
                    "{run}: a shadow twin let calls over its cap pass unchecked: {}",
                    unchecked.join(" ")
                ),
            );
        }
    };
    skips(&mut report, "the main run", &main);
    for (n, observed) in &bounded {
        skips(&mut report, &format!("the run at {n} instances"), observed);
    }

    let rejected = |line: &str| {
        (line.starts_with("Error: model has errors") && !case.rejects.is_empty())
            || case.rejects.iter().any(|r| line.contains(r.as_str()))
    };
    for line in main.unnamed.iter().filter(|l| !rejected(l)) {
        fail(&mut report, format!("an error without a name: {line}"));
    }
    for r in &case.rejects {
        if !main.unnamed.iter().any(|l| l.contains(r.as_str())) {
            fail(
                &mut report,
                format!("the model loads without the error `{r}`"),
            );
        }
    }
    // Every check the run names is stated, and every stated check is in the run.
    let seen = main.checks();
    for check in seen.difference(&case.expects.keys().cloned().collect()) {
        fail(
            &mut report,
            format!("{check} is in the run but has no `expect` line"),
        );
    }
    for (check, e) in &case.expects {
        let absent = e.native == V::None || case.known.iter().any(|k| k.check == *check);
        if !seen.contains(check) && !case.can_reach.contains(check) && !absent {
            fail(
                &mut report,
                format!("{check} is stated but neither in the run nor a `can_reach` of the model"),
            );
        }
    }
    // A `can_reach` prints no line of its own when it holds, so the summary's count of
    // violations must be the count of `can_reach` errors.
    if let Some(violated) = main.can_reach_violated {
        let errors = case
            .can_reach
            .iter()
            .filter(|c| main.native_errors.contains(*c))
            .count();
        if violated != errors {
            fail(&mut report, format!("the can_reach summary counts {violated} violated, the run prints {errors} errors"));
        }
    } else if !case.can_reach.is_empty() {
        fail(
            &mut report,
            "the model has a can_reach and the run prints no can_reach summary".into(),
        );
    }

    // Each observation, against the header and the `known` lines.
    let judge = |report: &mut Report, check: &str, engine: Engine, want: String, got: String| {
        let known = case
            .known
            .iter()
            .find(|k| k.check == check && k.engine == engine);
        match (want == got, known) {
            (true, None) => {}
            (false, None) => report.failures.push(format!(
                "{check}: {engine} gives {got}, the header states {want}"
            )),
            (false, Some(k)) if k.observed == got => report.known.push(format!(
                "{check}: {engine} gives {got}, should be {want} ({})",
                k.issue
            )),
            (false, Some(k)) => report.failures.push(format!(
                "{check}: {engine} gives {got}, the header states {want}, and `known` records {}",
                k.observed
            )),
            (true, Some(k)) => report.failures.push(format!(
                "{check}: {engine} now gives {want}, as the header states; the known disagreement ({}) is gone, so remove its `known` line",
                k.issue
            )),
        }
    };
    let can_reach = |check: &str| case.can_reach.contains(check);
    for (check, e) in &case.expects {
        let native = main.verdict(false, check, can_reach(check));
        judge(
            &mut report,
            check,
            Engine::Native,
            e.native.to_string(),
            native.to_string(),
        );
        let tlc = main.verdict(true, check, false);
        if run_tlc {
            judge(
                &mut report,
                check,
                Engine::Tlc,
                e.tlc.to_string(),
                tlc.to_string(),
            );
            // Rule 1: both engines decided, so they agree.
            if native.decided() && tlc.decided() && native != tlc {
                fail(&mut report, format!("{check}: native {native}, TLC {tlc}"));
            }
        }
        let z3 = main.z3.get(check).copied();
        if tools.z3 {
            let want = e.z3.map_or("none".to_string(), |z| z.to_string());
            let got = z3.map_or("none".to_string(), |z| z.to_string());
            judge(&mut report, check, Engine::Z3, want, got);
        }
        let mut at_bounds = vec![(2u8, native)];
        if let Some(bfs) = &e.bfs {
            for (n, run) in bounded
                .iter()
                .filter(|(n, _)| usize::from(**n) <= bfs.len())
            {
                let got = run.verdict(false, check, can_reach(check));
                judge(
                    &mut report,
                    check,
                    Engine::Bfs(*n),
                    bfs[*n as usize - 1].to_string(),
                    got.to_string(),
                );
                at_bounds.push((*n, got));
                // Rule 1 at this bound: TLC runs beside BFS here too.
                let tlc = run.verdict(true, check, false);
                if run_tlc && got.decided() && tlc.decided() && got != tlc {
                    fail(
                        &mut report,
                        format!("{check} at {n} instances: native {got}, TLC {tlc}"),
                    );
                }
            }
        }
        // Rule 9: the escalation of a rule z3 leaves unproved gives, at each bound past the
        // run's it decides, the verdict BFS gives there, and prints an error exactly when it
        // finds a counterexample.
        if let Some(at) = main.escalated.get(check) {
            if z3 != Some(Z3::Unproved) {
                fail(
                    &mut report,
                    format!("{check}: escalated, but z3 gives {z3:?}"),
                );
            }
            // Only a count every entity of the cone has indexes `bfs=`.
            let uniform = at.iter().filter_map(|(n, v)| Some((n.as_ref()?, v)));
            for (n, v) in uniform.filter(|(_, v)| v.decided()) {
                let want = e.bfs.as_ref().and_then(|b| b.get(usize::from(*n) - 1));
                if want.is_some_and(|w| w != v) {
                    fail(
                        &mut report,
                        format!(
                            "{check}: the escalation gives {v} at {n} instances, bfs= states {}",
                            want.unwrap()
                        ),
                    );
                }
            }
            let broken = at.iter().any(|(_, v)| *v == V::Counterexample);
            if broken != main.escalated_errors.contains(check) {
                fail(
                    &mut report,
                    format!("{check}: the escalation line and its error disagree"),
                );
            }
        } else if main.escalated_errors.contains(check) {
            fail(
                &mut report,
                format!("{check}: an escalation error without its line"),
            );
        }
        // Rules 4 and 5: a rule z3 proves for any number of rows has no counterexample at any
        // bound.
        if z3 == Some(Z3::Proved) {
            for (n, v) in &at_bounds {
                if *v == V::Counterexample {
                    fail(
                        &mut report,
                        format!(
                            "{check}: z3 proves it, BFS at {n} instances finds a counterexample"
                        ),
                    );
                }
            }
        }
    }
    // Rule 2: per run.
    if run_tlc {
        report.failures.extend(rule_2(case, &main));
        for (n, run) in &bounded {
            let at = |f: String| format!("at {n} instances: {f}");
            report
                .failures
                .extend(rule_2(case, run).into_iter().map(at));
            for line in run.unnamed.iter().filter(|l| !rejected(l)) {
                report
                    .failures
                    .push(format!("at {n} instances: an error without a name: {line}"));
            }
        }
    }
    // Rule 3: no engine disagreement and no counterexample that fails its own check, unless
    // a `known` line covers a check the fault line names.
    for line in main
        .faults
        .iter()
        .chain(bounded.values().flat_map(|o| &o.faults))
    {
        let covered = case.known.iter().any(|k| {
            line.contains(&format!("[{}]", k.check)) || line.contains(&format!("{}, ", k.check))
        });
        match covered {
            true => report.known.push(line.clone()),
            false => fail(&mut report, line.clone()),
        }
    }
    // Rule 8: up to instance symmetry, the native checker gives the verdict it gives without,
    // for every check the plain run decides, at every bound the case runs, and prints no fault and
    // no panic: a lifted counterexample that does not replay panics. Each run takes the
    // flags of the plain run it is compared with, less `--with-tlc`, once unreduced, so that
    // every cone goes through the orbit run of phase 1, and once reduced as `verify` reduces,
    // so that a reduced safety cone goes through the run up to `G_T` (phase 3). Both force
    // the run up to symmetry (`RDRA_ISH_FORCE_ORBITS`), which a plain run of the entity pass
    // would otherwise decide.
    let counts: Vec<u8> = std::iter::once(2).chain(bounded.keys().copied()).collect();
    for n in counts {
        let count = n.to_string();
        let mut args = vec!["--symmetry", "always"];
        match n {
            2 if tools.z3 => args.push("--prove"),
            2 => {}
            _ => args.extend(["--instance-count", count.as_str()]),
        }
        let plain = match n {
            2 => &main,
            n => &bounded[&n],
        };
        for (how, env) in [
            (
                "unreduced",
                &[("RDRA_ISH_NO_REDUCE", "1"), ("RDRA_ISH_FORCE_ORBITS", "1")][..],
            ),
            ("reduced", &[("RDRA_ISH_FORCE_ORBITS", "1")][..]),
        ] {
            let sym = verify_with(case, &args, env);
            skips(
                &mut report,
                &format!("rule 8, --symmetry always at {n} instances, {how}"),
                &sym,
            );
            for line in sym.panics.iter().chain(&sym.faults) {
                fail(
                    &mut report,
                    format!("rule 8, --symmetry always at {n} instances, {how}: {line}"),
                );
            }
            report.failures.extend(rule_8(
                case,
                (plain, &sym),
                &format!("at {n} instances, {how}"),
            ));
        }
    }
    report
}

/// Rule 2: per run. Each module both engines ran, and each run a line names, has the same
/// verdict where both decided it. A native `Cone_` line whose checks the header gives a TLC
/// verdict must have TLC's line for the same module: without it the runs on that module are
/// compared with nothing. A native `RdraSpec_` line may stand alone, since TLC's cone may have
/// decided what the native cone left to the whole model.
fn rule_2(case: &Case, main: &Observed) -> Vec<String> {
    let mut out = Vec::new();
    for mine in &main.native_lines {
        let Some(theirs) = main.tlc_lines.iter().find(|l| l.module == mine.module) else {
            let expected: Vec<&String> = (mine.checks.iter())
                .filter(|c| case.expects.get(*c).is_some_and(|e| e.tlc != V::None))
                .collect();
            if mine.module.starts_with("Cone_") && !expected.is_empty() {
                out.push(format!(
                    "rule 2: {}: TLC printed no line for the module, and the header gives {} a TLC verdict",
                    mine.module,
                    expected
                        .iter()
                        .map(|c| c.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            continue;
        };
        let mut runs = vec![(mine.module.clone(), mine.verdict, theirs.verdict)];
        for (m, v) in &mine.notes {
            if let Some(t) = theirs.notes.get(m) {
                runs.push((m.clone(), *v, *t));
            }
        }
        for (module, a, b) in runs {
            if a.decided() && b.decided() && a != b {
                out.push(format!("{module}: native {a}, TLC {b}"));
            }
        }
    }
    out
}

/// Rule 8 for one run up to instance symmetry, `sym`, against the plain run it repeats: each
/// check the plain run decides gets the same verdict, and is not left `not decided` (or
/// unnamed) by the run up to symmetry, which explores no more states than the plain run.
fn rule_8(case: &Case, (plain, sym): (&Observed, &Observed), at: &str) -> Vec<String> {
    let can_reach = |check: &str| case.can_reach.contains(check);
    let mut out = Vec::new();
    for check in case.expects.keys() {
        let a = plain.verdict(false, check, can_reach(check));
        let b = sym.verdict(false, check, can_reach(check));
        if a.decided() && a != b {
            out.push(format!(
                "rule 8: {check} {at}: {a}, and {b} up to instance symmetry"
            ));
        }
    }
    out
}

/// Every case: its header holds for every engine, and the engines agree by the rules of
/// `docs/engine-agreement.md`. The prefix keeps it out of the debug `test` step of CI,
/// which skips `bfs_and_tlc_`; the engine-equivalence job runs it in release.
#[test]
fn bfs_and_tlc_and_z3_agree_on_the_adversarial_corpus() {
    let tools = tools();
    let mut cases = cases();
    // `RDRA_CORPUS_CASE=<text>` runs only the cases whose name contains it.
    if let Ok(only) = std::env::var("RDRA_CORPUS_CASE") {
        cases.retain(|c| c.name.contains(&only));
    }
    let next = AtomicUsize::new(0);
    let reports: Mutex<Vec<(String, Report)>> = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4));
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(case) = cases.get(i) else { break };
                let report = check_case(case, &tools);
                reports.lock().unwrap().push((case.name.clone(), report));
            });
        }
    });
    let mut reports = reports.into_inner().unwrap();
    reports.sort_by(|a, b| a.0.cmp(&b.0));
    let mut failed = 0;
    for (name, report) in &reports {
        for k in &report.known {
            println!("known    {name}: {k}");
        }
        for f in &report.failures {
            println!("FAIL     {name}: {f}");
        }
        if report.failures.is_empty() {
            println!("ok       {name}");
        }
        failed += usize::from(!report.failures.is_empty());
    }
    println!("engine corpus: {} cases, {failed} failed", reports.len());
    assert_eq!(
        failed, 0,
        "{failed} corpus case(s) failed; see the FAIL lines above"
    );
}

/// Every header parses, names its trap, and states a verdict for each check, and the cases
/// are the ones `tests/engine_corpus/CASES` lists, so a deleted case fails here. Cheap, so it
/// runs in the debug `test` step as well.
#[test]
fn every_corpus_header_is_well_formed() {
    let cases = cases();
    let names: BTreeSet<String> = cases.iter().map(|c| c.name.clone()).collect();
    let listed: BTreeSet<String> = std::fs::read_to_string(corpus_dir().join("CASES"))
        .expect("tests/engine_corpus/CASES")
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect();
    let missing: Vec<&String> = listed.difference(&names).collect();
    let unlisted: Vec<&String> = names.difference(&listed).collect();
    assert!(
        missing.is_empty() && unlisted.is_empty(),
        "tests/engine_corpus/CASES lists every case: deleted or renamed {missing:?}, not listed {unlisted:?}"
    );
}

/// A graph a cap stopped partway decides nothing the full graph contradicts: on the whole
/// model of every case, each `always`, `eventually`, and `leads_to` explored under every
/// state cap from 1 up to its size is either undecided or has the full graph's
/// counterexample, under both fairness readings, and never gives `ok`.
#[test]
fn a_capped_graph_decides_nothing_the_full_graph_contradicts() {
    for case in cases() {
        let project = load_project(std::slice::from_ref(&case.path), None)
            .unwrap_or_else(|e| panic!("{}: {e}", case.name));
        let ts = TransitionSystem::build(&project.model, case.bounds(), &Scope::default()).ts;
        let full = ts.clone().run(Caps::new(Caps::VERIFY.patterns, 1 << 20));
        assert!(
            full.complete,
            "{}: the whole model passes 2^20 states",
            case.name
        );
        let n = full.states.len();
        let caps: BTreeSet<usize> = (1..n.min(64))
            .chain((0..12).map(|k| n * k / 12).filter(|&c| c > 0))
            .filter(|&c| c < n)
            .collect();
        let decide = |run: &rdra_ish_core::lifecycle::ComponentRun, i: usize, f: Fairness| match ts
            .properties()[i]
            .formula
            .kind()
            .is_liveness()
        {
            true => run.decide_liveness(i, f).unwrap_or_else(|fault| {
                panic!(
                    "{}: property {i}: a lasso fails its own check: {fault:?}",
                    case.name
                )
            }),
            false => run.decide_property(i).expect("an always"),
        };
        let verdicts: Vec<usize> = (0..ts.properties().len())
            .filter(|&i| {
                use rdra_ish_core::lifecycle::LtlKind::*;
                matches!(
                    ts.properties()[i].formula.kind(),
                    Always | Eventually | LeadsTo
                )
            })
            .collect();
        for fairness in [Fairness::Plain, Fairness::WfNext] {
            let whole: Vec<bool> = verdicts
                .iter()
                .map(|&i| matches!(decide(&full, i, fairness), PropertyVerdict::Violated(_)))
                .collect();
            for &cap in &caps {
                let run = ts.clone().run(Caps::new(Caps::VERIFY.patterns, cap));
                if run.complete {
                    continue;
                }
                for (k, &i) in verdicts.iter().enumerate() {
                    let name = &ts.properties()[i].name;
                    match decide(&run, i, fairness) {
                        PropertyVerdict::Holds => panic!(
                            "{}: {name} is ok on a graph capped at {cap} of {n} states ({fairness:?})",
                            case.name
                        ),
                        PropertyVerdict::Violated(_) => assert!(
                            whole[k],
                            "{}: {name} has a counterexample at a cap of {cap} states, and the full graph of {n} has none ({fairness:?})",
                            case.name
                        ),
                        PropertyVerdict::Undecided => {}
                        PropertyVerdict::Fault(fault) => panic!("{}: {name}: a tool fault: {fault:?}", case.name),
                    }
                }
            }
        }
    }
}

/// The run with `WF_vars(Next)` on a reduced cone (docs/formal-verification.md,
/// "WF_vars(Next) on a reduced cone") never contradicts the same run on the unreduced cone:
/// its `ok` is the unreduced `ok`, and a counterexample it certifies is one there. Four cases
/// pin what it decides: on `cone_reduced_class_loops` and `cone_reduced_inner_class_loops`
/// the run blind to the class loop answers ok where the property fails, and the conservative
/// run finds the loop (in the second only through an inner class); on
/// `cone_reduced_loop_unreached` the conservative run's counterexample does not lift; on
/// `cone_reduced_loop_fair_enabled` it decides ok with classes that can loop.
#[test]
fn a_reduced_wf_next_run_decides_what_the_unreduced_one_decides() {
    use rdra_ish_core::lifecycle::{ReducedVerdict, Spurious};
    let mut seen: BTreeMap<(String, String), &'static str> = BTreeMap::new();
    for case in cases() {
        let project = load_project(std::slice::from_ref(&case.path), None)
            .unwrap_or_else(|e| panic!("{}: {e}", case.name));
        let ts = TransitionSystem::build(&project.model, case.bounds(), &Scope::default()).ts;
        for i in 0..ts.properties().len() {
            let p = &ts.properties()[i];
            if !p.formula.kind().is_liveness() {
                continue;
            }
            let cone = ts.property_cone(i);
            let reduced = ts.reduced_cone(&cone, [ts.property_seed(i)], Caps::VERIFY);
            if reduced.reduction().is_none() {
                continue;
            }
            let unreduced = ts.restrict_to(&cone.vars, &cone.keep);
            let at = |sys: &TransitionSystem| {
                sys.properties()
                    .iter()
                    .position(|q| q.name == p.name)
                    .expect("the cone keeps its property")
            };
            let (ri, ui) = (at(&reduced), at(&unreduced));
            let full = unreduced.clone().run(Caps::VERIFY);
            let truth = full
                .decide_liveness(ui, Fairness::WfNext)
                .expect("a lasso that certifies");
            let run = reduced.clone().run(Caps::VERIFY);
            let blind = run.decide_liveness(ri, Fairness::WfNext);
            let got = run.decide_liveness_reduced(ri, &unreduced, ui);
            let name = (case.name.clone(), p.name.clone());
            match (&got, &truth) {
                (ReducedVerdict::Holds, PropertyVerdict::Holds)
                | (ReducedVerdict::Violated(_), PropertyVerdict::Violated(_))
                | (ReducedVerdict::Spurious(_), _) => {}
                _ => panic!("{name:?}: the reduced run says {got:?}, the unreduced cone {truth:?}"),
            }
            let blind_holds = matches!(blind, Ok(PropertyVerdict::Holds));
            let marks = reduced.reduction().map_or(0, |r| r.divergence.looping);
            let tag = match got {
                ReducedVerdict::Violated(_) if blind_holds => "found what the blind run misses",
                ReducedVerdict::Holds if marks > 0 => "ok with classes that can loop",
                ReducedVerdict::Spurious(Spurious::NoLoop) => "spurious, no loop",
                _ => "agrees",
            };
            seen.insert(name, tag);
        }
    }
    let at = |case: &str, p: &str| seen.get(&(case.to_string(), p.to_string())).copied();
    assert_eq!(
        at("cone_reduced_class_loops", "JobStartsUnfair"),
        Some("found what the blind run misses")
    );
    assert_eq!(
        at("cone_reduced_loop_unreached", "SeenFinishes"),
        Some("spurious, no loop")
    );
    // A class loops, but a fair step is enabled there: the run decides ok on the reduced
    // cone with the marks present, and does not fall back.
    assert_eq!(
        at("cone_reduced_loop_fair_enabled", "JobStarts"),
        Some("ok with classes that can loop")
    );
    // Only the inner reduction's class shows the loop.
    assert_eq!(
        at("cone_reduced_inner_class_loops", "JobStarts"),
        Some("found what the blind run misses")
    );
}

/// One reduced cone of a corpus case and the modules of its refinement check: `C`, the cone
/// unreduced, `R`, the cone reduced, and the check (docs/theory/tlc-agreement.md, "The
/// reduction, step by step").
struct Refinement {
    label: String,
    c: TlaBundle,
    r: TlaBundle,
    check: RefinementBundle,
}

/// The reduced cones of `case` at its header's bounds, each once: those of its targets and
/// of its properties. Each is a refinement check, or the reason it has none.
fn refinements(case: &Case) -> Vec<Result<Refinement, (String, NoClassTable)>> {
    let project = load_project(std::slice::from_ref(&case.path), None)
        .unwrap_or_else(|e| panic!("{}: {e}", case.name));
    let ts = TransitionSystem::build(&project.model, case.bounds(), &Scope::default()).ts;
    let cones = ts
        .targets()
        .into_iter()
        .map(|t| {
            let name = match t {
                Target::Entity(e) => format!("entity {}", ts.entity(e).id),
                Target::Invariant(i) => format!("invariant {}", ts.invariants()[i].name),
                Target::AfterAssert(i) => format!("after {}", ts.after_asserts()[i].name),
                Target::Reach(i) => format!("reach {i}"),
            };
            (name, ts.target_cone(t), ts.target_seed(t))
        })
        .chain((0..ts.properties().len()).map(|i| {
            let name = format!("property {}", ts.properties()[i].name);
            (name, ts.property_cone(i), ts.property_seed(i))
        }));
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut out = Vec::new();
    for (label, cone, seed) in cones {
        let reduced = ts.reduced_cone(&cone, [seed], Caps::VERIFY);
        if reduced.reduction().is_none() {
            continue;
        }
        let plain = ts.restrict_to(&cone.vars, &cone.keep);
        let c = print(&plain, PrintMode::Safety, "Cone");
        let r = print(&reduced, PrintMode::Safety, "Reduced");
        if !seen.insert((c.tla.clone(), r.tla.clone())) {
            continue;
        }
        let nested = match reduced.reduction().is_some_and(|r| r.inner().is_some()) {
            true => ", nested",
            false => "",
        };
        let label = format!("{} {label}{nested}", case.name);
        out.push(match print_refinement(&reduced, &c, &r, "Refines") {
            Ok(check) => Ok(Refinement { label, c, r, check }),
            Err(why) => Err((label, why)),
        });
    }
    out
}

/// What one TLC run of a refinement check, or of a module alone, printed.
fn tlc_on(dir: &Path, files: &[(&str, &str)], module: &str, cfg: &str) -> String {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join("java-tmp")).expect("work dir");
    for (name, text) in files {
        std::fs::write(dir.join(name), text).expect("write a module");
    }
    std::fs::write(dir.join(format!("{module}.cfg")), cfg).expect("write the cfg");
    let (key, value) = tlc_env(Heap::Cone, &dir.join("java-tmp"));
    let tlc = if on_path("tlc") { "tlc" } else { "tlc2" };
    let out = Command::new(tlc)
        .env(key, value)
        .args(["-workers", "1", "-metadir"])
        .arg(dir.join("meta"))
        .arg("-config")
        .arg(format!("{module}.cfg"))
        .arg(format!("{module}.tla"))
        .current_dir(dir)
        .output()
        .expect("run tlc");
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// TLC's run of a refinement check, in a directory of its own under `tag`.
fn tlc_refines(tag: &str, k: usize, m: &Refinement, r_tla: &str) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("refinement")
        .join(tag)
        .join(k.to_string());
    tlc_on(
        &dir,
        &[
            (&format!("{}.tla", m.c.module_name), &m.c.tla),
            (&format!("{}.tla", m.r.module_name), r_tla),
            (&format!("{}.tla", m.check.module_name), &m.check.tla),
        ],
        &m.check.module_name,
        &m.check.cfg,
    )
}

const TLC_NO_ERROR: &str = "Model checking completed. No error has been found.";

/// TLC's line for a violated invariant of the refinement check, which a planted fault must
/// produce by name: a parse error or a crash of TLC is no catch.
#[cfg(feature = "shadow")]
fn tlc_invariant_violated(name: &str) -> String {
    format!("Error: Invariant {name} is violated.")
}

/// Whether `log` says the `[][A]_v` of the check's `steps` property is violated. TLC names
/// the formula by where it is, so the line must point into the property's definition.
fn tlc_steps_violated(m: &RefinementBundle, log: &str) -> bool {
    let line = m
        .tla
        .lines()
        .position(|l| l.starts_with(&format!("{} ==", m.steps)))
        .expect("the module defines the property")
        + 1;
    let head = format!("Error: Action property line {line}, col ");
    let tail = format!(" of module {} is violated.", m.module_name);
    log.lines()
        .any(|l| l.starts_with(&head) && l.ends_with(&tail))
}

/// `tla` with the first `n` class moves of the table on the line that starts with `table`
/// left out (each nonempty cell, in class order, emptied), and how many it left out.
fn leave_out_moves(tla: &str, table: &str, n: usize) -> (String, usize) {
    let mut dropped = 0;
    let lines: Vec<String> = tla
        .lines()
        .map(|line| {
            if !line.starts_with(table) {
                return line.to_string();
            }
            let (mut out, mut rest) = (String::new(), line);
            while let Some(at) = rest.find('{') {
                let end = at + rest[at..].find('}').expect("a cell closes");
                out.push_str(&rest[..at]);
                match &rest[at..=end] {
                    cell if cell != "{}" && dropped < n => {
                        out.push_str("{}");
                        dropped += 1;
                    }
                    cell => out.push_str(cell),
                }
                rest = &rest[end + 1..];
            }
            out + rest
        })
        .collect();
    (lines.join("\n") + "\n", dropped)
}

/// The reduced cones of the corpus the refinement check runs on, and those it refuses.
const CHECKED: usize = 23;
const REFUSED: usize = 0;

/// Every reduced cone of the corpus refines its reduction under TLC: each reached state of
/// the cone unreduced maps to a class, its key being a state the extended sub-lifecycle
/// reaches, and each step to a step of the reduced cone or a stutter of it (claims A8 and
/// T19 of docs/theory/claims.md). TLC explores the unreduced cone with its own semantics,
/// so the check shares no code with the reducer but the class table. A cone the table
/// cannot list is refused with its reason, and the counts are pinned so the test cannot go
/// empty. The prefix keeps it out of the debug `test` step (scripts/diff-test.sh).
#[test]
fn tlc_refinement_holds_on_every_reduced_cone_of_the_corpus() {
    if !tools().tlc {
        return;
    }
    let mut jobs = Vec::new();
    let mut refused = Vec::new();
    for case in cases().iter().filter(|c| c.rejects.is_empty()) {
        for (k, m) in refinements(case).into_iter().enumerate() {
            match m {
                Ok(m) => jobs.push((format!("{}/{k}", case.name), m)),
                Err((label, why)) => refused.push(format!("{label}: {why}")),
            }
        }
    }
    // One TLC process a worker, as the corpus test runs its cases.
    let next = AtomicUsize::new(0);
    let logs: Mutex<Vec<(usize, String)>> = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4));
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((tag, m)) = jobs.get(i) else { break };
                let log = tlc_refines(tag, 0, m, &m.r.tla);
                logs.lock().unwrap().push((i, log));
            });
        }
    });
    let mut logs = logs.into_inner().unwrap();
    logs.sort_by_key(|(i, _)| *i);
    let mut checked = Vec::new();
    let mut failed = Vec::new();
    for ((_, m), (_, log)) in jobs.iter().zip(&logs) {
        match log.contains(TLC_NO_ERROR) {
            true => checked.push(format!("{} ({} X states)", m.label, m.check.states)),
            false => failed.push(format!("{}:\n{log}", m.label)),
        }
    }
    for line in checked.iter().chain(&refused) {
        println!("{line}");
    }
    assert!(
        failed.is_empty(),
        "refinement fails:\n{}",
        failed.join("\n")
    );
    assert_eq!(
        (checked.len(), refused.len()),
        (CHECKED, REFUSED),
        "the reduced cones of the corpus changed: pin the new counts"
    );
    assert!(
        checked.iter().any(|line| line.contains(", nested")),
        "a nested reduction's classes are composed and checked"
    );
}

/// Class moves left out of the reduced cone's tables fail the refinement check where TLC on
/// the reduced cone alone gives the same verdicts as before: the five first class moves of
/// `Use` on `cone_triggered_param_on_a_stub`'s cone of `Forbidden`. A missing move that
/// flips no verdict is invisible to every comparison of verdicts.
#[test]
fn tlc_refinement_catches_class_moves_left_out_that_tlc_on_the_reduced_cone_misses() {
    if !tools().tlc {
        return;
    }
    let case = cases()
        .into_iter()
        .find(|c| c.name == "cone_triggered_param_on_a_stub")
        .expect("the case");
    let m = refinements(&case)
        .into_iter()
        .filter_map(Result::ok)
        .find(|m| m.r.tla.contains("Succ_Use =="))
        .expect("a reduced cone whose S side runs Use");
    let (r_tla, planted) = leave_out_moves(&m.r.tla, "Succ_Use == ", 5);
    assert_eq!(planted, 5, "Use has five class moves to leave out");
    let alone = |tla: &str, tag: &str| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("refinement")
            .join(tag);
        let log = tlc_on(
            &dir,
            &[(&format!("{}.tla", m.r.module_name), tla)],
            &m.r.module_name,
            &m.r.cfg,
        );
        let verdicts: BTreeSet<String> = log
            .lines()
            .filter(|l| l.starts_with("Error: ") || l.contains(TLC_NO_ERROR))
            .map(str::to_string)
            .collect();
        assert!(!verdicts.is_empty(), "TLC gave no verdict:\n{log}");
        verdicts
    };
    assert_eq!(
        alone(&m.r.tla, "reduced-alone"),
        alone(&r_tla, "reduced-alone-planted"),
        "TLC on the reduced cone alone sees the class moves left out"
    );
    let log = tlc_refines("planted-moves", 0, &m, &r_tla);
    assert!(
        tlc_steps_violated(&m.check, &log),
        "the refinement check misses the class moves left out:\n{log}"
    );
}

/// With every param on a stub of the extended sub-lifecycle left unbound and the stub check
/// off (`bind_stub_params_unchecked`), the extended sub-lifecycle drops `Issue` and `Note`'s
/// rise, and the refinement check fails on the two corpus cases built around it, at the step it drops: a state
/// of the cone whose key the extended sub-lifecycle never reaches. The switch is read from
/// the environment, so the check runs in a process of its own
/// (`tlc_refinement_with_stub_params_left_unbound`). Only a `shadow` build reads it.
#[cfg(feature = "shadow")]
#[test]
fn tlc_refinement_catches_a_param_left_on_a_stub() {
    if !tools().tlc {
        return;
    }
    let out = Command::new(std::env::current_exe().expect("the test binary"))
        .args([
            "tlc_refinement_with_stub_params_left_unbound",
            "--exact",
            "--ignored",
            "--nocapture",
        ])
        .env("RDRA_ISH_DROP_RULE", "bind_stub_params_unchecked")
        .output()
        .expect("the test binary runs");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    assert!(text.contains("1 passed"), "the check did not run:\n{text}");
}

/// The run `tlc_refinement_catches_a_param_left_on_a_stub` starts, with the stub params left
/// unbound and unchecked.
#[cfg(feature = "shadow")]
#[test]
#[ignore = "run by tlc_refinement_catches_a_param_left_on_a_stub, with the fault planted"]
fn tlc_refinement_with_stub_params_left_unbound() {
    assert_eq!(
        std::env::var("RDRA_ISH_DROP_RULE").as_deref(),
        Ok("bind_stub_params_unchecked"),
        "run with the fault planted"
    );
    let mut caught = Vec::new();
    for case in cases().into_iter().filter(|c| {
        [
            "cone_triggered_param_on_a_stub",
            "cone_rise_param_on_a_stub",
        ]
        .contains(&c.name.as_str())
    }) {
        for (k, m) in refinements(&case).into_iter().enumerate() {
            let m = m.unwrap_or_else(|(label, why)| panic!("{label}: {why}"));
            let log = tlc_refines(&format!("{}-before-fix", case.name), k, &m, &m.r.tla);
            if log.contains(&tlc_invariant_violated(&m.check.reached)) {
                // The actions of TLC's trace: `State 2: <Place line 120, col 1 ...>`.
                let steps: Vec<&str> = log
                    .lines()
                    .filter_map(|l| l.strip_prefix("State ")?.split_once(": <"))
                    .filter_map(|(_, rest)| rest.split(' ').next())
                    .collect();
                println!(
                    "{}: {} after {}",
                    m.label,
                    m.check.reached,
                    steps.join(", ")
                );
                // TLC names a step by its action alone or with its parameters (`Note(1,1)`),
                // depending on the version; the action is what the check is about.
                let last = steps.last().map_or(String::new(), |a| {
                    a.split('(').next().unwrap_or(a).to_string()
                });
                caught.push((case.name.clone(), last));
            } else {
                assert!(log.contains(TLC_NO_ERROR), "{}:\n{log}", m.label);
            }
        }
    }
    let caught: Vec<(&str, &str)> = caught.iter().map(|(c, a)| (&c[..], &a[..])).collect();
    assert_eq!(
        caught,
        [
            ("cone_rise_param_on_a_stub", "Note"),
            ("cone_triggered_param_on_a_stub", "Issue")
        ],
        "the check catches each case at the step the build drops: Note's rise, Issue"
    );
}

/// The witnesses of the reasons `H` keeps an entity in place for that a corpus case shows
/// (docs/design/instance-symmetry.md, "Always by default", the per-rule gate): with the
/// sub-lifecycle run up to `H` at once and one reason dropped (`RDRA_ISH_DROP_RULE`), the
/// run stops loudly at the assertion that `H` moves nothing the quotient reads. Only a
/// `shadow` build reads the switches.
#[cfg(feature = "shadow")]
#[test]
fn each_h_reason_a_case_shows_has_a_witness() {
    for (case, reason) in [
        ("presence_first_absent_asymmetry", "Observed:obs"),
        ("presence_first_absent_asymmetry", "Observed:input"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .args(["verify", "--no-prove", "--symmetry", "always"])
            .arg(corpus_dir().join(format!("{case}.rdra")))
            .env("RDRA_ISH_FORCE_ORBITS", "1")
            .env("RDRA_ISH_FORCE_S_UP_TO_H", "1")
            .env("RDRA_ISH_DROP_RULE", reason)
            .env_remove("RDRA_TLC_JAR")
            .output()
            .expect("rdra-ish runs");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("symmetry: H moves the rows of"),
            "{case} with {reason} dropped: {stderr}"
        );
    }
}

/// A case whose header is `header`, parsed as the corpus parses one.
fn case_with(name: &str, header: &str) -> Case {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.rdra"));
    std::fs::write(&path, header).unwrap();
    parse_case(&path).unwrap_or_else(|e| panic!("{e}"))
}

/// Rule 2 fails a native `Cone_` line that TLC printed no line for when the header gives its
/// check a TLC verdict, so a missing TLC run is not compared with nothing; a native
/// `RdraSpec_` line may stand alone, and a check with `tlc=none` needs no TLC line (claim T3).
#[test]
fn rule_2_fails_a_tlc_line_the_header_expects_and_the_run_lacks() {
    let case = case_with(
        "rule_2_canned",
        "// trap: canned\n// expect P: native=ok tlc=ok\n// expect Q: native=ok tlc=none\n",
    );
    let failures = |stdout: &str| rule_2(&case, &Observed::parse(stdout, ""));
    assert_eq!(failures("Cone_P [P]: ok (5 states)\n").len(), 1);
    assert!(failures("Cone_P [P]: ok (5 states)\ntlc: Cone_P [P]: ok (5 states)\n").is_empty());
    assert!(failures("RdraSpec_P [P]: ok (9 states)\ntlc: Cone_P [P]: ok (5 states)\n").is_empty());
    assert!(failures("Cone_Q [Q]: ok (5 states)\n").is_empty());
    // The native run on the reduced cone is not TLC's `Cone_P_WF` on the unreduced one.
    assert!(failures(
        "Cone_P [P]: ok (5 states, WF_vars(Next) on the reduced cone (native only): ok)\ntlc: Cone_P [P]: ok (5 states, Cone_P_WF: counterexample)\n"
    )
    .is_empty());
    assert_eq!(
        failures("Cone_P [P]: ok (5 states)\ntlc: Cone_P [P]: counterexample (5 states)\n").len(),
        1
    );
}

/// Rule 8 fails a check the plain run decides and the run up to instance symmetry leaves
/// `not decided`, as well as one it decides differently (claim T10).
#[test]
fn rule_8_fails_a_check_symmetry_leaves_undecided() {
    let case = case_with(
        "rule_8_canned",
        "// trap: canned\n// expect P: native=ok tlc=ok\n",
    );
    let plain = Observed::parse("Cone_P [P]: ok (5 states)\n", "");
    let at = |sym: &str| rule_8(&case, (&plain, &Observed::parse(sym, "")), "at 2 instances");
    assert!(at("Cone_P [P]: ok (about 3 states)\n").is_empty());
    assert_eq!(
        at("Cone_P [P]: not decided (about 3 states, stopped at the state cap (--max-states) or the memory limit)\n").len(),
        1
    );
    assert_eq!(at("Cone_P [P]: counterexample (about 3 states)\n").len(), 1);
    let undecided = Observed::parse("Cone_P [P]: not decided (5 states)\n", "");
    assert!(rule_8(&case, (&undecided, &plain), "at 2 instances").is_empty());
}

/// A twin that lets a call pass unchecked says so without `RDRA_ISH_SHADOW_STATS`: at 7
/// instances a state's group can have 7! elements, past the 6^4 the canonical form's twin
/// enumerates, so the twin skips those calls, and the process names the twin and the count
/// (claim T14). The corpus harness fails a case on such a
/// line. Only a `shadow` build has twins.
#[cfg(feature = "shadow")]
#[test]
fn a_twin_that_skips_a_call_says_so() {
    let model = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples/formal-verification/check_met.rdra");
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args([
            "verify",
            "--no-prove",
            "--instance-count",
            "7",
            "--symmetry",
            "always",
        ])
        .arg(&model)
        .env("RDRA_ISH_FORCE_ORBITS", "1")
        .env_remove("RDRA_ISH_SHADOW_STATS")
        .env_remove("RDRA_TLC_JAR")
        .output()
        .expect("rdra-ish runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let observed = Observed::parse(&String::from_utf8_lossy(&out.stdout), &stderr);
    assert!(
        observed
            .shadow_skips
            .iter()
            .any(|count| count.starts_with("canonical=")),
        "no skip of the canonical form's twin named: {stderr}"
    );
}

/// In a `shadow` build, with the symbolic engine on as by default, each reader of the engine's set
/// (`symbolic::decide`) is held to explicit BFS's run of the same cone, both ways, and the twin
/// compared calls: min_card_unmet has two entity cones the engine decides.
#[cfg(feature = "shadow")]
#[test]
fn the_symbolic_readers_are_held_to_explicit_bfs() {
    let model = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples/formal-verification/min_card_unmet.rdra");
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .env_remove("RDRA_TLC_JAR")
        .env_remove("RDRA_ISH_SYMBOLIC")
        .env("RDRA_ISH_SHADOW_STATS", "1")
        .args(["verify", "--no-prove"])
        .arg(&model)
        .output()
        .expect("rdra-ish runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let compared: u64 = stderr
        .split_whitespace()
        .find_map(|w| w.strip_prefix("symbolic_readers="))
        .and_then(|counts| counts.split('/').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no symbolic_readers count: {stderr}"));
    assert!(compared >= 2, "{stderr}");
}

/// In a `shadow` build, with the symbolic engine on as by default, the readers of a reduced cone
/// the engine decides are held to explicit BFS's reduced run (`symbolic_reduced_readers`), whose
/// moves include the class moves and the T steps that move the class: the engine decides one of
/// cone_fold_key_dropped's reduced cones.
#[cfg(feature = "shadow")]
#[test]
fn the_symbolic_readers_of_a_reduced_cone_are_held_to_explicit_bfs() {
    let model = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/engine_corpus/cone_fold_key_dropped.rdra");
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .env_remove("RDRA_TLC_JAR")
        .env_remove("RDRA_ISH_SYMBOLIC")
        .env("RDRA_ISH_SHADOW_STATS", "1")
        .args(["verify", "--no-prove"])
        .arg(&model)
        .output()
        .expect("rdra-ish runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    // The model has findings; a twin that disagrees panics.
    assert_ne!(out.status.code(), Some(101), "{stderr}");
    let compared: u64 = stderr
        .split_whitespace()
        .find_map(|w| w.strip_prefix("symbolic_reduced_readers="))
        .and_then(|counts| counts.split('/').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no symbolic_reduced_readers count: {stderr}"));
    assert!(compared >= 1, "{stderr}");
}

/// In a `shadow` build, the partition of each S run that `Classes::of` computes from the
/// engine's set is held to the explicit partition (`symbolic_partition`): its blocks, `init`,
/// class moves, rises and loop marks. cone_fold_key_dropped's reduced cones have S runs.
#[cfg(feature = "shadow")]
#[test]
fn the_symbolic_partition_of_s_is_held_to_the_explicit_one() {
    let model = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/engine_corpus/cone_fold_key_dropped.rdra");
    symbolic_partition_compared(&model, &[]);
}

/// The loop marks of a nested S read the inner classes off every cell the inner key reads,
/// the vars its input bits fold over among them: here `Use`'s bit reads `K.status` and
/// `Sh.status`, outside the inner key's spans, and two classes whose rows sit in an inner
/// class that can loop were left unmarked (reduction-diff seed 0 with `--stubs`).
#[cfg(feature = "shadow")]
#[test]
fn the_symbolic_loop_marks_read_the_inner_bits() {
    let model = Path::new(env!("CARGO_TARGET_TMPDIR")).join("symbolic_loop_marks_inner_bits.rdra");
    std::fs::write(&model, INNER_BITS_MODEL).expect("model written");
    symbolic_partition_compared(&model, &["--instance-count", "2", "--deny-undecided"]);
}

#[cfg(feature = "shadow")]
const INNER_BITS_MODEL: &str = r#"entity O "o" { id: Int @pk  status: Enum(s0, s1, s2) @default(s0) }
entity V "v" { id: Int @pk  status: Enum(s0, s1) @default(s0) }
relate(V, O, N:1)
entity K "k" { id: Int @pk  status: Enum(s0, s1, s2) @default(s0) }
entity Sh "sh" { id: Int @pk  status: Enum(s0) @default(s0) }
relate(Sh, O, N:1)

usecase Place "place"
creates(Place, O)
usecase Go0 "Go0"
updates(Go0, O)
transitions(Go0, O.status, s0 -> s1)
usecase Go1 "Go1"
updates(Go1, O)
transitions(Go1, O.status, s1 -> s2)
condition C0 "C0"
holds(C0, V.status == s1)
applies_to(C0, Go1)
usecase Grant "grant"
creates(Grant, V)
usecase Draft "draft"
creates(Draft, K)
usecase Issue "issue"
updates(Issue, K)
transitions(Issue, K.status, s0 -> s2)
condition C1 "C1"
holds(C1, K.status == s2)
event Ev "ev"
raises(Go0, Ev)
triggers(Ev, Issue)
usecase Note "note"
creates(Note, Sh)
condition C2 "C2"
holds(C2, O.status == s1)
applies_to(C2, Note)
condition C3 "C3"
holds(C3, Sh.status == s0)
usecase Use "use"
updates(Use, V)
transitions(Use, V.status, s0 -> s1)
applies_to(C1, Use)
applies_to(C3, Use)
usecase BackK "BackK"
updates(BackK, K)
transitions(BackK, K.status, s2 -> s0)

property P0
  always(O.status != s2)
"#;

/// Runs `verify --no-prove` on `model` in a `shadow` build and asserts that no twin panicked
/// and that `symbolic_partition` compared at least one S.
#[cfg(feature = "shadow")]
fn symbolic_partition_compared(model: &Path, flags: &[&str]) {
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .env_remove("RDRA_TLC_JAR")
        .env("RDRA_ISH_SHADOW_STATS", "1")
        .args(["verify", "--no-prove"])
        .args(flags)
        .arg(model)
        .output()
        .expect("rdra-ish runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    // The models have findings; a twin that disagrees panics.
    assert_ne!(out.status.code(), Some(101), "{stderr}");
    let compared: u64 = stderr
        .split_whitespace()
        .find_map(|w| w.strip_prefix("symbolic_partition="))
        .and_then(|counts| counts.split('/').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no symbolic_partition count: {stderr}"));
    assert!(compared >= 1, "{stderr}");
}

/// In a `shadow` build, with the symbolic engine on as by default, the engine's set and count of
/// each cone it finishes are held to explicit BFS's run (`symbolic_set`), and the twin compared
/// calls: counting_rules has two plain cones.
#[cfg(feature = "shadow")]
#[test]
fn the_symbolic_engine_is_held_to_explicit_bfs() {
    let model = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples/formal-verification/counting_rules.rdra");
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .env_remove("RDRA_TLC_JAR")
        .env_remove("RDRA_ISH_SYMBOLIC")
        .env("RDRA_ISH_SHADOW_STATS", "1")
        .args(["verify", "--no-prove"])
        .arg(&model)
        .output()
        .expect("rdra-ish runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let compared: u64 = stderr
        .split_whitespace()
        .find_map(|w| w.strip_prefix("symbolic_set="))
        .and_then(|counts| counts.split('/').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no symbolic_set count: {stderr}"));
    assert!(compared >= 2, "{stderr}");
    // Each set the engine finished passed its certificate (`symbolic::certify`).
    let certified: u64 = stderr
        .split_whitespace()
        .find_map(|w| w.strip_prefix("symbolic_certificate="))
        .and_then(|counts| counts.split('/').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no symbolic_certificate count: {stderr}"));
    assert!(certified >= 2, "{stderr}");
}
