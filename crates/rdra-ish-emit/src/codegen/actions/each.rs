//! A call that changes every matching row (`updates(..).each(..)`). Its action binds neither the
//! rows nor those they name by a key, so [`spread`] gives it a param for one of each, and the
//! action is lowered as any other. [`Frame::gather`] then takes what the function does to them
//! out of it: that is done once for each row of a list.

use rdra_ish_core::lifecycle::{Arm, Each, EachTo, Guard, Param, Site, SumRow};
use rdra_ish_core::model::SetValue;

use super::*;
use crate::codegen::ir::{ChangedRows, EachDecl, EachTotal, NamedRows};

/// The action with a param for one of the matching rows, and one for each row they name.
pub(super) struct Spread {
    pub(super) action: Action,
    pub(super) child: usize,
    /// What makes a row match, read of the param `child`.
    pub(super) matches: Pred,
    /// The rows that a matching row names and adds to, each with the key that names it.
    pub(super) named: Vec<(usize, VarId)>,
    pub(super) added: Vec<Added>,
}

/// What the matching rows add to, or take from, a column of the row `param`.
pub(super) struct Added {
    pub(super) param: usize,
    pub(super) var: VarId,
    pub(super) amount: VarId,
    pub(super) minus: bool,
    pub(super) site: Site,
}

impl Spread {
    /// Whether the row of param `p` is one of several, which the function takes as flat rows.
    pub(super) fn is_row(&self, p: usize) -> bool {
        p == self.child || self.named.iter().any(|(q, _)| *q == p)
    }

    /// The place of the first of its params.
    pub(super) fn first(&self) -> usize {
        self.child
    }
}

/// The params of the rows that a call changes several of, for an action that does.
pub(super) fn spread(
    model: &SemanticModel,
    ts: &TransitionSystem,
    action: &Action,
) -> Result<Option<Spread>, String> {
    let Some(each) = action.each().cloned() else {
        return Ok(None);
    };
    let ActionOrigin::UseCase { uc, .. } = action.origin else {
        unreachable!("a use case has the `.each()` line");
    };
    let mut action = action.clone();
    action.effects.retain(|e| !matches!(e, Effect::Each(_)));
    let mut param = |entity| {
        action.params.push(Param {
            entity,
            role: ParamRole::Existing,
            via_api: None,
        });
        action.params.len() - 1
    };
    let child = param(each.child);
    let mut named: Vec<(usize, VarId)> = Vec::new();
    let mut added = Vec::new();
    for sum in &each.sums {
        let to = match sum.of {
            SumRow::Param(p) => usize::from(p),
            SumRow::Key(key) => match named.iter().find(|(_, k)| *k == key) {
                Some((p, _)) => *p,
                None => {
                    let VarKind::Owner { parent, .. } = ts.var(key).kind else {
                        unreachable!("a key names the row");
                    };
                    let p = param(parent);
                    named.push((p, key));
                    p
                }
            },
        };
        added.push(Added {
            param: to,
            var: sum.var,
            amount: sum.amount,
            minus: sum.minus,
            site: sum.site.clone(),
        });
    }
    let of_each = |e: EntId| {
        let key = ts.entity(e).key;
        (model.column_choices.iter()).find(|c| c.origin == uc && c.entity == key)
    };
    if let Some(choice) = of_each(each.child) {
        return Err(format!(
            "the caller gives {}.{} of each row of `.each`",
            model.entities[choice.entity].id, choice.column
        ));
    }
    action.effects.extend(sets(ts, &each, child)?);
    let at = u8::try_from(child).expect("an action binds few rows");
    // A time that the call sets is a value of the caller, which a guard holds to the clock.
    for set in &each.sets {
        if !sets_time(model, ts, uc, set.var) {
            continue;
        }
        let EachTo::Lit(value) = set.to else {
            continue;
        };
        let next = Term::Slot {
            var: set.var,
            at: At::Next(at),
        };
        action.guards.push(Guard {
            pred: Pred::Cmp(next, TsCmp::Eq, Term::Lit(value)),
            why: GuardWhy::Copy,
            site: set.site.clone(),
        });
    }
    Ok(Some(Spread {
        matches: each.matches_at(at),
        action,
        child,
        named,
        added,
    }))
}

/// Whether a line of `uc` sets the column of `var` to a time.
fn sets_time(model: &SemanticModel, ts: &TransitionSystem, uc: UseCaseKey, var: VarId) -> bool {
    let VarKind::Column { entity, column, .. } = &ts.var(var).kind else {
        return false;
    };
    let entity = ts.entity(*entity).key;
    (model.column_effects.iter()).any(|ce| {
        (ce.origin, ce.entity, &ce.column) == (uc, entity, column)
            && matches!(ce.value, SetValue::Time { .. })
    })
}

