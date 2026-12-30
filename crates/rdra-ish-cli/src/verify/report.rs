use super::bfs::STATE_MODEL_TLC_STATES;
use super::jobs::Job;
use super::json::VerifyJsonReport;
use super::native::{Native, Natives};
use crate::state_findings::{Finding, TraceSource};
use rdra_ish_core::lifecycle::{
    BoundsLine, Scope, Selection, Target, TransitionSystem, UncheckedKind, UncheckedReason,
    UncheckedSet,
};
use rdra_ish_core::{ResolvedProgram, SemanticModel};
use std::time::Duration;

/// A run line: `<module> [<checks>]: <verdict> (<states> states, <notes>)`, the same for
/// either engine.
pub(super) fn run_line(
    module: &str,
    checks: &[String],
    verdict: &str,
    states: Option<u128>,
    notes: &[String],
) -> String {
    let inside: Vec<String> = states
        .map(|n| format!("{n} states"))
        .into_iter()
        .chain(notes.iter().cloned())
        .collect();
    let inside = match inside.is_empty() {
        true => String::new(),
        false => format!(" ({})", inside.join(", ")),
    };
    format!("{module} [{}]: {verdict}{inside}", checks.join(", "))
}

/// The note of a cone whose choices were cut to value classes (`Caps::class_cut`): the count
/// beside it is the cut cone's.
pub(super) fn class_note(lumped: bool) -> Vec<String> {
    match lumped {
        true => vec!["after value classes".to_string()],
        false => Vec::new(),
    }
}

pub(super) fn print_plan(
    line: &BoundsLine,
    (model, ts): (&SemanticModel, &TransitionSystem),
    (scope, selection): (&Scope, &Selection),
    (cones, temporal, with_tlc): (usize, bool, bool),
    budget: Duration,
) {
    println!("{line}");
    if let Some(marks) = model.clock_marks() {
        println!("clock: {}", marks.text());
    }
    let checked = |pick: fn(&Target) -> bool| selection.targets.iter().filter(|t| pick(t)).count();
    println!(
        "cones: {cones} for {} invariant(s) and {} after-assert(s)",
        checked(|t| matches!(t, Target::Invariant(_))),
        checked(|t| matches!(t, Target::AfterAssert(_)))
    );
    let explored = ts
        .properties()
        .iter()
        .filter(|p| p.formula.kind().is_explored())
        .count();
    match (temporal, ts.properties().len() - explored, explored) {
        (_, 0, 0) => println!("temporal properties: none"),
        (true, n, m) => {
            if n > 0 {
                println!(
                    "temporal properties: {n}, each checked on its cone, and on the whole model only when the cone does not decide it (budget {} s)",
                    budget.as_secs()
                );
            }
            match (m, with_tlc) {
                (0, _) => {}
                (m, false) => println!(
                    "order and stability properties: {m}, each decided by BFS on its cone"
                ),
                (m, true) => println!(
                    "order and stability properties: {m}, each decided by BFS on its cone, and by TLC on the same cone"
                ),
            }
        }
        (false, n, m) => println!(
            "temporal properties: {}, not checked: a scoped run checks none",
            n + m
        ),
    }
    match (scope.is_whole(), ts.reach_properties().len()) {
        (_, 0) => {}
        (true, n) => println!(
            "can_reach properties: {n}, decided natively by BFS on each one's cone (TLC cannot check AG EF)"
        ),
        (false, n) => println!("can_reach properties: {n}, not checked: a scoped run checks none"),
    }
    if with_tlc {
        println!("tlc: runs the same cones beside the native checker (--with-tlc), and the state models of each entity cone up to {STATE_MODEL_TLC_STATES} states; a check the two decide differently fails the run");
    }
    // A verdict under `.fair(...)` holds only on the runs that do not starve those use cases.
    for p in ts.properties().iter().filter(|p| !p.fair.is_empty()) {
        let ucs: Vec<&str> = p
            .fair
            .iter()
            .map(|uk| model.use_cases[*uk].id.as_str())
            .collect();
        println!(
            "  {} assumes weak fairness per instance on {}",
            p.name,
            ucs.join(", ")
        );
    }
}

