//! `rdra-ish refines`: the refinement check of a model and the model its `refines(...)` block
//! names (docs/theory/refinement.md). The check itself is
//! `rdra_ish_core::lifecycle::refines`; this prints what it found.

use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use rdra_ish_core::layer::print_elaborated as print_plain;
use rdra_ish_core::lifecycle::prove::{self, Obligation, ProveOptions, Target, Verdict, Z3};
use rdra_ish_core::lifecycle::refines::{
    written_mapping, Bounded, Failure, FailureKind, HighVerdict, Kept, LiveForm, LiveKept,
    LocalKind, Outcome, Pair, Problem, Transfer,
};
use rdra_ish_core::lifecycle::{BoundsLine, Caps, Change, FindingTally, LtlKind};
use rdra_ish_core::memory::{MemoryPool, MemorySize};
use rdra_ish_core::{format_location, load_project, Project, ResolvedProgram, SemanticModel};

use crate::cli::BoundsArgs;
use crate::load::eprint_diagnostic;
use crate::memory::{enforce, Budgeted};
use crate::state_findings::{change_row, render_violation, trace_block, TraceSource};

/// How the block's `.invariant(...)` is checked: by z3 (`--z3`, `RDRA_Z3`, PATH), or at the
/// bounds only (`--bounded`, or no z3).
pub(crate) struct Local {
    pub z3: Option<PathBuf>,
    pub bounded: bool,
}

/// The most states of this model the bounded check by the invariant reads.
const BOUNDED_CAP: usize = 2_000_000;

/// How the refinement was established, as the `refinement:` line says it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Established {
    /// Theorem R6 with the invariant, by z3, for any number of rows.
    AnyRows,
    /// Theorem R6 with the invariant, on its states at these bounds.
    Bounded,
    /// Theorem R6a: the search.
    Search,
}

