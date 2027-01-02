//! State diagnostics as `check` and the generator gates print them, and the one renderer of
//! counterexample traces.

use std::fmt;

use rdra_ish_core::lifecycle::{
    derive_states_built, label_prefix, ActionOrigin, Birth, Blocked, Bounds, BoundsLine, Caps,
    Change, CheckRun, GuardWhy, InvText, Loop, ModelRef, ParamRole, Rows, Scope, Severity, Site,
    StateDiag, StatesReport, Trace, TraceStep, TransitionSystem, MOST_STATES,
};
use rdra_ish_core::model::LinkKind;
use rdra_ish_core::{format_location, ResolvedProgram, SemanticModel};
use rdra_ish_emit::codegen::Reached;
use serde_json::{json, Value};

use crate::generator_cache::Entry;

/// A lifecycle finding as `check`, `states`, `verify`, and the generator gates print it:
/// `error[<name>]: <message>`, with `warning` or `info` for the other severities.
#[derive(Debug)]
pub(crate) struct Finding {
    pub(crate) severity: Severity,
    /// `StateDiag::name`.
    pub(crate) name: String,
    pub(crate) message: String,
    /// The finding is a `StateDiag::Deadlock`.
    pub(crate) is_deadlock: bool,
    pub(crate) site: Option<String>,
    pub(crate) steps: Option<Vec<Value>>,
    trace_start: Option<usize>,
}

impl Finding {
    /// `diag` reported under the entity ids `entities`.
    pub(crate) fn new(diag: &StateDiag, entities: &[&str], message: String) -> Self {
        Finding {
            severity: diag.severity(),
            name: diag.name(entities),
            message,
            is_deadlock: matches!(diag, StateDiag::Deadlock { .. }),
            site: None,
            steps: None,
            trace_start: None,
        }
    }

    /// An error read back from `exploration_cache`: its text, as the gates print it.
    pub(crate) fn stored_error(name: String, message: String, is_deadlock: bool) -> Self {
        Finding {
            severity: Severity::Error,
            name,
            message,
            is_deadlock,
            site: None,
            steps: None,
            trace_start: None,
        }
    }

    pub(crate) fn rendered(
        program: &ResolvedProgram,
        model: &SemanticModel,
        diag: &StateDiag,
        source: TraceSource<'_>,
        with_steps: bool,
    ) -> Option<Self> {
        let mut evidence = Evidence::default();
        let message = render_with_evidence(program, model, diag, source, &mut evidence)?;
        let steps = if with_steps && source != TraceSource::Tlc {
            diag.trace()
                .map(|trace| steps_to_json(program, model, trace))
        } else {
            None
        };
        Some(Self {
            site: evidence.site,
            steps,
            trace_start: evidence.trace_start,
            ..Self::new(diag, &[], message)
        })
    }

    pub(crate) fn message_and_trace(&self) -> (&str, &str) {
        self.message
            .split_at(self.trace_start.unwrap_or(self.message.len()))
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let word = match self.severity {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        };
        write!(f, "{word}[{}]: {}", self.name, self.message)
    }
}

/// What `check` prints of the lifecycle: the bounds and scope, the findings, and the
/// `not checked:` block when the scope or a cap left something out.
pub(crate) struct StateFindings {
    pub(crate) bounds: BoundsLine,
    pub(crate) findings: Vec<Finding>,
    pub(crate) not_checked: Option<String>,
    /// The states a run of the whole model reached, when it found no error.
    pub(crate) reached: Option<Reached>,
    /// Whether no cap and no limit stopped the run.
    complete: bool,
}

impl StateFindings {
    /// The bounds line without its label, as the generated code names it.
    pub(crate) fn bounds_text(&self) -> String {
        let line = self.bounds.to_string();
        line.strip_prefix("bounds: ").unwrap_or(&line).to_string()
    }

    /// Keeps the states of a model that passed whole, explored at `bounds` and `caps`, for the
    /// next run that generates code from it (`generator_cache`).
    pub(crate) fn keep(&self, program: &ResolvedProgram, bounds: Bounds, caps: Caps) {
        let Some(reached) = self.reached.as_ref().filter(|_| self.complete) else {
            return;
        };
        if let Some(entry) = Entry::states(program, &CheckRun { bounds, caps }) {
            entry.write_states(&self.bounds_text(), reached);
        }
    }
}

/// Every diagnostic of the lifecycle views for `scope`: those on an entity view first, then
/// each violated constraint or assert once with its counterexample and each unwitnessed
/// state once, then those that name no entity. With its bounds line and what it did not
/// check.
pub(crate) fn state_findings(
    program: &ResolvedProgram,
    model: &SemanticModel,
    scope: &Scope,
    bounds: Bounds,
    caps: Caps,
) -> StateFindings {
    let (report, ts) = derive_states_built(model, scope, bounds, caps, Rows::Unread);
    findings_of(program, model, &report, &ts)
}

