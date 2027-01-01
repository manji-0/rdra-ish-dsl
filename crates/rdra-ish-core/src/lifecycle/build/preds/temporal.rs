//! `after` asserts and temporal properties as predicates, and the warning for a constrained var nothing writes.

use crate::lifecycle::build::many::rebind;
use crate::lifecycle::narrow::id8;
use std::collections::HashSet;

use super::display::cross_display;
use super::{at_of, cmp_op, collect_vars, columns_cmp, Binding};
use crate::analysis::{applied_bodies, AppliedBody};
use crate::lifecycle::build::{naming, Builder};
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::types::{
    ActId, ActionOrigin, AfterAssert, AfterStep, At, CmpOp, Effect, EntId, Guard, GuardWhy, Ltl,
    ModelRef, Pred, Property, Reach, Site, Start, Term, Value, VarId, VarKind,
};
use crate::model::{
    along_route, ConditionKey, CrossConstraintScope, CrossEntityCondition, EffectValue, EntityKey,
    FkId, SemanticModel, TemporalExpr, TemporalFormula, TemporalProperty, TemporalRhs,
};

impl Builder<'_> {
    /// One step per last action of the anchor use case (one, or one per `<UC>_by_<Ev>`
    /// variant of a use case several events trigger), so a split use case is checked once
    /// per run, after its last transaction group, on the run's rows: an entity an earlier
    /// step wrote is the last step's `Earlier` param. An entity no param of the step binds is
    /// read on the row a `holds(..).along(..)` guard of the use case joins to a param
    /// ([`guard_paths`]): with one such path, under `Exists` over the rows of the path
    /// past the param, linked hop by hop; with two that differ, `AmbiguousAfterRead`. With
    /// none it is universally bound, and `UnboundAfterRead`. The step that adds a row to a call
    /// (`.many()`) is checked too, on the rows it binds.
    pub(in crate::lifecycle::build) fn after_asserts(&mut self) {
        let model = self.model;
        let applied = applied_bodies(model);
        for (i, ta) in model.temporal_assertions.iter().enumerate() {
            let site = Site::new(ModelRef::TemporalAssertion(i), &ta.site);
            let anchor = model.use_cases[ta.anchor].id.clone();
            let Some(&last) = self.uc_actions.get(&ta.anchor).and_then(|acts| acts.last()) else {
                if !self.active_ucs.contains(&ta.anchor) {
                    self.diag(
                        ta.scope.clone(),
                        StateDiag::AssertOnInertUseCase { anchor, site },
                    );
                }
                continue;
            };
            let bodies: Vec<&AppliedBody> =
                applied.iter().filter(|b| b.usecase == ta.anchor).collect();
            let mut entities: Vec<EntityKey> = ta.scope.clone();
            for cond in &ta.requireds {
                let ek = match cond {
                    CrossEntityCondition::Equals { column, .. } => column.entity,
                    CrossEntityCondition::Comparison(p) => p.lhs.entity,
                    CrossEntityCondition::Mark { entity, .. }
                    | CrossEntityCondition::Row { entity } => *entity,
                };
                if !entities.contains(&ek) {
                    entities.push(ek);
                }
            }
            let step_of = |act: ActId| match self.ts.actions[act.index()].origin {
                ActionOrigin::UseCase { step, .. } => step,
                ActionOrigin::Clock => None,
            };
            let lasts: Vec<ActId> = self.uc_actions[&ta.anchor]
                .iter()
                .copied()
                .filter(|a| step_of(*a) == step_of(last))
                .chain(
                    self.more_actions
                        .get(&ta.anchor)
                        .into_iter()
                        .flatten()
                        .copied(),
                )
                .collect();
            let mut steps = Vec::new();
            for act in lasts {
                let params = self.ts.actions[act.index()].params.clone();
                // The row of each entity the step binds.
                let mut bound: Binding = Vec::new();
                for p in &params {
                    let ek = self.ts.entities[p.entity.index()].key;
                    if at_of(&bound, ek).is_none() {
                        if let Some(i) = self.read_param(&params, p.entity, &[]) {
                            bound.push((ek, At::Param(i)));
                        }
                    }
                }
                let mut binding: Binding = Vec::new();
                let mut unbound = Vec::new();
                for &ek in &entities {
                    match at_of(&bound, ek) {
                        Some(at) => binding.push((ek, at)),
                        None => unbound.push(ek),
                    }
                }
                let mut joined = Vec::new();
                let mut binders = Vec::new();
                let mut changed = None;
                let each = self.ts.actions[act.index()].each().cloned();
                for ek in unbound {
                    let e = self.ent_of[&ek];
                    if let Some(each) = each.as_ref().filter(|each| each.child == e) {
                        let at = id8(binders.len());
                        binding.push((ek, At::Bound(at)));
                        binders.push(e);
                        changed = Some((at, each.matches.clone()));
                        continue;
                    }
                    let linked = |fk: FkId| {
                        self.owners.iter().any(|(var, ..)| {
                            matches!(self.ts.vars[var.index()].kind, VarKind::Owner { fk: id, .. } if id == fk)
                        })
                    };
                    let paths = guard_paths(&bodies, &bound, ek, linked);
                    if let [path] = paths.as_slice() {
                        joined.push((ek, path.clone()));
                        continue;
                    }
                    binding.push((ek, At::Bound(id8(binders.len()))));
                    binders.push(e);
                    let entity = model.entities[ek].id.clone();
                    if paths.len() > 1 {
                        let paths = paths.iter().map(|p| p.display(model)).collect();
                        let diag = StateDiag::AmbiguousAfterRead {
                            anchor: anchor.clone(),
                            entity,
                            paths,
                            site: site.clone(),
                        };
                        self.diag(vec![ek], diag);
                    } else if !params.iter().any(|p| p.entity == e) {
                        let diag = StateDiag::UnboundAfterRead {
                            anchor: anchor.clone(),
                            entity,
                            site: site.clone(),
                        };
                        self.diag(vec![ek], diag);
                    }
                }
                let (witnesses, links) = self.join_paths(&joined, &mut binding, binders.len());
                let post = self.cross_all(&ta.requireds, &binding, &site);
                let post = match witnesses.is_empty() {
                    true => post,
                    false => witnesses.into_iter().rev().fold(
                        Pred::And(links.into_iter().chain([post]).collect()),
                        |inner, entity| Pred::Exists {
                            entity,
                            body: Box::new(inner),
                        },
                    ),
                };
                let depth = id8(binders.len());
                let of = changed.map_or(Pred::True, |(at, matches)| {
                    rebind(&matches, &|a| match a {
                        At::Bound(0) => At::Bound(at),
                        At::Bound(b) => At::Bound(b - 1 + depth),
                        a => a,
                    })
                });
                steps.push(AfterStep {
                    act,
                    binders,
                    post,
                    of,
                });
            }
            self.ts.after.push(AfterAssert {
                name: format!("AfterAssert_{anchor}_{i}"),
                anchor,
                steps,
                requireds: cross_display(model, &ta.requireds),
                label: ta.label.clone(),
                site,
            });
        }
    }

    /// Binds the target of each of `joined`'s paths in `binding`, after `depth` binders. The
    /// rows of a path past its first entity, which the step binds, are witnesses, one per
    /// distinct prefix so that two paths that start alike share their rows, bound at
    /// `depth`, `depth + 1`, .. in order; each hop is the owner link of its key. Returns the
    /// witnesses' entities and the links.
    fn join_paths(
        &self,
        joined: &[(EntityKey, GuardPath)],
        binding: &mut Binding,
        depth: usize,
    ) -> (Vec<EntId>, Vec<Pred>) {
        let mut prefixes: Vec<(&[EntityKey], &[FkId], At)> = Vec::new();
        let mut witnesses = Vec::new();
        let mut links = Vec::new();
        for (target, path) in joined {
            let mut at = path.start;
            for hop in 1..path.rows.len() {
                let (rows, keys) = (&path.rows[..=hop], &path.keys[..hop]);
                if let Some(&(.., next)) = prefixes.iter().find(|p| (p.0, p.1) == (rows, keys)) {
                    at = next;
                    continue;
                }
                let next = At::Bound(id8(depth + witnesses.len()));
                witnesses.push(self.ent_of[&rows[hop]]);
                let link = self.key_link(keys[hop - 1], (rows[hop - 1], at), (rows[hop], next));
                links.push(link.expect("guard_paths keeps the keys an owner var holds"));
                prefixes.push((rows, keys, next));
                at = next;
            }
            binding.push((*target, at));
        }
        (witnesses, links)
    }

    pub(in crate::lifecycle::build) fn properties(&mut self) {
        let model = self.model;
        for (i, prop) in model.temporal_properties.iter().enumerate() {
            let site = Site::new(ModelRef::TemporalProperty(i), &prop.site);
            if self.reads_published_column(prop, &site) {
                continue;
            }
            let constraint = format!("property {}", prop.id);
            let Some((mut binding, link)) =
                self.scope_binding(&prop.scope, &prop.scope_semantics, &constraint, &site)
            else {
                continue;
            };
            let formula = match &prop.formula {
                TemporalFormula::Always(e) => {
                    Ltl::Always(self.temporal(&prop.id, e, &mut binding, &site))
                }
                TemporalFormula::Eventually(e) => {
                    let goal = self.temporal(&prop.id, e, &mut binding, &site);
                    Ltl::Eventually(self.goal(goal, prop.present_goal, &binding))
                }
                TemporalFormula::LeadsTo {
                    antecedent,
                    consequent,
                } => {
                    let a = self.temporal(&prop.id, antecedent, &mut binding, &site);
                    let c = self.temporal(&prop.id, consequent, &mut binding, &site);
                    Ltl::LeadsTo(a, self.goal(c, prop.present_goal, &binding))
                }
                // `.fair` on it is an error, so there is no fairness to check.
                TemporalFormula::CanReach(e) => {
                    let goal = self.temporal(&prop.id, e, &mut binding, &site);
                    self.ts.reach.push(Reach {
                        name: prop.id.clone(),
                        binders: binding.iter().map(|(ek, _)| self.ent_of[ek]).collect(),
                        link,
                        goal,
                        site,
                    });
                    continue;
                }
                TemporalFormula::Stable(e) => {
                    Ltl::Stable(self.temporal(&prop.id, e, &mut binding, &site))
                }
                TemporalFormula::Unchanged { columns, when } => {
                    let mut terms = Vec::new();
                    for col in columns {
                        let at = Self::bind(&mut binding, col.entity);
                        // A key column (a relate's `.key(..)`) has no var: the relate's owner
                        // var holds the parent row it names, so the key is unchanged exactly
                        // where the owner is.
                        if let Some((fk, _)) = model.column_fk(col.entity, &col.column) {
                            match self.owner_var(fk) {
                                Some(var) => terms.push(Term::Slot { var, at }),
                                None => {
                                    let parent = &model.entities[model.foreign_key(fk).parent].id;
                                    let diag = StateDiag::UnsupportedComparison {
                                        comparison: format!(
                                            "property {}: unchanged({}.{})",
                                            prop.id, model.entities[col.entity].id, col.column
                                        ),
                                        reason: format!(
                                            "{} is a key to {parent}, which has no lifecycle state",
                                            col.column
                                        ),
                                        site: site.clone(),
                                    };
                                    self.diag(vec![col.entity], diag);
                                }
                            }
                            continue;
                        }
                        let unread = self.unread.len();
                        match self.read_slot(col.entity, &col.column, at, &site) {
                            Some((t, _)) => terms.push(t),
                            // A plain column no var holds (a non-null String, a number nothing
                            // writes): no effect writes it, so no step changes it and the
                            // column adds nothing to the formula. A `drives` of a comparison
                            // over it moves its value with no var to show it, so `unchanged`
                            // of it stays undecided, as a comparison of it is.
                            None if self.unread.len() > unread => {
                                self.unread.truncate(unread);
                                if !naming::drives_column(model, col.entity, &col.column) {
                                    continue;
                                }
                                let reason = "a `drives` changes the column, which holds no \
                                              value the lifecycle tracks";
                                let diag = StateDiag::UnsupportedComparison {
                                    comparison: format!(
                                        "property {}: unchanged({}.{})",
                                        prop.id, model.entities[col.entity].id, col.column
                                    ),
                                    reason: reason.to_string(),
                                    site: site.clone(),
                                };
                                self.diag(vec![col.entity], diag);
                            }
                            // Not a plain column (a key, `@derived`): `read_slot` reports what
                            // it refuses.
                            None => {}
                        }
                    }
                    let when = match when {
                        Some(e) => self.temporal(&prop.id, e, &mut binding, &site),
                        None => Pred::True,
                    };
                    Ltl::Unchanged {
                        when,
                        columns: terms,
                    }
                }
                TemporalFormula::Precedes { first, then } => {
                    let p = self.temporal(&prop.id, first, &mut binding, &site);
                    let q = self.temporal(&prop.id, then, &mut binding, &site);
                    Ltl::Precedes(p, q)
                }
            };
            for uk in &prop.fair {
                if !self.uc_actions.contains_key(uk) && !self.active_ucs.contains(uk) {
                    let diag = StateDiag::FairOnInertUseCase {
                        property: prop.id.clone(),
                        usecase: model.use_cases[*uk].id.clone(),
                        site: site.clone(),
                    };
                    self.diag(binding.iter().map(|(ek, _)| *ek).collect(), diag);
                }
            }
            self.ts.properties.push(Property {
                name: prop.id.clone(),
                binders: binding.iter().map(|(ek, _)| self.ent_of[ek]).collect(),
                link,
                formula,
                fair: prop.fair.clone(),
                site,
            });
        }
    }

    /// `GoalMetByDelete` for each `eventually` / `leads_to` whose goal holds on the base values
    /// a deleted row of its binders reads, where some action deletes a binder's entity. A
    /// `.present()` goal reads presence, which no deleted row has, so it is never named. Reads
    /// the laid-out system.
    pub(in crate::lifecycle::build) fn goals_met_by_delete(&mut self) {
        let base = self.ts.base_state();
        let mut found = Vec::new();
        for p in &self.ts.properties {
            let (Ltl::Eventually(goal) | Ltl::LeadsTo(_, goal)) = &p.formula else {
                continue;
            };
            let deleted = p.binders.iter().copied().find(|&e| {
                self.ts.actions.iter().any(|a| {
                    a.effects.iter().any(|eff| {
                        matches!(eff, Effect::Delete { param } if a.params[usize::from(*param)].entity == e)
                    })
                })
            });
            let Some(e) = deleted else { continue };
            if !self.ts.holds_bound(goal, &base, &vec![0; p.binders.len()]) {
                continue;
            }
            let keys = p.binders.iter().map(|b| self.ts.entity(*b).key).collect();
            let diag = StateDiag::GoalMetByDelete {
                property: p.name.clone(),
                entity: self.ts.entity(e).id.clone(),
                site: p.site.clone(),
            };
            found.push((keys, diag));
        }
        for (keys, diag) in found {
            self.diag(keys, diag);
        }
    }

    /// The goal of `eventually` / `leads_to`; with `.present()`, conjoined with the presence of
    /// every bound row, the `present` the trigger reads. `binding` is the whole binding, read
    /// after every operand is lowered. The presence vars are in the property's cone already,
    /// as the trigger reads them, so the cone and its reduction see the same vars as without
    /// `.present()`.
    fn goal(&self, goal: Pred, present: bool, binding: &Binding) -> Pred {
        if !present {
            return goal;
        }
        let mut parts: Vec<Pred> = binding
            .iter()
            .map(|&(ek, at)| {
                let exists = self.ts.entities[self.ent_of[&ek].index()].exists;
                Pred::Cmp(
                    Term::Slot { var: exists, at },
                    CmpOp::Eq,
                    Term::Lit(Value::PRESENT),
                )
            })
            .collect();
        parts.push(goal);
        Pred::And(parts)
    }

    /// `UnsupportedComparison` for each column of a published entity the property reads: the
    /// lifecycle has no entity for it, so none of its columns has a var. True when there is
    /// one, and the property is not built.
    fn reads_published_column(&mut self, prop: &TemporalProperty, site: &Site) -> bool {
        fn atoms<'e>(expr: &'e TemporalExpr, out: &mut Vec<(EntityKey, &'e str)>) {
            match expr {
                TemporalExpr::Atom(a) => {
                    out.push((a.entity, &a.column));
                    if let TemporalRhs::Column { entity, column } = &a.rhs {
                        out.push((*entity, column));
                    }
                }
                TemporalExpr::Not(e) => atoms(e, out),
                TemporalExpr::And(a, b) | TemporalExpr::Or(a, b) => {
                    atoms(a, out);
                    atoms(b, out);
                }
            }
        }
        let model = self.model;
        let mut read = Vec::new();
        if let TemporalFormula::Unchanged { columns, .. } = &prop.formula {
            read.extend(columns.iter().map(|c| (c.entity, c.column.as_str())));
        }
        for e in prop.formula.exprs() {
            atoms(e, &mut read);
        }
        let mut found = false;
        for (ek, column) in read {
            if !model.publication.is_published(ek) {
                continue;
            }
            found = true;
            let entity = &model.entities[ek].id;
            let diag = StateDiag::UnsupportedComparison {
                comparison: format!("property {}: {entity}.{column}", prop.id),
                reason: format!(
                    "{entity} is published, so the lifecycle tracks none of its columns"
                ),
                site: site.clone(),
            };
            self.diag(vec![ek], diag);
        }
        found
    }

    fn bind(binding: &mut Binding, ek: EntityKey) -> At {
        at_of(binding, ek).unwrap_or_else(|| {
            let at = At::Bound(id8(binding.len()));
            binding.push((ek, at));
            at
        })
    }

    fn temporal(
        &mut self,
        property: &str,
        expr: &TemporalExpr,
        binding: &mut Binding,
        site: &Site,
    ) -> Pred {
        match expr {
            TemporalExpr::Not(inner) => {
                Pred::Not(Box::new(self.temporal(property, inner, binding, site)))
            }
            TemporalExpr::And(a, b) => Pred::And(vec![
                self.temporal(property, a, binding, site),
                self.temporal(property, b, binding, site),
            ]),
            TemporalExpr::Or(a, b) => Pred::Or(vec![
                self.temporal(property, a, binding, site),
                self.temporal(property, b, binding, site),
            ]),
            TemporalExpr::Atom(atom) => {
                let ek = atom.entity;
                let at = Self::bind(binding, ek);
                if let TemporalRhs::Values(values) = &atom.rhs {
                    return self.member_atom(ek, at, &atom.column, atom.op, values, site);
                }
                let op = cmp_op(atom.op);
                let what = format!("property {property}: {}", atom.column);
                match &atom.rhs {
                    TemporalRhs::Value(v) if matches!(op, CmpOp::Eq | CmpOp::Ne) => {
                        self.value_atom(ek, at, &atom.column, op, v, site)
                    }
                    TemporalRhs::Value(EffectValue::Int(n)) | TemporalRhs::IntLit(n) => {
                        match self.numeric_term(ek, &atom.column, at, site, &what) {
                            Some(l) => {
                                let r = self.int_term(*n, &l, ek, site);
                                Pred::Cmp(l, op, r)
                            }
                            None => Pred::False,
                        }
                    }
                    TemporalRhs::Column { entity: rk, column } => {
                        let rk = *rk;
                        let rat = Self::bind(binding, rk);
                        let (lhs, rhs) =
                            ((ek, atom.column.as_str(), at), (rk, column.as_str(), rat));
                        let what = format!(
                            "property {property}: {}.{} {} {}.{column}",
                            self.model.entities[ek].id,
                            atom.column,
                            atom.op.as_str(),
                            self.model.entities[rk].id,
                        );
                        if self.compares_with_itself(lhs, rhs, &what, site) {
                            return Pred::False;
                        }
                        if let Some(keys) = self.keys_cmp(lhs, op, rhs) {
                            return keys;
                        }
                        let ordered = !matches!(op, CmpOp::Eq | CmpOp::Ne);
                        match (
                            self.read_slot(ek, &atom.column, at, site),
                            self.read_slot(rk, column, rat, site),
                        ) {
                            (Some(l), Some(r))
                                if (l.1.is_numeric() && r.1.is_numeric())
                                    || (!ordered && l.1.compares_with(&r.1)) =>
                            {
                                columns_cmp(&self.ts, l, op, r)
                            }
                            _ => {
                                self.diag(
                                    vec![ek, rk],
                                    StateDiag::UnsupportedComparison {
                                        comparison: what,
                                        reason: "operands are not both Int-typed or of one domain"
                                            .to_string(),
                                        site: site.clone(),
                                    },
                                );
                                Pred::False
                            }
                        }
                    }
                    TemporalRhs::Value(_) => Pred::False,
                    TemporalRhs::Values(_) => unreachable!("a set is read above"),
                }
            }
        }
    }

    pub(in crate::lifecycle::build) fn unwritten_vars(&mut self) {
        let mut read: Vec<VarId> = Vec::new();
        for inv in &self.ts.invariants {
            collect_vars(&inv.body, &mut read);
        }
        for step in self.ts.after.iter().flat_map(|a| a.steps.iter()) {
            collect_vars(&step.post, &mut read);
        }
        let condition_guards = self.ts.actions.iter().flat_map(|a| a.guards.iter());
        let read_by_condition = |g: &&Guard| {
            matches!(
                g.why,
                GuardWhy::Condition { .. } | GuardWhy::ArmCondition { .. }
            )
        };
        for g in condition_guards.filter(read_by_condition) {
            collect_vars(&g.pred, &mut read);
        }
        let written: HashSet<VarId> = self
            .ts
            .actions
            .iter()
            .flat_map(|a| a.effects.iter())
            .flat_map(|eff| match eff {
                Effect::Assign { var, .. }
                | Effect::Transition { var, .. }
                | Effect::Choose { var, .. } => vec![*var],
                Effect::Each(e) => e.writes().collect(),
                _ => Vec::new(),
            })
            .collect();
        let mut seen = HashSet::new();
        for var in read {
            let decl = &self.ts.vars[var.index()];
            let entity = match &decl.kind {
                VarKind::Column { entity, .. } | VarKind::Prop { entity, .. } => *entity,
                _ => continue,
            };
            if written.contains(&var) || decl.start == Start::Any || !seen.insert(var) {
                continue;
            }
            let column = self.ts.var_name(var);
            let site = decl.site.clone();
            let ek = self.ts.entities[entity.index()].key;
            let model = &self.model.entities[ek];
            let key = matches!(&decl.kind, VarKind::Column { column, .. } if model.primary_key == [column.clone()]);
            let row = key.then(|| model.id.clone());
            self.diag(
                vec![ek],
                StateDiag::UnwrittenConstrainedVar { column, row, site },
            );
        }
    }
}

