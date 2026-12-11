use std::fmt::Write as _;

use rdra_ish_core::lifecycle::{
    AbstractValue, ActionBlocker, AxisKind, BoundsLine, ReachableScreenState, Scope,
    ScreenActionState, ScreenAxis, ScreenAxisSource, ScreenStateView, Site,
};
use rdra_ish_core::SemanticModel;
use serde_json::{json, Value};

use crate::state_pattern::{axis_domain, trace_to_json};
use crate::EmitError;

pub fn render_table(screens: &[ScreenStateView]) -> String {
    let mut out = String::new();
    for screen in screens {
        let _ = writeln!(
            out,
            "Screen: {} ({})",
            screen.screen_id, screen.screen_label
        );
        let axes: Vec<_> = screen
            .axes
            .iter()
            .map(|axis| format!("{}[{}]", axis.key, axis_domain(&axis.kind).join("|")))
            .collect();
        let _ = writeln!(
            out,
            "  axes: {}",
            if axes.is_empty() {
                "-".into()
            } else {
                axes.join(", ")
            }
        );
        out.push_str("  # | State | Initial | Terminal | Enabled | Blocked | Witness\n");
        out.push_str("  --|-------|---------|----------|---------|---------|--------\n");
        for state in &screen.states {
            let enabled: Vec<_> = state
                .actions
                .iter()
                .filter(|action| action.enabled)
                .map(enabled_summary)
                .collect();
            let blocked: Vec<_> = state
                .actions
                .iter()
                .filter(|action| !action.enabled)
                .map(|a| format!("{} [{}]", a.usecase_id, blocker_summary(a)))
                .collect();
            let summary = summary(screen, state);
            let _ = writeln!(
                out,
                "  {} | {} | {} | {} | {} | {} | {}",
                state.idx,
                if summary.is_empty() { "-" } else { &summary },
                state.is_initial,
                state.is_terminal,
                enabled.join("; "),
                blocked.join("; "),
                witness_summary(state),
            );
        }
        let truncated = if screen.truncated { " (truncated)" } else { "" };
        let _ = writeln!(out, "  reachable: {}{truncated}", screen.states.len());
        for diag in &screen.diagnostics {
            let _ = writeln!(
                out,
                "  [{}][{}] {diag}",
                diag.severity().as_label(),
                diag.name(&[&screen.screen_id]),
            );
        }
        out.push('\n');
    }
    out
}

pub fn render_csv(screens: &[ScreenStateView]) -> Result<String, EmitError> {
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record([
        "screen_id",
        "screen_label",
        "pattern_idx",
        "usecase_id",
        "state_summary",
        "is_initial",
        "is_terminal",
        "enabled",
        "active_steps",
        "navigates_to",
        "blocked_by",
        "witness",
    ])?;
    for screen in screens {
        for state in &screen.states {
            let summary = summary(screen, state);
            let witness = witness_summary(state);
            for action in &state.actions {
                writer.write_record([
                    &screen.screen_id,
                    &screen.screen_label,
                    &state.idx.to_string(),
                    &action.usecase_id,
                    &summary,
                    &state.is_initial.to_string(),
                    &state.is_terminal.to_string(),
                    &action.enabled.to_string(),
                    &action.active_steps.join("; "),
                    &action.navigates_to.join("; "),
                    &blocker_summary(action),
                    &witness,
                ])?;
            }
        }
    }
    let bytes = writer
        .into_inner()
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    String::from_utf8(bytes).map_err(|e| std::io::Error::other(e).into())
}

pub struct JsonContext<'a> {
    pub inputs: &'a str,
    pub model_hash: &'a str,
    pub bounds_line: &'a BoundsLine,
    pub scope: &'a Scope,
    pub screens: &'a [String],
}