pub(crate) fn run(
    inputs: &[PathBuf],
    max_states: Option<usize>,
    memory: Option<MemorySize>,
    bounds: &BoundsArgs,
    transfer: bool,
    local: Local,
    print_elaborated: bool,
) -> Result<()> {
    let Project {
        program,
        model,
        diags,
        manifest,
        ..
    } = load_project(inputs, None)?;
    if !loaded(&program, &diags) {
        println!("FAIL: the model did not load, so nothing was checked");
        std::process::exit(1);
    }
    let Some(decl) = &model.refines else {
        bail!(
            "the model has no `refines(...)` or `overlays(...)` block, so it names no model to refine"
        );
    };
    let high_path = high_path(&program, decl.site.as_ref(), &decl.path);
    let at = decl
        .site
        .as_ref()
        .and_then(|s| format_location(&program, s));
    if !high_path.exists() {
        fail_with(
            &[Problem {
                name: "RefinesModel",
                message: format!(
                    "the refined model `{}` does not exist ({})",
                    decl.path,
                    high_path.display()
                ),
                site: decl.site.clone(),
            }],
            &program,
        );
    }
    let high = load_project(std::slice::from_ref(&high_path), None)?;
    if !loaded(&high.program, &high.diags) {
        let message = format!("the refined model {} did not load", high_path.display());
        println!(
            "FAIL: {message}{}",
            at.map_or(String::new(), |a| format!(" (refines at {a})"))
        );
        std::process::exit(1);
    }
    let bounds = bounds.bounds(&model, manifest.as_ref())?;
    if print_elaborated {
        let Some(written) = written_mapping(&model, decl, &high.model, &bounds) else {
            bail!(
                "the model has a `refines(...)` block, not an `overlays(...)` block: it is the whole lower model already, and there is nothing to elaborate"
            );
        };
        match print_plain(&program, &written) {
            Ok(text) => print!("{text}"),
            Err(why) => bail!("cannot print the elaborated model: {why}"),
        }
        return Ok(());
    }
    let int_top = bounds.int_max;
    let default = Caps::for_instances(bounds.most().get().into());
    enforce(memory, manifest.as_ref(), Budgeted::Check);
    let caps = Caps::new(default.patterns, max_states.unwrap_or(default.states))
        .charged_to(MemoryPool::unlimited());
    let pair = Pair::build(&model, decl, &high.model, bounds.clone());
    let ints = match &pair {
        Ok(pair) => pair.ints().clone(),
        Err(_) => rdra_ish_core::lifecycle::Ints::up_to(bounds.int_max),
    };
    let line = BoundsLine {
        ints: ints.clone(),
        bounds: bounds.clone(),
        caps: Some(caps),
        tla: false,
        scope: None,
    };
    eprintln!("refines: {}", high_path.display());
    let n = bounds.instances.get();
    let cap = match caps.states {
        usize::MAX => "no state cap".to_string(),
        states => format!("{states} states"),
    };
    eprintln!(
        "bounds: {n} instance{} per entity{}, Int {ints}, for both models; {cap}",
        if n == 1 { "" } else { "s" },
        bounds.per_entity_note(),
    );
    let pair = match pair {
        Ok(pair) => pair,
        Err(problems) => fail_with(&problems, &program),
    };
    let out = pair.check(caps);
    let mut tally = FindingTally::default();
    // The invariant (Theorem R6), by z3 for any number of rows, or at these bounds.
    let mut z3_binary = None;
    let by_invariant = match pair.has_invariant() {
        false => None,
        true => {
            let (how, errors, binary) =
                check_invariant(&pair, &decl.invariant, &local, &out, int_top)?;
            tally.errors += errors;
            z3_binary = binary;
            how
        }
    };
    let search_ok = out.refines();
    for f in &out.failures {
        tally.errors += 1;
        eprintln!("{}", failure_text(&program, &model, f));
    }
    if !out.complete {
        match by_invariant {
            // The invariant decides without the search.
            Some(_) => eprintln!(
                "note: the search of this model stopped after {} states ({}), so it held the invariant's verdict to those states only",
                out.states,
                out.stopped.as_deref().unwrap_or("a cap")
            ),
            None => {
                tally.errors += 1;
                eprintln!(
                    "error[RefinesUndecided]: the search of this model stopped after {} states ({}), so the steps past them were not checked; raise --max-states",
                    out.states,
                    out.stopped.as_deref().unwrap_or("a cap")
                );
            }
        }
    }
    eprintln!("{}", summary(&out));
    let refines = by_invariant.is_some() && out.failures.is_empty() || search_ok;
    let established = match by_invariant {
        Some(how) if out.failures.is_empty() => Some(how),
        _ if search_ok => Some(Established::Search),
        _ => None,
    };
    match established {
        Some(Established::AnyRows) => println!(
            "refinement: established by the invariant (R6), with z3, for any number of rows at Int 0..{int_top}"
        ),
        Some(Established::Bounded) => println!(
            "refinement: established by the invariant (R6) on its states at these bounds, without a search and without z3"
        ),
        Some(Established::Search) => println!(
            "refinement: established by the search (R6a) at these bounds{}",
            match pair.has_invariant() {
                true => "; the invariant does not establish it (see above)",
                false => "",
            }
        ),
        None => {}
    }
    if !refines {
        if transfer {
            eprintln!("transfer: none, since the refinement does not hold at these bounds");
        }
        println!("{}", line.fail(tally.errors, tally.warnings));
        std::process::exit(1);
    }
    // An overlay is not vacuous (D5): each commit step runs, and no reached state of `L` stops
    // where its image can move. A refinement of a model that never moves is empty.
    let vacuous = decl.layer.is_some() && (!out.never_runs.is_empty() || out.stuck.is_some());
    if decl.layer.is_some() {
        for name in &out.never_runs {
            tally.errors += 1;
            eprintln!(
                "error[RefinesNeverRuns]: no step of {name} is reachable in this model at these bounds, so `refines` holds of it vacuously and its use case of the refined model is never taken; a guard of the overlay may be too strong, or the steps before it cannot run"
            );
        }
        if let Some(stuck) = &out.stuck {
            tally.errors += 1;
            let mut text = format!(
                "error[RefinesStuck]: this model reaches a state no step leaves, where the refined model can move ({}): the overlay leaves the use case it implements unable to run\n  image: {}",
                stuck.high.join(", "),
                stuck.image
            );
            text.push_str(&trace_block(
                &program,
                &model,
                ("trace of this model to the state", "trace"),
                &stuck.trace,
                "",
            ));
            eprintln!("{text}");
        }
    }
    // The variant and the side conditions of the liveness transfer. A variant that does not
    // fall is an error of the block; the side conditions only limit the transfer.
    if let Some(side) = &out.live {
        for f in &side.variant_failures {
            tally.errors += 1;
            eprintln!("{}", failure_text(&program, &model, f));
        }
        eprintln!("{}", variant_summary(side, &decl.variant));
        if let Some(f) = &side.still {
            eprintln!("{}", failure_text(&program, &model, f));
        }
        if let (None, Some(stuck)) = (&decl.layer, &out.stuck) {
            let mut text = format!(
                "note: this model can stop where the refined model can move ({}), so a liveness property transfers only to the behaviours of this model that never stop (R14′, not R15′)\n  image: {}",
                stuck.high.join(", "),
                stuck.image
            );
            text.push_str(&trace_block(
                &program,
                &model,
                ("trace of this model to the state", "trace"),
                &stuck.trace,
                "",
            ));
            eprintln!("{text}");
        }
    }
    if transfer && vacuous {
        eprintln!("transfer: none, since the refinement holds of an overlay that does not run (see above)");
    } else if transfer {
        let t = pair.transfer(&out, refines, caps);
        // For any number of rows: the refined model's rules z3 proves, with the refinement by
        // the invariant for any number of rows (R2 at every slot count).
        let any_rows = match (established, &z3_binary) {
            (Some(Established::AnyRows), Some(binary)) => any_rows(&pair, &t, binary)?,
            _ => Vec::new(),
        };
        report_transfer(&t, &any_rows, int_top, &high.program, &high.model);
    }
    if tally.errors > 0 {
        println!("{}", line.fail(tally.errors, tally.warnings));
        std::process::exit(1);
    }
    println!("{}", line.ok());
    Ok(())
}

