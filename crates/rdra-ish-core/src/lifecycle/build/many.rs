//! `creates(UC, Child).many()` (docs/state-derivation.md, "Several rows"): one call of the use
//! case creates one row of the child or more, each under the row of the parent it creates.
//!
//! An action binds one row per entity it writes, so a call is a run of steps: the use case's
//! own action creates the parent and the first child, and `<UC>_more_<Child>` adds one child to
//! the same parent. A run mark on the parent (`VarKind::Run`) says whether the call adds
//! another; each step chooses it, so a call ends after any number of rows, and where no step is
//! left the system stands as it does after a call of that many rows. The added step also asks
//! that the parent is as the call left it. A step of another use case in between that leaves
//! the parent alone could as well have run after the call, and one that reads which rows the
//! parent has ends the call. So every state a call of `k` rows
//! gives is a state of the system, and a rule that holds in all of them holds after every call.
//!
//! A row the call updates and the child has a key to (`updates(PlaceOrder, Product)`) is one for
//! each child: the added step binds its own and applies the updates to it. A step of another use
//! case that writes that row between two children may let the next one run where a call in one
//! transaction is refused, so the system can have states no such call gives. It misses none.
//!
//! A column of the parent that a value of the child is added to (`sets(PlaceOrder, Order.total ==
//! Order.total + Line.amount)`) takes that of each child: the added step adds its own to what the
//! parent holds. A step of another use case that reads or writes that column ends the call, as a
//! count of the children does.

use std::collections::HashMap;

use super::{first_buc, ActionDraft, Builder};
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::narrow::id8;
use crate::lifecycle::types::{
    ActId, Action, ActionOrigin, Arm, At, Choice, CmpOp, Domain, Effect, EntId, Guard, GuardWhy,
    InvText, ModelRef, ParamRole, Pred, Rhs, Site, Term, Value, VarId, VarKind,
};
use crate::model::{EntityKey, NodeRef, RelKind, UseCaseKey};
use crate::tx::infer_usecase_transactions;
use rdra_ish_syntax::ast::Kind;

/// The run mark of a parent whose call may add a row.
const OPEN: Value = Value(1);