pub fn render_json(
    screens: &[ScreenStateView],
    model: &SemanticModel,
    locate: &dyn Fn(&Site) -> Option<String>,
    context: &JsonContext<'_>,
) -> Result<String, EmitError> {
    let screens: Vec<_> = screens.iter().map(|screen| {
        json!({
            "screen_id": screen.screen_id,
            "screen_label": screen.screen_label,
            "entities": screen.entities,
            "fields": screen.fields.iter().map(|field| json!({
                "id": field.id,
                "label": field.label,
                "access": field.access,
                "required": field.required,
                "source": field.source,
                "mapped_entity": field.mapped_entity,
                "mapped_column": field.mapped_column,
            })).collect::<Vec<_>>(),
            "navigations": screen.navigations.iter().map(|nav| json!({
                "to_screen": nav.to_screen,
                "to_label": nav.to_label,
                "via_usecase": nav.via_usecase,
            })).collect::<Vec<_>>(),
            "axes": screen.axes.iter().map(axis_json).collect::<Vec<_>>(),
            "states": screen.states.iter().map(|state| state_json(state, model, locate)).collect::<Vec<_>>(),
            "truncated": screen.truncated,
            "diagnostics": screen.diagnostics.iter().map(|diag| json!({
                "code": diag.name(&[&screen.screen_id]),
                "severity": diag.severity().as_label(),
                "message": diag.to_string(),
            })).collect::<Vec<_>>(),
        })
    }).collect();
    let scope = (!context.screens.is_empty() || !context.scope.is_whole()).then(|| {
        json!({
            "screens": context.screens,
            "bucs": context.scope.bucs,
            "without_flags": context.scope.without_flags,
        })
    });
    let report = json!({
        "format": "rdra-ish screen-states json 1",
        "generator": concat!("rdra-ish ", env!("CARGO_PKG_VERSION")),
        "model": {"inputs": context.inputs, "hash": context.model_hash},
        "bounds": bounds_json(context.bounds_line),
        "scope": scope,
        "screens": screens,
    });
    let output = serde_json::to_string_pretty(&report).map_err(std::io::Error::other)?;
    Ok(output + "\n")
}

fn bounds_json(line: &BoundsLine) -> Value {
    let bounds = &line.bounds;
    json!({
        "instance_count": bounds.instances.get(),
        "instances": bounds.per_entity,
        "int_range_max": bounds.int_max,
        "max_states": line.caps.and_then(|caps| (caps.states != usize::MAX).then_some(caps.states)),
        "max_patterns": line.caps.map(|caps| caps.patterns),
        "text": line.to_string(),
    })
}

fn axis_json(axis: &ScreenAxis) -> Value {
    let (source, column, mark, event) = match &axis.source {
        ScreenAxisSource::Existence => ("existence", None, Value::Null, Value::Null),
        ScreenAxisSource::Column { column } => ("column", Some(column), Value::Null, Value::Null),
        ScreenAxisSource::RunMark { usecase, step } => (
            "run_mark",
            None,
            json!({"usecase": usecase, "step": step}),
            Value::Null,
        ),
        ScreenAxisSource::Event { event, handler } => (
            "event",
            None,
            Value::Null,
            json!({"id": event, "handler": handler}),
        ),
    };
    let kind = match axis.kind {
        AxisKind::Enum(_) => "enum",
        AxisKind::NullableEnum(_) => "nullable_enum",
        AxisKind::Bool => "bool",
        AxisKind::NullableBool => "nullable_bool",
        AxisKind::Nullable => "nullable",
        AxisKind::Int { .. } => "int",
        AxisKind::NullableInt { .. } => "nullable_int",
        AxisKind::Proposition { .. } => "proposition",
    };
    json!({
        "key": axis.key,
        "entity": axis.entity,
        "slot": axis.slot,
        "source": source,
        "column": column,
        "mark": mark,
        "event": event,
        "kind": kind,
        "domain": axis_domain(&axis.kind),
    })
}