/// [`state_findings`] of an exploration already run.
pub(crate) fn findings_of(
    program: &ResolvedProgram,
    model: &SemanticModel,
    report: &StatesReport,
    ts: &TransitionSystem,
) -> StateFindings {
    let on_views = report.views.iter().flat_map(|result| {
        let diags = result.diagnostics.iter().filter(|d| !has_block(d));
        diags.map(move |diag| {
            Finding::new(
                diag,
                &[&result.entity_id],
                format!(
                    "state derivation for entity '{}': {}",
                    result.entity_id,
                    state_diag_message(diag)
                ),
            )
        })
    });
    let violations = report.diags.iter().filter_map(|d| {
        let mut text = render_violation(program, model, &d.diag, TraceSource::Bfs)?;
        if ts.most_slots() == 1 {
            text.push_str(&one_instance_note(&d.diag, ts));
        }
        Some(Finding::new(&d.diag, &[], text))
    });
    let unattributed = report
        .unattributed()
        .filter(|d| !has_block(d))
        .map(|diag| Finding::new(diag, &[], state_diag_message(diag)));
    let outside = report
        .outside_views(model)
        .filter(|(_, diag)| !has_block(diag))
        .map(|(ids, diag)| {
            Finding::new(
                diag,
                &ids,
                format!(
                    "state derivation for entity '{}': {}",
                    ids.join("', '"),
                    state_diag_message(diag)
                ),
            )
        });
    let findings: Vec<Finding> = on_views
        .chain(outside)
        .chain(violations)
        .chain(unattributed)
        .collect();
    let not_checked = report.not_checked(ts, model);
    let passed = findings.iter().all(|f| f.severity != Severity::Error);
    StateFindings {
        bounds: report.bounds_line(model),
        findings,
        not_checked: (!not_checked.is_empty()).then(|| not_checked.to_string()),
        reached: (passed && report.scope.is_whole()).then(|| Reached::of(report)),
        complete: report.complete(),
    }
}

/// The last row of a deadlock error at one instance per entity when a way out needs an
/// instance of an entity some use case creates, which one slot may never leave for it: a
/// second instance can, so the deadlock may be the bound's, not the model's. Empty otherwise.
fn one_instance_note(diag: &StateDiag, ts: &TransitionSystem) -> String {
    let StateDiag::Deadlock { exits, .. } = diag else {
        return String::new();
    };
    if diag.severity() != Severity::Error {
        return String::new();
    }
    let created = |entity: &str| {
        ts.entities()
            .iter()
            .any(|e| e.id == entity && e.birth == Birth::Created)
    };
    let mut short: Vec<&str> = Vec::new();
    for x in exits {
        let needs = match &x.why {
            Blocked::NoInstance(needs) | Blocked::Apart(needs) => needs,
            _ => continue,
        };
        for need in needs.iter().filter(|n| created(&n.entity)) {
            if !short.contains(&need.entity.as_str()) {
                short.push(&need.entity);
            }
        }
    }
    if short.is_empty() {
        return String::new();
    }
    format!(
        "\n  at one instance per entity, a way out needs a {} row the one slot never leaves for it; the deadlock may clear at --instance-count 2 (`rdra-ish verify` runs two)",
        short.join(" or ")
    )
}

/// `render_violation` prints it once, as a block with sites, instead of once per view.
fn has_block(diag: &StateDiag) -> bool {
    diag.trace().is_some()
        || matches!(
            diag,
            StateDiag::NoWitness { .. }
                | StateDiag::VacuousRule { .. }
                | StateDiag::HeldAtBound { .. }
                | StateDiag::NeverRuns { .. }
                | StateDiag::ArmNeverTaken { .. }
                | StateDiag::ValueNeverChosen { .. }
        )
}

/// `use case Refund`, or `transaction 2 of Pay (Pay_2)` for one group of a split use case.
fn action_label(model: &SemanticModel, action: &str, origin: &ActionOrigin) -> String {
    if let ActionOrigin::UseCase {
        uc, step: Some(n), ..
    } = origin
    {
        let id = &model.use_cases[*uc].id;
        return format!("transaction {n} of {id} ({action})");
    }
    format!("use case {action}")
}

/// A never-run action, its use case site, and only what blocks it: the instances no reachable
/// state has, or each guard that holds in no reachable state with its site.
fn render_never_runs(
    program: &ResolvedProgram,
    model: &SemanticModel,
    diag: &StateDiag,
) -> Option<String> {
    let StateDiag::NeverRuns {
        action,
        origin,
        site,
        why,
        unlinked,
        ..
    } = diag
    else {
        return None;
    };
    let reason = diag.to_string();
    let reason = reason.strip_prefix(action.as_str()).unwrap_or(&reason);
    let mut rows = vec![(
        format!("  declared: {}", action_label(model, action, origin)),
        location(program, site),
    )];
    rows.extend(blocked_rows(program, model, why, "  "));
    for (child, parent) in unlinked {
        rows.push((
            format!(
                "  note: it creates {child} without writing {parent}, so the {child} is unlinked and no {parent} is its parent for a guard to read; compare a {parent} column in a `holds` guard on the use case so the {child} links to the {parent} it reads, write {parent} in the use case (`updates`), or drop `.optional()` from the `relate`"
            ),
            None,
        ));
    }
    Some(format!(
        "{}{reason}{}",
        action_label(model, action, origin),
        aligned(rows)
    ))
}