/// The refinement by the invariant: by z3 when it is found and `--bounded` is not given, else at
/// these bounds. Prints what it found; returns how it established the refinement (`None` when
/// it did not), the errors, and the z3 it ran.
fn check_invariant(
    pair: &Pair,
    terms: &[rdra_ish_core::model::VariantTerm],
    local: &Local,
    out: &Outcome,
    int_top: u8,
) -> Result<(Option<Established>, usize, Option<PathBuf>)> {
    let conds: Vec<&str> = terms.iter().map(|t| t.text.as_str()).collect();
    let z3 = match local.bounded {
        true => None,
        false => crate::prove::find_z3(local.z3.clone()).ok(),
    };
    let Some(binary) = z3 else {
        let why = match local.bounded {
            true => "--bounded",
            false => "z3 not found",
        };
        eprintln!(
            "invariant ({why}): {}; checked on its states at these bounds only, enumerated without a search (R6 at these bounds); with z3 it is proved for any number of rows",
            conds.join("; ")
        );
        let b = pair.check_bounded(BOUNDED_CAP);
        let errors = report_bounded(pair, &b);
        return Ok((b.refines().then_some(Established::Bounded), errors, None));
    };
    let version = Z3::version(&binary).unwrap_or_default();
    let mut solvers = (0..rdra_ish_core::jobs())
        .map(|_| Z3::start(&binary))
        .collect::<Result<Vec<_>, _>>()?;
    let r = pair
        .prove_local(&mut solvers, ProveOptions::default())
        .map_err(|e| anyhow::anyhow!("z3 failed: {e}"))?;
    let solver = match version.as_str() {
        "" => String::new(),
        v => format!(" ({v})"),
    };
    let rows = format!("for any number of rows at Int 0..{int_top}");
    eprintln!("invariant{solver}: {}; checked {rows}", conds.join("; "));
    let mut errors = 0;
    for rule in &r.proof.rules {
        let name = &pair.low.invariants()[rule.inv].name;
        match &rule.verdict {
            Verdict::Proved => eprintln!("invariant: inductive: {name}"),
            Verdict::Unproved(prove::Unproved::NotInductive(cti)) => {
                errors += 1;
                eprintln!(
                    "error[RefinesInvariant]: the invariant's condition `{name}` is not inductive: a step breaks it from a state where the invariant holds\n  step: {}{}",
                    cti.step,
                    cti.rows.iter().map(|r| format!("\n  {r}")).collect::<String>()
                );
            }
            Verdict::Unproved(prove::Unproved::Initial) => {
                errors += 1;
                eprintln!(
                    "error[RefinesInvariantInit]: an initial state of this model breaks the invariant's condition `{name}`"
                );
            }
            v => {
                errors += 1;
                eprintln!(
                    "error[RefinesInvariant]: the invariant's condition `{name}` is not proved: {}",
                    match v {
                        Verdict::OutOfScope(why) => format!("out of scope ({why})"),
                        _ => "z3 gave up".to_string(),
                    }
                );
            }
        }
    }
    for lemma in &r.proof.lemmas {
        eprintln!("invariant: lemma: {lemma}");
    }
    let mut parts = Vec::new();
    match &r.init {
        Obligation::Holds => parts.push("initial states: map to initial states".to_string()),
        o => {
            errors += 1;
            eprintln!(
                "error[RefinesLocalInit]: an initial state of this model may map to a state that is not initial in the refined model ({})",
                obligation_text(o)
            );
        }
    }
    let targets = pair.targets();
    let mut discharged = Vec::new();
    for (a, (o, t)) in r.actions.iter().zip(&targets).enumerate() {
        let name = &pair.low.actions()[a].name;
        let high = match (t, &pair.labels()[a]) {
            (Target::Discharged, _) => {
                discharged.push(name.as_str());
                continue;
            }
            (_, rdra_ish_core::lifecycle::refines::Label::Step { name, .. }) => Some(name.as_str()),
            _ => None,
        };
        match (o, high) {
            (Obligation::Holds, Some(b)) => parts.push(format!("{name} -> {b}: holds")),
            (Obligation::Holds, None) => parts.push(format!("{name}: stutter, holds")),
            (Obligation::Unchecked, _) => {}
            (Obligation::Fails(cti), Some(b)) => {
                errors += 1;
                eprintln!(
                    "error[RefinesLocalStep]: a step of {name} maps to {b}, but from a state of the invariant no step of {b} matches it: its guard does not imply {b}'s on the image, or its effect on the refined model's variables is not {b}'s (Definition P (a))\n  step: {}{}",
                    cti.step,
                    cti.rows.iter().map(|r| format!("\n  {r}")).collect::<String>()
                );
            }
            (Obligation::Fails(cti), None) => {
                errors += 1;
                eprintln!(
                    "error[RefinesLocalStutter]: a step of {name} is a stutter, but from a state of the invariant it changes the image (Definition P (b))\n  step: {}{}",
                    cti.step,
                    cti.rows.iter().map(|r| format!("\n  {r}")).collect::<String>()
                );
            }
            (o, _) => {
                errors += 1;
                eprintln!(
                    "error[RefinesLocalStep]: the step of {name} is not shown to map ({})",
                    obligation_text(o)
                );
            }
        }
    }
    if !discharged.is_empty() {
        parts.push(format!(
            "{}: stutters discharged by their write sets (Lemma P2)",
            discharged.join(", ")
        ));
    }
    if !r.inductive() {
        parts
            .push("the steps were not checked, since the invariant is not proved inductive".into());
    }
    eprintln!(
        "invariant: Definition P under the invariant: {}",
        parts.join("; ")
    );
    let v = &r.validated;
    for fault in &r.faults {
        errors += 1;
        eprintln!(
            "fault: a check of the refinement by the invariant failed, so it is not claimed (a tool bug): {fault}"
        );
    }
    // The search's verdict is held to the invariant's: where z3 says it refines, every
    // complete search must agree.
    let proved = r.refines(&targets);
    if proved && out.complete && !out.failures.is_empty() {
        errors += 1;
        eprintln!(
            "fault: the invariant establishes the refinement for any number of rows, but the search of this model finds a step that fails it at these bounds (a tool bug)"
        );
    }
    eprintln!(
        "invariant: the lifted conditions held to {} native moves of this model at these bounds, from the {} states its search reaches{} and {}{}",
        v.moves,
        v.states,
        if v.complete { "" } else { " (capped)" },
        match v.kept_states {
            Some(n) => format!("the {n} states where the invariant and its lemmas hold, reached or not"),
            None => "not from the states the search does not reach (too many to read)".to_string(),
        },
        match v.missed {
            0 => String::new(),
            n => format!("; {n} matched steps the lifted match misses"),
        }
    );
    let ok = proved && errors == 0;
    Ok((ok.then_some(Established::AnyRows), errors, Some(binary)))
}