/// The writes of `each` to one matching row, the one at param `child`.
fn sets(ts: &TransitionSystem, each: &Each, child: usize) -> Result<Vec<Effect>, String> {
    let param = u8::try_from(child).expect("an action binds few rows");
    (each.sets.iter())
        .map(|set| {
            if let VarKind::Raised { event, .. } = &ts.var(set.var).kind {
                return Err(format!(
                    "raises {event} once for each row of `.each`, which its handlers read"
                ));
            }
            Ok(match &set.to {
                EachTo::Lit(v) => Effect::Assign {
                    var: set.var,
                    param,
                    rhs: Rhs::Lit(*v),
                    site: set.site.clone(),
                },
                EachTo::Arms(arms) => Effect::Transition {
                    var: set.var,
                    param,
                    arms: arms.clone(),
                    offset: None,
                },
            })
        })
        .collect()
}

/// The value that every one of `arms` goes to, if it is one.
pub(super) fn one_target(arms: &[Arm]) -> Option<Value> {
    let first = arms.first()?.to;
    arms.iter().all(|a| a.to == first).then_some(first)
}

/// What a function does to the rows of one list, as [`Frame::gather`] finds it.
pub(super) struct Gathered {
    pub(super) each: EachDecl,
    /// The rows at the function's own places after those it keeps.
    pub(super) elems: Vec<RowParam>,
}

/// The parts of a function that [`gather`] moves what it does to each row out of.
pub(super) struct Parts<'f> {
    pub(super) rows: &'f mut Vec<RowParam>,
    pub(super) outputs: &'f mut Vec<RowOut>,
    pub(super) conditions: &'f mut Vec<CondGuard>,
    pub(super) inputs: &'f mut Vec<FnInput>,
}

/// Takes what the function does to the rows of `spread` out of `parts`. `matches` is the
/// condition of a matching row, `keys` that each row names the one of each of `spread.named`, and
/// `totals` the numbers that the matching rows come to, each with the param of the row it is
/// added to.
pub(super) fn gather(
    spread: &Spread,
    parts: Parts<'_>,
    matches: Expr,
    keys: Vec<Expr>,
    totals: Vec<(usize, EachTotal)>,
) -> Gathered {
    let Parts {
        rows,
        outputs,
        conditions,
        inputs,
    } = parts;
    let kept = (rows.iter())
        .position(|r| r.param == Some(spread.first()))
        .expect("the function takes the rows");
    let elems = rows.split_off(kept);
    let mut changed = |p: usize| {
        let k = (elems.iter().position(|r| r.param == Some(p))).expect("the row is a param");
        let row = &elems[k];
        let input = input_index(
            inputs,
            format!("{}_rows", snake(&row.entity)),
            InputType::Rows(row.ty.clone()),
            format!(
                "Every present {} row: the function keeps those its keys link.",
                row.entity
            ),
        );
        let at = (outputs.iter().position(|o| o.param == p)).expect("the function writes the row");
        let OutKind::Row { fields, .. } = outputs.remove(at).kind else {
            unreachable!("`.each` deletes no row");
        };
        ChangedRows {
            field: inputs[input].name.clone(),
            input,
            elem: kept + k,
            writes: fields,
        }
    };
    let mut each = EachDecl {
        rows: changed(spread.child),
        matches,
        totals: Vec::new(),
        named: Vec::new(),
    };
    for ((p, _), key) in spread.named.iter().zip(keys) {
        each.named.push(NamedRows {
            rows: changed(*p),
            key,
            totals: Vec::new(),
            conditions: Vec::new(),
        });
    }
    for (p, total) in totals {
        match spread.named.iter().position(|(q, _)| *q == p) {
            Some(n) => each.named[n].totals.push(total),
            None => each.totals.push(total),
        }
    }
    let own: Vec<CondGuard> = std::mem::take(conditions);
    for mut c in own {
        let of = (each.named.iter()).position(|n| c.expr.reads_row(n.rows.elem));
        if let Some(n) = of {
            each.named[n].conditions.push(c);
            continue;
        }
        let child = &each.rows;
        if c.expr.reads_row(child.elem) {
            let body = Expr::Or(vec![Expr::Not(Box::new(each.matches.clone())), c.expr]);
            c.expr = Expr::Forall {
                input: child.input,
                elem: child.elem,
                body: Box::new(body),
            };
        }
        conditions.push(c);
    }
    Gathered { each, elems }
}