impl Builder<'_> {
    /// The mark and the added step of each `.many()` line whose use case has an action. Runs
    /// after the marks of events, since the added step is derived from the whole action.
    pub(super) fn many_creates(&mut self) {
        let model = self.model;
        if model.many_creates.is_empty() {
            return;
        }
        for utx in infer_usecase_transactions(model) {
            let uc = utx.usecase;
            if !self.uc_actions.contains_key(&uc) {
                continue;
            }
            let lines: Vec<(NodeRef, EntityKey)> = (utx.writes())
                .map(|w| {
                    (
                        w.via_api.map_or(NodeRef::UseCase(uc), NodeRef::Api),
                        w.entity,
                    )
                })
                .filter(|line| model.many_creates.contains(line))
                .collect();
            for (from, child) in lines {
                let site = self.creates_site(&from, child);
                if let Err(why) = self.many_create(uc, child, &site) {
                    let diag = StateDiag::UnsupportedMany {
                        usecase: model.use_cases[uc].id.clone(),
                        entity: model.entities[child].id.clone(),
                        why,
                        site,
                    };
                    self.diag(vec![child], diag);
                }
            }
        }
        self.readers_end_calls();
    }

    /// A step that reads which rows of the child a parent has, as a count does, runs after the
    /// call and not between two of its rows: it ends the call on each parent it binds, which
    /// then has all the rows it gets. So does a step that reads or writes a total the rows add
    /// to, which would change after it.
    fn readers_end_calls(&mut self) {
        let mut calls = Vec::new();
        for id in self.more_actions.values().flatten() {
            let a = &self.ts.actions[id.index()];
            let mark = a.effects.iter().find_map(|eff| match eff {
                Effect::Choose { var, param: 1, .. }
                    if matches!(self.ts.vars[var.index()].kind, VarKind::Run { .. }) =>
                {
                    Some(*var)
                }
                _ => None,
            });
            if let Some(mark) = mark {
                let entities = (a.params[0].entity, a.params[1].entity);
                calls.push((entities, mark, totals(a, 1, 0), a.site.clone()));
            }
        }
        calls.sort_by_key(|((child, _), mark, ..)| (mark.index(), child.index()));
        for ((child, parent), mark, totals, site) in calls {
            for a in &mut self.ts.actions {
                let of_total = (a.guards.iter().flat_map(|g| g.pred.terms()))
                    .any(|t| is_slot_of(t, &totals))
                    || a.effects.iter().any(|eff| match eff {
                        Effect::Assign { var, .. }
                        | Effect::Transition { var, .. }
                        | Effect::Choose { var, .. } => totals.contains(var),
                        _ => false,
                    });
                let counts = (a.guards.iter().flat_map(|g| g.pred.nodes())).any(|p| {
                    matches!(
                        p,
                        Pred::Forall { entity, .. }
                        | Pred::Exists { entity, .. }
                        | Pred::Count { entity, .. } if *entity == child
                    )
                });
                if !counts && !of_total {
                    continue;
                }
                for p in 0..id8(a.params.len()) {
                    let param = a.params[usize::from(p)];
                    let written = (a.effects.iter()).any(|eff| match eff {
                        Effect::Assign { var, param: q, .. }
                        | Effect::Choose { var, param: q, .. } => (*var, *q) == (mark, p),
                        _ => false,
                    });
                    if param.entity == parent && param.role != ParamRole::New && !written {
                        a.effects.push(Effect::Assign {
                            var: mark,
                            param: p,
                            rhs: Rhs::Lit(Value(0)),
                            site: site.clone(),
                        });
                    }
                }
            }
        }
    }

    /// The rows of one call differ on each unique set that names their parent: the call takes
    /// them as one list, which it refuses with two rows of one key. A set the call gives no
    /// value of its own gets no guard, so the rule over it reports the second row, and so does
    /// a set without the parent, on which rows of two calls can agree.
    pub(super) fn rows_of_a_call_differ(&mut self) {
        let mut found = Vec::new();
        for id in self.more_actions.values().flatten() {
            let a = &self.ts.actions[id.index()];
            let child = a.params[0].entity;
            let given = |v: VarId, by_call: bool| {
                a.effects.iter().any(|eff| match eff {
                    Effect::Assign {
                        var,
                        param: 0,
                        rhs: Rhs::Param(q),
                        ..
                    } => *var == v && by_call == (*q != 1),
                    Effect::Choose { var, param: 0, .. } => *var == v && by_call,
                    _ => false,
                })
            };
            for inv in &self.ts.invariants {
                if !matches!(inv.text, InvText::UniqueSet { .. }) || inv.binders[0] != child {
                    continue;
                }
                let vars: Vec<VarId> = (inv.body.terms())
                    .filter_map(|t| match t {
                        Term::Slot { var, .. } => Some(*var),
                        _ => None,
                    })
                    .collect();
                if vars.iter().any(|v| given(*v, false)) && vars.iter().any(|v| given(*v, true)) {
                    let pred = Pred::Forall {
                        entity: child,
                        body: Box::new(unlike_new_row(&inv.body, a)),
                    };
                    let guard = Guard {
                        pred,
                        why: GuardWhy::RowsDiffer,
                        site: a.site.clone(),
                    };
                    found.push((*id, guard));
                }
            }
        }
        for (id, guard) in found {
            self.ts.actions[id.index()].guards.push(guard);
        }
    }

    fn creates_site(&self, from: &NodeRef, child: EntityKey) -> Site {
        let (i, line) = (self.model.relations.iter().enumerate())
            .find(|(_, r)| {
                r.kind == RelKind::Creates && r.from == *from && r.to == NodeRef::Entity(child)
            })
            .expect("a `.many()` stands on a `creates` line");
        Site::new(ModelRef::Relation(i), &line.site)
    }

    fn many_create(&mut self, uc: UseCaseKey, child: EntityKey, site: &Site) -> Result<(), String> {
        let model = self.model;
        let id = &model.use_cases[uc].id;
        let child_id = &model.entities[child].id;
        let e = self.ent_of[&child];
        let acts = self.uc_actions[&uc].clone();
        let split = |a: &ActId| {
            matches!(
                self.ts.actions[a.index()].origin,
                ActionOrigin::UseCase { step: Some(_), .. }
            )
        };
        if acts.iter().any(split) {
            return Err(format!("{id} runs as several transactions"));
        }
        // The copies of a use case several events trigger differ in the event's guard alone.
        let whole = self.ts.actions[acts[0].index()].clone();
        let row = (whole.params.iter())
            .position(|p| p.entity == e && p.role == ParamRole::New)
            .map(id8)
            .ok_or_else(|| format!("{id} creates no {child_id} row"))?;
        let (parent, link) = self.created_parent(&whole, row).ok_or_else(|| {
            format!("{id} creates no row a {child_id} belongs to: create the parent there too")
        })?;
        if self.one_to_one(link) {
            return Err(format!(
                "a {} has one {child_id} row",
                self.ts.entities[whole.params[usize::from(parent)].entity.index()].id
            ));
        }
        let parent_entity = whole.params[usize::from(parent)].entity;
        let mark = (self.mark_calls).then(|| self.open_mark(uc, parent_entity, &acts, site));
        let mut added = ActionDraft::default();
        // The params of `whole` the added step binds too, by their index there.
        let mut kept: HashMap<u8, u8> = HashMap::new();
        kept.insert(row, added.param(e, ParamRole::New));
        added.params[0].via_api = whole.params[usize::from(row)].via_api;
        let totals = totals(&whole, parent, row);
        let sees = |g: &Guard| {
            let GuardWhy::Condition { cond, .. } = g.why else {
                return false;
            };
            let body = self.model.conditions[cond].body.as_ref();
            body.is_some_and(|b| (b.conds.iter()).any(|c| c.seen_version(self.model).is_some()))
        };
        if whole.guards.iter().any(sees) {
            return Err("a condition reads the version the caller saw, which the call takes once, of one row".to_string());
        }
        self.one_value_per_call(uc, child, (&whole, parent, row), &totals)?;
        // The step writes the parent's mark and its totals, and without either only reads the
        // parent.
        let VarKind::Owner { fk, .. } = self.ts.vars[link.index()].kind else {
            unreachable!("a key links the child");
        };
        let role = match (mark, totals.is_empty()) {
            (None, true) => ParamRole::Parent { key: fk },
            _ => ParamRole::Existing,
        };
        kept.insert(parent, added.param(parent_entity, role));
        // The rows the call updates once for each child: the child's other parents.
        let mut updated: Vec<u8> = Vec::new();
        for eff in &whole.effects {
            if effect_param(eff) != Some(row) {
                continue;
            }
            if let Effect::Assign {
                rhs: Rhs::Param(q), ..
            } = eff
            {
                if !kept.contains_key(q) {
                    let p = whole.params[usize::from(*q)];
                    if !matches!(p.role, ParamRole::Parent { .. }) {
                        if let Some(why) = one_per_call(&whole, parent, *q) {
                            return Err(format!(
                                "its {} row is one {id} {why}, and each {child_id} row would need its own",
                                self.ts.entities[p.entity.index()].id
                            ));
                        }
                        updated.push(*q);
                    }
                    kept.insert(*q, added.param(p.entity, p.role));
                }
            }
            added.effects.push(rebind_effect(eff, &kept));
        }
        for eff in &whole.effects {
            if !effect_param(eff).is_some_and(|p| updated.contains(&p)) {
                continue;
            }
            if let Effect::Assign {
                rhs: Rhs::Param(q), ..
            } = eff
            {
                if !kept.contains_key(q) {
                    return Err(format!(
                        "a row {id} updates for each {child_id} is linked to a {} row of the call",
                        self.ts.entities[whole.params[usize::from(*q)].entity.index()].id
                    ));
                }
            }
            added.effects.push(rebind_effect(eff, &kept));
        }
        for eff in &whole.effects {
            if matches!(eff, Effect::Choose { var, param, .. } if *param == parent && totals.contains(var))
            {
                added.effects.push(rebind_effect(eff, &kept));
            }
        }
        let per_row =
            |t: &Term| row_read(t).is_some_and(|q| differs_per_row(&whole, parent, row, q));
        let changed = |t: &Term| per_row(t) || is_slot_of(t, &totals);
        let bound = |t: &Term| row_read(t).is_none_or(|q| kept.contains_key(&q));
        // What each guard asks of the step. What the call adds to the parent once is in it when
        // the first row is.
        let asked: Vec<(&Guard, Pred)> = (whole.guards.iter())
            .filter(|g| own_sum(g, parent).is_none_or(|var| totals.contains(&var)))
            .filter_map(|g| Some((g, asked_of_each(&g.pred, &changed, &bound)?)))
            .collect();
        for (_, pred) in &asked {
            if pred.nodes().any(|p| quantified(p) == Some(parent_entity)) {
                let parent = &self.ts.entities[parent_entity.index()].id;
                return Err(format!(
                    "a condition on each {child_id} row looks for {parent} rows, and from the second row on it would find the one {id} creates"
                ));
            }
        }
        // A row of the call that a guard reads beside the row the step adds or a total, such as
        // the credit of the order's customer.
        let read: Vec<u8> = (asked.iter())
            .flat_map(|(_, pred)| pred.terms().filter_map(row_read))
            .collect();
        let mut limited = Vec::new();
        for q in read {
            if kept.contains_key(&q) {
                continue;
            }
            let p = whole.params[usize::from(q)];
            let key = whole.effects.iter().find_map(|eff| match eff {
                Effect::Assign {
                    var,
                    param,
                    rhs: Rhs::Param(to),
                    ..
                } if (*param, *to) == (parent, q) => Some(*var),
                _ => None,
            });
            let (Some(var), ParamRole::Parent { .. }) = (key, p.role) else {
                return Err(format!(
                    "a condition on each row or on a total of the call reads a {} row that the call writes or that the {} it creates has no key to",
                    self.ts.entities[p.entity.index()].id,
                    self.ts.entities[parent_entity.index()].id,
                ));
            };
            let bound = added.param(p.entity, p.role);
            kept.insert(q, bound);
            limited.push(Guard {
                pred: Pred::Cmp(
                    slot(var, kept[&parent]),
                    CmpOp::Eq,
                    Term::Index(At::Param(bound)),
                ),
                why: GuardWhy::Owner,
                site: self.ts.vars[var.index()].site.clone(),
            });
        }
        added.guards = (asked.iter())
            .map(|(g, pred)| Guard {
                pred: rebind(pred, &|at| match at {
                    At::Param(p) => At::Param(kept[&p]),
                    At::Next(p) => At::Next(kept[&p]),
                    At::Bound(b) => At::Bound(b),
                }),
                why: g.why,
                site: g.site.clone(),
            })
            .collect();
        added.guards.extend(limited);
        let at = kept[&parent];
        added
            .guards
            .extend(self.as_created(&whole, parent, at, mark, site));
        if let Some(mark) = mark {
            added.guards.push(Guard {
                pred: is(mark, at, OPEN),
                why: GuardWhy::Run { step: OPEN.0 },
                site: site.clone(),
            });
            added.effects.push(open_or_done(mark, at, site));
        }
        let buc = first_buc(model, uc);
        self.more_actions
            .entry(uc)
            .or_default()
            .push(ActId::at(self.ts.actions.len()));
        self.ts.actions.push(Action {
            name: format!("{id}_more_{child_id}"),
            source: ActId::at(0),
            origin: ActionOrigin::UseCase {
                uc,
                buc,
                step: None,
                trigger: None,
                more: Some(child),
            },
            site: site.clone(),
            params: added.params,
            guards: added.guards,
            effects: added.effects,
        });
        Ok(())
    }

    /// A guard or a copy of the call reads a total after the last row, and each step here after
    /// its own. The two agree on an upper limit of a total that only grows, and on a lower limit
    /// of one that only shrinks. Any other read is refused.
    fn one_value_per_call(
        &self,
        uc: UseCaseKey,
        child: EntityKey,
        (whole, parent, row): (&Action, u8, u8),
        totals: &[VarId],
    ) -> Result<(), String> {
        // One value for the whole call.
        let fixed = |t: &Term| {
            !is_slot_of(t, totals)
                && row_read(t).is_none_or(|q| !differs_per_row(whole, parent, row, q))
        };
        for total in totals {
            let is_own = |g: &Guard| g.sum().is_some_and(|s| is_slot_of(&s.after, &[*total]));
            let minus =
                (whole.guards.iter()).any(|g| is_own(g) && g.why == GuardWhy::Sum { minus: true });
            let early = (whole.guards.iter())
                .find(|g| !is_own(g) && !holds_until_last(&g.pred, *total, minus, &fixed));
            let Some(g) = early else { continue };
            let model = self.model;
            let (usecase, child) = (&model.use_cases[uc].id, &model.entities[child].id);
            let order = whole.params[usize::from(parent)].entity;
            let total = format!(
                "{}.{}",
                self.ts.entities[order.index()].id,
                self.ts.var_name(*total)
            );
            let what = match g.why {
                GuardWhy::Condition { cond, .. } | GuardWhy::ArmCondition { cond } => {
                    format!("the condition `{}` reads", model.conditions[cond].id)
                }
                GuardWhy::Range => "a `@range` limits".to_string(),
                _ => format!("another column of {usecase} takes"),
            };
            let (limit, side) = match minus {
                true => ("a lower limit", "subtracts from"),
                false => ("an upper limit", "adds to"),
            };
            return Err(format!(
                "{what} `{total}`, which each {child} row {side}, before the last row is in: only {limit} can be checked in the call. Check it in the use case that comes next"
            ));
        }
        Ok(())
    }

    /// The param of the created row that `row` is linked to, and the key's var.
    fn created_parent(&self, a: &Action, row: u8) -> Option<(u8, VarId)> {
        a.effects.iter().find_map(|eff| match eff {
            Effect::Assign {
                var,
                param,
                rhs: Rhs::Param(q),
                ..
            } if *param == row && a.params[usize::from(*q)].role == ParamRole::New => {
                Some((*q, *var))
            }
            _ => None,
        })
    }

    fn one_to_one(&self, owner: VarId) -> bool {
        let VarKind::Owner { fk, .. } = self.ts.vars[owner.index()].kind else {
            return false;
        };
        (self.model.foreign_keys()).any(|(id, key)| id == fk && key.unique())
    }

    /// The run mark of the use case on the parent, which every copy of its action sets to one
    /// of the two: made by its first `.many()` line.
    fn open_mark(&mut self, uc: UseCaseKey, parent: EntId, acts: &[ActId], site: &Site) -> VarId {
        if let Some(var) = self.run_marks.get(&(uc, parent)) {
            return *var;
        }
        let id = &self.model.use_cases[uc].id;
        let var = self.push_var(
            VarKind::Run {
                entity: parent,
                usecase: id.clone(),
            },
            Domain::Enum(vec!["none".to_string(), "1".to_string()]),
            Value(0),
            Site::new(
                ModelRef::UseCase(uc),
                &self.model.decl_sites.located(Kind::UseCase, id),
            ),
        );
        self.run_marks.insert((uc, parent), var);
        for act in acts {
            let a = &mut self.ts.actions[act.index()];
            let p = (a.params.iter())
                .position(|p| p.entity == parent && p.role == ParamRole::New)
                .expect("each copy creates the parent");
            a.effects.push(open_or_done(var, id8(p), site));
        }
        var
    }

    /// The parent's vars are what `whole` gives a row it creates, as far as it gives one value
    /// or one of a list: guards on the added step's param `at`.
    fn as_created(
        &self,
        whole: &Action,
        parent: u8,
        at: u8,
        mark: Option<VarId>,
        site: &Site,
    ) -> Vec<Guard> {
        let entity = whole.params[usize::from(parent)].entity;
        let vars = (self.ts.vars.iter().enumerate())
            .filter(|(_, v)| {
                v.kind.entity() == Some(entity) && !matches!(v.kind, VarKind::Exists(_))
            })
            .map(|(i, v)| (VarId::at(i), v.base));
        let mut out = Vec::new();
        for (var, base) in vars.filter(|(var, _)| Some(*var) != mark) {
            let writes = (whole.effects.iter()).find(|eff| match eff {
                Effect::Assign { var: v, param, .. }
                | Effect::Transition { var: v, param, .. }
                | Effect::Choose { var: v, param, .. } => (*v, *param) == (var, parent),
                _ => false,
            });
            let mut values = match writes {
                None => vec![base],
                Some(Effect::Assign {
                    rhs: Rhs::Lit(v), ..
                }) => vec![*v],
                Some(Effect::Transition { arms, .. }) => (arms.iter())
                    .filter(|arm| arm.from == base)
                    .map(|arm| arm.to)
                    .collect(),
                Some(Effect::Choose {
                    values,
                    numbers: None,
                    ..
                }) => values.iter().map(|c| c.value).collect(),
                // Any row of a parent, or any number.
                Some(_) => continue,
            };
            // An arm the base value has none of, or a guarded one, leaves it.
            let stays = |arms: &[Arm]| {
                let mut from_base = arms.iter().filter(|arm| arm.from == base).peekable();
                from_base.peek().is_none() || from_base.any(|arm| !arm.conds.is_empty())
            };
            if matches!(writes, Some(Effect::Transition { arms, .. }) if stays(arms)) {
                values.push(base);
            }
            let pred = match values.as_slice() {
                [v] => is(var, at, *v),
                _ => Pred::In(slot(var, at), values.into_iter().map(Term::Lit).collect()),
            };
            out.push(Guard {
                pred,
                why: GuardWhy::AsCreated,
                site: site.clone(),
            });
        }
        out
    }
}