fn obligation_text(o: &Obligation) -> String {
    match o {
        Obligation::Holds => "holds".into(),
        Obligation::Fails(cti) => format!("{} {}", cti.step, cti.rows.join("; ")),
        Obligation::Unknown => "z3 gave up".into(),
        Obligation::OutOfScope(why) => format!("out of scope: {why}"),
        Obligation::Unchecked => "not checked".into(),
    }
}

/// Prints what the bounded check by the invariant found; the errors.
fn report_bounded(pair: &Pair, b: &Bounded) -> usize {
    let mut errors = 0;
    if !b.complete {
        eprintln!(
            "error[RefinesUndecided]: the invariant's states at these bounds lie among {} states, past the {BOUNDED_CAP} the bounded check reads; install z3 to prove it for any number of rows",
            b.universe
        );
        errors += 1;
    }
    if !b.init {
        errors += 1;
        eprintln!(
            "error[RefinesInit]: an initial state of this model maps to a state that is not initial in the refined model"
        );
    }
    for f in &b.failures {
        errors += 1;
        let head = match &f.kind {
            LocalKind::InitOutside => format!(
                "error[RefinesInvariantInit]: an initial state of this model is outside the invariant\n  state: {}",
                f.state
            ),
            LocalKind::Leaves => format!(
                "error[RefinesInvariant]: the invariant is not inductive: a step of {} leaves it\n  from: {}\n  to:   {}",
                f.action, f.state, f.next
            ),
            LocalKind::Step { high } => format!(
                "error[RefinesLocalStep]: a step of {} from a state of the invariant maps to {high}, but no step of {high} in the refined model matches it (Definition P (a))\n  from: {}\n  to:   {}",
                f.action, f.state, f.next
            ),
            LocalKind::Stutter => format!(
                "error[RefinesLocalStutter]: a step of {} is a stutter, but from a state of the invariant it changes the image (Definition P (b))\n  from: {}\n  to:   {}",
                f.action, f.state, f.next
            ),
        };
        eprintln!("{head}");
    }
    eprintln!(
        "invariant: {} of the {} states at these bounds meet it, moves from them read: {}{}",
        b.states,
        b.universe,
        b.moves,
        match pair.discharged().is_empty() {
            true => String::new(),
            false => format!(
                "; {} discharged by the write set (Lemma P2)",
                pair.discharged().join(", ")
            ),
        }
    );
    errors
}

