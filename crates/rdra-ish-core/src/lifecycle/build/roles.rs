//! `updates(UC, E).role(role)`: the use case also writes the row of `E` that a row it writes names
//! by the key `role` (docs/state-derivation.md, "Rows by their role").
//!
//! The row is the `Parent` param of the key, as for a row that a guard or a copy reads by the
//! role, so each of them speaks of the row written. It is never the action's own row of `E`: a
//! line without `.role` writes that one.

use super::{ActionDraft, Builder};
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::narrow::id8;
use crate::lifecycle::types::{
    At, CmpOp, EntId, Guard, GuardWhy, ModelRef, ParamRole, Pred, Site, Term,
};
use crate::model::{EntityKey, FkId, NodeRef, SemanticModel, UseCaseKey};

/// An `updates(UC, E).role(role)`, as [`SemanticModel::role_updates`] gives it.
type RoleLine<'m> = (EntityKey, &'m str, usize);

fn no_row_names(model: &SemanticModel, uc: UseCaseKey, entity: EntityKey) -> String {
    let (uc, entity) = (&model.use_cases[uc].id, &model.entities[entity].id);
    format!("no row that {uc} writes has a key to {entity} with this role; write the row that names it there too")
}

impl Builder<'_> {
    /// Binds each row that `uc` writes by its role. Runs before the lines of the use case, which
    /// write it, and before the owner bindings, which link a created child to it.
    pub(super) fn role_rows(&mut self, uc: UseCaseKey, steps: usize, a: &mut ActionDraft) {
        let model = self.model;
        for line in model.role_updates(uc) {
            if let Err(why) = self.role_row(uc, steps, a, line) {
                self.unsupported_role(uc, line, why);
            }
        }
    }

    /// Each row written by its role in a use case that has no step: it writes no row of its own,
    /// so none names the row, and without a word the line would do nothing.
    pub(super) fn role_rows_of_no_step(&mut self, left_out: &[UseCaseKey]) {
        let model = self.model;
        for uc in model.use_cases.keys() {
            if self.uc_actions.contains_key(&uc) || left_out.contains(&uc) {
                continue;
            }
            for line in model.role_updates(uc) {
                let why = no_row_names(model, uc, line.0);
                self.unsupported_role(uc, line, why);
            }
        }
    }

    fn unsupported_role(&mut self, uc: UseCaseKey, (entity, role, line): RoleLine, why: String) {
        let model = self.model;
        let diag = StateDiag::UnsupportedRole {
            usecase: model.use_cases[uc].id.clone(),
            entity: model.entities[entity].id.clone(),
            role: role.to_string(),
            why,
            site: Site::new(ModelRef::Relation(line), &model.relations[line].site),
        };
        self.diag(vec![entity], diag);
    }

    fn role_row(
        &self,
        uc: UseCaseKey,
        steps: usize,
        a: &mut ActionDraft,
        (entity, role, line): RoleLine,
    ) -> Result<(), String> {
        let model = self.model;
        let uc_id = &model.use_cases[uc].id;
        let entity_id = &model.entities[entity].id;
        if steps > 1 {
            return Err(format!("{uc_id} runs as several transactions"));
        }
        if model.each_updates.iter().any(|(u, ..)| *u == uc) {
            return Err(format!(
                "{uc_id} changes every matching row with `.each(...)` too"
            ));
        }
        let many = |from: &NodeRef| *from == NodeRef::UseCase(uc);
        if model.many_creates.iter().any(|(from, _)| many(from)) {
            return Err(format!("{uc_id} creates rows with `.many()` too"));
        }
        let no_state = || format!("{entity_id} has no state the checks track");
        let e = *self.ent_of.get(&entity).ok_or_else(no_state)?;
        let keys: Vec<(FkId, EntId, u8)> = model
            .foreign_keys()
            .filter(|(_, k)| k.parent == entity && model.key_named(k, role))
            .filter_map(|(id, k)| {
                let child = *self.ent_of.get(&k.child)?;
                Some((id, child, a.param_of(child)?))
            })
            .collect();
        let (fk, c) = match keys.as_slice() {
            [(fk, _, c)] => (*fk, *c),
            [] => return Err(no_row_names(model, uc, entity)),
            _ => {
                return Err(format!(
                    "several rows that {uc_id} writes have a key to {entity_id} with this role"
                ))
            }
        };
        let var = self.owner_var(fk).ok_or_else(no_state)?;
        if a.parent(e, fk).is_some() {
            // The line stands twice.
            return Ok(());
        }
        let others: Vec<u8> = (0..id8(a.params.len()))
            .filter(|&q| {
                let p = &a.params[usize::from(q)];
                p.entity == e && p.role != ParamRole::New
            })
            .collect();
        let q = a.param(e, ParamRole::Parent { key: fk });
        let index = |p| Term::Index(At::Param(p));
        if a.params[usize::from(c)].role != ParamRole::New && !self.linked_key(uc, fk) {
            let owner = Term::Slot {
                var,
                at: At::Param(c),
            };
            a.guards.push(Guard {
                pred: Pred::Cmp(owner, CmpOp::Eq, index(q)),
                why: GuardWhy::Owner,
                site: self.ts.vars[var.index()].site.clone(),
            });
        }
        // Two lines on one row would be two writes of it.
        for other in others {
            a.guards.push(Guard {
                pred: Pred::Cmp(index(other), CmpOp::Ne, index(q)),
                why: GuardWhy::RolesDiffer,
                site: Site::new(ModelRef::Relation(line), &model.relations[line].site),
            });
        }
        Ok(())
    }

    /// The param of the row that a line of `uc` on `entity` with the `.role(..)` selectors `by`
    /// writes in this action.
    pub(super) fn line_param(
        &self,
        a: &ActionDraft,
        uc: UseCaseKey,
        entity: EntityKey,
        by: &[String],
    ) -> Option<u8> {
        let e = *self.ent_of.get(&entity)?;
        let Some(role) = self.model.role_written(uc, entity, by) else {
            return a.param_of(e);
        };
        a.params
            .iter()
            .position(|p| match p.role {
                ParamRole::Parent { key } => {
                    p.entity == e && self.model.key_named(self.model.foreign_key(key), role)
                }
                _ => false,
            })
            .map(id8)
    }
}

impl ActionDraft {
    /// The param of the row of `entity` that the key `fk` names, where one is bound already.
    pub(super) fn parent(&self, entity: EntId, fk: FkId) -> Option<u8> {
        (self.params.iter())
            .position(|p| p.entity == entity && p.role == ParamRole::Parent { key: fk })
            .map(id8)
    }
}