/// What blocks an action, one row each: the instances it lacks, or the guards that never
/// hold with their sites. Nothing when each guard holds somewhere, only never together.
fn blocked_rows(
    program: &ResolvedProgram,
    model: &SemanticModel,
    why: &Blocked,
    indent: &str,
) -> Vec<(String, Option<String>)> {
    match why {
        Blocked::NoInstance(needs) | Blocked::Apart(needs) | Blocked::Crowded(needs) => needs
            .iter()
            .map(|need| {
                let entity = &need.entity;
                let text = match need.role {
                    ParamRole::New => {
                        let via = match &need.via_api {
                            Some(api) => format!(" (created via api '{api}')"),
                            None => String::new(),
                        };
                        format!(
                            "{indent}needs: a free {entity} slot within the instance bound{via}"
                        )
                    }
                    ParamRole::Existing | ParamRole::Parent { .. } => {
                        format!("{indent}needs: an existing {entity}")
                    }
                    ParamRole::Earlier { step } => format!(
                        "{indent}needs: the {entity} step {step} of this use case's run wrote"
                    ),
                    ParamRole::Triggered => {
                        format!("{indent}needs: an existing {entity} its event was raised on")
                    }
                };
                (text, None)
            })
            .collect(),
        Blocked::Guards(guards) => guards
            .iter()
            .map(|(why, site)| {
                (
                    format!("{indent}guard: {}", guard_text(model, *why, site)),
                    location(program, site),
                )
            })
            .collect(),
        Blocked::CrowdedBefore { action, needs } => {
            let mut rows = Vec::new();
            for need in needs {
                rows.push((format!("{indent}needs: another {}", need.entity), None));
            }
            let slots = blocked_rows(program, model, &Blocked::Crowded(needs.clone()), indent);
            rows.extend(
                (slots.into_iter()).map(|(text, at)| (format!("{text}, for {action}"), at)),
            );
            rows
        }
        Blocked::OutOfRange { int_max } => vec![(
            format!("{indent}needs: a number above {int_max}, the top of the Int bound"),
            None,
        )],
        Blocked::Together => Vec::new(),
    }
}

/// A deadlock, each way out of its state with what blocks it, and the path into it.
fn render_deadlock(
    program: &ResolvedProgram,
    model: &SemanticModel,
    diag: &StateDiag,
    evidence: &mut Evidence,
) -> Option<String> {
    let StateDiag::Deadlock {
        entity,
        value,
        exits,
        trace,
        ..
    } = diag
    else {
        return None;
    };
    let mut rows = Vec::new();
    for x in exits {
        let how = match &x.to {
            Some(to) => format!("{value} -> {to}"),
            None => format!("deletes the {entity}"),
        };
        rows.push((
            format!("  leaves {value}: {} ({how})", x.action),
            location(program, &x.site),
        ));
        rows.extend(blocked_rows(program, model, &x.why, "    "));
        if x.why == Blocked::Together {
            rows.push((
                "    its guards never hold together while stuck".to_string(),
                None,
            ));
        }
    }
    let mut out = format!("{diag}{}", aligned(rows));
    evidence.trace_start = Some(out.len() + 1);
    out.push_str(&trace_block(
        program,
        model,
        ("reached by", "path"),
        trace,
        "",
    ));
    Some(out)
}