/// The refined model's state rules z3 proves for any number of rows, by name; each one the
/// refined model's search does not break. A rule that search left undecided, at a cap, is no
/// violation, so it is not passed to `prove` as refuted.
fn any_rows(pair: &Pair, t: &Transfer, binary: &Path) -> Result<Vec<String>> {
    let h = &pair.high;
    let rules: Vec<usize> = (0..h.invariants().len()).collect();
    let refuted = (h.invariants().iter().enumerate())
        .filter(|(_, inv)| {
            t.checks
                .iter()
                .any(|c| c.name == inv.name && matches!(c.verdict, HighVerdict::Broken(_)))
        })
        .map(|(i, _)| i)
        .collect();
    let mut solvers = (0..rdra_ish_core::jobs())
        .map(|_| Z3::start(binary))
        .collect::<Result<Vec<_>, _>>()?;
    let proof = prove::prove(
        h,
        pair.high_twin(),
        &rules,
        &refuted,
        &mut solvers,
        ProveOptions::default(),
    )
    .map_err(|e| anyhow::anyhow!("z3 failed: {e}"))?;
    Ok((proof.rules.iter())
        .filter(|r| matches!(r.verdict, Verdict::Proved))
        .map(|r| h.invariants()[r.inv].name.clone())
        .collect())
}

