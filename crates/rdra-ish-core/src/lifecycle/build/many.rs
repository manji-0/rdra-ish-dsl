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
    /// then has all the rows it gets.
    fn readers_end_calls(&mut self) {
        let mut calls = Vec::new();
        for id in self.more_actions.values().flatten() {
            let a = &self.ts.actions[id.index()];
            let mark = a.effects.iter().find_map(|eff| match eff {
                Effect::Choose { var, param: 1, .. } => Some(*var),
                _ => None,
            });
            if let Some(mark) = mark {
                calls.push((a.params[0].entity, a.params[1].entity, mark, a.site.clone()));
            }
        }
        calls.sort_by_key(|(child, _, mark, _)| (mark.index(), child.index()));
        for (child, parent, mark, site) in calls {
            for a in &mut self.ts.actions {
                let counts = (a.guards.iter().flat_map(|g| g.pred.nodes())).any(|p| {
                    matches!(
                        p,
                        Pred::Forall { entity, .. }
                        | Pred::Exists { entity, .. }
                        | Pred::Count { entity, .. } if *entity == child
                    )
                });
                if !counts {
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
        // The step writes the parent's mark, and without one only reads the parent.
        let VarKind::Owner { fk, .. } = self.ts.vars[link.index()].kind else {
            unreachable!("a key links the child");
        };
        let role = match mark {
            Some(_) => ParamRole::Existing,
            None => ParamRole::Parent { key: fk },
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
        added.guards = (whole.guards.iter())
            .filter_map(|g| {
                let binds = |t: &Term| match t {
                    Term::Slot { at, .. } | Term::Index(at) => match at {
                        At::Param(p) | At::Next(p) => kept.contains_key(p),
                        At::Bound(_) => false,
                    },
                    _ => true,
                };
                let quantified = g.pred.nodes().any(|p| {
                    matches!(
                        p,
                        Pred::Forall { .. } | Pred::Exists { .. } | Pred::Count { .. }
                    )
                });
                // A guard dropped here only lets the step run more often: a row the step does
                // not bind, or a count of rows, which the call read before it began.
                (!quantified && g.pred.terms().all(binds)).then(|| Guard {
                    pred: rebind(&g.pred, &|at| match at {
                        At::Param(p) => At::Param(kept[&p]),
                        At::Next(p) => At::Next(kept[&p]),
                        At::Bound(b) => At::Bound(b),
                    }),
                    why: g.why,
                    site: g.site.clone(),
                })
            })
            .collect();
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
        Effect::Tick => None,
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
        Effect::Tick => {}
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

/// `pred`, which has no quantifier, with each slot it reads moved by `at`.
fn rebind(pred: &Pred, at: &impl Fn(At) -> At) -> Pred {
    let term = |t: &Term| match t {
        Term::Slot { var, at: a } => Term::Slot {
            var: *var,
            at: at(*a),
        },
        Term::Index(a) => Term::Index(at(*a)),
        other => other.clone(),
    };
    let each = |parts: &[Pred]| parts.iter().map(|p| rebind(p, at)).collect();
    match pred {
        Pred::Cmp(a, op, b) => Pred::Cmp(term(a), *op, term(b)),
        Pred::In(a, values) => Pred::In(term(a), values.iter().map(term).collect()),
        Pred::Not(p) => Pred::Not(Box::new(rebind(p, at))),
        Pred::And(parts) => Pred::And(each(parts)),
        Pred::Or(parts) => Pred::Or(each(parts)),
        other => other.clone(),
    }
}
