//! The guards a `holds` condition body gives an action: one per body, with its `.along` path.

use crate::lifecycle::narrow::id8;
use std::collections::HashSet;

use super::{at_of, cond_entities, implies, Binding};
use crate::analysis::{applied_bodies, AppliedBody};
use crate::lifecycle::build::Builder;
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::types::{At, Guard, GuardWhy, ModelRef, Param, ParamRole, Pred, Site};
use crate::model::{
    along_hops, ApiKey, ConditionKey, CrossConstraintScope, CrossEntityCondition, EntityKey, FkId,
    HoldsBody, Join, LinkKind, QualifiedModelColumnRef, QuantifierKind, RelatedQuantifier,
    UseCaseKey,
};
use crate::tx::{UcWrite, WriteKind};

/// What an entity of a `holds` body's `.along` path is to the guard ([`Builder::path_roles`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PathRole {
    /// A row the action binds.
    Bound,
    /// A row some present instance supplies: the body compares it, or nothing counts it.
    Witness,
    /// The row a `.has`/`.none` counts along the path.
    Counted,
    /// A row of a counted entity's chain, between its anchor and it.
    Hop,
}

impl PathRole {
    /// Bound in the guard's outer scope, where a counted entity's chain starts.
    fn is_outer(self) -> bool {
        matches!(self, PathRole::Bound | PathRole::Witness)
    }
}

/// The part of an `.along` path a `.has`/`.none` counts along ([`Builder::quantified_along`]):
/// from its anchor to the counted entity, with the keys of its hops, and what an unbindable
/// hop is reported on.
#[derive(Clone, Copy)]
pub(super) struct Chain<'a> {
    pub(super) segment: &'a [EntityKey],
    pub(super) keys: &'a [Option<FkId>],
    pub(super) owner: PathOwner<'a>,
    pub(super) site: &'a Site,
}

/// The statement an `.along` path belongs to, which a hop no key binds is reported on
/// ([`Builder::path_links`]).
#[derive(Clone, Copy)]
pub(super) enum PathOwner<'a> {
    /// The `holds` body of `ck` applied to `uc`, comparing `read`: `UnbindableCondition`.
    Body {
        uc: UseCaseKey,
        ck: ConditionKey,
        read: &'a [EntityKey],
    },
    /// A rule over `scope`: `UnbindableScope`.
    Rule {
        constraint: &'a str,
        scope: &'a [EntityKey],
    },
}