/// A guard as the model states it: the `from` states of the use case's transitions on the
/// column, the condition, the relate, or the clock.
fn guard_text(model: &SemanticModel, why: GuardWhy, site: &Site) -> String {
    match (why, &site.fact) {
        (GuardWhy::TransitionFrom, ModelRef::Transition(i)) => {
            let st = &model.state_transitions[*i];
            let froms: Vec<&str> = model
                .state_transitions
                .iter()
                .filter(|t| {
                    t.usecase == st.usecase && t.entity == st.entity && t.column == st.column
                })
                .map(|t| t.from.as_str())
                .collect();
            let entity = &model.entities[st.entity].id;
            let uc = &model.use_cases[st.usecase].id;
            format!(
                "{entity}.{} is {} (transitions of {uc})",
                st.column,
                froms.join(" or ")
            )
        }
        (GuardWhy::Condition { cond, later }, _) => match later {
            Some(ek) => format!(
                "condition {}, read before the transaction that creates {} (GuardReadsLaterStep)",
                model.conditions[cond].id, model.entities[ek].id
            ),
            None => format!("condition {}", model.conditions[cond].id),
        },
        (GuardWhy::ArmCondition { .. }, ModelRef::Transition(i)) => {
            let st = &model.state_transitions[*i];
            let guarded: Vec<String> = model
                .state_transitions
                .iter()
                .filter(|t| {
                    t.usecase == st.usecase && t.entity == st.entity && t.column == st.column
                })
                .map(|t| match t.guard {
                    Some(ck) => format!("{} -> {} when {}", t.from, t.to, model.conditions[ck].id),
                    None => format!("{} -> {}", t.from, t.to),
                })
                .collect();
            format!(
                "an arm of {}.{} whose guard holds ({})",
                model.entities[st.entity].id,
                st.column,
                guarded.join(", ")
            )
        }
        (GuardWhy::ArmCondition { .. }, ModelRef::ColumnChoice(i)) => {
            let choice = &model.column_choices[*i];
            let values: Vec<String> = choice
                .values
                .iter()
                .map(|v| match v.guard {
                    Some(ck) => format!("{} when {}", v.value, model.conditions[ck].id),
                    None => v.value.clone(),
                })
                .collect();
            format!(
                "a value of {}.{} whose guard holds ({})",
                model.entities[choice.entity].id,
                choice.column,
                values.join(", ")
            )
        }
        (GuardWhy::ArmCondition { .. }, ModelRef::ColumnEffect(i)) => {
            let line = &model.column_effects[*i];
            let values: Vec<String> = model
                .column_effects
                .iter()
                .filter(|ce| {
                    (ce.origin, ce.entity, &ce.column) == (line.origin, line.entity, &line.column)
                })
                .filter_map(|ce| {
                    let value = ce.value.text(model, ce.entity, &ce.column);
                    Some(format!("{value} when {}", model.conditions[ce.guard?].id))
                })
                .collect();
            format!(
                "a value of {}.{} whose guard holds ({})",
                model.entities[line.entity].id,
                line.column,
                values.join(", ")
            )
        }
        (GuardWhy::ArmCondition { cond }, _) => {
            format!(
                "condition {} on a transitions arm",
                model.conditions[cond].id
            )
        }
        (GuardWhy::Owner, _) => "the bound instances belong to each other (relate)".to_string(),
        (GuardWhy::Link, ModelRef::Link(i)) => match model.links[*i].kind {
            LinkKind::Links => "the child is not linked to a parent yet (links)".to_string(),
            LinkKind::Relinks => "the child is linked to a parent (relinks)".to_string(),
            LinkKind::Unlinks => {
                "the child is linked to a parent, the bound one when the step writes it (unlinks)"
                    .to_string()
            }
        },
        (GuardWhy::Link, _) => "the child is linked as the link form needs".to_string(),
        (GuardWhy::Copy, _) => "the column takes the value it copies (sets)".to_string(),
        (GuardWhy::Range, _) => "the column stays in its @range".to_string(),
        (GuardWhy::Sum { minus: true }, _) => {
            "the column stays at 0 or more after the subtraction (sets)".to_string()
        }
        (GuardWhy::Sum { minus: false }, _) => {
            "the column has room for the sum in the Int range (sets)".to_string()
        }
        (GuardWhy::Clock, _) => "now has room to tick".to_string(),
        (GuardWhy::Room, _) => {
            "the column has room for the addition in the Int range (sets)".to_string()
        }
        (GuardWhy::Floor, _) => {
            "the column stays at 0 or more after the subtraction (sets)".to_string()
        }
        (GuardWhy::TransitionFrom, _) => {
            "the column is in a from state of its transitions".to_string()
        }
        (GuardWhy::Run { step: 0 }, ModelRef::UseCase(uc)) => format!(
            "the bound rows are in no run of {} (a run is its steps in order)",
            model.use_cases[*uc].id
        ),
        (GuardWhy::Run { step }, ModelRef::UseCase(uc)) => format!(
            "step {step} of {} ran on the bound rows and step {} has not",
            model.use_cases[*uc].id,
            step + 1
        ),
        (GuardWhy::Run { .. }, _) => "the bound rows are at this step of the run".to_string(),
        (GuardWhy::AsCreated, _) => "the parent is as the call created it (many)".to_string(),
        (GuardWhy::RowsDiffer, _) => {
            "no row of the same parent has the key of the row the call adds (many)".to_string()
        }
        (GuardWhy::RolesDiffer, _) => "the rows of the two roles are not one (role)".to_string(),
        (GuardWhy::Raised { event }, _) => format!(
            "event {} was raised on the bound row (triggers)",
            model.events[event].id
        ),
        (GuardWhy::Restrict { fk }, _) => {
            let fk = model.foreign_key(fk);
            let (child, parent) = (&model.entities[fk.child].id, &model.entities[fk.parent].id);
            let action = fk
                .on_delete
                .map_or("unset, the SQL default", |a| a.as_str());
            format!(
                "no {child} names the deleted {parent} through '{}' (.on_delete: {action}, so the database rejects the delete); delete the {child} rows first",
                fk.role_or(parent)
            )
        }
    }
}

pub(crate) fn location(program: &ResolvedProgram, site: &Site) -> Option<String> {
    format_location(program, site.span.as_ref()?)
}

/// The instances per entity a counterexample was found at, as `verify` prints them (claim A25
/// of docs/theory/claims.md): `n` when every entity has `n` slots, else each entity's own
/// count, `Loan=4 Member=3`, in the system's entity order. `--instances E=k` keeps the counts
/// apart, and one maximum would name slots some entity does not have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Instances(Vec<(String, usize)>);

impl Instances {
    /// The slots of each entity of `ts`.
    pub(crate) fn of(ts: &TransitionSystem) -> Self {
        Instances(
            (ts.entity_ids())
                .map(|e| (ts.entity(e).id.clone(), ts.slots(e)))
                .collect(),
        )
    }

    /// `entity` at `n` instances or more: a counterexample that creates `n` of its rows.
    pub(crate) fn at_least(&mut self, entity: &str, n: usize) {
        match self.0.iter_mut().find(|(e, _)| e == entity) {
            Some((_, k)) => *k = (*k).max(n),
            None => self.0.push((entity.to_string(), n)),
        }
    }

    /// The largest count, 1 without entities.
    pub(crate) fn most(&self) -> usize {
        self.0.iter().map(|(_, n)| *n).max().unwrap_or(1)
    }

