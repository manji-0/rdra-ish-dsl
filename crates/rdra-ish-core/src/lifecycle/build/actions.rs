//! The actions of a system: one per use case transaction step, named apart, with their run marks.

use crate::lifecycle::narrow::id8;
use rdra_ish_syntax::ast::Kind;
use std::collections::{HashMap, HashSet};

use super::naming::Named;
use super::{first_buc, ActionDraft, Builder};
use crate::analysis::{applied_bodies, AppliedBody};
use crate::event_flow::collect_event_flows;
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::types::{
    Action, ActionOrigin, At, CmpOp, Domain, Effect, EntId, Guard, GuardWhy, ModelRef, Param,
    ParamRole, Pred, Rhs, Site, Term, Value, VarKind,
};
use crate::lifecycle::Scope;
use crate::model::{ApiKey, EntityKey, NodeRef, RelKind, UseCaseKey};
use crate::resolver::reachable_from_bucs;
use crate::tx::{infer_usecase_transactions, UcWrite, WriteKind};

impl<'m> Builder<'m> {
    pub(super) fn actions(&mut self, scope: &Scope) {
        let left_out = self.usecase_actions(scope);
        self.role_rows_of_no_step(&left_out);
        self.left_out_last = self.left_out_raisers_last(&left_out);
        self.event_marks();
        self.many_creates();
        self.each_updates();
        if let Some(tick) = self.tick() {
            self.ts.actions.push(tick);
        }
        for (i, a) in self.ts.actions.iter_mut().enumerate() {
            a.source = crate::lifecycle::types::ActId::at(i);
        }
        self.name_generated_actions_apart();
        self.inert_conditions();
    }

    /// The params of the last step of each use case in `left_out` that raises an event, read
    /// from the use case actions of the whole model. A scope leaves the use case's steps out
    /// and nothing else (D24 of docs/theory/semantics.md), so an event it raises stays tracked
    /// and keeps the whole model's mark entities, which its raisers' last steps decide.
    fn left_out_raisers_last(&self, left_out: &[UseCaseKey]) -> HashMap<UseCaseKey, Vec<Param>> {
        let raisers: HashSet<UseCaseKey> = collect_event_flows(self.model)
            .iter()
            .flat_map(|f| f.raising_usecases())
            .collect();
        let wanted: Vec<UseCaseKey> = left_out
            .iter()
            .copied()
            .filter(|uc| raisers.contains(uc))
            .collect();
        if wanted.is_empty() {
            return HashMap::new();
        }
        let named = Named::collect(self.model);
        let constants = named.constants(self.model, self.bounds.int_max);
        let mut whole = Builder::new(self.model, self.bounds.clone(), named, constants);
        whole.entities();
        whole.clock();
        whole.usecase_actions(&Scope::ALL);
        wanted
            .into_iter()
            .map(|uc| {
                let last = whole.uc_actions[&uc]
                    .last()
                    .expect("a use case with a write has an action");
                (uc, whole.ts.actions[last.index()].params.clone())
            })
            .collect()
    }