/// The declared unique sets and primary keys that give no rule: the ones whose rows are issued a
/// value on one line, the ones the caller gives on another, and the rest under a count, one line for each reason:
/// `  <reason>: @unique(email) of Member; @pk(id) of Member, Order`.
pub(super) fn print_unchecked(sets: &[UncheckedSet]) {
    let (issued, sets): (Vec<_>, Vec<_>) =
        (sets.iter()).partition(|s| s.reason == UncheckedReason::Issued);
    let (given, sets): (Vec<_>, Vec<_>) =
        (sets.into_iter()).partition(|s| s.reason == UncheckedReason::Given);
    for (told_apart, how) in [
        (issued, "issued by @generated, taken as unique"),
        (given, "given by the caller, refused when a row has it"),
    ] {
        if !told_apart.is_empty() {
            println!("{how}: {}", grouped(&told_apart));
        }
    }
    if sets.is_empty() {
        return;
    }
    let overlaps = (sets.iter())
        .filter(|s| s.kind == UncheckedKind::NoOverlap)
        .count();
    let mut counts = Vec::new();
    if sets.len() > overlaps {
        let keys = sets.len() - overlaps;
        counts.push(format!("{keys} unique set(s) and primary key(s)"));
    }
    if overlaps > 0 {
        counts.push(format!("{overlaps} no_overlap rule(s)"));
    }
    println!("left to the database: {}, not checked", counts.join(", "));
    for same_reason in sets.chunk_by(|a, b| a.reason == b.reason) {
        println!(
            "  {}: {}",
            same_reason[0].reason.text(),
            grouped(same_reason)
        );
    }
}

/// `@unique(email) of Member; @pk(id) of Member, Order`.
fn grouped(sets: &[&UncheckedSet]) -> String {
    let groups: Vec<String> = sets
        .chunk_by(|a, b| (a.kind, &a.columns, &a.filter) == (b.kind, &b.columns, &b.filter))
        .map(|g| {
            let entities: Vec<&str> = g.iter().map(|s| s.entity.as_str()).collect();
            let filter =
                (g[0].filter.as_ref()).map_or(String::new(), |filter| format!(" where {filter}"));
            format!(
                "{}({}){filter} of {}",
                g[0].kind.annotation(),
                g[0].columns.join(", "),
                entities.join(", ")
            )
        })
        .collect();
    groups.join("; ")
}

/// What the native checker decided of the `always`, `eventually`, and `leads_to` properties.
#[derive(Default)]
pub(super) struct Temporal {
    pub(super) violated: usize,
    /// Counterexamples that failed their own check: a tool bug.
    pub(super) faults: usize,
    /// Properties a cone run stopped at the state cap or the work budget left undecided.
    pub(super) capped: usize,
    /// The symbolic engine's work budget is a reason for one of `capped`.
    pub(super) over_work: bool,
}

/// Prints each property's cone line and then its whole-model line, renders each
/// counterexample, and reports each fault.
pub(super) fn report_properties(
    program: &ResolvedProgram,
    model: &SemanticModel,
    ts: &TransitionSystem,
    jobs: &[Job],
    natives: &Natives,
    whole_modules: &[String],
    mut json: Option<&mut VerifyJsonReport>,
) -> Temporal {
    let mut out = Temporal::default();
    let mut report = |module: &str, checks: &[String], native: &Native| {
        textln!(json.is_none(), "{}", native.line(module, checks));
        if let Some(diag) = &native.found {
            let finding = Finding::rendered(program, model, diag, TraceSource::Bfs, json.is_some())
                .expect("a property violation renders");
            eprintln!("{finding}");
            if let Some(json) = json.as_deref_mut() {
                json.violation(finding);
            }
            out.violated += 1;
        }
        if let Some(fault) = &native.fault {
            eprintln!("error[LassoFault]: {module} [{}]: {fault}; a tool bug, not a finding about the model", checks.join(", "));
            out.faults += 1;
        }
    };
    let (mut capped, mut over_work) = (0, false);
    for (job, native) in jobs.iter().zip(&natives.properties) {
        if let Some(native) = native {
            report(&job.module, &job.checks, native);
            capped += usize::from(native.cone_capped);
            over_work |= native.work.is_some();
        }
    }
    for (i, native) in &natives.wholes {
        let checks = [ts.properties()[*i].name.clone()];
        report(&whole_modules[*i], &checks, native);
    }
    out.capped = capped;
    out.over_work = over_work;
    out
}