    /// `"<counts> instance"`, or `"instances"` unless every count is 1.
    pub(crate) fn noun(&self) -> String {
        match self.most() {
            1 => format!("{self} instance"),
            _ => format!("{self} instances"),
        }
    }
}

impl fmt::Display for Instances {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut counts = self.0.iter().map(|(_, n)| *n);
        let first = counts.next().unwrap_or(1);
        if counts.all(|n| n == first) {
            return write!(f, "{first}");
        }
        let each: Vec<String> = (self.0.iter()).map(|(e, n)| format!("{e}={n}")).collect();
        write!(f, "{}", each.join(" "))
    }
}

/// The engine that found a counterexample; only the trace header names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TraceSource<'a> {
    Bfs,
    Tlc,
    /// BFS at these instances, more than the run's (`verify --prove`'s escalation).
    BfsAt(&'a Instances),
}

#[derive(Default)]
struct Evidence {
    site: Option<String>,
    trace_start: Option<usize>,
}

/// A violation, the rule's site, and its counterexample: one step per line with its use case
/// site, and under it each changed value with the site of the effect that wrote it. An
/// unwitnessed state prints with the arms that would enter it, and a never-run action with
/// what blocks it. `None` for any other diagnostic.
pub(crate) fn render_violation(
    program: &ResolvedProgram,
    model: &SemanticModel,
    diag: &StateDiag,
    source: TraceSource<'_>,
) -> Option<String> {
    render_with_evidence(program, model, diag, source, &mut Evidence::default())
}

fn render_with_evidence(
    program: &ResolvedProgram,
    model: &SemanticModel,
    diag: &StateDiag,
    source: TraceSource<'_>,
    evidence: &mut Evidence,
) -> Option<String> {
    if let Some(text) = render_never_runs(program, model, diag) {
        return Some(text);
    }
    if let Some(text) = render_deadlock(program, model, diag, evidence) {
        return Some(text);
    }
    if let StateDiag::VacuousRule { site, .. } | StateDiag::HeldAtBound { site, .. } = diag {
        return Some(format!(
            "{diag}{}",
            aligned(vec![("  rule:".to_string(), location(program, site))])
        ));
    }
    if let StateDiag::ArmNeverTaken { site, .. } = diag {
        return Some(format!(
            "{diag}{}",
            aligned(vec![("  arm:".to_string(), location(program, site))])
        ));
    }
    if let StateDiag::ValueNeverChosen { site, .. } = diag {
        return Some(format!(
            "{diag}{}",
            aligned(vec![("  value:".to_string(), location(program, site))])
        ));
    }
    if let StateDiag::NoWitness {
        entity,
        column,
        value,
        into,
        ..
    } = diag
    {
        let mut rows: Vec<(String, Option<String>)> = into
            .iter()
            .map(|entry| {
                let how = match &entry.from {
                    Some(from) => format!("{from} -> {value}"),
                    None => "creates it".to_string(),
                };
                (
                    format!(
                        "  state model: {entity}.{column}, entered by {} ({how})",
                        entry.action
                    ),
                    location(program, &entry.site),
                )
            })
            .collect();
        if rows.is_empty() {
            rows.push((
                format!("  state model: {entity}.{column}; no use case enters {value}"),
                None,
            ));
        }
        return Some(format!("{diag}{}", aligned(rows)));
    }
    let (head, site, trace) = match diag {
        StateDiag::ConstraintViolated {
            name, site, trace, ..
        } => (
            format!("invariant {name} is violated: {}", state_diag_message(diag)),
            site,
            trace,
        ),
        StateDiag::AfterAssertViolated { site, trace, .. }
        | StateDiag::PropertyViolated { site, trace, .. }
        | StateDiag::GoalUnreachable { site, trace, .. } => (state_diag_message(diag), site, trace),
        _ => return None,
    };
    let mut out = head;
    evidence.site = location(program, site);
    if let Some(at) = &evidence.site {
        out.push_str(&format!("\n  rule: {at}"));
    }
    let from = match source {
        TraceSource::Bfs => String::new(),
        TraceSource::Tlc => ", from TLC".to_string(),
        TraceSource::BfsAt(n) => format!(", at {}", n.noun()),
    };
    evidence.trace_start = Some(out.len() + 1);
    out.push_str(&trace_block(
        program,
        model,
        ("counterexample", "counterexample"),
        trace,
        &from,
    ));
    match diag {
        StateDiag::PropertyViolated {
            lasso: Some(Loop::Stutter),
            ..
        } => out.push_str("\n    then nothing changes forever"),
        StateDiag::PropertyViolated {
            lasso: Some(Loop::Back { to }),
            ..
        } => out.push_str(&format!("\n    then loops back to step {to}")),
        StateDiag::GoalUnreachable {
            instance,
            confined,
            states,
            ..
        } => {
            let inst: Vec<String> = instance.iter().map(ToString::to_string).collect();
            let plural = if *states == 1 { "" } else { "s" };
            out.push_str(&format!(
                "\n  confined: from there {} stays within {states} reachable state{plural}, where its goal never holds:",
                inst.join(", ")
            ));
            for line in confined {
                out.push_str(&format!("\n    {line}"));
            }
        }
        _ => {}
    }
    Some(out)
}