    /// The actions of the use cases `scope` keeps, one per transaction step. Returns the use
    /// cases with a step that `scope` leaves out.
    fn usecase_actions(&mut self, scope: &Scope) -> Vec<UseCaseKey> {
        let model = self.model;
        let mut left_out = Vec::new();
        let in_scope: Option<HashSet<NodeRef>> =
            (!scope.bucs.is_empty()).then(|| reachable_from_bucs(model, &scope.bucs));
        let mut txs = infer_usecase_transactions(model);
        self.active_ucs = txs.iter().map(|utx| utx.usecase).collect();
        // Transitions first in declaration order, then the rest by use case id.
        let first_transition = |uc: UseCaseKey| {
            model
                .state_transitions
                .iter()
                .position(|t| t.usecase == uc)
                .unwrap_or(usize::MAX)
        };
        txs.sort_by_key(|utx| {
            (
                first_transition(utx.usecase),
                model.use_cases[utx.usecase].id.clone(),
            )
        });
        for utx in &txs {
            let uc = utx.usecase;
            let groups: Vec<Vec<UcWrite>> = utx
                .groups()
                .map(|g| {
                    g.ordered_writes
                        .iter()
                        .filter(|w| self.ent_of.contains_key(&w.entity))
                        .cloned()
                        .collect()
                })
                .filter(|writes: &Vec<UcWrite>| !writes.is_empty())
                .collect();
            if in_scope
                .as_ref()
                .is_some_and(|r| !r.contains(&NodeRef::UseCase(uc)))
                || scope.without.contains(&uc)
            {
                if !groups.is_empty() {
                    left_out.push(uc);
                }
                continue;
            }
            let entities: Vec<Vec<EntityKey>> = groups
                .iter()
                .map(|writes| writes.iter().map(|w| w.entity).collect())
                .collect();
            let id = &model.use_cases[uc].id;
            let written_apis: HashSet<ApiKey> = utx.writes().filter_map(|w| w.via_api).collect();
            self.run_mark_vars(uc, &entities);
            let rows = run_rows(&groups);
            self.later_step_reads(uc, &groups, &written_apis);
            let first_action = self.ts.actions.len();
            for (g, writes) in groups.iter().enumerate() {
                let step = (entities.len() > 1).then(|| u8::try_from(g + 1).expect("few groups"));
                let name = match step {
                    None => id.clone(),
                    Some(n) => format!("{id}_{n}"),
                };
                let bodies = self.step_bodies(uc, writes, g, &written_apis);
                self.acting = entities[g].clone();
                let action = self.usecase_action(uc, name, writes, &entities, &rows[g], &bodies);
                self.acting.clear();
                self.uc_actions
                    .entry(uc)
                    .or_default()
                    .push(crate::lifecycle::types::ActId::at(self.ts.actions.len()));
                self.ts.actions.push(action);
            }
            let built = self.ts.actions[first_action..].to_vec();
            self.unjoined_writes(uc, &built);
        }
        left_out
    }

    /// A generated action name, `<UC>_<n>` for a step of a split use case or `Tick` for the
    /// clock, that is a use case's id or an earlier generated name takes the first free
    /// `<name>_<k>`, k from 2, so action names are unique and a model whose generated names
    /// collide with nothing keeps every name.
    fn name_generated_actions_apart(&mut self) {
        let model = self.model;
        let generated = |a: &Action| match &a.origin {
            ActionOrigin::Clock => true,
            ActionOrigin::UseCase { uc, .. } => a.name != model.use_cases[*uc].id,
        };
        let mut taken: HashSet<String> = self
            .ts
            .actions
            .iter()
            .filter(|a| !generated(a))
            .map(|a| a.name.clone())
            .collect();
        for a in &mut self.ts.actions {
            if !generated(a) {
                continue;
            }
            let mut name = a.name.clone();
            let mut k = 2;
            while taken.contains(&name) {
                name = format!("{}_{k}", a.name);
                k += 1;
            }
            taken.insert(name.clone());
            a.name = name;
        }
    }

    /// An invariant or after-assert name (`Check_<E>_<column>_<n>`, `Unique_<Child>_<role>`,
    /// ...) that a temporal property's id or an earlier check's name already spells takes the
    /// first free `<name>_<k>`, k from 2, that no other check is named. Entity, column, and
    /// role ids may hold `_`, so two generated names can coincide; a model whose names collide
    /// with nothing keeps every name. A use case's id is not avoided: the TLA+ module renames
    /// the action instead, as action names are not promised (docs/compatibility.md).
    pub(super) fn name_generated_checks_apart(&mut self) {
        let mut taken: HashSet<String> = self
            .model
            .temporal_properties
            .iter()
            .map(|p| p.id.clone())
            .collect();
        let names: Vec<&mut String> = self
            .ts
            .invariants
            .iter_mut()
            .map(|i| &mut i.name)
            .chain(self.ts.after.iter_mut().map(|a| &mut a.name))
            .collect();
        let wanted: HashSet<String> = names.iter().map(|n| n.to_string()).collect();
        for name in names {
            let base = name.clone();
            let mut k = 2;
            while !taken.insert(name.clone()) {
                loop {
                    *name = format!("{base}_{k}");
                    k += 1;
                    if !wanted.contains(name.as_str()) {
                        break;
                    }
                }
            }
        }
    }

