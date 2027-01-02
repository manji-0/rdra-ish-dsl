//! 状態パターン出力エミッタ（table / CSV / JSON）。

use crate::{EmitError, Emitter, Scope, View};
use rdra_ish_core::model::NodeRef;
use rdra_ish_core::{
    lifecycle::{
        derive_states, label_prefix, ActionOrigin, AxisKind, Caps, Change, EntityStateResult, Ints,
        InvText, Provenance, Scope as SystemScope, Site, StateDiag, Trace,
    },
    SemanticModel,
};

// ── ヘルパー ─────────────────────────────────────────────────────────────────

/// The entity views `states` prints for the view's BUC scope.
fn derive_views(model: &SemanticModel, view: &View, caps: Caps) -> Vec<EntityStateResult> {
    let scope = match &view.scope {
        Scope::Bucs(ids) => SystemScope::from_bucs(ids),
        Scope::Events(ids) => {
            let reachable = rdra_ish_core::reachable_from_events(model, ids);
            let entities: Vec<_> = model
                .entities
                .keys()
                .filter(|key| reachable.contains(&NodeRef::Entity(*key)))
                .collect();
            if entities.is_empty() {
                return Vec::new();
            }
            SystemScope {
                entities,
                ..SystemScope::ALL
            }
        }
        Scope::Whole | Scope::UseCases(_) => SystemScope::ALL,
    };
    derive_states(model, &scope, caps).views
}