fn slot(var: VarId, at: u8) -> Term {
    Term::Slot {
        var,
        at: At::Param(at),
    }
}

fn is(var: VarId, at: u8, value: Value) -> Pred {
    Pred::Cmp(slot(var, at), CmpOp::Eq, Term::Lit(value))
}

/// The call adds another row, or is done.
fn open_or_done(var: VarId, param: u8, site: &Site) -> Effect {
    Effect::Choose {
        var,
        param,
        values: [Value(0), OPEN]
            .map(|value| Choice {
                value,
                site: Some(site.clone()),
                conds: Vec::new(),
            })
            .to_vec(),
        numbers: None,
    }
}

/// The columns of the row `parent`, which `whole` creates, that a value of its row `row` is
/// added to, or one of another row that `row` has a key to, such as the price of a line's
/// product: each row of the call adds its own.
fn totals(whole: &Action, parent: u8, row: u8) -> Vec<VarId> {
    let per_row = |t: &Term| row_read(t).is_some_and(|q| differs_per_row(whole, parent, row, q));
    (whole.guards.iter())
        .filter_map(|g| Some((own_sum(g, parent)?, g.sum()?.amount)))
        .filter_map(|(var, amount)| per_row(&amount).then_some(var))
        .collect()
}

/// The column of the created row `parent` that `g` adds a value to, from where it starts.
fn own_sum(g: &Guard, parent: u8) -> Option<VarId> {
    let sum = g.sum()?;
    match (sum.before, sum.after) {
        (
            Term::Slot {
                var: before,
                at: At::Param(from),
            },
            Term::Slot {
                var,
                at: At::Next(to),
            },
        ) if (before, from, to) == (var, parent, parent) => Some(var),
        _ => None,
    }
}

