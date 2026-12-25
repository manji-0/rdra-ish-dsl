//! Rules of one entity: its invariants, driven columns, min cards, unique keys and column
//! sets, and what deleting a key's parent asks of its children.

use super::display::{local_display, local_displays};
use super::{forbidden_premises, implies, premise, Binding};
use crate::lifecycle::build::{ActionDraft, Builder};
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::types::{
    Action, ActionOrigin, At, Birth, CmpOp, Domain, Effect, Guard, GuardWhy, InvText, Invariant,
    ModelRef, ParamRole, Pred, Premise, Rhs, Site, Term, Value, VarId, VarKind,
};
use crate::lifecycle::{EntId, UncheckedKind, UncheckedReason, UncheckedSet};
use crate::model::{
    CmpRhs, ColumnType, CountBound, EntityCondition, EntityKey, ForeignKey, Min, RefAction,
    UniqueSource, UseCaseKey,
};

impl Builder<'_> {
    fn local_binding(ek: EntityKey) -> Binding {
        vec![(ek, At::Bound(0))]
    }

    fn local_conds(&mut self, ek: EntityKey, conds: &[EntityCondition], site: &Site) -> Vec<Pred> {
        self.conds_at(ek, At::Bound(0), conds, site)
    }

    fn conds_at(
        &mut self,
        ek: EntityKey,
        at: At,
        conds: &[EntityCondition],
        site: &Site,
    ) -> Vec<Pred> {
        let mut out: Vec<Pred> = EntityCondition::equals(conds)
            .map(|(c, v)| self.eq_atom(ek, at, c, v, site))
            .collect();
        out.extend(EntityCondition::comparisons(conds).map(|p| self.cmp_atom(ek, at, p, site)));
        out
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_invariant(
        &mut self,
        prefix: &str,
        idx: usize,
        binding: &Binding,
        (body, premises): (Pred, Vec<Premise>),
        text: InvText,
        label: Option<String>,
        site: Site,
    ) {
        let entity = self.model.entities[binding[0].0].id.clone();
        self.ts.invariants.push(Invariant {
            name: format!("{prefix}_{entity}_{idx}"),
            binders: binding.iter().map(|(ek, _)| self.ent_of[ek]).collect(),
            body,
            premises,
            text,
            label,
            site,
        });
    }

    /// The overflow rule of each counted mark, after the model's own rules.
    pub(in crate::lifecycle::build) fn overflow_rules(&mut self) {
        let overflows = std::mem::take(&mut self.overflows);
        self.ts.invariants.extend(overflows);
    }

    pub(in crate::lifecycle::build) fn invariants(&mut self) {
        let model = self.model;
        for (i, c) in model.forbidden_constraints.iter().enumerate() {
            let site = Site::new(ModelRef::Forbidden(i), &c.site);
            let conds = self.local_conds(c.entity, &c.conditions, &site);
            let text = InvText::Forbidden(local_display(&c.conditions));
            let b = Self::local_binding(c.entity);
            let premises = forbidden_premises(&Pred::True, &conds, &local_displays(&c.conditions));
            let body = Pred::Not(Box::new(Pred::And(conds)));
            let label = c.label.clone();
            self.push_invariant("Forbidden", i, &b, (body, premises), text, label, site);
        }
        for (i, c) in model.entity_invariants.iter().enumerate() {
            let site = Site::new(ModelRef::EntityInvariant(i), &c.site);
            let guards = self.local_conds(c.entity, &c.guards, &site);
            let reqs = self.local_conds(c.entity, &c.requireds, &site);
            let text = InvText::Invariant {
                guards: local_display(&c.guards),
                requireds: local_display(&c.requireds),
            };
            let b = Self::local_binding(c.entity);
            let premises = vec![premise(guards.clone(), local_display(&c.guards))];
            let body = implies(Pred::And(guards), Pred::And(reqs));
            let label = c.label.clone();
            self.push_invariant("Inv", i, &b, (body, premises), text, label, site);
        }
        for (i, c) in model.required_constraints.iter().enumerate() {
            let site = Site::new(ModelRef::Required(i), &c.site);
            let conds = self.local_conds(c.entity, &c.conditions, &site);
            let text = InvText::Required(local_display(&c.conditions));
            let b = Self::local_binding(c.entity);
            self.push_invariant(
                "Required",
                i,
                &b,
                (Pred::And(conds), vec![Premise::rows()]),
                text,
                c.label.clone(),
                site,
            );
        }
        for (i, c) in model.exclusive_constraints.iter().enumerate() {
            let site = Site::new(ModelRef::Exclusive(i), &c.site);
            let conds = self.local_conds(c.entity, &c.conditions, &site);
            let mut pairs = Vec::new();
            for x in 0..conds.len() {
                for y in x + 1..conds.len() {
                    pairs.push(Pred::And(vec![conds[x].clone(), conds[y].clone()]));
                }
            }
            let text = InvText::Exclusive(local_display(&c.conditions));
            let b = Self::local_binding(c.entity);
            let body = Pred::Not(Box::new(Pred::Or(pairs)));
            let label = c.label.clone();
            let premises = vec![Premise::rows()];
            self.push_invariant("Exclusive", i, &b, (body, premises), text, label, site);
        }
        self.column_checks();
        self.cross_invariants();
        self.quantifiers();
        self.unique_keys();
        self.unique_columns();
        self.min_cards();
        self.max_cards();
        self.cascade_deletes();
        self.dangling_keys();
        self.driven_columns_written();
    }

    /// `DrivenComparisonColumnWritten` per use case that `sets` a column a driven comparison
    /// reads and does not drive that comparison: the comparison is a variable of its own,
    /// which only a `drives` moves, so it keeps its last driven truth.
    fn driven_columns_written(&mut self) {
        let model = self.model;
        let mut seen: Vec<(EntityKey, String)> = Vec::new();
        for pe in &model.proposition_effects {
            let key = pe.prop.axis_key();
            let Some(&e) = self.ent_of.get(&pe.entity) else {
                continue;
            };
            if seen.contains(&(pe.entity, key.clone()))
                || !self.prop_var.contains_key(&(e, key.clone()))
            {
                continue;
            }
            seen.push((pe.entity, key.clone()));
            let driving: Vec<(UseCaseKey, Site)> = model
                .proposition_effects
                .iter()
                .enumerate()
                .filter(|(_, other)| other.entity == pe.entity && other.prop.axis_key() == key)
                .map(|(i, other)| {
                    (
                        other.origin,
                        Site::new(ModelRef::PropositionEffect(i), &other.site),
                    )
                })
                .collect();
            let mut drivers: Vec<String> = Vec::new();
            for (uc, _) in &driving {
                let id = model.use_cases[*uc].id.clone();
                if !drivers.contains(&id) {
                    drivers.push(id);
                }
            }
            let mut columns = vec![pe.prop.lhs_column.as_str()];
            if let CmpRhs::Column(c) = &pe.prop.rhs {
                columns.push(c);
            }
            let proposition = format!("{}.{}", model.entities[pe.entity].id, pe.prop.display());
            for (i, ce) in model.column_effects.iter().enumerate() {
                if ce.entity != pe.entity
                    || !columns.contains(&ce.column.as_str())
                    || driving.iter().any(|(uc, _)| *uc == ce.origin)
                {
                    continue;
                }
                let mut sites = vec![Site::new(ModelRef::ColumnEffect(i), &ce.site)];
                sites.extend(driving.iter().map(|(_, site)| site.clone()));
                self.diag(
                    vec![pe.entity],
                    StateDiag::DrivenComparisonColumnWritten {
                        usecase: model.use_cases[ce.origin].id.clone(),
                        column: ce.column.clone(),
                        proposition: proposition.clone(),
                        drivers: drivers.clone(),
                        sites,
                    },
                );
            }
        }
    }

    /// Per key with `.on_delete(cascade)`, `set_null`, or `set_default`, and use case that
    /// deletes its parent: the lifecycle runs none of these actions, so the children stay and
    /// keep naming the deleted row, where the database the SQL export describes removes them
    /// or clears their key. `DeleteLeavesChildren` for `cascade` unless the use case deletes
    /// the child too; `DeleteLeavesChildKeys` for the other two unless it deletes the child or
    /// moves its key (`unlinks`, `relinks`). A `@soft_delete` parent is marked, not removed,
    /// so no SQL action fires and neither is drawn.
    fn cascade_deletes(&mut self) {
        let model = self.model;
        for (id, fk) in model.foreign_keys() {
            let Some(action) = fk.on_delete.filter(|_| !fk.delete_rejected()) else {
                continue;
            };
            let (Some(&parent), Some(&child)) =
                (self.ent_of.get(&fk.parent), self.ent_of.get(&fk.child))
            else {
                continue;
            };
            if !self.hard_deleted_parent(fk) {
                continue;
            }
            let owner = self.owner_var(id);
            let moves_key = |a: &Action| {
                owner.is_some_and(|owner| {
                    a.effects
                        .iter()
                        .any(|eff| matches!(eff, Effect::Assign { var, .. } if *var == owner))
                })
            };
            let deleting: Vec<UseCaseKey> = self
                .ts
                .actions
                .iter()
                .filter(|a| deletes(a, parent) && !deletes(a, child))
                .filter(|a| action == RefAction::Cascade || !moves_key(a))
                .filter_map(|a| match a.origin {
                    ActionOrigin::UseCase { uc, .. } => Some(uc),
                    _ => None,
                })
                .collect();
            for uc in deleting {
                let (usecase, parent, child) = (
                    model.use_cases[uc].id.clone(),
                    model.entities[fk.parent].id.clone(),
                    model.entities[fk.child].id.clone(),
                );
                let site = Site::new(ModelRef::Relation(fk.relation), &fk.site);
                let diag = match action {
                    RefAction::Cascade => StateDiag::DeleteLeavesChildren {
                        usecase,
                        parent,
                        child,
                        site,
                    },
                    _ => StateDiag::DeleteLeavesChildKeys {
                        usecase,
                        parent,
                        child,
                        action,
                        site,
                    },
                };
                self.diag(vec![fk.parent], diag);
            }
        }
    }

    /// Whether deleting a row of the key's parent removes the row in the database, where the
    /// key can reject it. A parent with a `@soft_delete` column is deleted by an update that
    /// marks the row, which no key rejects and after which its children still name a row.
    fn hard_deleted_parent(&self, fk: &ForeignKey) -> bool {
        !self.model.entities[fk.parent]
            .columns
            .iter()
            .any(|c| c.is_soft_delete)
    }

    /// A `Restrict` guard per row the draft deletes and per key of that row's entity whose
    /// database rejects the delete (`ForeignKey::delete_rejected`): no present child names the
    /// row, apart from the children the same step deletes, unlinks, or relinks (semantics D9). A child outside the system (a published entity) has no owner var, so no
    /// guard reads it.
    pub(in crate::lifecycle::build) fn restrict_guards(&self, a: &mut ActionDraft) {
        let model = self.model;
        let deleted: Vec<u8> = a
            .effects
            .iter()
            .filter_map(|eff| match eff {
                Effect::Delete { param } => Some(*param),
                _ => None,
            })
            .collect();
        let entity = |p: u8| a.params[usize::from(p)].entity;
        let mut guards = Vec::new();
        for &p in &deleted {
            for (id, fk) in model.foreign_keys() {
                if self.ent_of.get(&fk.parent) != Some(&entity(p))
                    || !fk.delete_rejected()
                    || !self.hard_deleted_parent(fk)
                {
                    continue;
                }
                let Some(owner) = self.owner_var(id) else {
                    continue;
                };
                let child = self.ent_of[&fk.child];
                // The child at the binder, so a self-relate reads the parent at the param.
                let names = Pred::Cmp(
                    Term::Slot {
                        var: owner,
                        at: At::Bound(0),
                    },
                    CmpOp::Eq,
                    Term::Index(At::Param(p)),
                );
                // A child whose key the step writes (`unlinks`, `relinks`), even back to the
                // row it deletes: D9 exempts it, and `DanglingKey_*` then reports the latter.
                let moved = a.effects.iter().filter_map(|eff| match eff {
                    Effect::Assign { var, param, .. } if *var == owner => Some(*param),
                    _ => None,
                });
                let mut body: Vec<Pred> = deleted
                    .iter()
                    .copied()
                    .filter(|&q| entity(q) == child)
                    .chain(moved)
                    .map(|q| {
                        Pred::Cmp(
                            Term::Index(At::Bound(0)),
                            CmpOp::Eq,
                            Term::Index(At::Param(q)),
                        )
                    })
                    .collect();
                body.push(Pred::Not(Box::new(names)));
                let body = match body.len() {
                    1 => body.pop().expect("one part"),
                    _ => Pred::Or(body),
                };
                guards.push(Guard {
                    pred: Pred::Forall {
                        entity: child,
                        body: Box::new(body),
                    },
                    why: GuardWhy::Restrict { fk: id },
                    site: Site::new(ModelRef::Relation(fk.relation), &fk.site),
                });
            }
        }
        a.guards.extend(guards);
    }

    /// `DanglingKey_{child}_{role}` per key whose parent some step deletes and whose database
    /// rejects that delete (`ForeignKey::delete_rejected`): every present child names a present
    /// parent, or none on an optional key. The `Restrict` guard keeps it. A `cascade`,
    /// `set_null`, or `set_default` key gets no rule: the lifecycle does not run that action
    /// yet and deletes the one row, so a failure would describe the engine, not the model
    /// (`DeleteLeavesChildren` says so for `cascade`). A parent with a `@soft_delete` column
    /// keeps its rows in the database, so its key has no such rule.
    fn dangling_keys(&mut self) {
        let model = self.model;
        for (id, fk) in model.foreign_keys() {
            let (Some(&p), Some(&c)) = (self.ent_of.get(&fk.parent), self.ent_of.get(&fk.child))
            else {
                continue;
            };
            let deleted = self.ts.actions.iter().any(|a| deletes(a, p));
            // A pre-existing child of a created parent starts naming a parent that does not
            // exist yet (`PreExistingChildOfCreatedParent` says so), which no delete causes.
            let birth = |e: EntId| self.ts.entities[e.index()].birth;
            let starts_dangling =
                birth(c) == Birth::PreExisting && birth(p) == Birth::Created && !fk.optional();
            if !deleted || !fk.delete_rejected() || !self.hard_deleted_parent(fk) || starts_dangling
            {
                continue;
            }
            let Some(owner) = self.owner_var(id) else {
                continue;
            };
            let at = |ek, b| (ek, At::Bound(b));
            let Some(link) = self.key_link(id, at(fk.child, 0), at(fk.parent, 1)) else {
                continue;
            };
            let mut body = vec![Pred::Exists {
                entity: p,
                body: Box::new(link),
            }];
            if fk.optional() {
                body.insert(
                    0,
                    Pred::Cmp(
                        Term::Slot {
                            var: owner,
                            at: At::Bound(0),
                        },
                        CmpOp::Eq,
                        Term::Lit(Value::NULL),
                    ),
                );
            }
            let (child, parent) = (
                model.entities[fk.child].id.clone(),
                model.entities[fk.parent].id.clone(),
            );
            let role = fk.role_or(&parent).to_string();
            self.ts.invariants.push(Invariant {
                name: format!("DanglingKey_{child}_{role}"),
                binders: vec![c],
                premises: vec![Premise::rows()],
                body: Pred::Or(body),
                text: InvText::DanglingKey {
                    child,
                    parent,
                    role,
                },
                label: None,
                site: Site::new(ModelRef::Relation(fk.relation), &fk.site),
            });
        }
    }

    /// `MinCard_{child}_{role}` per child-side range `1..*` / `1..1`: every present parent
    /// slot is owned by a present child.
    fn min_cards(&mut self) {
        let model = self.model;
        for (id, fk) in model
            .foreign_keys()
            .filter(|(_, fk)| fk.children.min == Min::One)
        {
            let at = |ek, b| (ek, At::Bound(b));
            // Child first, so a self-relate reads the child at the inner binder.
            let Some(link) = self.key_link(id, at(fk.child, 1), at(fk.parent, 0)) else {
                continue;
            };
            let (child, parent) = (
                model.entities[fk.child].id.clone(),
                model.entities[fk.parent].id.clone(),
            );
            let role = fk.role_or(&parent).to_string();
            let site = Site::new(ModelRef::Relation(fk.relation), &fk.site);
            let (c, p) = (self.ent_of[&fk.child], self.ent_of[&fk.parent]);
            let birth = |e: EntId| self.ts.entities[e.index()].birth;
            if birth(p) == Birth::PreExisting && birth(c) == Birth::Created {
                self.diag(
                    vec![fk.parent],
                    StateDiag::MinCardOfPreExistingParent {
                        child: child.clone(),
                        site: site.clone(),
                    },
                );
            }
            let creates = |a: &Action, e: EntId| {
                a.params
                    .iter()
                    .any(|q| q.entity == e && q.role == ParamRole::New)
            };
            // An action that creates the parent and links a child it creates or updates to it
            // through this key (`owner_bindings`) gives the parent its first child.
            let owner = self.owner_var(id);
            let gives_child = |a: &Action| {
                a.effects.iter().any(|eff| match eff {
                    Effect::Assign {
                        var,
                        rhs: Rhs::Param(q),
                        ..
                    } => Some(*var) == owner && a.params[usize::from(*q)].role == ParamRole::New,
                    _ => false,
                })
            };
            let lone: Vec<UseCaseKey> = self
                .ts
                .actions
                .iter()
                .filter(|a| creates(a, p) && !gives_child(a))
                .filter_map(|a| match a.origin {
                    ActionOrigin::UseCase { uc, .. } => Some(uc),
                    _ => None,
                })
                .collect();
            for uc in lone {
                self.diag(
                    vec![fk.parent],
                    StateDiag::MinCardNeedsCreate {
                        usecase: model.use_cases[uc].id.clone(),
                        child: child.clone(),
                        site: site.clone(),
                    },
                );
            }
            self.ts.invariants.push(Invariant {
                name: format!("MinCard_{child}_{role}"),
                binders: vec![self.ent_of[&fk.parent]],
                premises: vec![Premise::rows()],
                body: Pred::Exists {
                    entity: self.ent_of[&fk.child],
                    body: Box::new(link),
                },
                text: InvText::MinCard {
                    child,
                    parent,
                    role,
                },
                label: None,
                site,
            });
        }
    }

    /// `MaxCard_{child}_{role}` per child-side range `lo..hi` with `hi` from 2 to 255: no
    /// present parent slot has more than `hi` present children through the key, a count as
    /// `.at_most(hi, Child)` makes.
    fn max_cards(&mut self) {
        let model = self.model;
        for (id, fk) in model.foreign_keys() {
            let Some(most) = fk.children.most else {
                continue;
            };
            let at = |ek, b| (ek, At::Bound(b));
            let Some(link) = self.key_link(id, at(fk.child, 1), at(fk.parent, 0)) else {
                continue;
            };
            let (child, parent) = (
                model.entities[fk.child].id.clone(),
                model.entities[fk.parent].id.clone(),
            );
            let role = fk.role_or(&parent).to_string();
            let site = Site::new(ModelRef::Relation(fk.relation), &fk.site);
            let premises = self
                .count_premise(fk.child, CountBound::AtMost, most)
                .into_iter()
                .collect();
            self.ts.invariants.push(Invariant {
                name: format!("MaxCard_{child}_{role}"),
                binders: vec![self.ent_of[&fk.parent]],
                premises,
                body: Pred::Count {
                    entity: self.ent_of[&fk.child],
                    body: Box::new(link),
                    op: CmpOp::Le,
                    n: most,
                },
                text: InvText::MaxCard {
                    child,
                    parent,
                    role,
                    most,
                },
                label: None,
                site,
            });
        }
    }

    /// Two present rows of one entity that agree on every var of `vars` break it. A row whose
    /// var of a null-capable domain is null agrees with none, as SQL's NULLs are distinct.
    /// Two rows exist only above one instance per entity, which the bounds say, so at one the
    /// rule has no premise to miss. With a `marker`, the entity's `@soft_delete` column, a row
    /// it marks as deleted (a `Bool` that is not `false`, another column that is not null)
    /// agrees with none either. `outside` holds the predicates of a row, at either binder, that
    /// put it outside the rows the set covers.
    #[allow(clippy::too_many_arguments)]
    fn push_unique(
        &mut self,
        name: String,
        e: EntId,
        vars: &[VarId],
        marker: Option<VarId>,
        outside: Vec<Pred>,
        text: InvText,
        site: Site,
    ) {
        let index = |b| Term::Index(At::Bound(b));
        let slot = |var, b| Term::Slot {
            var,
            at: At::Bound(b),
        };
        let mut apart = vec![Pred::Cmp(index(0), CmpOp::Eq, index(1))];
        apart.extend(
            vars.iter()
                .map(|&v| Pred::Cmp(slot(v, 0), CmpOp::Ne, slot(v, 1))),
        );
        apart.extend(
            vars.iter()
                .filter(|v| {
                    matches!(
                        self.ts.vars[v.index()].domain,
                        Domain::NullableInt
                            | Domain::NullableEnum(_)
                            | Domain::NullableBool
                            | Domain::Instance { optional: true, .. }
                    )
                })
                .map(|&v| Pred::Cmp(slot(v, 0), CmpOp::Eq, Term::Lit(Value::NULL))),
        );
        if let Some(marker) = marker {
            let domain = &self.ts.vars[marker.index()].domain;
            let live = match domain {
                Domain::Bool | Domain::NullableBool => domain.of_bool(false),
                _ => Value::NULL,
            };
            apart.extend([0, 1].map(|b| Pred::Cmp(slot(marker, b), CmpOp::Ne, Term::Lit(live))));
        }
        apart.extend(outside);
        let premises = match self.ts.slots(e) {
            1 => Vec::new(),
            _ => vec![premise(
                vec![Pred::Cmp(index(0), CmpOp::Ne, index(1))],
                String::new(),
            )],
        };
        self.ts.invariants.push(Invariant {
            name,
            binders: vec![e, e],
            premises,
            body: Pred::Or(apart),
            text,
            label: None,
            site,
        });
    }

    /// `Unique_{child}_{role}` per 1:1 key: two distinct present children never share a
    /// parent slot. An unlinked optional owner shares nothing.
    fn unique_keys(&mut self) {
        let model = self.model;
        for (id, fk) in model.foreign_keys().filter(|(_, fk)| fk.unique()) {
            let Some(owner) = self.owner_var(id) else {
                continue;
            };
            let (child, parent) = (
                model.entities[fk.child].id.clone(),
                model.entities[fk.parent].id.clone(),
            );
            let role = fk.role_or(&parent).to_string();
            let name = format!("Unique_{child}_{role}");
            let text = InvText::Unique {
                child,
                parent,
                role,
            };
            let site = Site::new(ModelRef::Relation(fk.relation), &fk.site);
            self.push_unique(
                name,
                self.ent_of[&fk.child],
                &[owner],
                None,
                Vec::new(),
                text,
                site,
            );
        }
    }

    /// `Unique_{entity}_{columns}` per unique column set whose every column the system holds
    /// by value: a single `@unique` column, a `@unique(a, b)`, an N:M junction's pair of
    /// keys, and a primary key (`SemanticModel::primary_key_is_checkable`). A key column reads
    /// as its key's owner, so a set must hold every column of the key. A set with a column held
    /// as null or present only, or with none, is the database's to check; and a set that is a
    /// 1:1 key already has `Unique_{child}_{role}`. A declared set on an entity with a
    /// `@soft_delete` column holds among the live rows (`SemanticModel::live_marker`), as the
    /// partial index the SQL export makes does. Pre-existing rows no step writes the set of
    /// stay as the database holds them, so a declared set over them gives no rule.
    ///
    /// A primary key covers the soft-deleted rows too, so it is checked there, and it gives no
    /// second rule beside a set over the same columns. It is checked only where some use case
    /// creates the rows: pre-existing rows all start at the base values, so they would share a
    /// key before any step, and no guard could prevent it.
    fn unique_columns(&mut self) {
        let model = self.model;
        let mut keys: Vec<(EntityKey, EntId)> = self.ent_of.iter().map(|(&k, &e)| (k, e)).collect();
        keys.sort_by_key(|&(_, e)| e);
        for (ek, e) in keys {
            let entity = &model.entities[ek];
            let singles = entity
                .columns
                .iter()
                .filter(|c| c.is_unique && entity.primary_key != [c.name.clone()])
                .map(|c| (vec![c.name.clone()], Some(UniqueSource::Declared)));
            let sets = singles.chain(
                model
                    .unique_keys(ek)
                    .into_iter()
                    .map(|u| (u.columns, Some(u.source))),
            );
            let created = self.ts.entities[e.index()].birth == Birth::Created;
            let primary = (created && model.primary_key_is_checkable(ek))
                .then(|| (entity.primary_key.clone(), None));
            let primary_columns = primary.as_ref().map(|(columns, _)| columns.clone());
            self.unchecked_key(ek, created);
            let mut held: Vec<Vec<VarId>> = Vec::new();
            for (columns, source) in sets.chain(primary).collect::<Vec<_>>() {
                let site = match source {
                    Some(UniqueSource::OneToOne(_)) => continue,
                    Some(UniqueSource::Declared) | None => Site::bare(ModelRef::Column {
                        entity: ek,
                        column: columns[0].clone(),
                    }),
                    Some(UniqueSource::Junction(a, _)) => {
                        let fk = model.foreign_key(a);
                        Site::new(ModelRef::Relation(fk.relation), &fk.site)
                    }
                };
                let unset = model.issues_one_of(ek, &columns)
                    || model.creators_choose_one_of(ek, &columns)
                    || (created && !self.unset_numbers(ek, e, &columns).is_empty());
                let vars = self.unique_set_vars(ek, e, &columns);
                let Some(vars) = vars.filter(|_| !unset) else {
                    let kind = match source {
                        None => UncheckedKind::PrimaryKey,
                        Some(_) => UncheckedKind::Unique,
                    };
                    let reason = self.settled_or_unheld(ek, &columns);
                    self.unchecked(ek, kind, &columns, reason);
                    continue;
                };
                let one_to_one = |&v: &VarId| {
                    matches!(self.ts.vars[v.index()].kind,
                        VarKind::Owner { fk, .. } if model.foreign_key(fk).unique())
                };
                let name = format!("Unique_{}_{}", entity.id, columns.join("_"));
                if matches!(vars.as_slice(), [v] if one_to_one(v))
                    || self.ts.invariants.iter().any(|i| i.name == name)
                {
                    continue;
                }
                if !created && source == Some(UniqueSource::Declared) && !self.writes_any(&vars) {
                    let reason = UncheckedReason::RowsNotCreated;
                    self.unchecked(ek, UncheckedKind::Unique, &columns, reason);
                    continue;
                }
                // A checked primary key over the same columns covers every row.
                let keyed = primary_columns.as_ref().is_some_and(|key| {
                    key.len() == columns.len() && key.iter().all(|c| columns.contains(c))
                });
                let marker = match source {
                    Some(UniqueSource::Declared) if !keyed => model.live_marker(ek, &columns),
                    _ => None,
                };
                let marker = marker.and_then(|c| self.col_var.get(&(e, c.name.clone())).copied());
                let mut set = vars.clone();
                set.sort_unstable();
                if source.is_none() && held.contains(&set) {
                    continue;
                }
                held.push(set);
                let text = InvText::UniqueSet {
                    entity: entity.id.clone(),
                    columns: columns.join(", "),
                    filter: String::new(),
                };
                self.push_unique(name, e, &vars, marker, Vec::new(), text, site);
            }
            self.filtered_uniques(ek, e, created);
            for (_, rule) in model.no_overlaps_of(ek) {
                let filter = &rule.filter;
                self.unchecked.push(UncheckedSet {
                    reason: UncheckedReason::RangeOverlap,
                    kind: UncheckedKind::NoOverlap,
                    columns: vec![rule.start.clone(), rule.end.clone()],
                    entity: entity.id.clone(),
                    filter: (!filter.is_empty()).then(|| EntityCondition::display_all(filter)),
                });
            }
        }
    }

    /// The numbers in `columns` that are the base value in a new row only because nothing says
    /// what they are: the column has no default, and some use case that creates the row does not
    /// set it. Two such rows agree in the lifecycle, which says nothing about the numbers they get.
    fn unset_numbers(&self, ek: EntityKey, e: EntId, columns: &[String]) -> Vec<VarId> {
        (self.model.entities[ek].columns.iter())
            .filter(|c| columns.contains(&c.name) && c.default_val.is_none())
            .filter_map(|c| Some((c, *self.col_var.get(&(e, c.name.clone()))?)))
            .filter(|(_, v)| self.ts.vars[v.index()].domain == Domain::Int)
            .filter(|(c, _)| !self.model.creators_write(ek, &c.name, |_| true))
            .map(|(_, v)| v)
            .collect()
    }

    /// `Unique_{entity}_{columns}_where_{filter columns}` per `unique(...).where(...)`: as a
    /// `@unique` set, among the rows the filter holds for.
    fn filtered_uniques(&mut self, ek: EntityKey, e: EntId, created: bool) {
        let model = self.model;
        for (i, name, unique) in model.filtered_uniques(ek) {
            let columns = unique.column_names();
            let site = Site::new(ModelRef::DeclaredIndex(i), &unique.site);
            let reason = match self.unique_set_vars(ek, e, &columns) {
                _ if model.issues_one_of(ek, &columns) => UncheckedReason::Issued,
                _ if model.creators_choose_one_of(ek, &columns) => {
                    let among: Vec<String> = (unique.filter.iter())
                        .map(|c| c.column().to_string())
                        .collect();
                    self.given_or_unheld(ek, &columns, &among)
                }
                None => self.unheld_reason(ek, &columns),
                // A step that moves the row under the filter may set the number, so one that any
                // step writes still counts.
                Some(_)
                    if created
                        && (self.unset_numbers(ek, e, &columns).iter())
                            .any(|v| !self.writes_any(&[*v])) =>
                {
                    self.unheld_reason(ek, &columns)
                }
                Some(vars) if !created && !self.writes_any(&vars) => {
                    UncheckedReason::RowsNotCreated
                }
                Some(vars) => {
                    let outside = [0, 1]
                        .map(|b| {
                            let conds = self.conds_at(ek, At::Bound(b), &unique.filter, &site);
                            Pred::Not(Box::new(Pred::And(conds)))
                        })
                        .to_vec();
                    let marker = model
                        .live_marker(ek, &columns)
                        .filter(|m| unique.filter.iter().all(|c| c.column() != m.name))
                        .and_then(|m| self.col_var.get(&(e, m.name.clone())).copied());
                    let text = InvText::UniqueSet {
                        entity: model.entities[ek].id.clone(),
                        columns: columns.join(", "),
                        filter: unique.filter_text(),
                    };
                    self.push_unique(name, e, &vars, marker, outside, text, site);
                    continue;
                }
            };
            self.unchecked.push(UncheckedSet {
                reason,
                kind: UncheckedKind::Unique,
                columns,
                entity: model.entities[ek].id.clone(),
                filter: Some(EntityCondition::display_all(&unique.filter)),
            });
        }
    }

    /// Whether a step writes one of `vars`.
    fn writes_any(&self, vars: &[VarId]) -> bool {
        let written = |eff: &Effect| match eff {
            Effect::Assign { var, .. }
            | Effect::Transition { var, .. }
            | Effect::Choose { var, .. } => vars.contains(var),
            _ => false,
        };
        (self.ts.actions.iter()).any(|a| a.effects.iter().any(written))
    }

    /// Lists the primary key of `ek` when it is not a set `unique_columns` checks: it holds a
    /// number no creating use case sets or a `String`, or no use case creates the rows. A 1:1 key has a rule of its own,
    /// and a key over the columns of a `@unique` set is that set's.
    fn unchecked_key(&mut self, ek: EntityKey, created: bool) {
        let model = self.model;
        let key = &model.entities[ek].primary_key;
        let same = |set: &[String]| set.len() == key.len() && set.iter().all(|c| key.contains(c));
        let one_to_one = model.foreign_keys().any(|(_, fk)| {
            let columns: Vec<String> = fk.columns.iter().map(|(c, _)| c.clone()).collect();
            fk.child == ek && fk.unique() && same(&columns)
        });
        if key.is_empty() || one_to_one || model.unique_keys(ek).iter().any(|u| same(&u.columns)) {
            return;
        }
        let reason = match (model.primary_key_is_checkable(ek), created) {
            (true, true) => return,
            (true, false) => UncheckedReason::RowsNotCreated,
            (false, _) => match self.settled_or_unheld(ek, key) {
                UncheckedReason::UnreadNumber => UncheckedReason::KeyNumber,
                reason => reason,
            },
        };
        self.unchecked(ek, UncheckedKind::PrimaryKey, key, reason);
    }

    /// Why `columns` give no rule when no two rows agree on them, a column being issued to each row
    /// or given by the caller; else [`Self::unheld_reason`].
    fn settled_or_unheld(&self, ek: EntityKey, columns: &[String]) -> UncheckedReason {
        if self.model.issues_one_of(ek, columns) {
            UncheckedReason::Issued
        } else {
            self.given_or_unheld(ek, columns, &[])
        }
    }

    /// As [`Self::settled_or_unheld`], for a set that holds among the rows the columns `among` say.
    fn given_or_unheld(
        &self,
        ek: EntityKey,
        columns: &[String],
        among: &[String],
    ) -> UncheckedReason {
        if self.model.callers_give_one_of(ek, columns, among) {
            UncheckedReason::Given
        } else {
            self.unheld_reason(ek, columns)
        }
    }

    /// Why the lifecycle holds no value for `columns`: the first of a `String` column, a number or
    /// a date, and a foreign key whose other columns the set leaves out.
    fn unheld_reason(&self, ek: EntityKey, columns: &[String]) -> UncheckedReason {
        let types = || {
            let declared = self.model.entities[ek].columns.iter();
            declared
                .filter(|c| columns.contains(&c.name))
                .filter(|c| self.model.column_fk(ek, &c.name).is_none())
                .map(|c| &c.col_type)
        };
        let numeric = |t: &ColumnType| {
            matches!(
                t,
                ColumnType::Int
                    | ColumnType::Money
                    | ColumnType::Decimal
                    | ColumnType::Date
                    | ColumnType::DateTime
            )
        };
        if types().any(|t| *t == ColumnType::String) {
            UncheckedReason::StringColumn
        } else if types().any(numeric) {
            UncheckedReason::UnreadNumber
        } else {
            UncheckedReason::PartOfKey
        }
    }

    fn unchecked(
        &mut self,
        ek: EntityKey,
        kind: UncheckedKind,
        columns: &[String],
        reason: UncheckedReason,
    ) {
        self.unchecked.push(UncheckedSet {
            reason,
            kind,
            columns: columns.to_vec(),
            entity: self.model.entities[ek].id.clone(),
            filter: None,
        });
    }

    /// The vars that hold the values of `columns`, each once, or `None` when one is not held
    /// by value.
    fn unique_set_vars(&self, ek: EntityKey, e: EntId, columns: &[String]) -> Option<Vec<VarId>> {
        let mut vars = Vec::new();
        for column in columns {
            let var = match self.col_var.get(&(e, column.clone())) {
                Some(&v) if self.ts.vars[v.index()].domain == Domain::Nullable => return None,
                Some(&v) => v,
                None => {
                    let (id, fk) = self.model.column_fk(ek, column)?;
                    if !fk.columns.iter().all(|(c, _)| columns.contains(c)) {
                        return None;
                    }
                    self.owner_var(id)?
                }
            };
            if !vars.contains(&var) {
                vars.push(var);
            }
        }
        Some(vars)
    }
}

/// Whether a step of `a` deletes a row of `e`.
fn deletes(a: &Action, e: EntId) -> bool {
    a.effects.iter().any(
        |eff| matches!(eff, Effect::Delete { param } if a.params[usize::from(*param)].entity == e),
    )
}