/// `variant: ...`: what the variant's check read, and whether it held.
fn variant_summary(
    side: &rdra_ish_core::lifecycle::refines::LiveSide,
    terms: &[rdra_ish_core::model::VariantTerm],
) -> String {
    let what: Vec<&str> = terms.iter().map(|t| t.text.as_str()).collect();
    let (lo, hi) = side.range;
    let steps = match side.stutter_steps {
        1 => "1 stutter step that changes the state".to_string(),
        n => format!("{n} stutter steps that change the state"),
    };
    match side.variant_ok() {
        true => format!(
            "variant: the number of rows that meet {} ({lo} to {hi} on the reached states) falls on each of the {steps} (P3)",
            what.join(" plus those that meet ")
        ),
        false => format!(
            "variant: the number of rows that meet {} does not fall on every one of the {steps}, so no liveness property transfers",
            what.join(" plus those that meet ")
        ),
    }
}

/// What the refined model's own verdicts say of this model, now that it refines it
/// (docs/theory/refinement.md, "What transfers and what does not"): one stdout line per check
/// of the refined model, `transferred: <name>` or `not transferred: <name>`, and on stderr the
/// counterexample of each check the refined model breaks.
fn report_transfer(
    t: &Transfer,
    any_rows: &[String],
    int_top: u8,
    program: &ResolvedProgram,
    model: &SemanticModel,
) {
    let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    match t.complete {
        true => eprintln!(
            "transfer: the refined model's state rules, `after` assertions and temporal properties, decided by its own search ({}) at the bounds above, the liveness properties under WF_vars(Next) alone, read on this model through the mapping; what holds there holds here at these bounds (R2, R3, R3a, R4a, R14′ and R15′ of docs/theory/refinement.md)",
            plural(t.states, "state")
        ),
        false => eprintln!(
            "transfer: the search of the refined model stopped after {}, so a check it did not find broken is undecided there and transfers nothing at these bounds; raise --max-states",
            plural(t.states, "state")
        ),
    }
    for c in &t.checks {
        let what = match &c.after {
            None if any_rows.contains(&c.name) => format!(
                "holds on every reachable state of this model, read through the mapping, for any number of rows at Int 0..{int_top} (R2 with the refinement by the invariant and the refined model's proof of it)"
            ),
            None => "holds on every reachable state of this model, read through the mapping (R2)"
                .to_string(),
            Some(on) if on.low.is_empty() => format!(
                "after {}: no use case of this model maps to {}, so it says nothing here (R3a)",
                on.use_case, on.use_case
            ),
            Some(on) => format!(
                "after {}: holds, read through the mapping, after every step of {} that changes the image (R3a)",
                on.use_case,
                on.low.join(", ")
            ),
        };
        match &c.verdict {
            HighVerdict::Holds => println!("transferred: {}: {what}", c.name),
            // z3's proof does not read the search: Corollary R2∞ transfers the rule though
            // the search stopped at a cap.
            HighVerdict::Undecided if c.after.is_none() && any_rows.contains(&c.name) => {
                println!("transferred: {}: {what}", c.name)
            }
            HighVerdict::Undecided => println!(
                "not transferred: {}: undecided on the refined model, whose search stopped at a cap",
                c.name
            ),
            HighVerdict::Broken(d) => {
                println!(
                    "not transferred: {}: the refined model breaks it, so nothing follows for this model; decide it here with `verify`",
                    c.name
                );
                if let Some(text) = render_violation(program, model, d, TraceSource::Bfs) {
                    eprintln!("in the refined model: {text}");
                }
            }
        }
    }
    for c in &t.props {
        let what = match c.kind {
            LtlKind::Always => {
                "holds on every reachable state of this model, read through the mapping (R2)"
            }
            LtlKind::Stable | LtlKind::Unchanged => {
                "holds of every step of this model, a stutter included, read through the mapping (R3)"
            }
            _ => "holds of every finite trace of this model, read through the mapping (R4a)",
        };
        match &c.verdict {
            HighVerdict::Holds => println!("transferred: {}: {what}", c.name),
            HighVerdict::Undecided => println!(
                "not transferred: {}: undecided on the refined model, whose search stopped at a cap",
                c.name
            ),
            HighVerdict::Broken(d) => {
                println!(
                    "not transferred: {}: the refined model breaks it, so nothing follows for this model; decide it here with `verify`",
                    c.name
                );
                if let Some(text) = render_violation(program, model, d, TraceSource::Bfs) {
                    eprintln!("in the refined model: {text}");
                }
            }
        }
    }
    for c in &t.live {
        let fair = match c.fair {
            true => ", which holds on the refined model without its `.fair(...)`",
            false => "",
        };
        match c.transfer {
            Ok(LiveForm::WfNext) => println!(
                "transferred: {}: holds of this model under WF_vars(Next), read through the mapping{fair} (R15′)",
                c.name
            ),
            Ok(LiveForm::Changing) => println!(
                "transferred: {}: holds, read through the mapping, on every behaviour of this model that never stops{fair}; this model can stop where the refined model moves, so not under WF_vars(Next) (R14′)",
                c.name
            ),
            Err(why) => {
                let why = match why {
                    LiveKept::NoVariant => "a liveness property transfers only under a variant: declare `.variant(...)` in the `refines` block (R14′, R15′)",
                    LiveKept::VariantFails => "the variant does not fall on every stutter step (error above), so the stutters may run forever",
                    LiveKept::Still => "a step of this model maps to a step of the refined model but leaves the image unchanged (note above), so the image of a behaviour may stand still where the refined model must move (R14′)",
                    LiveKept::Broken => "the refined model breaks it under WF_vars(Next), so nothing follows for this model",
                    LiveKept::NeedsFair => "the refined model breaks it without its `.fair(...)`, and a verdict under per-instance fairness transfers only with a correspondence between the two models' instances, which `refines` does not have (R13)",
                    LiveKept::Undecided => "undecided on the refined model, whose search stopped at a cap",
                    LiveKept::SearchStopped => "the search of this model stopped at a cap, so the variant and the side conditions were not read on all its states",
                };
                println!("not transferred: {}: {why}; decide it here with `verify`", c.name);
                let broken = matches!(c.transfer, Err(LiveKept::Broken | LiveKept::NeedsFair));
                if let (true, HighVerdict::Broken(d)) = (broken, &c.verdict) {
                    if let Some(text) = render_violation(program, model, d, TraceSource::Bfs) {
                        eprintln!("in the refined model: {text}");
                    }
                }
            }
        }
    }
    for (name, why) in &t.kept {
        let why = match why {
            Kept::CanReach => {
                "a `can_reach` goal does not transfer (refinement keeps every path, not some path)"
            }
        };
        println!("not transferred: {name}: {why}; decide it here with `verify`");
    }
}

