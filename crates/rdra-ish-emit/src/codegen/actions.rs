//! Transition functions from the transition system's actions (docs/design/algebraic-codegen.md,
//! "Transition functions"). The functions read the one system `states`, `check`, and `verify`
//! read, so they do what the verified model does.
//!
//! An action gets one function per combination of the source states of its rows, so every
//! type in a function is concrete. An action that uses a part of the vocabulary the generator
//! does not print is listed as skipped, with the reason, and gets no function: the output
//! stays buildable and says what it leaves out.

use std::collections::BTreeMap;

use rdra_ish_core::collect_event_flows;
use rdra_ish_core::lifecycle::{
    Action, ActionOrigin, At, CmpOp as TsCmp, Domain, Effect, EntId, GuardWhy, ParamRole, Pred,
    Rhs, Term, TransitionSystem, Value, VarId, VarKind,
};
use rdra_ish_core::location::LocatedSpan;
use rdra_ish_core::model::{ColumnType, Raiser, UseCaseKey};
use rdra_ish_core::SemanticModel;

use super::ir::{
    Adapt, Amount, ArgCheck, Assigned, CmpOp, CondGuard, DispatchCase, DispatchDecl, DomainModel,
    EnumValue, EventDecl, Expr, Field, FieldType, FnDecl, FnInput, InputType, Lit, Operand,
    OutKind, RecordDecl, RowOut, RowParam, Scalar, Skipped, SumDecl, TimeOperand, UnmetDecl,
    VariantDecl,
};
use super::{snake, type_ident, CodegenError, Lang, Names};

mod alike;
mod derived;
mod dispatch;
mod each;
mod guards;
mod input_names;
mod lower;
mod pred;
mod unstated;
mod values;

use dispatch::dispatchers;
pub(super) use guards::reads_a_mark;
use guards::{arm_conditions, fold_next, reads_only_created, NextRead, TagState};
use input_names::InputNames;
pub(super) use lower::date_marks;
use lower::{dated, function, untracked_dates, ActionCx, ColumnArms, DateWrite, TagArms};
pub(super) use pred::expr;
use pred::{remap_lists, set_clock, Quant};
use values::{enum_lit, input_index, literal, start_literal, start_value, Write};

/// The most functions one action gets, and the most choices among its arms; past it the
/// action is skipped.
const MAX_FUNCTIONS: usize = 16;

/// The most combinations of source states tried for one action. Most get no function where a
/// condition fixes the states, so this only bounds the generator's own time.
const MAX_COMBINATIONS: usize = 1024;

/// The type of an entity, as `build` declared it.
enum Declared<'d> {
    Record(&'d RecordDecl),
    Sum(&'d SumDecl),
}

/// One source state of a row: the type, its fields, and (for a state type) its variant.
#[derive(Clone)]
struct Source<'d> {
    ty: String,
    fields: Vec<Field>,
    always_null: Vec<String>,
    variant: Option<&'d VariantDecl>,
}

/// Why an action or one of its combinations gets no function.
enum Skip {
    /// The whole action: it uses vocabulary the generator does not print.
    Action(String),
    /// This combination: the verified model never runs the action from it.
    Combination,
}

