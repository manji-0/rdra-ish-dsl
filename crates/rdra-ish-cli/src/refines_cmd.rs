//! `rdra-ish refines`: the refinement check of a model and the model its `refines(...)` block
//! names (#683, docs/theory/refinement.md). The check itself is
//! `rdra_ish_core::lifecycle::refines`; this prints what it found.

use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use rdra_ish_core::lifecycle::refines::{
    Failure, FailureKind, HighVerdict, Kept, LiveForm, LiveKept, Outcome, Pair, Problem, Transfer,
};
use rdra_ish_core::lifecycle::{BoundsLine, Caps, Change, FindingTally, LtlKind};
use rdra_ish_core::memory::MemorySize;
use rdra_ish_core::{format_location, load_project, Project, ResolvedProgram, SemanticModel};

use crate::cli::BoundsArgs;
use crate::load::eprint_diagnostic;
use crate::memory::{charged, Budgeted};
use crate::state_findings::{change_row, render_violation, trace_block, TraceSource};

pub(crate) fn run(
    inputs: &[PathBuf],
    max_states: Option<usize>,
    memory: Option<MemorySize>,
    bounds: &BoundsArgs,
    transfer: bool,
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
        bail!("the model has no `refines(...)` block, so it names no model to refine");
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
    let default = Caps::for_instances(bounds.most().get().into());
    let caps = charged(
        Caps::new(default.patterns, max_states.unwrap_or(default.states)),
        memory,
        manifest.as_ref(),
        Budgeted::Check,
    );
    let line = BoundsLine {
        bounds: bounds.clone(),
        caps: Some(caps),
        tla: false,
        scope: None,
    };
    eprintln!("refines: {}", high_path.display());
    let n = bounds.instances.get();
    let cap = match (caps.states, caps.memory) {
        (usize::MAX, Some(pool)) => format!("no state cap, memory {}", pool.limit()),
        (usize::MAX, None) => "no state cap".to_string(),
        (states, _) => format!("{states} states"),
    };
    eprintln!(
        "bounds: {n} instance{} per entity{}, Int 0..{}, for both models; {cap}",
        if n == 1 { "" } else { "s" },
        bounds.per_entity_note(),
        bounds.int_max
    );
    let pair = match Pair::build(&model, decl, &high.model, bounds) {
        Ok(pair) => pair,
        Err(problems) => fail_with(&problems, &program),
    };
    let out = pair.check(caps);
    let mut tally = FindingTally::default();
    for f in &out.failures {
        tally.errors += 1;
        eprintln!("{}", failure_text(&program, &model, f));
    }
    if !out.complete {
        tally.errors += 1;
        eprintln!(
            "error[RefinesUndecided]: the search of this model stopped after {} states ({}), so the steps past them were not checked; raise --max-states or --memory",
            out.states,
            out.stopped.as_deref().unwrap_or("a cap")
        );
    }
    eprintln!("{}", summary(&out));
    if tally.errors > 0 {
        if transfer {
            eprintln!("transfer: none, since the refinement does not hold at these bounds");
        }
        println!("{}", line.fail(tally.errors, tally.warnings));
        std::process::exit(1);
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
        if let Some(stuck) = &side.stuck {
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
    if transfer {
        let t = pair.transfer(&out, caps);
        report_transfer(&t, &high.program, &high.model);
    }
    if tally.errors > 0 {
        println!("{}", line.fail(tally.errors, tally.warnings));
        std::process::exit(1);
    }
    println!("{}", line.ok());
    Ok(())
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
fn report_transfer(t: &Transfer, program: &ResolvedProgram, model: &SemanticModel) {
    let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    match t.complete {
        true => eprintln!(
            "transfer: the refined model's state rules, `after` assertions and temporal properties, decided by its own search ({}) at the bounds above, the liveness properties under WF_vars(Next) alone, read on this model through the mapping; what holds there holds here at these bounds (R2, R3, R3a, R4a, R14′ and R15′ of docs/theory/refinement.md)",
            plural(t.states, "state")
        ),
        false => eprintln!(
            "transfer: the search of the refined model stopped after {}, so a check it did not find broken is undecided there and transfers nothing; raise --max-states or --memory",
            plural(t.states, "state")
        ),
    }
    for c in &t.checks {
        let what = match &c.after {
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
fn high_path(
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
    let before = match f.image_trace.is_empty() {
        true => "an initial state".to_string(),
        false => f.image_trace.join(", "),
    };
    out.push_str(&format!(
        "\n  image in the refined model of the trace before the step: {before}, reaching {}",
        f.image
    ));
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