/// `  <header> (N steps<from>):`, then the start and each step with its changes and sites.
/// `noun` names the trace in the note on a trace past the bound.
pub(crate) fn trace_block(
    program: &ResolvedProgram,
    model: &SemanticModel,
    (header, noun): (&str, &str),
    trace: &Trace,
    from: &str,
) -> String {
    let steps = trace.steps.len();
    let plural = if steps == 1 { "" } else { "s" };
    let mut out = format!("\n  {header} ({steps} step{plural}{from}):");
    let mut rows: Vec<(String, Option<String>)> = Vec::new();
    if !trace.start.is_empty() {
        rows.push(("    start".to_string(), None));
        rows.extend(trace.start.iter().map(|c| change_row(program, c)));
    }
    for (i, step) in trace.steps.iter().enumerate() {
        rows.push((
            format!("    {}. {}", i + 1, step_text(model, step)),
            location(program, &step.site),
        ));
        rows.extend(step.changes.iter().map(|c| change_row(program, c)));
    }
    out.push_str(&aligned(rows));
    for entity in &trace.over_bound {
        out.push_str(&format!(
            "\n  note: the {noun} creates more {entity} instances than the instance bound allows; this check's cone does not count {entity} slots, so the whole model may not reach it at this bound"
        ));
    }
    for (usecase, event) in &trace.free_triggers {
        out.push_str(&format!(
            "\n  note: the {noun} runs {usecase} without {event} having been raised; this check's cone does not hold the use case that raises it, so the whole model may not reach it"
        ));
    }
    out
}

/// One line per row, each row's site in a column after the longest text.
fn aligned(rows: Vec<(String, Option<String>)>) -> String {
    let width = rows
        .iter()
        .map(|(text, _)| text.chars().count())
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for (text, at) in rows {
        match at {
            Some(at) => {
                let pad = width - text.chars().count();
                out.push_str(&format!("\n{text}{}   {at}", " ".repeat(pad)));
            }
            None => out.push_str(&format!("\n{text}")),
        }
    }
    out
}

/// `Pay_1, transaction 1 of Pay [Payment#1]`.
fn step_text(model: &SemanticModel, step: &TraceStep) -> String {
    let mut text = step.action.clone();
    if let ActionOrigin::UseCase {
        uc, step: Some(n), ..
    } = &step.origin
    {
        let id = &model.use_cases[*uc].id;
        text.push_str(&format!(", transaction {n} of {id}"));
    }
    if !step.bound.is_empty() {
        let bound: Vec<String> = step.bound.iter().map(ToString::to_string).collect();
        text.push_str(&format!(" [{}]", bound.join(", ")));
    }
    text
}

// Match the witness steps in rdra_ish_emit::state_pattern::trace_to_json.
fn steps_to_json(program: &ResolvedProgram, model: &SemanticModel, trace: &Trace) -> Vec<Value> {
    trace
        .steps
        .iter()
        .map(|step| {
            let usecase = match &step.origin {
                ActionOrigin::UseCase { uc, .. } => Some(model.use_cases[*uc].id.as_str()),
                ActionOrigin::Clock => None,
            };
            let changes: Vec<_> = step
                .changes
                .iter()
                .map(|change| change_to_json(program, change))
                .collect();
            json!({
                "action": step.action,
                "usecase": usecase,
                "bound": step.bound.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "changes": changes,
                "site": location(program, &step.site),
            })
        })
        .collect()
}

fn change_to_json(program: &ResolvedProgram, change: &Change) -> Value {
    match change {
        Change::Create { at, values } => {
            let values: serde_json::Map<_, _> =
                values.iter().map(|(f, v)| (f.clone(), json!(v))).collect();
            json!({
                "kind": "create",
                "at": at.to_string(),
                "values": values,
            })
        }
        Change::Delete { at } => json!({
            "kind": "delete",
            "at": at.to_string(),
        }),
        Change::Set {
            at,
            field,
            from,
            to,
            cause,
        } => json!({
            "kind": "set",
            "at": at.to_string(),
            "field": field,
            "from": from,
            "to": to,
            "site": cause.as_ref().and_then(|site| location(program, site)),
        }),
        Change::Tick { from, to } => json!({
            "kind": "tick",
            "from": from,
            "to": to,
        }),
    }
}

pub(crate) fn change_row(program: &ResolvedProgram, change: &Change) -> (String, Option<String>) {
    let indent = "         ";
    match change {
        Change::Create { at, values } if values.is_empty() => (format!("{indent}+ {at}"), None),
        Change::Create { at, values } => {
            let values: Vec<String> = values.iter().map(|(f, v)| format!("{f}={v}")).collect();
            (format!("{indent}+ {at} ({})", values.join(", ")), None)
        }
        Change::Delete { at } => (format!("{indent}- {at}"), None),
        Change::Set {
            at,
            field,
            from,
            to,
            cause,
        } => (
            format!("{indent}{at}.{field}: {from} -> {to}"),
            cause.as_ref().and_then(|site| location(program, site)),
        ),
        Change::Tick { from, to } => (format!("{indent}now: {from} -> {to}"), None),
    }
}

