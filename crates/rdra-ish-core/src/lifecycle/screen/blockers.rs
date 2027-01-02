use std::collections::BTreeSet;

use super::super::build::holds_formula;
use super::super::{Action, At, Effect, Guard, GuardWhy, ParamRole, Term};
use super::{ActId, StateSlice, TransitionSystem};
use crate::model::{ConditionKey, SemanticModel};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ActionBlocker {
    EntityAbsent {
        entity: String,
    },
    StateMismatch {
        entity: String,
        column: String,
        expected: Vec<String>,
        actual: String,
    },
    ConditionFailed {
        condition: Option<String>,
        label: Option<String>,
        formula: String,
    },
    MissingTrigger {
        event: String,
    },
    InFlightMark {
        step: String,
        detail: String,
    },
    TargetBoundReached {
        entity: String,
    },
    GuardFailed {
        detail: String,
    },
}

pub(super) fn explain(
    model: &SemanticModel,
    ts: &TransitionSystem,
    s: &StateSlice,
    acts: &[ActId],
) -> Vec<ActionBlocker> {
    let mut blockers = BTreeSet::new();
    for &act in acts {
        let action = &ts.actions()[act.index()];
        match ts.failed_checks(act, s) {
            crate::lifecycle::explore::FailedAction::Unbound(unbound) => {
                for p in unbound {
                    let param = action.params[p];
                    let entity = ts.entity(param.entity).id.clone();
                    blockers.insert(if param.role == ParamRole::New {
                        ActionBlocker::TargetBoundReached { entity }
                    } else {
                        ActionBlocker::EntityAbsent { entity }
                    });
                }
            }
            crate::lifecycle::explore::FailedAction::Guards(guards) => {
                for (guard, binding) in guards {
                    blockers.insert(explain_guard(model, ts, s, action, guard, &binding));
                }
            }
            crate::lifecycle::explore::FailedAction::NoSuccessor => {
                blockers.insert(ActionBlocker::GuardFailed {
                    detail: format!("{} has no valid successor", action.name),
                });
            }
        }
    }
    blockers.into_iter().collect()
}

fn explain_guard(
    model: &SemanticModel,
    ts: &TransitionSystem,
    s: &StateSlice,
    action: &Action,
    guard: &Guard,
    binding: &[u8],
) -> ActionBlocker {
    let slot = guard.pred.terms().find_map(|term| match term {
        Term::Slot {
            var,
            at: At::Param(p),
        } => Some((*var, usize::from(binding[usize::from(*p)]))),
        _ => None,
    });
    let generic = |reason: &str| ActionBlocker::GuardFailed {
        detail: format!("{}: {reason}", action.name),
    };
    match guard.why {
        GuardWhy::TransitionFrom => {
            let Some((var, slot)) = slot else {
                return generic("transition source does not match");
            };
            let e = ts.var(var).kind.entity().expect("transition reads a row");
            let expected = guard
                .pred
                .terms()
                .filter_map(|t| match t {
                    Term::Lit(v) => Some(ts.value_text(var, *v)),
                    _ => None,
                })
                .collect();
            ActionBlocker::StateMismatch {
                entity: ts.entity(e).id.clone(),
                column: ts.var_name(var),
                expected,
                actual: ts.value_text(var, s.get(ts, var, slot)),
            }
        }
        GuardWhy::Condition { cond, .. } => condition(model, cond),
        GuardWhy::ArmCondition { cond } => arm_condition(model, action, guard, cond),
        GuardWhy::Raised { event } => ActionBlocker::MissingTrigger {
            event: model.events[event].id.clone(),
        },
        GuardWhy::Run { step } => {
            let wanted = if step == 0 {
                "no pending run".into()
            } else {
                format!("a run after step {step}")
            };
            let actual = slot.map_or_else(
                || "no matching mark".into(),
                |(var, slot)| ts.value_text(var, s.get(ts, var, slot)),
            );
            ActionBlocker::InFlightMark {
                step: action.name.clone(),
                detail: format!("expected {wanted}; found run mark {actual}"),
            }
        }
        GuardWhy::Owner => generic("the rows do not have the required relationship"),
        GuardWhy::Link => generic("the key is not in the required link state"),
        GuardWhy::Clock => generic("the clock reached the Int bound"),
        GuardWhy::Copy => generic("no successor can hold the copied value"),
        GuardWhy::Range => generic("the value would leave the column's @range"),
        GuardWhy::Room => generic("the addition would exceed the Int bound"),
        GuardWhy::Sum { minus: true } => generic("the subtraction would go below zero"),
        GuardWhy::Sum { minus: false } => generic("the addition would exceed the Int bound"),
        GuardWhy::Floor => generic("the subtraction would go below zero"),
        GuardWhy::Restrict { .. } => generic("a referencing row prevents deletion"),
        GuardWhy::AsCreated => generic("the parent changed since the call created it"),
        GuardWhy::RowsDiffer => generic("a row of the same parent has the key"),
        GuardWhy::RolesDiffer => generic("the rows of the two roles are one"),
    }
}

fn condition(model: &SemanticModel, key: ConditionKey) -> ActionBlocker {
    let cond = &model.conditions[key];
    ActionBlocker::ConditionFailed {
        condition: Some(cond.id.clone()),
        label: Some(cond.label.clone()),
        formula: cond
            .body
            .as_ref()
            .map_or_else(|| cond.id.clone(), |body| holds_formula(model, body)),
    }
}

fn arm_condition(
    model: &SemanticModel,
    action: &Action,
    guard: &Guard,
    first: ConditionKey,
) -> ActionBlocker {
    let var = guard.pred.terms().find_map(|t| match t {
        Term::Slot {
            var,
            at: At::Next(_),
        } => Some(*var),
        _ => None,
    });
    let mut keys = BTreeSet::from([first]);
    for eff in &action.effects {
        match eff {
            Effect::Transition { var: v, arms, .. } if Some(*v) == var => {
                keys.extend(
                    arms.iter()
                        .flat_map(|a| a.conds.iter().map(|(key, _)| *key)),
                );
            }
            Effect::Choose {
                var: v,
                values,
                numbers,
                ..
            } if Some(*v) == var => {
                keys.extend(
                    values
                        .iter()
                        .flat_map(|a| a.conds.iter().map(|(key, _)| *key)),
                );
                keys.extend(
                    numbers
                        .iter()
                        .flat_map(|a| a.conds.iter().map(|(key, _)| *key)),
                );
            }
            _ => {}
        }
    }
    if keys.len() == 1 {
        return condition(model, first);
    }
    let alternatives: Vec<_> = keys
        .into_iter()
        .map(|key| {
            let cond = &model.conditions[key];
            cond.body.as_ref().map_or_else(
                || cond.id.clone(),
                |body| format!("{} ({})", cond.id, holds_formula(model, body)),
            )
        })
        .collect();
    ActionBlocker::ConditionFailed {
        condition: None,
        label: None,
        formula: format!(
            "no applicable arm satisfies its conditions: {}",
            alternatives.join("; ")
        ),
    }
}