pub(super) fn add_functions(
    model: &SemanticModel,
    ts: &TransitionSystem,
    domain: &mut DomainModel,
    names: &mut Names,
    lang: Option<Lang>,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Result<(), CodegenError> {
    let flows = collect_event_flows(model);
    let snake = !matches!(lang, Some(Lang::TypeScript | Lang::Go));
    let raises_of = |uc| {
        flows
            .iter()
            .filter(move |f| f.raised_by.contains(&Raiser::UseCase(uc)))
            .map(|f| model.events[f.event].id.clone())
    };
    let mut events: BTreeMap<String, EventDecl> = BTreeMap::new();
    let mut fns = Vec::new();
    let mut skipped = Vec::new();
    let mut marks: Vec<super::ir::MarkDecl> = Vec::new();
    // The number of steps of each split use case.
    let mut steps_of: BTreeMap<String, u8> = BTreeMap::new();
    for action in ts.actions() {
        if let ActionOrigin::UseCase {
            uc, step: Some(i), ..
        } = &action.origin
        {
            let n = steps_of.entry(model.use_cases[*uc].id.clone()).or_insert(0);
            *n = (*n).max(*i);
        }
    }
    {
        let declared = declared_types(domain);
        for action in ts.actions() {
            let ActionOrigin::UseCase { uc, step, .. } = &action.origin else {
                continue;
            };
            let steps = step.map(|i| (i, steps_of[&model.use_cases[*uc].id]));
            // A split use case raises its events at its last step.
            let raises: Vec<String> = raises_of(*uc)
                .filter(|_| steps.is_none_or(|(i, k)| i == k))
                .collect();
            match functions(
                model, ts, domain, action, *uc, &declared, &raises, steps, &mut marks, names,
                snake, site,
            ) {
                Ok(list) if list.is_empty() => skipped.push(Skipped {
                    action: action.name.clone(),
                    usecase: model.use_cases[*uc].id.clone(),
                    reason: "no source state the verified model runs it from".to_string(),
                }),
                Ok(list) => {
                    for event in &raises {
                        events.entry(event.clone()).or_insert_with(|| {
                            event_decl(model, ts, domain, event, type_ident(event))
                        });
                    }
                    for f in &list {
                        if let Some(ev) = &f.event_in {
                            events.entry(ev.event.clone()).or_insert_with(|| {
                                event_decl(model, ts, domain, &ev.event, ev.ty.clone())
                            });
                        }
                    }
                    fns.extend(list);
                }
                Err(reason) => skipped.push(Skipped {
                    action: action.name.clone(),
                    usecase: model.use_cases[*uc].id.clone(),
                    reason,
                }),
            }
        }
    }
    for event in events.values() {
        names.claim(event.name.clone(), format!("the event {}", event.name))?;
    }
    for f in &fns {
        names.claim(f.name.clone(), format!("the function of {}", f.usecase))?;
        names.claim(f.result.clone(), format!("the result of {}", f.name))?;
    }
    let dispatchers = dispatchers(&fns, domain);
    for d in &dispatchers {
        names.claim(d.name.clone(), format!("the dispatcher of {}", d.usecase))?;
        names.claim(d.outcome.clone(), format!("the outcome of {}", d.name))?;
    }
    domain.dispatchers = dispatchers;
    if fns.iter().any(|f| f.each.is_some()) {
        names.claim(
            "ChangedRow".to_string(),
            "a row of a list that a call changes".to_string(),
        )?;
    }
    // `check` and `verify` run each action as one atomic step.
    if !fns.is_empty() {
        names.claim(
            "ExpectedSource".to_string(),
            "the expected source of a written row".to_string(),
        )?;
        domain.obligations.push(super::ir::Obligation {
            name: "OneTransaction".to_string(),
            subject: super::ir::ObligationSubject::of("transaction"),
            checked: false,
            text: "each function runs in one transaction with the reads of its rows, marks, and events: `check` and `verify` explore every use case, and every step of a split one, as one atomic action, and a run of another use case between the read and the write is a state they never explored. Hold what the function read until the write commits (SELECT .. FOR UPDATE, or serializable isolation), and write each row only where it still is what the result's `<row>_expected` (`<Row>Expected` in Go) names (UPDATE .. WHERE id = ? AND <tag> = ?; INSERT a created row only where none has its id; DELETE likewise); when a write matches no row, roll the transaction back and treat the call as NotEnabled. The condition catches a row another call created, deleted, or moved to another state; it does not catch a change to another column a condition read, to a row the function reads and does not write, or to a run mark or event it consumes, which only the held reads keep.".to_string(),
            site: None,
        });
    }
    // The run marks, and what a split use case asks of the code that stores them.
    marks.sort_by(|a, b| a.name.cmp(&b.name));
    marks.dedup();
    let mut split: Vec<String> = marks.iter().map(|m| m.usecase.clone()).collect();
    split.sort();
    split.dedup();
    for uc in &split {
        let names: Vec<&str> = marks
            .iter()
            .filter(|m| &m.usecase == uc)
            .map(|m| m.name.as_str())
            .collect();
        domain.obligations.push(super::ir::Obligation {
            name: format!("RunMarks_{uc}"),
            subject: super::ir::ObligationSubject::of("run-marks"),
            checked: false,
            text: format!(
                "{uc} runs as separate transactions linked by run marks ({}): store each mark with its row in the transaction of the step that returns it; keep at most one mark of {uc} per row and start step 1 only on a row with none; never abandon a run, but retry a step that returns NotEnabled or Rejected until it runs.",
                names.join(", ")
            ),
            site: None,
        });
    }
    // A list a `.has` / `.none` ranges over must hold every present row of its entity.
    let mut lists: Vec<String> = fns
        .iter()
        .flat_map(|f| f.inputs.iter())
        .filter_map(|i| match &i.ty {
            InputType::Rows(ty) => Some(ty.clone()),
            _ => None,
        })
        .collect();
    lists.sort();
    lists.dedup();
    for ty in lists {
        domain.obligations.push(super::ir::Obligation {
            name: format!("CompleteRows_{ty}"),
            subject: super::ir::ObligationSubject::of("complete-rows"),
            checked: false,
            text: format!(
                "a function input of {ty} rows holds every present row of the entity, read in the function's transaction: a `.has` / `.none` condition reads them all."
            ),
            site: None,
        });
    }
    for m in &marks {
        names.claim(
            m.name.clone(),
            format!("the run mark of {} at step {}", m.usecase, m.step),
        )?;
    }
    domain.marks = marks;
    domain.events = events.into_values().collect();
    let on_clock = |ty: super::ir::Scalar| {
        (fns.iter()).any(|f| {
            let now = f.clock().map(|i| &f.inputs[i].ty);
            now == Some(&InputType::Value(FieldType::Scalar(ty)))
                || f.dates.iter().any(|d| d.ty == ty)
        })
    };
    domain.calendar = super::ir::Calendar::of(
        model.clock_marks().as_ref(),
        on_clock(super::ir::Scalar::Date),
    );
    domain.fns = fns;
    domain.unstated = unstated::unstated_columns(model, ts, domain);
    domain.keys = (model.foreign_keys())
        .map(|(_, fk)| super::ir::KeyDecl {
            child: model.entities[fk.child].id.clone(),
            parent: model.entities[fk.parent].id.clone(),
            columns: fk.columns.iter().map(|(child, _)| child.clone()).collect(),
            cascade: fk.on_delete == Some(rdra_ish_core::model::RefAction::Cascade),
        })
        .collect();
    domain.skipped = skipped;
    // One error type per use case with functions: what its functions, its dispatcher, and the
    // commit of its result can fail with.
    let mut errors: Vec<super::ir::UseCaseErrorDecl> = Vec::new();
    for f in &domain.fns {
        let invalid = domain.invalid_argument_possible(f);
        match errors.iter_mut().find(|e| e.usecase == f.usecase) {
            Some(e) => {
                e.rejects |= f.all_conditions().next().is_some();
                e.invalid_argument |= invalid;
            }
            None => errors.push(super::ir::UseCaseErrorDecl {
                name: super::claim_first(
                    names,
                    [
                        format!("{}Error", type_ident(&f.usecase)),
                        format!("{}UseCaseError", type_ident(&f.usecase)),
                    ],
                    format!("the error of {}", f.usecase),
                )?,
                usecase: f.usecase.clone(),
                rejects: f.all_conditions().next().is_some(),
                invalid_argument: invalid,
            }),
        }
    }
    // A use case with an action the generator printed no function for still has an entry
    // point, which returns its error.
    for s in &domain.skipped {
        if errors.iter().any(|e| e.usecase == s.usecase) {
            continue;
        }
        errors.push(super::ir::UseCaseErrorDecl {
            name: super::claim_first(
                names,
                [
                    format!("{}Error", type_ident(&s.usecase)),
                    format!("{}UseCaseError", type_ident(&s.usecase)),
                ],
                format!("the error of {}", s.usecase),
            )?,
            usecase: s.usecase.clone(),
            rejects: false,
            invalid_argument: false,
        });
    }
    domain.errors = errors;
    // Event-only use cases have no transition to lower, hence no entry point or error
    // type. They still have an effect that the service must implement.
    for (key, uc) in &model.use_cases {
        if ts
            .actions()
            .iter()
            .any(|a| matches!(a.origin, ActionOrigin::UseCase { uc, .. } if uc == key))
        {
            continue;
        }
        let events: Vec<_> = raises_of(key).collect();
        if !events.is_empty() {
            domain.skipped.push(Skipped {
                action: uc.id.clone(),
                usecase: uc.id.clone(),
                reason: format!("raises {} without writing an entity", events.join(", ")),
            });
        }
    }
    Ok(())
}

/// The generated type of each entity, by entity id.
fn declared_types(domain: &DomainModel) -> BTreeMap<String, Declared<'_>> {
    let mut out = BTreeMap::new();
    for record in &domain.records {
        if record.kind == super::ir::RecordKind::Entity {
            out.insert(record.id.clone(), Declared::Record(record));
        }
    }
    for sum in &domain.sums {
        out.insert(sum.entity.clone(), Declared::Sum(sum));
    }
    out
}