/// via フィールドを "BucA/UcA, BucB/UcB" 形式に整形する
fn format_via(provenance: &Provenance) -> String {
    if provenance.via.is_empty() {
        return "-".to_string();
    }
    provenance
        .via
        .iter()
        .map(|(buc, uc)| match buc {
            Some(b) => format!("{}/{}", b, uc),
            None => uc.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The values an axis takes, as the JSON `domain` lists them.
pub(crate) fn axis_domain(kind: &AxisKind) -> Vec<String> {
    let text = |ints: &Ints| ints.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    match kind {
        AxisKind::Enum(v) => v.clone(),
        AxisKind::NullableEnum(v) => std::iter::once("null".to_string())
            .chain(v.iter().cloned())
            .collect(),
        AxisKind::Bool | AxisKind::Proposition { .. } => vec!["false".into(), "true".into()],
        AxisKind::NullableBool => vec!["null".into(), "false".into(), "true".into()],
        AxisKind::Nullable => vec!["null".into(), "present".into()],
        AxisKind::Int { ints } => text(ints),
        AxisKind::NullableInt { ints } => std::iter::once("null".to_string())
            .chain(text(ints))
            .collect(),
    }
}

/// A constraint violation in the wording `states` has always used for its kind.
fn violation_message(text: &InvText, p: &str) -> String {
    match text {
        InvText::Forbidden(c) => {
            format!("forbidden state reached: ({c}) in pattern ({p})")
        }
        InvText::Required(c) => {
            format!("required state missing: ({c}) is not satisfied in pattern ({p})")
        }
        InvText::Exclusive(c) => {
            format!("exclusive state conditions co-occur: ({c}) in pattern ({p})")
        }
        InvText::Check(c) => {
            format!("check constraint false: ({c}) in pattern ({p})")
        }
        InvText::Invariant { guards, requireds } => format!(
            "invariant violated: when ({guards}) holds, ({requireds}) must also hold — but found pattern ({p})"
        ),
        InvText::CrossForbidden {
                entities,
                conditions,
} => format!(
            "multi-entity forbidden state reached across [{entities}]: ({conditions}) in patterns ({p})"
        ),
        InvText::CrossInvariant {
                entities,
                guards,
                requireds,
} => format!(
            "multi-entity invariant violated across [{entities}]: when ({guards}) holds, ({requireds}) must also hold — but found patterns ({p})"
        ),
        InvText::Quantifier {
                anchor,
                related,
                constraint,
} => format!(
            "to-many quantifier constraint violated from '{anchor}' to '{related}': {constraint} in patterns ({p})"
        ),
        InvText::Unique {
                child,
                parent,
                role,
} => format!(
            "1:1 key shared: two '{child}' rows belong to one '{parent}' through '{role}' in patterns ({p})"
        ),
        InvText::UniqueSet { entity, columns, filter } => format!(
            "unique set shared: two '{entity}' rows agree on ({columns}){filter} in patterns ({p})"
        ),
        InvText::MinCard {
                child,
                parent,
                role,
} => format!(
            "minimum children unmet: a '{parent}' has no '{child}' through '{role}' in patterns ({p})"
        ),
        InvText::DanglingKey {
                child,
                parent,
                role,
                ..
} => format!(
            "dangling key: a '{child}' names a '{parent}' through '{role}' that is not present in patterns ({p})"
        ),
        InvText::MaxCard {
            child,
            parent,
            role,
            most,
        } => format!(
            "maximum children exceeded: a '{parent}' has more than {most} '{child}' through '{role}' in patterns ({p})"
        ),
        InvText::Overflow {
                event,
                usecase,
                cap,
} => format!(
            "event overflow: a raise of {event} finds {cap} raises already pending for {usecase} in patterns ({p})"
        ),
    }
}

/// 診断メッセージを文字列化する（severity は `StateDiag::severity`、名前は `StateDiag::name` と共有）
fn diag_message(d: &StateDiag, entity: &str) -> String {
    let label = d.severity().as_label();
    let body = match d {
        StateDiag::UnreachableEnumVariant { column, variant } => {
            format!("column '{}': variant '{}' is unreachable", column, variant)
        }
        StateDiag::ConflictingEffects {
            usecase, column, ..
        } => {
            format!(
                "usecase '{}': conflicting effects on column '{}' (last-wins)",
                usecase, column
            )
        }
        StateDiag::DoubleModeledEnum { column, .. } => {
            format!(
                "column '{}': driven by both transitions and sets (transitions takes precedence)",
                column
            )
        }
        StateDiag::NoCreationPath => {
            "no creates(...) found; seeded from column defaults".to_string()
        }
        StateDiag::RowsCut { .. } => d.to_string(),
        StateDiag::PatternCapReached { cap, bound } => {
            format!(
                "pattern cap reached: {} patterns generated, theoretical bound is {} (constraints on truncated set are not sound)",
                cap, bound
            )
        }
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
            "{}temporal assertion violated after '{anchor}': expected ({requireds}) but found {actual}",
            label_prefix(label)
        ),
        StateDiag::StateCapReached { .. }
        | StateDiag::MemoryCapReached { .. }
        | StateDiag::TimeBudgetReached { .. }
        | StateDiag::LiftFault { .. }
        | StateDiag::TraceFault { .. }
        | StateDiag::NoWitness { .. }
        | StateDiag::VacuousRule { .. }
        | StateDiag::HeldAtBound { .. }
        | StateDiag::NeverRuns { .. }
        | StateDiag::ArmNeverTaken { .. }
        | StateDiag::ValueNeverChosen { .. }
        | StateDiag::Deadlock { .. }
        | StateDiag::GoalUnreachable { .. }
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
        | StateDiag::GoalMetByDelete { .. }
        | StateDiag::DefaultOnVariationIgnored { .. } => d.to_string(),
    };
    format!("[{label}][{}] {body}", d.name(&[entity]))
}

/// `status[paid=支払済|...]` for each inline `Enum` axis whose values carry labels.
fn value_labels(model: &SemanticModel, r: &EntityStateResult) -> Vec<String> {
    let Some(entity) = model.entities.values().find(|e| e.id == r.entity_id) else {
        return Vec::new();
    };
    r.axes
        .iter()
        .filter_map(|ax| {
            let (AxisKind::Enum(values) | AxisKind::NullableEnum(values)) = &ax.kind else {
                return None;
            };
            let column = entity.columns.iter().find(|c| c.name == ax.column)?;
            let labeled: Vec<String> = values
                .iter()
                .filter_map(|v| column.value_label(v).map(|label| format!("{v}={label}")))
                .collect();
            (!labeled.is_empty()).then(|| format!("{}[{}]", ax.column, labeled.join("|")))
        })
        .collect()
}

// ── Table エミッタ ────────────────────────────────────────────────────────────

pub struct StatePatternTableEmitter {
    pub caps: Caps,
}

impl Emitter for StatePatternTableEmitter {
    fn emit(&self, model: &SemanticModel, view: &View) -> Result<String, EmitError> {
        Ok(render_table(&derive_views(model, view, self.caps), model))
    }
}

/// One block per entity: its axes, the labels of their values, a row per pattern, the
/// reachable count, and diagnostics.
pub fn render_table(results: &[EntityStateResult], model: &SemanticModel) -> String {
    let mut out = String::new();

    for r in results {
        // ── エンティティヘッダ ────────────────────────────────────────
        out.push_str(&format!("Entity: {} ({})\n", r.entity_id, r.entity_label));

        if r.axes.is_empty() {
            out.push_str("  (no state axes)\n");
            out.push_str(&format!("  reachable: {} / bound: 1\n", r.patterns.len()));
            push_diagnostics(&mut out, r);
            out.push('\n');
            continue;
        }

        // 軸名の表示（ドメイン付き）
        let axis_header: Vec<String> = r
            .axes
            .iter()
            .map(|ax| match &ax.kind {
                AxisKind::Proposition { axis_key } => format!("{}[false|true]", axis_key),
                AxisKind::Int { ints } => format!("{}[{ints}]", ax.column),
                AxisKind::NullableInt { ints } => format!("{}[null|{ints}]", ax.column),
                kind => format!("{}[{}]", ax.column, axis_domain(kind).join("|")),
            })
            .collect();
        out.push_str(&format!("  axes: {}\n", axis_header.join(", ")));
        let labels = value_labels(model, r);
        if !labels.is_empty() {
            out.push_str(&format!("  labels: {}\n", labels.join(", ")));
        }
        out.push('\n');

        // ── テーブル ────────────────────────────────────────────────
        // Proposition 軸はプレフィックス抜きの axis_key を表示名として使う
        let axis_cols: Vec<String> = r
            .axes
            .iter()
            .map(|a| match &a.kind {
                AxisKind::Proposition { axis_key } => axis_key.clone(),
                _ => a.column.clone(),
            })
            .collect();
        let mut col_widths: Vec<usize> = axis_cols.iter().map(|c| c.len()).collect();
        let initial_w = "INITIAL".len();
        let terminal_w = "TERMINAL".len();

        // via の最大幅
        let mut via_w = "VIA".len();
        for p in &r.patterns {
            let v = format_via(&p.provenance);
            via_w = via_w.max(v.len());
        }

        // 各パターンの値の最大幅
        for (i, ax) in r.axes.iter().enumerate() {
            let col_w = &mut col_widths[i];
            for p in &r.patterns {
                if let Some(val) = p.pattern.values.get(&ax.column) {
                    let s = val.display();
                    *col_w = (*col_w).max(s.len());
                }
            }
        }

        let header_parts: Vec<String> = axis_cols
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{:<width$}", c.to_uppercase(), width = col_widths[i]))
            .chain([
                format!("{:<width$}", "INITIAL", width = initial_w),
                format!("{:<width$}", "TERMINAL", width = terminal_w),
                format!("{:<width$}", "VIA", width = via_w),
            ])
            .collect();
        out.push_str(&format!("  {}\n", header_parts.join("  ")));

        let sep_parts: Vec<String> = col_widths
            .iter()
            .map(|&w| "\u{2500}".repeat(w))
            .chain([
                "\u{2500}".repeat(initial_w),
                "\u{2500}".repeat(terminal_w),
                "\u{2500}".repeat(via_w),
            ])
            .collect();
        out.push_str(&format!("  {}\n", sep_parts.join("  ")));

        for p in &r.patterns {
            let vals: Vec<String> = r
                .axes
                .iter()
                .enumerate()
                .map(|(i, ax)| {
                    let v = p
                        .pattern
                        .values
                        .get(&ax.column)
                        .map(|v| v.display())
                        .unwrap_or_else(|| "?".to_string());
                    format!("{:<width$}", v, width = col_widths[i])
                })
                .chain([
                    format!(
                        "{:<width$}",
                        if p.is_initial { "yes" } else { "no" },
                        width = initial_w
                    ),
                    format!(
                        "{:<width$}",
                        if p.is_terminal { "yes" } else { "no" },
                        width = terminal_w
                    ),
                    format_via(&p.provenance),
                ])
                .collect();
            out.push_str(&format!("  {}\n", vals.join("  ")));
        }

        out.push_str(&format!(
            "\n  reachable: {}{}/ bound: {}\n",
            r.patterns.len(),
            if r.truncated { " (truncated) " } else { " " },
            r.bound()
        ));

        push_diagnostics(&mut out, r);
        out.push('\n');
    }

    out
}

/// The `diagnostics:` block of an entity, if it has any.
fn push_diagnostics(out: &mut String, r: &EntityStateResult) {
    if r.diagnostics.is_empty() {
        return;
    }
    out.push_str("  diagnostics:\n");
    for d in &r.diagnostics {
        out.push_str(&format!("    {}\n", diag_message(d, &r.entity_id)));
    }
}

// ── CSV エミッタ（long-form） ─────────────────────────────────────────────────

pub struct StatePatternCsvEmitter {
    pub caps: Caps,
}

impl Emitter for StatePatternCsvEmitter {
    fn emit(&self, model: &SemanticModel, view: &View) -> Result<String, EmitError> {
        render_csv(&derive_views(model, view, self.caps))
    }
}

/// One row per (entity, pattern, axis).
pub fn render_csv(results: &[EntityStateResult]) -> Result<String, EmitError> {
    let mut wtr = csv::Writer::from_writer(vec![]);
    wtr.write_record([
        "entity_id",
        "entity_label",
        "pattern_idx",
        "column",
        "value",
        "is_initial",
        "is_terminal",
        "via",
    ])?;

    for r in results {
        for (pi, p) in r.patterns.iter().enumerate() {
            let is_initial = if p.is_initial { "true" } else { "false" };
            let is_terminal = if p.is_terminal { "true" } else { "false" };
            let via = format_via(&p.provenance);

            if r.axes.is_empty() {
                // 軸なし: 1行出力
                wtr.write_record([
                    &r.entity_id,
                    &r.entity_label,
                    &pi.to_string(),
                    "(no axes)",
                    "",
                    is_initial,
                    is_terminal,
                    &via,
                ])?;
            } else {
                for ax in &r.axes {
                    let val = p
                        .pattern
                        .values
                        .get(&ax.column)
                        .map(|v| v.display())
                        .unwrap_or_default();
                    wtr.write_record([
                        &r.entity_id,
                        &r.entity_label,
                        &pi.to_string(),
                        &ax.column,
                        &val,
                        is_initial,
                        is_terminal,
                        &via,
                    ])?;
                }
            }
        }
    }

    let data = wtr
        .into_inner()
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(String::from_utf8(data).unwrap_or_default())
}

// ── JSON エミッタ ─────────────────────────────────────────────────────────────

pub struct StatePatternJsonEmitter {
    pub caps: Caps,
}

impl Emitter for StatePatternJsonEmitter {
    fn emit(&self, model: &SemanticModel, view: &View) -> Result<String, EmitError> {
        render_json(&derive_views(model, view, self.caps), model, &|_| None)
    }
}

/// A pretty-printed array with one object per entity. `locate` prints a site as
/// `path:line:col`; each pattern's `witness` names its steps' sites with it.
pub fn render_json(
    results: &[EntityStateResult],
    model: &SemanticModel,
    locate: &dyn Fn(&Site) -> Option<String>,
) -> Result<String, EmitError> {
    let serializable: Vec<serde_json::Value> = results
        .iter()
        .map(|r| entity_result_to_json(r, model, locate))
        .collect();
    let json = serde_json::to_string_pretty(&serializable)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(json + "\n")
}

/// A witness path: the instances the initial state holds, then one object per step.
pub(crate) fn trace_to_json(
    trace: &Trace,
    model: &SemanticModel,
    locate: &dyn Fn(&Site) -> Option<String>,
) -> serde_json::Value {
    let changes = |changes: &[Change]| -> Vec<serde_json::Value> {
        changes
            .iter()
            .map(|c| match c {
                Change::Create { at, values } => serde_json::json!({
                    "kind": "create",
                    "at": at.to_string(),
                    "values": values
                        .iter()
                        .map(|(f, v)| (f.clone(), serde_json::json!(v)))
                        .collect::<serde_json::Map<_, _>>(),
                }),
                Change::Delete { at } => serde_json::json!({
                    "kind": "delete",
                    "at": at.to_string(),
                }),
                Change::Set {
                    at,
                    field,
                    from,
                    to,
                    cause,
                } => serde_json::json!({
                    "kind": "set",
                    "at": at.to_string(),
                    "field": field,
                    "from": from,
                    "to": to,
                    "site": cause.as_ref().and_then(locate),
                }),
                Change::Tick { from, to } => serde_json::json!({
                    "kind": "tick",
                    "from": from,
                    "to": to,
                }),
            })
            .collect()
    };
    let steps: Vec<serde_json::Value> = trace
        .steps
        .iter()
        .map(|step| {
            let usecase = match &step.origin {
                ActionOrigin::UseCase { uc, .. } => Some(model.use_cases[*uc].id.clone()),
                ActionOrigin::Clock => None,
            };
            serde_json::json!({
                "action": step.action,
                "usecase": usecase,
                "bound": step.bound.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "changes": changes(&step.changes),
                "site": locate(&step.site),
            })
        })
        .collect();
    serde_json::json!({
        "start": changes(&trace.start),
        "steps": steps,
        "over_bound": trace.over_bound,
        "free_triggers": trace
            .free_triggers
            .iter()
            .map(|(usecase, event)| serde_json::json!({ "usecase": usecase, "event": event }))
            .collect::<Vec<_>>(),
    })
}

fn entity_result_to_json(
    r: &EntityStateResult,
    model: &SemanticModel,
    locate: &dyn Fn(&Site) -> Option<String>,
) -> serde_json::Value {
    let axes: Vec<serde_json::Value> = r
        .axes
        .iter()
        .map(|ax| {
            serde_json::json!({
                "column": ax.column,
                "domain": axis_domain(&ax.kind),
            })
        })
        .collect();

    let patterns: Vec<serde_json::Value> = r
        .patterns
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let values: serde_json::Map<String, serde_json::Value> = r
                .axes
                .iter()
                .filter_map(|ax| {
                    p.pattern
                        .values
                        .get(&ax.column)
                        .map(|v| (ax.column.clone(), serde_json::json!(v.display())))
                })
                .collect();
            serde_json::json!({
                "idx": i,
                "values": values,
                "is_initial": p.is_initial,
                "is_terminal": p.is_terminal,
                "via": p.provenance.via.iter().map(|(b, u)| {
                    match b {
                        Some(buc) => format!("{}/{}", buc, u),
                        None => u.clone(),
                    }
                }).collect::<Vec<_>>(),
                "witness": p.witness.as_ref().map(|t| trace_to_json(t, model, locate)),
            })
        })
        .collect();

    let diagnostics: Vec<serde_json::Value> = r
        .diagnostics
        .iter()
        .map(|d| serde_json::json!(diag_message(d, &r.entity_id)))
        .collect();

    serde_json::json!({
        "entity_id": r.entity_id,
        "entity_label": r.entity_label,
        "axes": axes,
        "patterns": patterns,
        "reachable": r.patterns.len(),
        "truncated": r.truncated,
        "no_creation_path": r.no_creation_path,
        "diagnostics": diagnostics,
    })
}