    /// One run mark per slot of each entity a step before the last of a split use case
    /// writes (docs/state-derivation.md, "Runs of a split use case"). `groups` lists every
    /// group's entities, in transaction order.
    fn run_mark_vars(&mut self, uc: UseCaseKey, groups: &[Vec<EntityKey>]) {
        let Some((_, earlier)) = groups.split_last() else {
            return;
        };
        let model = self.model;
        let names: Vec<String> = std::iter::once("none".to_string())
            .chain((1..groups.len()).map(|i| i.to_string()))
            .collect();
        let id = &model.use_cases[uc].id;
        let site = Site::new(
            ModelRef::UseCase(uc),
            &model.decl_sites.located(Kind::UseCase, id),
        );
        for &ek in earlier.iter().flatten() {
            let e = self.ent_of[&ek];
            if self.run_marks.contains_key(&(uc, e)) {
                continue;
            }
            let var = self.push_var(
                VarKind::Run {
                    entity: e,
                    usecase: id.clone(),
                },
                Domain::Enum(names.clone()),
                Value(0),
                site.clone(),
            );
            self.run_marks.insert((uc, e), var);
        }
    }

    /// The `holds` bodies step `step` (0-based) of the use case carries: the bodies applied
    /// to the use case on step 1, the precondition of the run, and a body applied to an API
    /// on the step of that API's group, or on step 1 when the API is in `written_apis`, the
    /// APIs the use case writes through, for no group.
    pub(super) fn step_bodies(
        &self,
        uc: UseCaseKey,
        writes: &[UcWrite],
        step: usize,
        written_apis: &HashSet<ApiKey>,
    ) -> Vec<AppliedBody<'m>> {
        applied_bodies(self.model)
            .into_iter()
            .filter(|b| b.usecase == uc)
            .filter(|b| match b.api {
                Some(api) if written_apis.contains(&api) => {
                    writes.iter().any(|w| w.via_api == Some(api))
                }
                _ => step == 0,
            })
            .collect()
    }

    /// One atomic action for one transaction group of the use case: every effect on every
    /// entity of the group in one step. `groups` lists every group's entities, in transaction
    /// order, `rows` says which rows of its run the step meets, and `bodies` the `holds` bodies
    /// this step carries.
    fn usecase_action(
        &mut self,
        uc: UseCaseKey,
        name: String,
        writes: &[UcWrite],
        groups: &[Vec<EntityKey>],
        rows: &StepRows,
        bodies: &[AppliedBody<'m>],
    ) -> Action {
        let step = rows.step;
        let model = self.model;
        let mut a = ActionDraft::default();
        let mut sorted: Vec<(EntId, WriteKind, Option<ApiKey>)> = writes
            .iter()
            .map(|w| (self.ent_of[&w.entity], w.kind.clone(), w.via_api))
            .collect();
        sorted.sort_by_key(|(e, _, _)| *e);
        for (e, kind, via_api) in sorted {
            let role = match kind {
                WriteKind::Creates => ParamRole::New,
                WriteKind::Updates | WriteKind::Deletes => ParamRole::Existing,
            };
            let p = a.param(e, role);
            if rows.continued.contains(&self.ts.entities[e.index()].key) {
                a.continued.push(p);
            }
            if let (ParamRole::New, Some(api)) = (role, via_api) {
                a.params[usize::from(p)].via_api = Some(api);
                self.ts
                    .api_ids
                    .entry(api)
                    .or_insert_with(|| model.apis[api].id.clone());
            }
            match kind {
                WriteKind::Creates => a.effects.push(Effect::Create { param: p }),
                WriteKind::Deletes => a.effects.push(Effect::Delete { param: p }),
                WriteKind::Updates => {}
            }
        }
        let ent_of = &self.ent_of;
        let mut earlier: Vec<(EntId, u8)> = (rows.earlier.iter())
            .map(|(ek, wrote)| (ent_of[ek], *wrote))
            .collect();
        earlier.sort();
        for (e, wrote) in earlier {
            a.param(e, ParamRole::Earlier { step: wrote });
        }
        self.role_rows(uc, groups.len(), &mut a);
        self.sets_effects(uc, &mut a);
        self.add_effects(uc, &mut a);
        self.chosen_columns(uc, &mut a);
        self.transition_effects(uc, &mut a);
        self.writes_of_deleted_rows(uc, &a);
        self.conflicting_writes(uc, writes);
        self.creation_choices(&mut a);
        self.owner_bindings(uc, bodies, &mut a);
        self.link_effects(uc, &mut a);
        self.copy_effects(uc, &mut a, groups);
        self.time_effects(uc, &mut a, groups);
        self.default_times(&mut a);
        self.range_guards(uc, &mut a);
        self.run_marks(uc, &mut a, step, groups.len());
        let guards = self.condition_guards(bodies, &a.params);
        a.guards.extend(guards);
        self.arm_guards(uc, &mut a);
        self.restrict_guards(&mut a);
        Action {
            name,
            source: crate::lifecycle::types::ActId::at(0),
            origin: ActionOrigin::UseCase {
                uc,
                buc: first_buc(model, uc),
                step: (groups.len() > 1).then(|| u8::try_from(step + 1).expect("few groups")),
                trigger: None,
                more: None,
            },
            site: Site::new(
                ModelRef::UseCase(uc),
                &model
                    .decl_sites
                    .located(Kind::UseCase, &model.use_cases[uc].id),
            ),
            params: a.params,
            guards: a.guards,
            effects: a.effects,
        }
    }

    /// `ConflictingEffects` for each column of a row the use case deletes that a line of it
    /// also writes: a `transitions` arm, a `sets`, a `chooses`, or a `drives` (whose
    /// proposition is a column of the row). The delete resets every column of the row to base,
    /// so the line is a second write of the slot. A copy into the row is refused where it is
    /// built (`copy_effects`).
    fn writes_of_deleted_rows(&mut self, uc: UseCaseKey, a: &ActionDraft) {
        for eff in &a.effects {
            let (var, p, sites): (_, _, Vec<Site>) = match eff {
                Effect::Assign {
                    var, param, site, ..
                } => (*var, *param, vec![site.clone()]),
                Effect::Transition {
                    var, param, arms, ..
                } => (
                    *var,
                    *param,
                    (arms.iter()).map(|x| x.site.clone()).collect(),
                ),
                Effect::Choose {
                    var, param, values, ..
                } => (
                    *var,
                    *param,
                    (values.iter()).filter_map(|x| x.site.clone()).collect(),
                ),
                Effect::Create { .. } | Effect::Delete { .. } | Effect::Tick | Effect::Each(_) => {
                    continue
                }
            };
            let entity = a.params[usize::from(p)].entity;
            let decl = &self.ts.entities[entity.index()];
            if !a.effects.contains(&Effect::Delete { param: p }) || !decl.columns.contains(&var) {
                continue;
            }
            let mut sites = sites;
            sites.dedup();
            let diag = StateDiag::ConflictingEffects {
                usecase: self.model.use_cases[uc].id.clone(),
                column: self.ts.var_name(var),
                sites,
            };
            self.diag(vec![decl.key], diag);
        }
    }

    /// `ConflictingEffects` for each entity of the step's group that the use case, or one API
    /// it invokes, writes by two of `creates`, `updates` and `deletes`: the lines act on one
    /// parameter (D7), which cannot be a new row and an existing one, or kept and deleted.
    /// `infer_usecase_transactions` keeps one kind per entity, so the step holds only that one;
    /// this reads the lines of the write's origin instead. A `sets` or a transition is no such
    /// line, and a direct line beside an API's write of the entity is left alone (the
    /// API-versus-direct gap of D6).
    fn conflicting_writes(&mut self, uc: UseCaseKey, writes: &[UcWrite]) {
        let model = self.model;
        for w in writes {
            let from = w.via_api.map_or(NodeRef::UseCase(uc), NodeRef::Api);
            let sites: Vec<Site> = [RelKind::Creates, RelKind::Updates, RelKind::Deletes]
                .into_iter()
                .filter_map(|kind| {
                    let to = NodeRef::Entity(w.entity);
                    let i = (model.relations.iter()).position(|r| {
                        (r.kind == kind && r.options.role.is_none()) && r.from == from && r.to == to
                    })?;
                    Some(Site::new(ModelRef::Relation(i), &model.relations[i].site))
                })
                .collect();
            if sites.len() < 2 {
                continue;
            }
            let e = self.ent_of[&w.entity];
            let diag = StateDiag::ConflictingEffects {
                usecase: model.use_cases[uc].id.clone(),
                column: self.ts.var_name(self.ts.entities[e.index()].exists),
                sites,
            };
            self.diag(vec![w.entity], diag);
        }
    }

    /// The run guards and mark effects of step `step` (0-based) of `k`: a row the run first
    /// writes here is in no run (`none`) and takes this step's number; an `Earlier` row, or one
    /// the step goes on writing, carries the previous step's number and takes this step's, or
    /// `none` at the last step. A created row's mark is at base already. Two rows of one entity
    /// the run wrote carry the same mark, so the step binds two different ones.
    fn run_marks(&mut self, uc: UseCaseKey, a: &mut ActionDraft, step: usize, k: usize) {
        let this = id8(step) + 1;
        let next = if usize::from(this) < k {
            Value(this)
        } else {
            Value(0)
        };
        let mut of_run: Vec<(EntId, u8)> = Vec::new();
        for p in 0..a.params.len() {
            let Param { entity, role, .. } = a.params[p];
            let Some(&var) = self.run_marks.get(&(uc, entity)) else {
                continue;
            };
            let expected = match role {
                ParamRole::New => None,
                ParamRole::Existing if a.continued.contains(&id8(p)) => Some(this - 1),
                ParamRole::Existing => Some(0),
                ParamRole::Earlier { .. } => Some(this - 1),
                ParamRole::Parent { .. } | ParamRole::Triggered => continue,
            };
            let site = self.ts.vars[var.index()].site.clone();
            if let Some(mark) = expected {
                a.guards.push(Guard {
                    pred: Pred::Cmp(
                        Term::Slot {
                            var,
                            at: At::Param(id8(p)),
                        },
                        CmpOp::Eq,
                        Term::Lit(Value(mark)),
                    ),
                    why: GuardWhy::Run { step: mark },
                    site: site.clone(),
                });
                if mark > 0 {
                    for &(_, q) in of_run.iter().filter(|(e, _)| *e == entity) {
                        a.guards.push(Guard {
                            pred: Pred::Cmp(
                                Term::Index(At::Param(q)),
                                CmpOp::Ne,
                                Term::Index(At::Param(id8(p))),
                            ),
                            why: GuardWhy::Run { step: mark },
                            site: site.clone(),
                        });
                    }
                    of_run.push((entity, id8(p)));
                }
            }
            a.effects.push(Effect::Assign {
                var,
                param: id8(p),
                rhs: Rhs::Lit(next),
                site,
            });
        }
    }
}