/// The functions of one action, or why it gets none.
#[allow(clippy::too_many_arguments)]
fn functions(
    model: &SemanticModel,
    ts: &TransitionSystem,
    domain: &DomainModel,
    action: &Action,
    uc: UseCaseKey,
    declared: &BTreeMap<String, Declared<'_>>,
    raises: &[String],
    steps: Option<(u8, u8)>,
    marks: &mut Vec<super::ir::MarkDecl>,
    names: &Names,
    snake: bool,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Result<Vec<FnDecl>, String> {
    let lower = |inputs: &InputNames, marks: &mut Vec<super::ir::MarkDecl>| {
        functions_with(
            model, ts, domain, action, uc, declared, raises, steps, marks, names, inputs, site,
        )
    };
    let inputs = InputNames::new(snake);
    let mut left = marks.clone();
    let plain = lower(&inputs, &mut left);
    if let Some(apart) = inputs.apart() {
        return lower(&apart, marks);
    }
    *marks = left;
    plain
}

/// [`functions`], with the names of their inputs.
#[allow(clippy::too_many_arguments)]
fn functions_with(
    model: &SemanticModel,
    ts: &TransitionSystem,
    domain: &DomainModel,
    action: &Action,
    uc: UseCaseKey,
    declared: &BTreeMap<String, Declared<'_>>,
    raises: &[String],
    steps: Option<(u8, u8)>,
    marks: &mut Vec<super::ir::MarkDecl>,
    names: &Names,
    inputs: &InputNames,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Result<Vec<FnDecl>, String> {
    let each = each::spread(model, ts, action)?;
    let action = each.as_ref().map_or(action, |e| &e.action);
    // Whether the row of a param is one of a list, in any state.
    let in_list = |p: usize| each.as_ref().is_some_and(|e| e.is_row(p));
    printable_guards(action)?;
    // The tag var of each param's entity, when it is a state type.
    let tag_var = |p: usize| -> Option<VarId> {
        let e = action.params[p].entity;
        let Declared::Sum(sum) = type_of(model, ts, declared, e).ok()? else {
            return None;
        };
        ts.var_ids().find(|v| {
            matches!(&ts.var(*v).kind, VarKind::Column { entity, column, .. }
                if *entity == e && *column == sum.tag.wire)
        })
    };
    let clock = clock_type(model, ts, action)?;
    let (arms, column_choices) = transition_arms(ts, action, &tag_var, &in_list)?;
    let sources = param_sources(model, ts, action, declared, &arms, &in_list)?;

    let combos = combinations(&sources).len();
    if combos > MAX_COMBINATIONS {
        return Err(format!(
            "{combos} combinations of source states (more than {MAX_COMBINATIONS})"
        ));
    }
    let usecase = &model.use_cases[uc];
    let cx = ActionCx {
        model,
        ts,
        domain,
        action,
        declared,
        raises,
        site,
        usecase: &usecase.id,
        steps,
        clock,
        names: inputs,
        each: each.as_ref(),
    };
    let build = |sources: &[Vec<Source<'_>>],
                 varies: &[bool],
                 marks: &mut Vec<super::ir::MarkDecl>|
     -> Result<Vec<Built>, String> {
        let mut out = Vec::new();
        for combo in combinations(sources) {
            let picked: Vec<&Source<'_>> = combo
                .iter()
                .enumerate()
                .map(|(p, i)| &sources[p][*i])
                .collect();
            let base = combination_name(action, &picked, varies);
            let options = arm_options(&arms, &picked);
            // The params whose tag this combination chooses a target of.
            let tag_choices: Vec<usize> = options
                .iter()
                .filter(|(p, open)| open.len() > 1 && picked[*p].variant.is_some())
                .map(|(p, _)| *p)
                .collect();
            for (choice, (chosen, columns)) in
                arm_choices(&arms, &options, &picked, &column_choices)?
                    .into_iter()
                    .enumerate()
            {
                let name = choice_name(&base, &tag_choices, &chosen, &columns);
                match function(&cx, &picked, &chosen, &columns, &tag_choices, &name, marks) {
                    Ok(f) => out.push(Built {
                        combo: combo.clone(),
                        choice,
                        f,
                    }),
                    Err(Skip::Combination) => {}
                    Err(Skip::Action(reason)) => return Err(reason),
                }
            }
        }
        Ok(out)
    };

    let mut sources = sources;
    let mut varies: Vec<bool> = sources.iter().map(|s| s.len() > 1).collect();
    let mut built = build(&sources, &varies, &mut marks.clone())?;
    let mut any_state: Vec<(usize, &SumDecl)> = Vec::new();
    for (p, param) in action.params.iter().enumerate() {
        if in_list(p) {
            continue;
        }
        let Ok(&Declared::Sum(sum)) = type_of(model, ts, declared, param.entity) else {
            continue;
        };
        if sources[p].len() < 2 || !alike::in_every_state(&built, p, sum) {
            continue;
        }
        let states = sources[p].split_off(1);
        varies[p] = false;
        let one = build(&sources, &varies, &mut marks.clone())?;
        // Its shorter name can be a type's: the functions per state then keep theirs.
        let is_type = |name: &str| {
            names.0.contains_key(name) || model.events.values().any(|e| type_ident(&e.id) == name)
        };
        if (one.iter()).any(|b| is_type(&b.f.name) || is_type(&b.f.result)) {
            sources[p].extend(states);
            varies[p] = true;
            continue;
        }
        built = one;
        any_state.push((p, sum));
    }
    let mut out: Vec<FnDecl> = (build(&sources, &varies, marks)?.into_iter())
        .map(|b| b.f)
        .collect();
    if out.len() > MAX_FUNCTIONS {
        return Err(format!(
            "more than {MAX_FUNCTIONS} combinations of source states it runs from"
        ));
    }
    let at = (domain.usecases.iter())
        .find(|u| u.id == usecase.id)
        .and_then(|u| u.site.as_ref())
        .map_or_else(String::new, |site| format!(" at {site}"));
    for f in &mut out {
        f.doc
            .insert(0, format!("{} ({}){at}.", usecase.label, usecase.id));
        for (p, sum) in &any_state {
            alike::take_any_state(f, *p, sum);
        }
    }
    Ok(out)
}

/// A function, and what it was built from: the source of each param, and which choice among
/// the arms of that combination it is.
struct Built {
    combo: Vec<usize>,
    choice: usize,
    f: FnDecl,
}

/// The type of the current time the action's guards read: that of the columns they compare it
/// with or write it to. A Date and a DateTime do not compare without a time zone.
fn clock_type(
    model: &SemanticModel,
    ts: &TransitionSystem,
    action: &Action,
) -> Result<Option<super::ir::Scalar>, String> {
    fn read(p: &Pred, out: &mut Vec<VarId>) {
        match p {
            // A `@derived` date has the type of the one it moves.
            Pred::Cmp(time, _, Term::Now) | Pred::Cmp(Term::Now, _, time) => {
                time.each_leaf(&mut |leaf| {
                    if let Term::Slot { var, .. } = leaf {
                        out.push(*var);
                    }
                });
            }
            Pred::Not(p) => read(p, out),
            Pred::And(ps) | Pred::Or(ps) => ps.iter().for_each(|p| read(p, out)),
            Pred::Forall { body, .. } | Pred::Exists { body, .. } | Pred::Count { body, .. } => {
                read(body, out);
            }
            _ => {}
        }
    }
    let mut vars = Vec::new();
    for g in &action.guards {
        read(&g.pred, &mut vars);
        if let Some(dated) = dated(model, ts, g)?.filter(|d| d.reads_now()) {
            vars.push(dated.var());
        }
    }
    let mut types: Vec<_> =
        (vars.into_iter())
            .filter_map(|v| time_column(model, ts, v))
            .chain((untracked_dates(model, ts, action).into_iter()).filter_map(
                |((p, column), _)| time_type(model, ts, action.params[p].entity, &column),
            ))
            .collect();
    types.sort_by_key(|t| t.name());
    types.dedup();
    match types.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(*one)),
        _ => Err("conditions that compare `now` with a Date and with a DateTime, or `sets` that write it to both: the function takes one".into()),
    }
}

/// The type of a Date or DateTime column, by its var. Its numbers in the system are marks of
/// the model's clock, which name no date: the code takes the date from its caller.
fn time_column(
    model: &SemanticModel,
    ts: &TransitionSystem,
    var: VarId,
) -> Option<super::ir::Scalar> {
    let VarKind::Column { entity, column, .. } = &ts.var(var).kind else {
        return None;
    };
    time_type(model, ts, *entity, column)
}

/// The type of the Date or DateTime column `column` of `entity`.
fn time_type(
    model: &SemanticModel,
    ts: &TransitionSystem,
    entity: EntId,
    column: &str,
) -> Option<super::ir::Scalar> {
    let entity = &model.entities[ts.entity(entity).key];
    match entity.columns.iter().find(|c| c.name == *column)?.col_type {
        ColumnType::Date => Some(super::ir::Scalar::Date),
        ColumnType::DateTime => Some(super::ir::Scalar::DateTime),
        _ => None,
    }
}

/// The generated type of entity `e`.
fn type_of<'a, 'd>(
    model: &SemanticModel,
    ts: &TransitionSystem,
    declared: &'a BTreeMap<String, Declared<'d>>,
    e: EntId,
) -> Result<&'a Declared<'d>, String> {
    let id = &model.entities[ts.entity(e).key].id;
    declared
        .get(id)
        .ok_or_else(|| format!("entity {id} has no generated type"))
}

/// Why the action's guards cannot be printed, if they cannot.
fn printable_guards(action: &Action) -> Result<(), String> {
    if (0..action.params.len()).any(|p| action.writes_by_role(p)) {
        return Err(
            "writes a row by its role (`.role`), which the generator does not write yet".into(),
        );
    }
    for guard in &action.guards {
        match guard.why {
            GuardWhy::TransitionFrom | GuardWhy::Owner | GuardWhy::Link => {}
            // A read of what the step writes folds to the value it writes (`next_read`).
            GuardWhy::Condition { later: None, .. } => {}
            GuardWhy::Raised { .. } => {}
            GuardWhy::Clock => return Err("reads `now`".into()),
            GuardWhy::Copy => {}
            GuardWhy::Room | GuardWhy::Floor | GuardWhy::Range | GuardWhy::Sum { .. } => {}
            GuardWhy::ArmCondition { .. } => {}
            GuardWhy::Run { .. }
            | GuardWhy::Restrict { .. }
            | GuardWhy::RowsDiffer
            | GuardWhy::RolesDiffer
            | GuardWhy::AsCreated => {}
            GuardWhy::Condition { later: Some(_), .. } => {
                return Err("a condition on what a later step of the use case writes".into())
            }
        }
    }
    Ok(())
}

/// The arms each param's tag takes, `(from, to)` by value names; and the second lifecycle
/// columns whose arms share a `from`, by `(param, var)`: a choice, one function per target,
/// as for the tag.
fn transition_arms(
    ts: &TransitionSystem,
    action: &Action,
    tag_var: &dyn Fn(usize) -> Option<VarId>,
    in_list: &dyn Fn(usize) -> bool,
) -> Result<(TagArms, ColumnArms), String> {
    let mut arms: TagArms = BTreeMap::new();
    let mut column_choices: ColumnArms = BTreeMap::new();
    for effect in &action.effects {
        if let Effect::Transition {
            var,
            param,
            arms: a,
            offset: None,
        } = effect
        {
            let p = usize::from(*param);
            if in_list(p) {
                continue;
            }
            let domain = &ts.var(*var).domain;
            if domain.names().is_none() {
                return Err("a transition on a column that is not an enum".into());
            }
            let name = |v: Value| {
                domain
                    .name(v)
                    .expect("an arm names declared values")
                    .to_string()
            };
            let named: Vec<(String, String)> =
                a.iter().map(|arm| (name(arm.from), name(arm.to))).collect();
            if Some(*var) != tag_var(p) {
                // A second lifecycle column: a branch on its value, not a state type.
                let mut froms: Vec<&String> = named.iter().map(|(f, _)| f).collect();
                froms.sort();
                froms.dedup();
                if froms.len() != named.len() {
                    column_choices.insert((p, *var), named);
                }
                continue;
            }
            arms.insert(p, named);
        }
    }
    Ok((arms, column_choices))
}

/// The source states of each param.
fn param_sources<'d>(
    model: &SemanticModel,
    ts: &TransitionSystem,
    action: &Action,
    declared: &BTreeMap<String, Declared<'d>>,
    arms: &TagArms,
    in_list: &dyn Fn(usize) -> bool,
) -> Result<Vec<Vec<Source<'d>>>, String> {
    let mut sources: Vec<Vec<Source<'d>>> = Vec::new();
    for (p, param) in action.params.iter().enumerate() {
        let list = match (param.role, type_of(model, ts, declared, param.entity)?) {
            // A row of an earlier step: the step takes its run mark, and its flat row as it is
            // now where a guard reads the row (`row_params`).
            (ParamRole::Earlier { .. }, &Declared::Sum(sum)) => vec![Source {
                ty: sum.row.clone(),
                fields: sum.row_fields.clone(),
                always_null: Vec::new(),
                variant: None,
            }],
            (ParamRole::Earlier { .. }, &Declared::Record(r)) => vec![record_source(r)],
            // A row of a list, which holds flat rows.
            (_, &Declared::Record(r)) if in_list(p) => {
                let (ty, fields) = r.stored();
                vec![Source {
                    ty: ty.clone(),
                    fields: fields.clone(),
                    always_null: Vec::new(),
                    variant: None,
                }]
            }
            (_, &Declared::Sum(sum)) if in_list(p) => vec![Source {
                ty: sum.row.clone(),
                fields: sum.row_fields.clone(),
                always_null: Vec::new(),
                variant: None,
            }],
            // The row an event was raised on: read only, in any state, as its flat row.
            (ParamRole::Triggered, &Declared::Sum(sum)) => vec![Source {
                ty: sum.row.clone(),
                fields: sum.row_fields.clone(),
                always_null: Vec::new(),
                variant: None,
            }],
            (ParamRole::New, &Declared::Record(r)) => vec![record_source(r)],
            (ParamRole::New, &Declared::Sum(_)) => vec![Source {
                ty: String::new(),
                fields: Vec::new(),
                always_null: Vec::new(),
                variant: None,
            }],
            (_, &Declared::Record(r)) => vec![record_source(r)],
            (_, &Declared::Sum(sum)) => sum
                .variants
                .iter()
                .filter(|v| match arms.get(&p) {
                    Some(a) => a.iter().any(|(from, _)| *from == v.value.wire),
                    None => true,
                })
                .map(variant_source)
                .collect(),
        };
        sources.push(list);
    }
    Ok(sources)
}