// ── テスト ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use rdra_ish_core::analysis::build_model;
    use rdra_ish_syntax::parse;

    const CAPS: Caps = Caps::for_instances(1);

    fn model_from(src: &str) -> SemanticModel {
        let (ast, errors) = parse(src);
        assert!(errors.is_empty(), "parse errors: {:?}", errors);
        let (model, diags) = build_model(&ast);
        let errs: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
        assert!(errs.is_empty(), "model errors: {:?}", errs);
        model
    }

    const ORDER_SRC: &str = r#"
entity Order "注文" {
  id:           Int @pk
  status:       Enum(pending, paid, shipped, delivered, cancelled) @default(pending)
  delivered_at: DateTime @null
}
usecase PlaceOrder  "注文確定"
usecase CapturePay  "決済確定"
usecase ShipOrder   "発送"
usecase DeliverOrder "配達確認"
usecase CancelOrder "注文キャンセル"
creates(PlaceOrder, Order)
updates(CapturePay,   Order)
updates(ShipOrder,    Order)
updates(DeliverOrder, Order)
updates(CancelOrder,  Order)
transitions(CapturePay, Order.status, pending -> paid)
transitions(ShipOrder, Order.status, paid -> shipped)
transitions(DeliverOrder, Order.status, shipped -> delivered)
transitions(CancelOrder, Order.status, pending -> cancelled)
sets(usecase::DeliverOrder, Order.delivered_at == present)
"#;

    #[test]
    fn test_order_states_table_snapshot() {
        let model = model_from(ORDER_SRC);
        let view = View::whole();
        let result = StatePatternTableEmitter { caps: CAPS }
            .emit(&model, &view)
            .unwrap();
        insta::assert_snapshot!(result);
    }

    #[test]
    fn test_order_states_csv_snapshot() {
        let model = model_from(ORDER_SRC);
        let view = View::whole();
        let result = StatePatternCsvEmitter { caps: CAPS }
            .emit(&model, &view)
            .unwrap();
        insta::assert_snapshot!(result);
    }

    #[test]
    fn test_order_states_json_snapshot() {
        let model = model_from(ORDER_SRC);
        let view = View::whole();
        let result = StatePatternJsonEmitter { caps: CAPS }
            .emit(&model, &view)
            .unwrap();
        insta::assert_snapshot!(result);
    }

    #[test]
    fn pattern_cap_reached_is_error() {
        let msg = diag_message(&StateDiag::PatternCapReached { cap: 1, bound: 48 }, "Order");
        assert!(
            msg.starts_with("[error]"),
            "truncation must be fail-closed, got: {msg}"
        );
        assert!(msg.contains("not sound"));
    }

    #[test]
    fn int_columns_print_their_values_and_domain() {
        let model = model_from(
            r#"
entity Item "商品" {
  id:      Int @pk
  status:  Enum(active, archived) @default(active)
  stock:   Int @default(1)
}
usecase Add "登録"
usecase Restock "補充"
creates(Add, Item)
updates(Restock, Item)
sets(Restock, Item.stock == 3)
forbidden(Item, stock < 1)
"#,
        );
        let table = StatePatternTableEmitter { caps: CAPS }
            .emit(&model, &View::whole())
            .unwrap();
        assert!(
            table.contains("axes: status[active|archived], stock[0..5]"),
            "{table}"
        );
        assert!(table.contains("reachable: 2 / bound: 12"), "{table}");
        let json = StatePatternJsonEmitter { caps: CAPS }
            .emit(&model, &View::whole())
            .unwrap();
        assert!(json.contains(r#""stock": "3""#), "{json}");
    }
}
