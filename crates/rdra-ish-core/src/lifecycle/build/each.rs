//! `updates(UC, Child).each(Parent)`: one call changes every row of the child that belongs to its
//! `Parent` row and that the lines of the use case apply to (docs/state-derivation.md, "Calls of
//! every row").
//!
//! The action is built for one child, as any other, and then the child's param goes: what the
//! lines do to it becomes one `Effect::Each`, and what a condition asks of it is asked of every
//! child that matches. So do the params of the rows the child names by a key (`Role::Named`).

use super::many::rebind;
use super::Builder;
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::narrow::id8;
use crate::lifecycle::types::{
    Action, ActionOrigin, At, CmpOp, Each, EachSet, EachSum, EachTo, Effect, EntId, Guard,
    GuardWhy, ModelRef, Param, ParamRole, Pred, Rhs, Site, SumRow, Term, Value, VarId,
};
use crate::model::{EntityKey, NodeRef, RelKind, UseCaseKey};

/// What becomes of a param of the action of one child.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// A row of the call: the param it is from now on.
    Call(u8),
    Child,
    /// The row the child names by this key.
    Named(VarId),
}

/// A row a child names: its entity, and the key that names it.
type NamedRow = (EntId, VarId);

impl Builder<'_> {
    /// Each `.each()` line whose use case has an action. Runs after `.many()`, whose added steps
    /// are derived from the whole action, and after the marks of events.
    pub(super) fn each_updates(&mut self) {
        for (uc, child, parent) in self.model.each_updates.clone() {
            let acts = self.uc_actions.get(&uc).cloned().unwrap_or_default();
            for act in acts {
                let one = self.ts.actions[act.index()].clone();
                match self.each_of(one, uc, child, parent) {
                    Ok(a) => self.ts.actions[act.index()] = a,
                    Err(why) => {
                        let id = |e: EntityKey| self.model.entities[e].id.clone();
                        let diag = StateDiag::UnsupportedEach {
                            usecase: self.model.use_cases[uc].id.clone(),
                            entity: id(child),
                            parent: id(parent),
                            why,
                            site: self.updates_site(uc, child),
                        };
                        self.diag(vec![child], diag);
                        // The copies of a use case several events trigger are refused alike.
                        break;
                    }
                }
            }
        }
    }

    fn updates_site(&self, uc: UseCaseKey, child: EntityKey) -> Site {
        let (from, to) = (NodeRef::UseCase(uc), NodeRef::Entity(child));
        let (i, line) = (self.model.relations.iter().enumerate())
            .find(|(_, r)| r.kind == RelKind::Updates && r.from == from && r.to == to)
            .expect("an `.each()` stands on an `updates` line");
        Site::new(ModelRef::Relation(i), &line.site)
    }

    /// `one`, the action of one child row, as the step on every child of its parent's row that
    /// the lines apply to; otherwise why no such step can be made.
    fn each_of(
        &self,
        one: Action,
        uc: UseCaseKey,
        child: EntityKey,
        parent: EntityKey,
    ) -> Result<Action, String> {
        let id = |e: EntityKey| &self.model.entities[e].id;
        let (uc_id, child_id, parent_id) = (&self.model.use_cases[uc].id, id(child), id(parent));
        if matches!(one.origin, ActionOrigin::UseCase { step: Some(_), .. }) {
            return Err(format!("{uc_id} runs as several transactions"));
        }
        if self.more_actions.contains_key(&uc) {
            return Err(format!("{uc_id} creates rows with `.many()` too"));
        }
        if one.each().is_some() {
            return Err(format!("{uc_id} has `.each(...)` on another entity too"));
        }
        let no_state = |e: EntityKey| format!("{} has no state the checks track", id(e));
        let ce = *self.ent_of.get(&child).ok_or_else(|| no_state(child))?;
        let pe = *self.ent_of.get(&parent).ok_or_else(|| no_state(parent))?;
        let row = |e: EntId, role: fn(ParamRole) -> bool| {
            let mut all = (one.params.iter().enumerate())
                .filter(|(_, p)| p.entity == e && role(p.role))
                .map(|(i, _)| i);
            match (all.next(), all.next()) {
                (Some(p), None) => Some(id8(p)),
                _ => None,
            }
        };
        let c = row(ce, |r| r == ParamRole::Existing).ok_or_else(|| {
            format!("{uc_id} does not update one {child_id} row that exists before the call")
        })?;
        let present = |r| {
            matches!(
                r,
                ParamRole::Existing | ParamRole::Parent { .. } | ParamRole::Triggered
            )
        };
        let p = row(pe, present)
            .filter(|p| *p != c)
            .ok_or_else(|| format!("{uc_id} writes no {parent_id} row that exists before the call: write one there too, such as with `updates({uc_id}, {parent_id})`"))?;
        if !one.guards.iter().any(|g| key_to(g, c, p).is_some()) {
            return Err(format!("no N:1 key of {child_id} names its {parent_id}"));
        }
        let mut params: Vec<Param> = Vec::new();
        let roles: Vec<Role> = (0..id8(one.params.len()))
            .map(|q| {
                if q == c {
                    return Role::Child;
                }
                let key = || one.guards.iter().find_map(|g| key_to(g, c, q));
                match (q != p).then(key).flatten() {
                    Some(key) => Role::Named(key),
                    None => {
                        params.push(one.params[usize::from(q)]);
                        Role::Call(id8(params.len() - 1))
                    }
                }
            })
            .collect();
        let role = |q: u8| roles[usize::from(q)];
        // A param of the call, or a row the quantifiers around the term bind: the child first,
        // then the row it names.
        let at = |q: u8| match role(q) {
            Role::Call(to) => At::Param(to),
            Role::Child => At::Bound(0),
            Role::Named(_) => At::Bound(1),
        };
        // `pred` under `depth` more quantifiers.
        let moved = |pred: &Pred, depth: u8| {
            rebind(pred, &|a| match a {
                At::Param(q) => at(q),
                At::Next(q) => match at(q) {
                    At::Param(q) => At::Next(q),
                    _ => unreachable!("a guard on what the step gives a child is refused"),
                },
                At::Bound(b) => At::Bound(b + depth),
            })
        };
        // Each guard goes to one of: the call, what makes a child match, what a child adds to a
        // row, or what is asked of every child that matches.
        let (mut guards, mut matches) = (Vec::new(), Vec::new());
        let mut sums: Vec<(u8, EachSum)> = Vec::new();
        let mut asked: Vec<(&Guard, Option<NamedRow>, Pred)> = Vec::new();
        // The one value that the step leaves in a column of each child, such as that a time is there.
        let mut left: Vec<(VarId, Value)> = Vec::new();
        for g in &one.guards {
            let rows = named_params(&g.pred);
            let of_child = rows.iter().any(|&q| !matches!(role(q), Role::Call(_)));
            if !of_child {
                guards.push(Guard {
                    pred: moved(&g.pred, 0),
                    ..g.clone()
                });
                continue;
            }
            let named: Vec<(u8, VarId)> = (rows.iter())
                .filter_map(|&q| match role(q) {
                    Role::Named(key) => Some((q, key)),
                    _ => None,
                })
                .collect();
            let of = named
                .first()
                .map(|&(q, key)| (one.params[usize::from(q)].entity, key));
            if key_to(g, c, p).is_some() {
                matches.push(moved(&g.pred, 1));
            } else if g.why == GuardWhy::TransitionFrom {
                if of.is_some() {
                    return Err(format!("a row that each {child_id} names has a transition"));
                }
                matches.push(moved(&g.pred, 1));
            } else if let Some(sum) = g.sum() {
                sums.push(self.each_sum(&sum, &g.site, c, role, child_id)?);
            } else if matches!(g.why, GuardWhy::ArmCondition { .. }) {
                return Err(format!(
                    "a transition of the {child_id} rows has `.when(...)`; write its condition with `applies_to`, which each row that matches must meet"
                ));
            } else if let Some(one) = left_in(g, c) {
                left.push(one);
            } else if g.reads_successor() {
                return Err(format!(
                    "the call gives each {child_id} a value of its own, or limits what a row that each names gets"
                ));
            } else if named.iter().any(|(_, key)| Some(*key) != of.map(|o| o.1)) {
                return Err(format!(
                    "a condition reads two rows that each {child_id} names"
                ));
            } else if of.is_some() && named.iter().any(|&(q, _)| key_to(g, c, q).is_some()) {
                // The join itself: the row is there.
                asked.push((g, of, Pred::True));
            } else {
                let depth = 1 + u8::from(of.is_some());
                asked.push((g, of, moved(&g.pred, depth)));
            }
        }
        let matches = Pred::And(matches);
        for (g, of, body) in asked {
            let body = match of {
                None => body,
                // A key names one row, so "some row it names" is that row.
                Some((entity, key)) => Pred::Exists {
                    entity,
                    body: Box::new(Pred::And(vec![
                        Pred::Cmp(
                            slot(key, At::Bound(0)),
                            CmpOp::Eq,
                            Term::Index(At::Bound(1)),
                        ),
                        body,
                    ])),
                },
            };
            let body = Pred::Or(vec![Pred::Not(Box::new(matches.clone())), body]);
            guards.push(Guard {
                pred: Pred::Forall {
                    entity: ce,
                    body: Box::new(body),
                },
                ..g.clone()
            });
        }
        let (mut effects, mut sets) = (Vec::new(), Vec::new());
        for eff in &one.effects {
            match self.each_effect(eff, c, role, &sums, &left, child_id)? {
                Moved::Call(eff) => effects.push(eff),
                Moved::Child(set) => sets.push(set),
                Moved::Summed => {}
            }
        }
        let each = Each {
            child: ce,
            matches,
            sets,
            sums: sums.into_iter().map(|(_, s)| s).collect(),
        };
        let mut out = Action {
            params,
            guards,
            effects,
            ..one
        };
        // One write of a var for every row: two would meet where a row is in both.
        let mut written = self.ts.action_writes(&out);
        if let Some(v) = each.writes().find(|v| !written.insert(*v)) {
            return Err(format!("two lines write {}", self.ts.var_name(v)));
        }
        out.effects.push(Effect::Each(Box::new(each)));
        Ok(out)
    }

    /// `row.total ± child.amount` as what the child adds to the row, with that row's param.
    fn each_sum(
        &self,
        sum: &crate::lifecycle::types::Sum,
        site: &Site,
        c: u8,
        role: impl Fn(u8) -> Role,
        child_id: &str,
    ) -> Result<(u8, EachSum), String> {
        let refused = || {
            format!("a calculated number is not a column of the row plus or minus one of the {child_id}")
        };
        let parts = match (&sum.before, &sum.amount, &sum.after) {
            (
                Term::Slot {
                    var: from,
                    at: At::Param(f),
                },
                Term::Slot {
                    var: amount,
                    at: At::Param(a),
                },
                Term::Slot {
                    var,
                    at: At::Next(t),
                },
            ) if (from, f) == (var, t) && *a == c && *t != c => (*var, *amount, *t),
            _ => return Err(refused()),
        };
        let (var, amount, t) = parts;
        let of = match role(t) {
            Role::Call(p) => SumRow::Param(p),
            Role::Named(key) => SumRow::Key(key),
            Role::Child => return Err(refused()),
        };
        let minus = sum.minus;
        let site = site.clone();
        let sum = EachSum {
            var,
            of,
            amount,
            minus,
            site,
        };
        Ok((t, sum))
    }

    fn each_effect(
        &self,
        eff: &Effect,
        c: u8,
        role: impl Fn(u8) -> Role,
        sums: &[(u8, EachSum)],
        left: &[(VarId, Value)],
        child_id: &str,
    ) -> Result<Moved, String> {
        let one_value = |var: VarId| {
            let mut of = left
                .iter()
                .filter(|(v, _)| *v == var)
                .map(|(_, value)| *value);
            of.next().filter(|first| of.all(|value| value == *first))
        };
        let call = |q: u8| match role(q) {
            Role::Call(to) => Some(to),
            _ => None,
        };
        let refused = || {
            Err(match eff {
                Effect::Choose { var, .. } => {
                    format!("the call chooses {} of each row", self.ts.var_name(*var))
                }
                Effect::Transition { .. } => {
                    "a row that each names has a transition, or a number of each row changes by an amount".into()
                }
                Effect::Delete { .. } => format!("the call deletes the {child_id} rows"),
                _ => format!("the call links the {child_id} rows, or sets a row that each names"),
            })
        };
        Ok(match eff {
            Effect::Assign {
                var,
                param,
                rhs: Rhs::Lit(v),
                site,
            } if *param == c => Moved::Child(EachSet {
                var: *var,
                to: EachTo::Lit(*v),
                site: site.clone(),
            }),
            Effect::Transition {
                var,
                param,
                arms,
                offset: None,
            } if *param == c => {
                let twice = |i: usize| arms[..i].iter().any(|a| a.from == arms[i].from);
                if (0..arms.len()).any(twice) {
                    return Err(format!(
                        "the call chooses the next {} of each row",
                        self.ts.var_name(*var)
                    ));
                }
                let site = arms.first().expect("a transition has an arm").site.clone();
                Moved::Child(EachSet {
                    var: *var,
                    to: EachTo::Arms(arms.clone()),
                    site,
                })
            }
            Effect::Choose {
                var, param, values, ..
            } if *param == c && one_value(*var).is_some() => {
                let value = one_value(*var).expect("the guard of this arm");
                let Some(Some(site)) = (values.iter().find(|v| v.value == value)).map(|v| &v.site)
                else {
                    return refused();
                };
                Moved::Child(EachSet {
                    var: *var,
                    to: EachTo::Lit(value),
                    site: site.clone(),
                })
            }
            // The sum gives the value.
            Effect::Choose { var, param, .. }
                if sums.iter().any(|(t, s)| (t, s.var) == (param, *var)) =>
            {
                Moved::Summed
            }
            Effect::Tick | Effect::Each(_) => Moved::Call(eff.clone()),
            Effect::Assign { .. }
            | Effect::Create { .. }
            | Effect::Delete { .. }
            | Effect::Transition { .. }
            | Effect::Choose { .. } => {
                let mut eff = eff.clone();
                let mut ok = true;
                let mut to = |p: &mut u8| match call(*p) {
                    Some(q) => *p = q,
                    None => ok = false,
                };
                match &mut eff {
                    Effect::Assign { param, rhs, .. } => {
                        to(param);
                        if let Rhs::Param(q) = rhs {
                            to(q);
                        }
                    }
                    Effect::Create { param }
                    | Effect::Delete { param }
                    | Effect::Transition { param, .. }
                    | Effect::Choose { param, .. } => to(param),
                    Effect::Tick | Effect::Each(_) => {}
                }
                if !ok {
                    return refused();
                }
                Moved::Call(eff)
            }
        })
    }
}