/// The name of the functions of one combination of source states: the action, and
/// `From<State>And..` for each param with more than one source.
fn combination_name(action: &Action, picked: &[&Source<'_>], varies: &[bool]) -> String {
    let base = type_ident(&action.name);
    let suffix: Vec<String> = picked
        .iter()
        .zip(varies)
        .filter(|(_, v)| **v)
        .filter_map(|(s, _)| s.variant.map(|v| v.value.ident.clone()))
        .collect();
    if suffix.is_empty() {
        base
    } else {
        format!("{base}From{}", suffix.join("And"))
    }
}

/// The arms each param can take from its source: several from one state are a choice.
fn arm_options(arms: &TagArms, picked: &[&Source<'_>]) -> Vec<(usize, Vec<(String, String)>)> {
    let mut options: Vec<(usize, Vec<(String, String)>)> = Vec::new();
    for (p, a) in arms {
        let from = picked[*p].variant.map(|v| v.value.wire.clone());
        let open: Vec<(String, String)> = match &from {
            Some(from) => a.iter().filter(|(f, _)| f == from).cloned().collect(),
            None => a.clone(),
        };
        options.push((*p, open));
    }
    options
}

/// Each choice among arms of one combination, a function of its own: the arms of each tag,
/// and of each second lifecycle column with a choice, the arms to one target.
fn arm_choices(
    arms: &TagArms,
    options: &[(usize, Vec<(String, String)>)],
    picked: &[&Source<'_>],
    column_choices: &ColumnArms,
) -> Result<Vec<(TagArms, ColumnArms)>, String> {
    let mut choices: Vec<TagArms> = vec![BTreeMap::new()];
    for (p, open) in options {
        let mut next = Vec::new();
        for chosen in &choices {
            if open.len() > 1 && picked[*p].variant.is_some() {
                for arm in open {
                    let mut c = chosen.clone();
                    c.insert(*p, vec![arm.clone()]);
                    next.push(c);
                }
            } else {
                let mut c = chosen.clone();
                c.insert(*p, arms[p].clone());
                next.push(c);
            }
        }
        choices = next;
    }
    // A second lifecycle column's choice: one function per target, with the arms to it.
    let mut choices: Vec<(TagArms, ColumnArms)> =
        choices.into_iter().map(|c| (c, BTreeMap::new())).collect();
    for (&(p, var), a) in column_choices {
        let mut targets: Vec<&String> = Vec::new();
        for (_, to) in a {
            if !targets.contains(&to) {
                targets.push(to);
            }
        }
        let mut next = Vec::new();
        for (tag, columns) in &choices {
            for target in &targets {
                let mut c = columns.clone();
                c.insert(
                    (p, var),
                    a.iter().filter(|(_, to)| to == *target).cloned().collect(),
                );
                next.push((tag.clone(), c));
            }
        }
        choices = next;
    }
    if choices.len() > MAX_FUNCTIONS {
        return Err(format!(
            "{} choices among arms (more than {MAX_FUNCTIONS})",
            choices.len()
        ));
    }
    Ok(choices)
}

/// The name of the function of one choice: `base`, and `To<Target>And..` for each chosen
/// tag target, then each chosen column target.
fn choice_name(
    base: &str,
    tag_choices: &[usize],
    chosen: &TagArms,
    columns: &ColumnArms,
) -> String {
    let mut to: Vec<String> = tag_choices
        .iter()
        .filter_map(|p| chosen[p].first().map(|(_, t)| type_ident(t)))
        .collect();
    to.extend(
        columns
            .values()
            .filter_map(|a| a.first().map(|(_, t)| type_ident(t))),
    );
    if to.is_empty() {
        base.to_string()
    } else {
        format!("{base}To{}", to.join("And"))
    }
}

fn record_source(record: &RecordDecl) -> Source<'_> {
    Source {
        ty: record.name.clone(),
        fields: record.fields.clone(),
        always_null: Vec::new(),
        variant: None,
    }
}

fn variant_source(variant: &VariantDecl) -> Source<'_> {
    Source {
        ty: variant.name.clone(),
        fields: variant.fields.clone(),
        always_null: variant.always_null.iter().map(|f| f.wire.clone()).collect(),
        variant: Some(variant),
    }
}

/// Every pick of one source per param.
fn combinations(sources: &[Vec<Source<'_>>]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new()];
    for list in sources {
        let mut next = Vec::new();
        for prefix in &out {
            for i in 0..list.len() {
                let mut c = prefix.clone();
                c.push(i);
                next.push(c);
            }
        }
        out = next;
    }
    out
}

/// The declaration of the event `id`, named `name`.
fn event_decl(
    model: &SemanticModel,
    ts: &TransitionSystem,
    domain: &DomainModel,
    id: &str,
    name: String,
) -> EventDecl {
    EventDecl {
        name,
        id: id.to_string(),
        doc: model
            .events
            .values()
            .find(|e| e.id == id)
            .map(|e| vec![e.label.clone()])
            .unwrap_or_default(),
        fields: event_fields(ts, domain, id),
    }
}

/// The payload of an event: the id of each row its raise marks, by the system's `Raised`
/// vars. An event no use case raise orders anything by has none.
fn event_fields(
    ts: &TransitionSystem,
    domain: &DomainModel,
    event: &str,
) -> Vec<super::ir::EventField> {
    let mut out: Vec<super::ir::EventField> = Vec::new();
    for v in ts.var_ids() {
        let VarKind::Raised {
            entity,
            event: ev,
            handler: None,
        } = &ts.var(v).kind
        else {
            continue;
        };
        if ev != event {
            continue;
        }
        let id = ts.entity(*entity).id.clone();
        let Some(want) = domain
            .ids
            .iter()
            .find(|i| i.entity == id)
            .map(|i| i.name.clone())
        else {
            continue;
        };
        let field = super::ir::EventField {
            name: format!("{}_id", snake(&id)),
            entity: id,
            id_ty: want,
        };
        if !out.contains(&field) {
            out.push(field);
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}