/// The rows of a run that one step of a split use case meets.
struct StepRows {
    /// The step's index, from 0.
    step: usize,
    /// The entities it updates or deletes the run's own row of: an earlier step wrote it.
    continued: Vec<EntityKey>,
    /// The other rows earlier steps wrote, each by its entity and the step that first wrote it,
    /// from 1.
    earlier: Vec<(EntityKey, u8)>,
}

/// The rows each step meets. A run holds one row of an entity from the first step that writes
/// it, which every later update or delete of the entity goes on with, and one more for each
/// later step that creates a row of it (docs/state-derivation.md, "Runs of a split use case").
fn run_rows(groups: &[Vec<UcWrite>]) -> Vec<StepRows> {
    let mut held: Vec<(EntityKey, u8)> = Vec::new();
    let mut steps = Vec::new();
    for (step, writes) in groups.iter().enumerate() {
        let mut earlier = held.clone();
        let mut continued = Vec::new();
        for w in writes {
            let last = earlier.iter().rposition(|(ek, _)| *ek == w.entity);
            match last {
                Some(row) if w.kind != WriteKind::Creates => {
                    earlier.remove(row);
                    continued.push(w.entity);
                }
                _ => held.push((w.entity, id8(step) + 1)),
            }
        }
        steps.push(StepRows {
            step,
            continued,
            earlier,
        });
    }
    steps
}