/// What an effect of the action of one child is in the step on every child.
enum Moved {
    Call(Effect),
    Child(EachSet),
    Summed,
}

/// The value that `g` says the step leaves in a column of the row `c`.
fn left_in(g: &Guard, c: u8) -> Option<(VarId, Value)> {
    match &g.pred {
        Pred::Cmp(
            Term::Slot {
                var,
                at: At::Next(p),
            },
            CmpOp::Eq,
            Term::Lit(value),
        ) if *p == c => Some((*var, *value)),
        _ => None,
    }
}

fn slot(var: VarId, at: At) -> Term {
    Term::Slot { var, at }
}

/// The params `pred` names.
fn named_params(pred: &Pred) -> Vec<u8> {
    let mut out = Vec::new();
    pred.each_term(&mut |t| {
        if let Term::Slot {
            at: At::Param(q) | At::Next(q),
            ..
        }
        | Term::Index(At::Param(q) | At::Next(q)) = t
        {
            if !out.contains(q) {
                out.push(*q);
            }
        }
    });
    out
}

/// The key by which `g` says that the row at `child` names the row at `parent`.
fn key_to(g: &Guard, child: u8, parent: u8) -> Option<VarId> {
    match &g.pred {
        Pred::Cmp(
            Term::Slot {
                var,
                at: At::Param(a),
            },
            CmpOp::Eq,
            Term::Index(At::Param(b)),
        ) if (*a, *b) == (child, parent) => Some(*var),
        _ => None,
    }
}