/// The modules of a run that the print-time checks fault (`TlaBundle::faults`, C35 and C36
/// of docs/design/certificate-plan.md), by module, each fault as its module printed it. A
/// module printed twice (the whole-model module of a property, for `-o` and for TLC) is
/// listed once.
#[derive(Default)]
pub(super) struct PrintFaults(std::collections::BTreeMap<String, Vec<String>>);

impl PrintFaults {
    pub(super) fn add<'a>(&mut self, modules: impl IntoIterator<Item = (&'a str, &'a [String])>) {
        for (module, faults) in modules {
            if !faults.is_empty() {
                self.0.insert(module.to_string(), faults.to_vec());
            }
        }
    }

    /// One `error[TlaPrintFault]` line per module and clause, `<module> [<clause>]: <the
    /// first fault>`, with how many more the clause has; the module's comments list them all.
    pub(super) fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (module, faults) in &self.0 {
            // Each clause's faults in the order the checks found them, the clauses too.
            let mut clauses: Vec<(&str, Vec<&str>)> = Vec::new();
            for f in faults {
                let (clause, what) = f.split_once(": ").unwrap_or(("?", f));
                match clauses.iter_mut().find(|(c, _)| *c == clause) {
                    Some((_, whats)) => whats.push(what),
                    None => clauses.push((clause, vec![what])),
                }
            }
            for (clause, whats) in clauses {
                let more = match whats.len() {
                    1 => String::new(),
                    n => format!(" (and {} more)", n - 1),
                };
                out.push(format!(
                    "error[TlaPrintFault]: {module} [{clause}]: {}{more}; the module does not print the system, so TLC does not run it (a tool bug, not a finding about the model)",
                    whats[0]
                ));
            }
        }
        out
    }

    /// The modules with a fault.
    pub(super) fn modules(&self) -> usize {
        self.0.len()
    }
}

#[cfg(test)]
mod print_fault_tests {
    use super::PrintFaults;

    /// Each clause a module fails prints as a tool error that names the module, the clause
    /// and its first fault; a module listed twice counts once, and a module without a fault
    /// not at all.
    #[test]
    fn a_print_fault_names_its_module_and_clause() {
        let succ = vec![
            "Succ: cell 13 of Succ_Use is not class 12's moves".to_string(),
            "Succ: cell 14 of Succ_Use is not class 13's moves".to_string(),
            "Succ: cell 3 of Succ_Issue is not class 2's moves".to_string(),
        ];
        let two = vec![
            "Total: the name of the class var is missing or extra".to_string(),
            "Keys: two slots have the key `x[1]`".to_string(),
        ];
        let mut faults = PrintFaults::default();
        faults.add([
            ("StateModel_Order", succ.as_slice()),
            ("Cone_P", two.as_slice()),
            ("Cone_Q", &[][..]),
        ]);
        faults.add([("StateModel_Order", succ.as_slice())]);
        assert_eq!(faults.modules(), 2);
        let tail = "; the module does not print the system, so TLC does not run it (a tool bug, not a finding about the model)";
        assert_eq!(
            faults.lines(),
            vec![
                format!("error[TlaPrintFault]: Cone_P [Total]: the name of the class var is missing or extra{tail}"),
                format!("error[TlaPrintFault]: Cone_P [Keys]: two slots have the key `x[1]`{tail}"),
                format!("error[TlaPrintFault]: StateModel_Order [Succ]: cell 13 of Succ_Use is not class 12's moves (and 2 more){tail}"),
            ]
        );
    }
}