impl<'m> Builder<'m> {
    /// One guard per `holds` body the action carries (`Builder::step_bodies`), each read on
    /// the action's pre-state. An entity the action binds reads its param: on the pre-state,
    /// or in the successor (`At::Next`) when the action creates it, so the body constrains
    /// what is created. Any other entity, an entity a later step of the use case writes
    /// included, is `Exists` over present instances of the pre-state, one witness per entity
    /// shared by the body's atoms, linked by a direct owner var (one hop) to each param or
    /// other witness it relates to; with no such relate it is independent.
    pub(in crate::lifecycle::build) fn condition_guards(
        &mut self,
        bodies: &[AppliedBody<'m>],
        params: &[Param],
    ) -> Vec<Guard> {
        let mut guards = Vec::new();
        for b in bodies {
            let site = Site::new(ModelRef::Condition(b.cond), &b.body.site);
            let pred = self.body_pred(b.usecase, b.cond, params, &site);
            guards.push(Guard {
                pred,
                why: GuardWhy::Condition {
                    cond: b.cond,
                    later: self.later_reads.get(&(b.usecase, b.cond)).copied(),
                },
                site,
            });
        }
        guards
    }

    /// `GuardReadsLaterStep` for each `holds` body that step 1 of the split use case `uc`
    /// carries and that compares an entity step 1 does not write and a later step creates:
    /// the guard is read before step 1, when the run has no row of it yet, so it reads rows
    /// that are not the run's. `groups` lists each step's writes, in transaction order.
    pub(in crate::lifecycle::build) fn later_step_reads(
        &mut self,
        uc: UseCaseKey,
        groups: &[Vec<UcWrite>],
        written_apis: &HashSet<ApiKey>,
    ) {
        let model = self.model;
        let Some(first) = groups.first() else {
            return;
        };
        for b in self.step_bodies(uc, first, 0, written_apis) {
            let later = b
                .body
                .conds
                .iter()
                .flat_map(cond_entities)
                .filter(|ek| !first.iter().any(|w| w.entity == *ek))
                .find_map(|ek| {
                    let (step, writes) =
                        groups.iter().enumerate().skip(1).find(|(_, writes)| {
                            writes
                                .iter()
                                .any(|w| w.entity == ek && w.kind == WriteKind::Creates)
                        })?;
                    let mut apis: Vec<String> = Vec::new();
                    for api in writes
                        .iter()
                        .filter(|w| w.entity == ek && w.kind == WriteKind::Creates)
                        .filter_map(|w| w.via_api)
                    {
                        let id = model.apis[api].id.clone();
                        if !apis.contains(&id) {
                            apis.push(id);
                        }
                    }
                    Some((ek, step + 1, apis))
                });
            let Some((ek, step, apis)) = later else {
                continue;
            };
            self.later_reads.insert((uc, b.cond), ek);
            self.diag(
                vec![ek],
                StateDiag::GuardReadsLaterStep {
                    condition: model.conditions[b.cond].id.clone(),
                    usecase: model.use_cases[uc].id.clone(),
                    entity: model.entities[ek].id.clone(),
                    step,
                    apis,
                    site: Site::new(ModelRef::Condition(b.cond), &b.body.site),
                },
            );
        }
    }

    /// The first `given(E.col)` of `body` on an entity of which `params` writes no row: another
    /// transaction of the use case takes the value.
    fn unwritten_given<'b>(
        &self,
        body: &'b HoldsBody,
        params: &[Param],
    ) -> Option<&'b QualifiedModelColumnRef> {
        let written = |ek: EntityKey| {
            let mut rows = params.iter().filter(|p| p.role.is_written());
            rows.any(|p| self.ts.entities[p.entity.index()].key == ek)
        };
        (body.conds.iter())
            .flat_map(CrossEntityCondition::columns)
            .find(|c| c.given && !written(c.entity))
    }

    /// The `holds` body of `ck` over an action's params, as [`Self::condition_guards`] reads it.
    /// With `.along(..)`, the path's keys join its rows and only the hops link: a path entity
    /// the action does not bind is a witness, or, when a `.has`/`.none` counts it and the body
    /// does not compare it, the quantifier's row, counted along the path from the nearest
    /// entity before it that the action binds or the body compares ([`Self::path_roles`]).
    /// Each entity of the path is one row, so the entities before a brace are one row for
    /// every braced sibling, and each sibling links to that row. Without a path, each witness
    /// links to each bound entity or other witness that one key joins it to. A quantifier's
    /// row links to the rows of the entities the body compares or its path names, not to every
    /// row the action binds. Where the step links or moves a child to the parent it binds, the
    /// body reads that key as the step leaves it, so it speaks of the parent the child gets.
    pub(in crate::lifecycle::build) fn body_pred(
        &mut self,
        uc: UseCaseKey,
        ck: ConditionKey,
        params: &[Param],
        site: &Site,
    ) -> Pred {
        let entities = &self.ts.entities;
        let row = |ek: EntityKey, is: &dyn Fn(ParamRole) -> bool| {
            let at =
                (params.iter()).position(|p| entities[p.entity.index()].key == ek && is(p.role));
            at.map(id8)
        };
        // The rows `Builder::link_effects` links.
        self.moved = (self.model.links.iter())
            .filter(|l| l.origin == uc && l.kind != LinkKind::Unlinks && l.child != l.parent)
            .filter_map(|l| {
                let key = l.key?;
                let parent = row(l.parent, &|r| r.is_row())
                    .or_else(|| row(l.parent, &|r| r == ParamRole::Parent { key }))?;
                Some((key, row(l.child, &|r| r.is_written())?, parent))
            })
            .collect();
        let pred = self.read_body(uc, ck, params, site);
        self.moved.clear();
        pred
    }

    fn read_body(
        &mut self,
        uc: UseCaseKey,
        ck: ConditionKey,
        params: &[Param],
        site: &Site,
    ) -> Pred {
        let model = self.model;
        let Some(body) = model.conditions[ck].body.as_ref() else {
            return Pred::True;
        };
        let statement = format!("holds({}, ...)", model.conditions[ck].id);
        let body_site = Site::new(ModelRef::Condition(ck), &body.site);
        let mut binding: Binding = Vec::new();
        for e in params.iter().map(|p| p.entity) {
            let ek = self.ts.entities[e.index()].key;
            if at_of(&binding, ek).is_some() {
                continue;
            }
            let Some(i) = self.read_param(params, e, &body.by) else {
                continue;
            };
            let at = match params[usize::from(i)].role {
                ParamRole::New => At::Next(i),
                ParamRole::Existing
                | ParamRole::Parent { .. }
                | ParamRole::Earlier { .. }
                | ParamRole::Triggered => At::Param(i),
            };
            binding.push((ek, at));
        }
        if let Some(given) = self.unwritten_given(body, params) {
            let entity = &model.entities[given.entity].id;
            let diag = StateDiag::UnsupportedComparison {
                comparison: given.display(model),
                reason: format!("the transaction of {} that checks {} does not write {entity}, so the caller gives it no value of {entity}; apply the condition to the API of the transaction that does", model.use_cases[uc].id, model.conditions[ck].id),
                site: body_site,
            };
            self.diag(vec![given.entity], diag);
            return Pred::False;
        }
        let read: Vec<EntityKey> = body.conds.iter().flat_map(cond_entities).collect();
        let (path, keys, branches): (&[EntityKey], &[Option<FkId>], usize) = match &body.along {
            CrossConstraintScope::RelationPath {
                path,
                links,
                branches,
                ..
            } => (path, links, *branches),
            CrossConstraintScope::GlobalProduct => (&[], &[], 0),
        };
        let roles = self.path_roles(uc, ck, body, path, &binding, &read, &body_site);
        let mut witnesses = Vec::new();
        let outer = path
            .iter()
            .zip(&roles)
            .filter(|(_, role)| **role == PathRole::Witness)
            .map(|(ek, _)| *ek)
            .chain(read.iter().copied());
        for ek in outer {
            if at_of(&binding, ek).is_none() {
                binding.push((ek, At::Bound(id8(witnesses.len()))));
                witnesses.push(self.ent_of[&ek]);
            }
        }
        let witness = |(_, at): (EntityKey, At)| matches!(at, At::Bound(_));
        let mut parts = Vec::new();
        let owner = PathOwner::Body {
            uc,
            ck,
            read: &read,
        };
        // The pairs of entities a key joins, linked or reported as ambiguous.
        let mut joined: Vec<(EntityKey, EntityKey)> = Vec::new();
        if path.is_empty() {
            for (i, &x) in binding.iter().enumerate() {
                for &y in &binding[i + 1..] {
                    if !(witness(x) || witness(y)) {
                        continue;
                    }
                    if model.join_key(x.0, y.0, &body.by) != Join::Unrelated {
                        joined.push((x.0, y.0));
                    }
                    parts.extend(self.owner_link(x, y, &body.by, &statement, &body_site));
                }
            }
        } else if branches > 0 {
            // A branching path counts no entity of it (`AlongBranchCounted`), so each of its
            // entities is bound or a witness, and each hop links in the outer scope.
            debug_assert!(roles.iter().all(|r| r.is_outer()));
            for (i, (a, b)) in along_hops(path.len(), branches).enumerate() {
                let (hop, key) = ([path[a], path[b]], [keys.get(i).copied().flatten()]);
                parts.extend(self.path_links(&hop, &key, &binding, &owner, &body_site));
            }
        } else {
            // The hops between two entities of the outer scope link there; a hop into a
            // counted entity's chain links inside its quantifier.
            let mut from = 0;
            while from < path.len() {
                let mut to = from + 1;
                while to < path.len() && roles[from].is_outer() && roles[to].is_outer() {
                    to += 1;
                }
                if to - from >= 2 {
                    let (run, hops) = (&path[from..to], &keys[from..to - 1]);
                    parts.extend(self.path_links(run, hops, &binding, &owner, &body_site));
                }
                from = to;
            }
            if path.len() < 2 {
                parts.extend(self.path_links(path, keys, &binding, &owner, &body_site));
            }
        }
        joined.extend(along_hops(path.len(), branches).map(|(a, b)| (path[a], path[b])));
        self.unjoined_reads(uc, ck, &binding, &joined, &read, &body_site);
        parts.extend(
            body.conds
                .iter()
                .map(|c| self.cross_atom(c, &binding, site)),
        );
        parts.retain(|p| *p != Pred::True);
        let depth = id8(witnesses.len());
        // The rows this body reads. A row the action binds for its writes or for another
        // condition is not among them, and links no counted row.
        let own: Binding = binding
            .iter()
            .filter(|(ek, _)| read.contains(ek) || path.contains(ek))
            .copied()
            .collect();
        for q in &body.quantifiers {
            if let QuantifierKind::Count { bound, n } = q.kind {
                let rule = (model.conditions[ck].id.as_str(), true);
                self.count_above_bound(rule, q.related, bound, n, &body_site);
            }
            let counted = path
                .iter()
                .position(|ek| *ek == q.related)
                .filter(|&r| roles[r] == PathRole::Counted);
            let anchor = counted.map(|r| {
                (0..r)
                    .rev()
                    .find(|&i| roles[i].is_outer())
                    .expect("a counted entity follows an anchor")
            });
            let (rows, hops): (&Binding, &[EntityKey]) = match (counted, anchor) {
                (Some(r), Some(anchor)) => (&binding, &path[anchor..=r]),
                _ => (&own, &[]),
            };
            let unread =
                q.conditions.iter().flat_map(cond_entities).find(|ek| {
                    *ek != q.related && !hops.contains(ek) && at_of(rows, *ek).is_none()
                });
            if let Some(ek) = unread {
                let reason = format!(
                    "`.{}(...)` compares {}, of which the body reads no row; compare it beside the other conditions, `holds({}, .., {}.column == value)`, or name it on the `.along(...)` path before {}",
                    q.kind.method(),
                    model.entities[ek].id,
                    model.conditions[ck].id,
                    model.entities[ek].id,
                    model.entities[q.related].id
                );
                self.unbindable(uc, ck, vec![ek], reason, &body_site);
            }
            let pred = match counted.zip(anchor) {
                Some((r, anchor)) => {
                    let chain = Chain {
                        segment: &path[anchor..=r],
                        keys: &keys[anchor..r],
                        owner: PathOwner::Body {
                            uc,
                            ck,
                            read: &read,
                        },
                        site: &body_site,
                    };
                    self.quantified_along(q, &binding, depth, chain, site)
                }
                None => self.quantified(q, &own, depth, site),
            };
            parts.push(pred);
        }
        witnesses
            .into_iter()
            .rev()
            .fold(Pred::And(parts), |inner, entity| Pred::Exists {
                entity,
                body: Box::new(inner),
            })
    }

    /// The role of each entity of a `holds` body's `.along` path on an action that binds
    /// `binding` (its params), where the body compares `read`. A counted entity's chain runs
    /// from the nearest bound or compared entity before it; a path that names a counted
    /// entity before any such anchor, or goes on past a counted entity to an entity nothing
    /// counts, is `UnbindableCondition`, and the entity is read as a witness.
    #[allow(clippy::too_many_arguments)]
    fn path_roles(
        &mut self,
        uc: UseCaseKey,
        ck: ConditionKey,
        body: &HoldsBody,
        path: &[EntityKey],
        binding: &Binding,
        read: &[EntityKey],
        site: &Site,
    ) -> Vec<PathRole> {
        let model = self.model;
        let outer = |ek: EntityKey| at_of(binding, ek).is_some() || read.contains(&ek);
        let counting = |ek: EntityKey| {
            body.quantifiers
                .iter()
                .find(|q| q.related == ek)
                .map(|q| q.kind.method())
        };
        let id = |ek: EntityKey| model.entities[ek].id.as_str();
        let mut roles: Vec<PathRole> = Vec::with_capacity(path.len());
        for (i, &ek) in path.iter().enumerate() {
            let anchor = (0..i).rev().find(|&j| outer(path[j]));
            let run_end = (i + 1..path.len())
                .find(|&j| outer(path[j]))
                .unwrap_or(path.len());
            let last_counted = (anchor.map_or(0, |a| a + 1)..i)
                .rev()
                .find(|&j| roles[j] == PathRole::Counted);
            let counted_after = (i + 1..run_end).any(|j| counting(path[j]).is_some());
            let reason = if at_of(binding, ek).is_some() {
                roles.push(PathRole::Bound);
                continue;
            } else if read.contains(&ek) {
                roles.push(PathRole::Witness);
                let Some(c) = last_counted else {
                    continue;
                };
                format!(
                    "along(..) joins {}, which the body compares, through {}, which `.{}` counts; put {} before {}",
                    id(ek), id(path[c]), counting(path[c]).unwrap_or("none"), id(ek), id(path[c])
                )
            } else if let Some(kind) = counting(ek) {
                if anchor.is_some() {
                    roles.push(PathRole::Counted);
                    continue;
                }
                roles.push(PathRole::Witness);
                format!(
                    "along(..) names {}, which `.{kind}` counts, before any entity {} binds or the body compares; start the path at one",
                    id(ek),
                    model.use_cases[uc].id
                )
            } else if counted_after && anchor.is_some() {
                roles.push(PathRole::Hop);
                continue;
            } else {
                roles.push(PathRole::Witness);
                let Some(c) = last_counted else {
                    continue;
                };
                format!(
                    "along(..) goes on past {}, which `.{}` counts, to {}, which nothing reads; end the path at {}",
                    id(path[c]), counting(path[c]).unwrap_or("none"), id(ek), id(path[c])
                )
            };
            self.unbindable(uc, ck, vec![ek], reason, site);
        }
        roles
    }

    /// `UnbindableCondition` on `entities`: the body of `ck` applied to `uc` guards nothing
    /// for `reason`.
    fn unbindable(
        &mut self,
        uc: UseCaseKey,
        ck: ConditionKey,
        entities: Vec<EntityKey>,
        reason: String,
        site: &Site,
    ) {
        let model = self.model;
        self.diag(
            entities,
            StateDiag::UnbindableCondition {
                condition: model.conditions[ck].id.clone(),
                usecase: model.use_cases[uc].id.clone(),
                reason,
                site: site.clone(),
            },
        );
    }

    /// [`Self::hop_links`] over `path`, or the error it reports on `owner` and no link.
    fn path_links(
        &mut self,
        path: &[EntityKey],
        keys: &[Option<FkId>],
        binding: &Binding,
        owner: &PathOwner<'_>,
        site: &Site,
    ) -> Vec<Pred> {
        match self.hop_links(path, keys, binding) {
            Ok(links) => links,
            Err(reason) => {
                match *owner {
                    PathOwner::Body { uc, ck, read } => {
                        self.unbindable(uc, ck, read.to_vec(), reason, site);
                    }
                    PathOwner::Rule { constraint, scope } => {
                        self.unbindable_scope(scope, constraint, reason, site);
                    }
                }
                Vec::new()
            }
        }
    }

    /// [`Self::quantified`] along a path: `chain.segment` runs from an entity `binding` binds
    /// to `q.related`, whose entities after the first are bound at `depth`, `depth + 1`, .. in
    /// path order. Every row of each entity between, and of `q.related`, that the hops' keys
    /// chain to the anchor's row is counted: `Forall` for `.none`, so no chain reaches a
    /// matching row, and `Exists` for `.has`, so some chain does. A count binds `q.related`
    /// first, at `depth`, and the entities between after it: it counts the rows of
    /// `q.related` that some chain reaches, each once however many chains reach it.
    pub(super) fn quantified_along(
        &mut self,
        q: &RelatedQuantifier,
        binding: &Binding,
        depth: u8,
        chain: Chain<'_>,
        site: &Site,
    ) -> Pred {
        if let QuantifierKind::Tally(tally) = &q.kind {
            return self.tally(q, tally, binding, depth, site, |b, rows| {
                b.quantified_along(rows, binding, depth, chain, site)
            });
        }
        let Chain {
            segment,
            keys,
            owner,
            site: path_site,
        } = chain;
        let rows = &segment[1..];
        // The binder order: path order, or for a count the counted entity first.
        let order: Vec<EntityKey> = match q.kind {
            QuantifierKind::Count { .. } | QuantifierKind::Tally(_) => std::iter::once(q.related)
                .chain(rows.iter().copied().filter(|ek| *ek != q.related))
                .collect(),
            QuantifierKind::Has | QuantifierKind::None => rows.to_vec(),
        };
        let mut inner: Binding = binding
            .iter()
            .filter(|(ek, _)| !rows.contains(ek))
            .copied()
            .collect();
        for (i, &ek) in order.iter().enumerate() {
            inner.push((ek, At::Bound(depth + id8(i))));
        }
        let links = self.path_links(segment, keys, &inner, &owner, path_site);
        let conds = self.cross_all(&q.conditions, &inner, site);
        let link = Pred::And(links);
        let body = match q.kind {
            QuantifierKind::Has | QuantifierKind::Count { .. } | QuantifierKind::Tally(_) => {
                Pred::And(vec![link, conds])
            }
            QuantifierKind::None => implies(link, Pred::Not(Box::new(conds))),
        };
        let (outer, between) = order.split_first().expect("a path past its anchor");
        let body = between.iter().rev().fold(body, |body, ek| {
            let entity = self.ent_of[ek];
            let body = Box::new(body);
            match q.kind {
                QuantifierKind::Has | QuantifierKind::Count { .. } | QuantifierKind::Tally(_) => {
                    Pred::Exists { entity, body }
                }
                QuantifierKind::None => Pred::Forall { entity, body },
            }
        });
        let (entity, body) = (self.ent_of[outer], Box::new(body));
        match q.kind {
            QuantifierKind::Tally(_) => unreachable!("a tally is built above"),
            QuantifierKind::Has => Pred::Exists { entity, body },
            QuantifierKind::None => Pred::Forall { entity, body },
            QuantifierKind::Count { bound, n } => Pred::Count {
                entity,
                body,
                op: super::cross_rules::count_op(bound),
                n,
            },
        }
    }

    /// `UnjoinedGuardRead` for each entity the body compares that is a witness no chain of
    /// `joined` pairs reaches from a row the action binds: the guard holds when any row of it
    /// satisfies the body, wherever it is.
    fn unjoined_reads(
        &mut self,
        uc: UseCaseKey,
        ck: ConditionKey,
        binding: &Binding,
        joined: &[(EntityKey, EntityKey)],
        read: &[EntityKey],
        site: &Site,
    ) {
        let model = self.model;
        let bound: Vec<EntityKey> = binding
            .iter()
            .filter(|(_, at)| !matches!(at, At::Bound(_)))
            .map(|(ek, _)| *ek)
            .collect();
        let mut reached = bound.clone();
        let mut grew = true;
        while grew {
            grew = false;
            for &(a, b) in joined {
                for (from, to) in [(a, b), (b, a)] {
                    if reached.contains(&from) && !reached.contains(&to) {
                        reached.push(to);
                        grew = true;
                    }
                }
            }
        }
        let mut reported: Vec<EntityKey> = Vec::new();
        for &ek in read {
            if reached.contains(&ek) || reported.contains(&ek) {
                continue;
            }
            reported.push(ek);
            let usecase = &model.use_cases[uc].id;
            let entity = &model.entities[ek].id;
            let fix = match model.key_path(&bound, ek) {
                Some(path) => {
                    let ids: Vec<&str> =
                        path.iter().map(|e| model.entities[*e].id.as_str()).collect();
                    format!(
                        "add `.along({})` to read the row joined to the use case's, or write {entity} in {usecase}",
                        ids.join(", ")
                    )
                }
                None => format!(
                    "relate {entity} to an entity {usecase} writes and add `.along(...)`, or write {entity} in {usecase}"
                ),
            };
            self.diag(
                vec![ek],
                StateDiag::UnjoinedGuardRead {
                    condition: model.conditions[ck].id.clone(),
                    usecase: usecase.clone(),
                    entity: entity.clone(),
                    fix,
                    site: site.clone(),
                },
            );
        }
    }

    /// A body applied to a use case that writes nothing has no action to guard.
    pub(in crate::lifecycle::build) fn inert_conditions(&mut self) {
        let model = self.model;
        for b in applied_bodies(model) {
            if self.active_ucs.contains(&b.usecase) {
                continue;
            }
            self.unbindable(
                b.usecase,
                b.cond,
                b.body.conds.iter().flat_map(cond_entities).collect(),
                format!(
                    "the use case writes nothing, so no action carries the guard; to give it a step, write what it records, such as a flag `sets({uc}, Entity.reminded == true)`, or raise an event and guard the use case it triggers",
                    uc = model.use_cases[b.usecase].id
                ),
                &Site::new(ModelRef::Condition(b.cond), &b.body.site),
            );
        }
    }
}