/// Whether the param `q` of `whole` may be another row for each row `row` of the call: `row`
/// itself, or one it has a key to, but for the `parent` they share.
fn differs_per_row(whole: &Action, parent: u8, row: u8, q: u8) -> bool {
    q == row
        || q != parent
            && whole.effects.iter().any(|eff| {
                matches!(eff, Effect::Assign { param, rhs: Rhs::Param(to), .. }
                    if (*param, *to) == (row, q))
            })
}

/// Whether `pred`, once false for a value of `total`, stays false as the rows of a call add to it
/// (take from it, for `minus`), so that checking it at each row is checking it at the last.
/// `fixed` says which terms have one value for the whole call.
fn holds_until_last(pred: &Pred, total: VarId, minus: bool, fixed: &dyn Fn(&Term) -> bool) -> bool {
    let reads = |t: &Term| is_slot_of(t, &[total]);
    let still = |t: &Term| t.leaves().all(fixed);
    match pred {
        Pred::And(parts) | Pred::Or(parts) => {
            (parts.iter()).all(|p| holds_until_last(p, total, minus, fixed))
        }
        // `total < b` limits it from above, and `a < total` from below.
        Pred::Cmp(a, op, b) if reads(a) && still(b) => match minus {
            false => matches!(op, CmpOp::Lt | CmpOp::Le),
            true => matches!(op, CmpOp::Gt | CmpOp::Ge),
        },
        Pred::Cmp(a, op, b) if reads(b) && still(a) => match minus {
            false => matches!(op, CmpOp::Gt | CmpOp::Ge),
            true => matches!(op, CmpOp::Lt | CmpOp::Le),
        },
        other => !other.terms().any(reads),
    }
}