/// Fail closed when `findings` has an error other than a deadlock: the state diagram colours
/// a deadlock.
pub(crate) fn reject_state_errors_except_deadlock(findings: &[Finding]) -> anyhow::Result<()> {
    let mut has_error = false;
    for finding in findings {
        if finding.severity == Severity::Error && !finding.is_deadlock {
            eprintln!("{finding}");
            has_error = true;
        }
    }
    if has_error {
        anyhow::bail!("model has state errors; refusing to emit artifacts");
    }
    Ok(())
}

/// An output that is written on lifecycle errors, though a checker of it meets them, gets
/// one note that counts them and ends in `why`, the reason the output is still worth
/// writing.
pub(crate) fn note_state_errors(findings: &[Finding], why: &str) {
    let errors = findings
        .iter()
        .filter(|finding| finding.severity == Severity::Error)
        .count();
    if errors > 0 {
        eprintln!("note: the lifecycle has {errors} error(s) (see `rdra-ish check`); {why}");
    }
}

/// The reason the TLA+ export writes on lifecycle errors, and where TLC checks the deadlocks
/// and missing witnesses.
pub(crate) const TLA_STATE_MODELS: &str = "the whole-model .cfg checks the rules only; the StateModel_* specs written beside it let TLC check the deadlocks and missing witnesses, but a deadlock pass there is no proof, and `rdra-ish verify` decides them";

/// A constraint violation in the wording `check` has always used for its kind.
fn violation_message(text: &InvText, p: &str) -> String {
    match text {
        InvText::Forbidden(c) => {
            format!("forbidden state is reachable: {c} witnessed by {p}")
        }
        InvText::Required(c) => {
            format!("required state is missing: {c} is not satisfied by {p}")
        }
        InvText::Exclusive(c) => {
            format!("exclusive state conditions co-occur: {c} witnessed by {p}")
        }
        InvText::Invariant { guards, requireds } => {
            format!("invariant violated: when {guards} then {requireds} is broken by {p}")
        }
        InvText::Check(c) => {
            format!("check constraint is false: {c} is broken by {p}")
        }
        InvText::CrossForbidden {
                entities,
                conditions,
} => format!(
            "multi-entity forbidden state is reachable across [{entities}]: {conditions} witnessed by {p}"
        ),
        InvText::CrossInvariant {
                entities,
                guards,
                requireds,
} => format!(
            "multi-entity invariant violated across [{entities}]: when {guards} then {requireds} is broken by {p}"
        ),
        InvText::Quantifier {
                anchor,
                related,
                constraint,
} => format!(
            "to-many quantifier constraint is violated from '{anchor}' to '{related}': {constraint} witnessed by {p}"
        ),
        InvText::Unique {
                child,
                parent,
                role,
} => format!(
            "1:1 key is shared: two '{child}' rows belong to one '{parent}' through '{role}', witnessed by {p}"
        ),
        InvText::UniqueSet { entity, columns, filter } => format!(
            "unique set is shared: two '{entity}' rows agree on ({columns}){filter}, witnessed by {p}; guard each use case that writes the set, such as with `.none({entity}...)` on the parent it binds"
        ),
        InvText::MinCard {
                child,
                parent,
                role,
} => format!(
            "minimum children unmet: a '{parent}' has no '{child}' through '{role}', witnessed by {p}"
        ),
        InvText::DanglingKey {
                child,
                parent,
                role,
} => format!(
            "dangling key: a '{child}' names a '{parent}' through '{role}' that is not present, witnessed by {p}; the '{child}' row names a parent that was never created or is gone"
        ),
        InvText::MaxCard {
            child,
            parent,
            role,
            most,
        } => format!(
            "maximum children exceeded: a '{parent}' has more than {most} '{child}' through '{role}', witnessed by {p}"
        ),
        InvText::Overflow {
                event,
                usecase,
                cap,
} => format!(
            "event overflow: a raise of {event} finds {cap} raises already pending for {usecase}, witnessed by {p}; raise `.counted({cap})` if {cap} is not the real capacity"
        ),
    }
}