/// Prints the diagnostics of a load; whether it had no error.
fn loaded(program: &ResolvedProgram, diags: &[rdra_ish_core::Diagnostic]) -> bool {
    for d in diags {
        eprint_diagnostic(program, d);
    }
    diags.iter().all(|d| d.is_warning)
}

/// The refined model's path: `path` relative to the directory of the file that declares it.
pub(crate) fn high_path(
    program: &ResolvedProgram,
    site: Option<&rdra_ish_core::location::LocatedSpan>,
    path: &str,
) -> PathBuf {
    let dir = site
        .and_then(|s| s.path(program))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_default();
    dir.join(path)
}

fn fail_with(problems: &[Problem], program: &ResolvedProgram) -> ! {
    for p in problems {
        let at = p.site.as_ref().and_then(|s| format_location(program, s));
        let at = at.map_or(String::new(), |a| format!("\n  at {a}"));
        eprintln!("error[{}]: {}{at}", p.name, p.message);
    }
    let n = problems.len();
    println!(
        "FAIL: {n} error{} in the refinement mapping, so nothing was checked",
        if n == 1 { "" } else { "s" }
    );
    std::process::exit(1);
}

/// One failure: what failed, the trace of this model to it, and its image in the refined
/// model (R4 of docs/theory/refinement.md).
fn failure_text(program: &ResolvedProgram, model: &SemanticModel, f: &Failure) -> String {
    let mut out = match &f.kind {
        FailureKind::Init => format!(
            "error[RefinesInit]: an initial state of this model maps to a state that is not initial in the refined model\n  image: {}",
            f.image
        ),
        FailureKind::Step { high } => format!(
            "error[RefinesStep]: a step of {} maps to {high}, but no step of {high} in the refined model goes from the image of its source to the image of its target",
            f.action
        ),
        FailureKind::Stutter => format!(
            "error[RefinesStutter]: a step of {} is a stutter, but it changes the image in the refined model",
            f.action
        ),
        FailureKind::Variant { before, after } => format!(
            "error[RefinesVariant]: a step of {} is a stutter, but the variant goes from {before} to {after} on it; it must fall on every stutter step that changes the state",
            f.action
        ),
        FailureKind::Still { high } => format!(
            "note: a step of {} maps to {high} and changes this model's state, but not the image in the refined model, so no liveness property transfers",
            f.action
        ),
    };
    if f.kind == FailureKind::Init {
        out.push_str("\n  the initial state of this model:");
        out.push_str(&changes(program, &f.trace.start));
        return out;
    }
    out.push_str(&trace_block(
        program,
        model,
        ("trace of this model", "trace"),
        &f.trace,
        "",
    ));
    match &f.through {
        Some((n, action)) => out.push_str(&format!(
            "\n  the trace before the step passes through step {n}, a failing step of {action}, so it has no image in the refined model; the image of the step's source: {}",
            f.image
        )),
        None => {
            let before = match f.image_trace.is_empty() {
                true => "an initial state".to_string(),
                false => f.image_trace.join(", "),
            };
            out.push_str(&format!(
                "\n  image in the refined model of the trace before the step: {before}, reaching {}",
                f.image
            ));
        }
    }
    match &f.kind {
        FailureKind::Step { high } => {
            out.push_str(&format!(
                "\n  image of the step, which should be a step of {high}:"
            ));
            out.push_str(&changes(program, &f.image_change));
            if f.offered.is_empty() {
                out.push_str(&format!("\n  {high} is not enabled there"));
            } else {
                out.push_str(&format!("\n  the steps of {high} from there:"));
                for c in &f.offered {
                    out.push_str(&changes(program, c));
                }
            }
        }
        FailureKind::Stutter => {
            out.push_str("\n  image of the step, which should change nothing:");
            out.push_str(&changes(program, &f.image_change));
        }
        FailureKind::Init | FailureKind::Variant { .. } | FailureKind::Still { .. } => {}
    }
    out
}

fn changes(program: &ResolvedProgram, cs: &[Change]) -> String {
    if cs.is_empty() {
        return "\n         nothing".into();
    }
    cs.iter()
        .map(|c| format!("\n{}", change_row(program, c).0))
        .collect()
}

/// What was checked: `checked: 1 initial state, 9 states and 12 steps; ...`.
fn summary(out: &Outcome) -> String {
    let plural = |n: u64, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    let mut text = format!(
        "checked: {}, {} and {} of this model; {} checked against the steps of the refined model, {} compared with the image",
        plural(out.initial as u64, "initial state"),
        plural(out.states as u64, "state"),
        plural(out.steps, "step"),
        plural(out.mapped, "mapped step"),
        plural(out.compared, "stutter step"),
    );
    if !out.discharged.is_empty() {
        text.push_str(&format!(
            "; {} of {} not compared: {} no mapped variable (Lemma P2)",
            match out.discharged_steps {
                1 => "the 1 stutter step".to_string(),
                n => format!("the {n} stutter steps"),
            },
            out.discharged.join(", "),
            if out.discharged_steps == 1 {
                "it writes"
            } else {
                "they write"
            },
        ));
    }
    text
}