fn is_slot_of(term: &Term, vars: &[VarId]) -> bool {
    matches!(term, Term::Slot { var, .. } if vars.contains(var))
}

/// The param of the step whose row `term` reads, a calculated number the row of its columns.
fn row_read(term: &Term) -> Option<u8> {
    match term {
        Term::Arith(_) => term.leaves().find_map(row_read),
        Term::Slot {
            at: At::Param(q) | At::Next(q),
            ..
        }
        | Term::Index(At::Param(q) | At::Next(q)) => Some(*q),
        _ => None,
    }
}

/// Why the row `q`, which `whole` writes beside the row `parent` it creates, is one for the
/// whole call and not one for each child: `None` when it only updates the row and gives no row
/// but the child a key to it.
fn one_per_call(whole: &Action, parent: u8, q: u8) -> Option<&'static str> {
    if whole.params[usize::from(q)].role != ParamRole::Existing {
        return Some("creates");
    }
    if whole.effects.contains(&Effect::Delete { param: q }) {
        return Some("deletes");
    }
    let of_parent = whole.effects.iter().any(|eff| {
        matches!(eff, Effect::Assign { param, rhs: Rhs::Param(to), .. } if (*param, *to) == (parent, q))
    });
    of_parent.then_some("links to the row it creates")
}