/// An `.along(..)` path of a `holds` body applied to an after-assert's use case, from an
/// entity the step binds (`rows[0]`, read at `start`) to the entity the assert reads, with the
/// key of each hop.
#[derive(Clone, Debug)]
struct GuardPath {
    cond: ConditionKey,
    start: At,
    rows: Vec<EntityKey>,
    keys: Vec<FkId>,
}

impl GuardPath {
    /// `Cond: A -> B -> C`.
    fn display(&self, model: &SemanticModel) -> String {
        let rows: Vec<&str> = (self.rows.iter())
            .map(|ek| model.entities[*ek].id.as_str())
            .collect();
        format!("{}: {}", model.conditions[self.cond].id, rows.join(" -> "))
    }
}

/// The distinct `.along(..)` paths of `bodies` that reach `target` from an entity `binding`
/// binds: each runs from the bound path entity nearest `target` (the one earlier on the path on
/// a tie) to `target`, with the keys of its hops; on a branching path the route goes through
/// the entity before the brace. Two bodies whose paths take the same rows through
/// the same keys give one path. A path with a hop no key joins, or whose key no owner var
/// holds (`linked`), is left out; the guard reports it (`UnbindableCondition`).
fn guard_paths(
    bodies: &[&AppliedBody],
    binding: &Binding,
    target: EntityKey,
    linked: impl Fn(FkId) -> bool,
) -> Vec<GuardPath> {
    let mut out: Vec<GuardPath> = Vec::new();
    for b in bodies {
        let CrossConstraintScope::RelationPath {
            path,
            links,
            branches,
            ..
        } = &b.body.along
        else {
            continue;
        };
        let Some(t) = path.iter().position(|ek| *ek == target) else {
            continue;
        };
        // The route from each bound path entity to `target`, the fewest hops first, then the
        // entity earlier on the path.
        let nearest = (0..path.len())
            .filter(|&i| i != t && at_of(binding, path[i]).is_some())
            .map(|i| along_route(path.len(), *branches, i, t))
            .min_by_key(|(rows, _)| rows.len());
        let Some((rows, hops)) = nearest else {
            continue;
        };
        let rows: Vec<EntityKey> = rows.iter().map(|&i| path[i]).collect();
        let keys = hops.iter().map(|&h| links.get(h).copied().flatten());
        let Some(keys) = keys.collect::<Option<Vec<FkId>>>() else {
            continue;
        };
        if !keys.iter().all(|fk| linked(*fk)) {
            continue;
        }
        if !out.iter().any(|p| (&p.rows, &p.keys) == (&rows, &keys)) {
            let start = at_of(binding, rows[0]).expect("a path starts at a bound entity");
            out.push(GuardPath {
                cond: b.cond,
                start,
                rows,
                keys,
            });
        }
    }
    out
}