pub(crate) fn state_diag_message(diag: &StateDiag) -> String {
    match diag {
        StateDiag::UnreachableEnumVariant { column, variant } => format!(
            "enum variant '{}.{}' is unreachable; add a create/default/transition/sets path or remove the variant",
            column, variant
        ),
        StateDiag::ConflictingEffects { usecase, column, .. } if column.ends_with("._exists") => {
            format!(
                "usecase '{usecase}' writes entity '{}' by two of `creates`, `updates` and `deletes`; both lines act on one row, which cannot be new and existing, or kept and deleted: keep one (a `sets` on a created row needs no `updates`), or split the use case to write two rows",
                column.trim_end_matches("._exists")
            )
        }
        StateDiag::ConflictingEffects { usecase, column, .. } => format!(
            "usecase '{}' assigns conflicting effects to column '{}'; a `sets` is not a choice: keep one value, or split the use case per value (for an Enum lifecycle column, several `transitions` arms from one state are a choice); a use case that deletes a row writes none of its columns, since the delete resets them to base: drop the write, or guard the delete with a condition (`applies_to`) instead of a `transitions` arm",
            usecase, column
        ),
        StateDiag::DoubleModeledEnum { column, .. } => format!(
            "enum column '{}' is driven by both transitions and sets; transitions are treated as the source of truth",
            column
        ),
        StateDiag::NoCreationPath => {
            "no creates path; state derivation is seeded from defaults only".to_string()
        }
        StateDiag::RowsCut { .. } => diag.to_string(),
        StateDiag::PatternCapReached { cap, bound } => format!(
            "pattern cap reached at {} while the theoretical state-space bound is {} (constraints on truncated set are not sound; raise --max-patterns or narrow --buc)",
            cap, bound
        ),
        StateDiag::StateCapReached { cap, .. } if *cap >= MOST_STATES => format!(
            "{diag}; --max-states cannot raise it: narrow with --instances, --entity or --buc"
        ),
        StateDiag::StateCapReached { .. } => format!(
            "{diag}; raise --max-states, or narrow with --entity or --buc"
        ),
        StateDiag::TimeBudgetReached { .. } => format!("{diag}; raise --temporal-budget"),
        StateDiag::MemoryCapReached { .. }
        | StateDiag::LiftFault { .. }
        | StateDiag::TraceFault { .. } => diag.to_string(),
        StateDiag::ConstraintViolated {
            text,
            label,
            pattern_desc,
            ..
        } => format!(
"{}{}",
label_prefix(label),
violation_message(text, pattern_desc)
),
        StateDiag::AfterAssertViolated {
            anchor,
            requireds,
            label,
            actual,
            ..
        } => format!(
            "{}temporal assertion violated after '{anchor}': expected {requireds}, but found {actual}",
            label_prefix(label)
        ),
        StateDiag::NoWitness { .. }
        | StateDiag::VacuousRule { .. }
        | StateDiag::HeldAtBound { .. }
        | StateDiag::NeverRuns { .. }
        | StateDiag::ArmNeverTaken { .. }
        | StateDiag::ValueNeverChosen { .. }
        | StateDiag::Deadlock { .. }
        | StateDiag::ContradictoryDrivenComparison { .. }
        | StateDiag::AssertOnInertUseCase { .. }
        | StateDiag::FairOnInertUseCase { .. }
        | StateDiag::IntLiteralOutOfBounds { .. }
        | StateDiag::UnbindableScope { .. }
        | StateDiag::UnbindableCondition { .. }
        | StateDiag::UnboundCopySource { .. }
        | StateDiag::OffsetOnCreatedRow { .. }
        | StateDiag::StartOutsideRange { .. }
        | StateDiag::RangeNotExplored { .. }
        | StateDiag::ClockTooShort { .. }
        | StateDiag::MovedDateOrderOnly { .. }
        | StateDiag::AmbiguousOwnerLink { .. }
        | StateDiag::UnwrittenConstrainedVar { .. }
        | StateDiag::PreExistingChildOfCreatedParent { .. }
        | StateDiag::IdentityStartSlots { .. }
        | StateDiag::DomainTooLarge { .. }
        | StateDiag::StateTooWide { .. }
        | StateDiag::CountAboveBound { .. }
        | StateDiag::MinCardOfPreExistingParent { .. }
        | StateDiag::MinCardNeedsCreate { .. }
        | StateDiag::UnsupportedComparison { .. }
        | StateDiag::NoSuchMark { .. }
        | StateDiag::DerivedColumnRead { .. }
        | StateDiag::PropertyViolated { .. }
        | StateDiag::UnjoinedGuardRead { .. }
        | StateDiag::UnjoinedWrite { .. }
        | StateDiag::UnsupportedMany { .. }
        | StateDiag::UnsupportedEach { .. }
        | StateDiag::UnsupportedRole { .. }
        | StateDiag::UnboundAfterRead { .. }
        | StateDiag::AmbiguousAfterRead { .. }
        | StateDiag::UnanchoredTrigger { .. }
        | StateDiag::UnjoinedTrigger { .. }
        | StateDiag::TriggerNeverRuns { .. }
        | StateDiag::UncountedTrigger { .. }
        | StateDiag::DeleteLeavesChildren { .. }
        | StateDiag::DeleteLeavesChildKeys { .. }
        | StateDiag::GuardReadsLaterStep { .. }
        | StateDiag::DrivenComparisonColumnWritten { .. }
        | StateDiag::DefaultOnVariationIgnored { .. }
        | StateDiag::GoalMetByDelete { .. }
        | StateDiag::GoalUnreachable { .. } => diag.to_string(),
    }
}

#[cfg(test)]
mod cap_tests {
    use super::state_diag_message;
    use rdra_ish_core::lifecycle::{CapGrowth, StateDiag, MOST_STATES};

    fn message(cap: usize) -> String {
        state_diag_message(&StateDiag::StateCapReached {
            cap,
            growth: CapGrowth::default(),
        })
    }

    /// A run stopped at the most states it numbers says so and does not offer `--max-states`,
    /// which cannot raise it (#699); a run stopped at a cap below that still offers it.
    #[test]
    fn a_state_cap_at_the_numbering_limit_offers_no_raise() {
        let at = message(MOST_STATES);
        assert!(at.contains("the most states one run numbers"), "{at}");
        assert!(at.contains("--max-states cannot raise it"), "{at}");
        assert!(at.contains("--instances"), "{at}");
        let below = message(10);
        assert!(below.contains("raise --max-states"), "{below}");
        assert!(!below.contains("the most states"), "{below}");
    }
}