fn effect_param(eff: &Effect) -> Option<u8> {
    match eff {
        Effect::Create { param }
        | Effect::Delete { param }
        | Effect::Assign { param, .. }
        | Effect::Transition { param, .. }
        | Effect::Choose { param, .. } => Some(*param),
        Effect::Tick | Effect::Each(_) => None,
    }
}

fn rebind_effect(eff: &Effect, kept: &HashMap<u8, u8>) -> Effect {
    let mut out = eff.clone();
    match &mut out {
        Effect::Assign { param, rhs, .. } => {
            *param = kept[param];
            if let Rhs::Param(q) = rhs {
                *q = kept[q];
            }
        }
        Effect::Create { param }
        | Effect::Delete { param }
        | Effect::Transition { param, .. }
        | Effect::Choose { param, .. } => *param = kept[param],
        // `.each()` is built after `.many()`, and no use case has both.
        Effect::Tick | Effect::Each(_) => {}
    }
    out
}

/// The body of a unique rule over two rows, read of the row `a` creates (param 0) and a
/// present one: a key the step links reads as the row it names.
fn unlike_new_row(body: &Pred, a: &Action) -> Pred {
    let Pred::Or(parts) = body else {
        unreachable!("a unique rule is a list of ways two rows differ");
    };
    let linked = |v: &VarId| {
        a.effects.iter().find_map(|eff| match eff {
            Effect::Assign {
                var,
                param: 0,
                rhs: Rhs::Param(q),
                ..
            } if var == v => Some(*q),
            _ => None,
        })
    };
    let parts = parts.iter().filter_map(|part| match part {
        // The new row is none of the present ones.
        Pred::Cmp(Term::Index(_), CmpOp::Eq, Term::Index(_)) => None,
        Pred::Cmp(Term::Slot { var, .. }, CmpOp::Ne, Term::Slot { var: other, .. })
            if var == other && linked(var).is_some() =>
        {
            let names = Pred::Cmp(
                Term::Slot {
                    var: *var,
                    at: At::Bound(0),
                },
                CmpOp::Eq,
                Term::Index(At::Param(linked(var)?)),
            );
            Some(Pred::Not(Box::new(names)))
        }
        part => Some(rebind(part, &|at| match at {
            At::Bound(0) => At::Next(0),
            _ => At::Bound(0),
        })),
    });
    Pred::Or(parts.collect())
}