fn state_json(
    state: &ReachableScreenState,
    model: &SemanticModel,
    locate: &dyn Fn(&Site) -> Option<String>,
) -> Value {
    let values: serde_json::Map<_, _> = state
        .values
        .iter()
        .map(|(key, value)| {
            let value = match value {
                AbstractValue::Enum(v) => json!(v),
                AbstractValue::Bool(v) => json!(v),
                AbstractValue::Int(v) => json!(v),
                AbstractValue::Present => json!("present"),
                AbstractValue::Null => Value::Null,
            };
            (key.clone(), value)
        })
        .collect();
    json!({
        "idx": state.idx,
        "values": values,
        "is_initial": state.is_initial,
        "is_terminal": state.is_terminal,
        "witness": state.witness.as_ref().map(|t| trace_to_json(t, model, locate)),
        "actions": state.actions.iter().map(|action| json!({
            "usecase_id": action.usecase_id,
            "usecase_label": action.usecase_label,
            "actors": action.actors,
            "read_only": action.read_only,
            "enabled": action.enabled,
            "active_steps": action.active_steps,
            "navigates_to": action.navigates_to,
            "blocked_by": action.blocked_by.iter().map(blocker_json).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

fn blocker_json(blocker: &ActionBlocker) -> Value {
    use ActionBlocker::*;
    match blocker {
        EntityAbsent { entity } => json!({"kind": "entity_absent", "entity": entity}),
        StateMismatch {
            entity,
            column,
            expected,
            actual,
        } => json!({
            "kind": "state_mismatch", "entity": entity, "column": column,
            "expected": expected, "actual": actual
        }),
        ConditionFailed {
            condition,
            label,
            formula,
        } => json!({
            "kind": "condition_failed", "condition": condition, "label": label, "formula": formula
        }),
        MissingTrigger { event } => json!({"kind": "missing_trigger", "event": event}),
        InFlightMark { step, detail } => {
            json!({"kind": "in_flight_mark", "step": step, "detail": detail})
        }
        TargetBoundReached { entity } => json!({"kind": "target_bound_reached", "entity": entity}),
        GuardFailed { detail } => json!({"kind": "guard_failed", "detail": detail}),
    }
}

fn summary(screen: &ScreenStateView, state: &ReachableScreenState) -> String {
    screen
        .axes
        .iter()
        .map(|axis| format!("{}={}", axis.key, state.values[&axis.key].display()))
        .collect::<Vec<_>>()
        .join(", ")
}

fn enabled_summary(action: &ScreenActionState) -> String {
    let steps = if action.read_only {
        "read only".into()
    } else {
        action.active_steps.join(", ")
    };
    format!("{} [{steps}]", action.usecase_id)
}

fn blocker_summary(action: &ScreenActionState) -> String {
    use ActionBlocker::*;
    action
        .blocked_by
        .iter()
        .map(|blocker| match blocker {
            EntityAbsent { entity } => format!("entity_absent: {entity}"),
            StateMismatch {
                entity,
                column,
                expected,
                actual,
            } => format!(
                "state_mismatch: {entity}.{column} is {actual}, expected {}",
                expected.join(" or ")
            ),
            ConditionFailed {
                condition, formula, ..
            } => match condition {
                Some(id) => format!("condition_failed: {id} ({formula})"),
                None => format!("condition_failed: {formula}"),
            },
            MissingTrigger { event } => format!("missing_trigger: {event}"),
            InFlightMark { step, detail } => format!("in_flight_mark: {step} ({detail})"),
            TargetBoundReached { entity } => format!("target_bound_reached: {entity}"),
            GuardFailed { detail } => format!("guard_failed: {detail}"),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn witness_summary(state: &ReachableScreenState) -> String {
    state.witness.as_ref().map_or_else(String::new, |trace| {
        if trace.steps.is_empty() {
            "(start)".to_string()
        } else {
            trace
                .steps
                .iter()
                .map(|step| step.action.as_str())
                .collect::<Vec<_>>()
                .join(" -> ")
        }
    })
}