/// The part of the guard `pred` that a further row of the call asks again: each conjunct that
/// reads what the step changes (`changed`: a row it adds, a total), and each without a
/// quantifier that reads only rows the step binds (`bound`). Any other has one answer for the
/// call, which its first row asked for, before the call wrote a row of its own.
fn asked_of_each(
    pred: &Pred,
    changed: &dyn Fn(&Term) -> bool,
    bound: &dyn Fn(&Term) -> bool,
) -> Option<Pred> {
    if let Pred::And(parts) = pred {
        let parts: Vec<Pred> = (parts.iter())
            .filter_map(|p| asked_of_each(p, changed, bound))
            .collect();
        return (!parts.is_empty()).then_some(Pred::And(parts));
    }
    let asks = pred.terms().any(changed)
        || pred.nodes().all(|p| quantified(p).is_none()) && pred.terms().all(bound);
    asks.then(|| pred.clone())
}

/// The entity whose rows `pred` itself looks through, when it is a quantifier.
fn quantified(pred: &Pred) -> Option<EntId> {
    match pred {
        Pred::Forall { entity, .. } | Pred::Exists { entity, .. } | Pred::Count { entity, .. } => {
            Some(*entity)
        }
        _ => None,
    }
}

/// `pred` with each slot it reads moved by `at`.
pub(in crate::lifecycle::build) fn rebind(pred: &Pred, at: &impl Fn(At) -> At) -> Pred {
    let term = |t: &Term| {
        t.map_leaves(&mut |t| match t {
            Term::Slot { var, at: a } => Term::Slot {
                var: *var,
                at: at(*a),
            },
            Term::Index(a) => Term::Index(at(*a)),
            other => other.clone(),
        })
    };
    let each = |parts: &[Pred]| parts.iter().map(|p| rebind(p, at)).collect();
    match pred {
        Pred::Cmp(a, op, b) => Pred::Cmp(term(a), *op, term(b)),
        Pred::In(a, values) => Pred::In(term(a), values.iter().map(term).collect()),
        Pred::Not(p) => Pred::Not(Box::new(rebind(p, at))),
        Pred::And(parts) => Pred::And(each(parts)),
        Pred::Or(parts) => Pred::Or(each(parts)),
        Pred::Forall { entity, body } => Pred::Forall {
            entity: *entity,
            body: Box::new(rebind(body, at)),
        },
        Pred::Exists { entity, body } => Pred::Exists {
            entity: *entity,
            body: Box::new(rebind(body, at)),
        },
        Pred::Count {
            entity,
            body,
            op,
            n,
        } => Pred::Count {
            entity: *entity,
            body: Box::new(rebind(body, at)),
            op: *op,
            n: *n,
        },
        Pred::True | Pred::False => pred.clone(),
    }
}
