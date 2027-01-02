//! Rules over several entities: scoped cross-entity invariants and related-row quantifiers.

use super::display::{cross_display, cross_displays, entity_list, quantifier_display};
use super::guards::{Chain, PathOwner};
use super::{at_of, cmp_op, columns_cmp, forbidden_premises, implies, premise, Binding};
use crate::lifecycle::build::Builder;
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::narrow::id8;
use crate::lifecycle::types::{arith, Addend, Arith, ArithOp, CmpOp, Premise, Total};
use crate::lifecycle::types::{At, Domain, InvText, ModelRef, Pred, Site, Term, Value};
use crate::model::{
    CountBound, CrossConstraintScope, CrossEntityCondition, EntityKey, FkId, PeerCmp, PeerColumn,
    QuantifierKind, RelatedQuantifier, TallyCmp, TallyThan,
};

impl Builder<'_> {
    /// Binders for a cross constraint's scope, plus the relate links its `.along` names.
    pub(super) fn scope_binding(
        &mut self,
        scope: &[EntityKey],
        semantics: &CrossConstraintScope,
        constraint: &str,
        site: &Site,
    ) -> Option<(Binding, Pred)> {
        let mut binding: Binding = Vec::new();
        for &ek in scope {
            if at_of(&binding, ek).is_none() {
                binding.push((ek, At::Bound(id8(binding.len()))));
            }
        }
        let CrossConstraintScope::RelationPath {
            path, links: keys, ..
        } = semantics
        else {
            return Some((binding, Pred::True));
        };
        if let Some(out) = scope.iter().find(|ek| !path.contains(ek)) {
            let id = self.model.entities[*out].id.clone();
            let reason = format!("along(..) does not cover {id}");
            self.unbindable_scope(scope, constraint, reason, site);
            return None;
        }
        // A path entity the conditions do not read joins the binders. The conditions do not
        // depend on it, so binding it universally under the link is binding it existentially.
        for &ek in path {
            if at_of(&binding, ek).is_none() {
                binding.push((ek, At::Bound(id8(binding.len()))));
            }
        }
        match self.hop_links(path, keys, &binding) {
            Ok(links) => Some((binding, Pred::And(links))),
            Err(reason) => {
                self.unbindable_scope(scope, constraint, reason, site);
                None
            }
        }
    }

    /// `UnbindableScope` on `scope`: the rule `constraint` binds nothing for `reason`.
    pub(super) fn unbindable_scope(
        &mut self,
        scope: &[EntityKey],
        constraint: &str,
        reason: String,
        site: &Site,
    ) {
        self.diag(
            scope.to_vec(),
            StateDiag::UnbindableScope {
                constraint: constraint.to_string(),
                reason,
                site: site.clone(),
            },
        );
    }

    /// The owner links of the hops of an `.along(..)` path, each through the key resolved
    /// for it, over a `binding` that binds every path entity. `Err` says why the path binds
    /// nothing: it is too short, or no key joins a hop.
    pub(super) fn hop_links(
        &self,
        path: &[EntityKey],
        keys: &[Option<FkId>],
        binding: &Binding,
    ) -> Result<Vec<Pred>, String> {
        if path.len() < 2 {
            return Err("along(..) needs at least two entities".to_string());
        }
        let mut links = Vec::new();
        for (i, pair) in path.windows(2).enumerate() {
            let key = keys.get(i).copied().flatten();
            let bound = |ek| at_of(binding, ek).expect("every path entity is bound");
            let (a, b) = (bound(pair[0]), bound(pair[1]));
            match key.and_then(|fk| self.key_link(fk, (pair[0], a), (pair[1], b))) {
                Some(link) => links.push(link),
                None => {
                    let (x, y) = (
                        &self.model.entities[pair[0]].id,
                        &self.model.entities[pair[1]].id,
                    );
                    return Err(format!("no N:1, 1:N, or 1:1 relate binds {x} and {y}"));
                }
            }
        }
        Ok(links)
    }

    pub(super) fn cross_invariants(&mut self) {
        let model = self.model;
        for (i, c) in model.cross_forbidden_constraints.iter().enumerate() {
            let site = Site::new(ModelRef::CrossForbidden(i), &c.site);
            let conditions = cross_display(model, &c.conditions);
            let constraint = format!("forbidden({conditions})");
            let Some((binding, link)) =
                self.scope_binding(&c.scope, &c.scope_semantics, &constraint, &site)
            else {
                continue;
            };
            let conds = self.cross_all(&c.conditions, &binding, &site);
            let Pred::And(parts) = &conds else {
                unreachable!("cross_all builds a conjunction")
            };
            let premises = forbidden_premises(&link, parts, &cross_displays(model, &c.conditions));
            let body = implies(link, Pred::Not(Box::new(conds)));
            let text = InvText::CrossForbidden {
                entities: entity_list(model, &c.scope),
                conditions,
            };
            self.push_invariant(
                "MultiForbidden",
                i,
                &binding,
                (body, premises),
                text,
                c.label.clone(),
                site,
            );
        }
        for (i, c) in model.cross_entity_invariants.iter().enumerate() {
            let site = Site::new(ModelRef::CrossInvariant(i), &c.site);
            let guards = cross_display(model, &c.guards);
            let requireds = cross_display(model, &c.requireds);
            let constraint = format!("invariant(when {guards} then {requireds})");
            let Some((binding, link)) =
                self.scope_binding(&c.scope, &c.scope_semantics, &constraint, &site)
            else {
                continue;
            };
            let g = self.cross_all(&c.guards, &binding, &site);
            let r = self.cross_all(&c.requireds, &binding, &site);
            let premises = vec![premise(vec![link.clone(), g.clone()], guards.clone())];
            let body = implies(link, implies(g, r));
            let text = InvText::CrossInvariant {
                entities: entity_list(model, &c.scope),
                guards,
                requireds,
            };
            let body = (body, premises);
            self.push_invariant("MultiInv", i, &binding, body, text, c.label.clone(), site);
        }
    }

    /// `Has` is a witness among the related rows, `None` a universal over them. The related
    /// instance is `At::Bound(depth)`, linked to every entity of `binding` it has an owner var
    /// with; with no such relate the related rows are quantified independently.
    ///
    /// The quantifier ranges over the rows present in the pre-state. Its conditions read the
    /// quantified row even where `binding` already holds the related entity (the instance a
    /// use case creates or updates, a witness, or the anchor itself), so a guard on a use case
    /// that creates the related entity never reads the instance being created.
    pub(super) fn quantified(
        &mut self,
        q: &RelatedQuantifier,
        binding: &Binding,
        depth: u8,
        site: &Site,
    ) -> Pred {
        if let QuantifierKind::Tally(tally) = &q.kind {
            return self.tally(q, tally, binding, depth, site, |b, rows| {
                b.quantified(rows, binding, depth, site)
            });
        }
        let mut inner: Binding = binding
            .iter()
            .filter(|(ek, _)| *ek != q.related)
            .copied()
            .collect();
        inner.push((q.related, At::Bound(depth)));
        let conds = self.cross_all(&q.conditions, &inner, site);
        let statement = quantifier_display(self.model, q);
        let peers = match at_of(binding, q.related) {
            Some(own) => self.peer_values(q, own, At::Bound(depth), site),
            None => Vec::new(),
        };
        let links: Vec<Pred> = binding
            .iter()
            // A row `.same`, `.below` or `.above` compares with is its peer, not its parent: a self key links nothing.
            .filter(|(ek, _)| q.peers.is_empty() || *ek != q.related)
            .filter_map(|&owner| {
                let related = (q.related, At::Bound(depth));
                self.owner_link(owner, related, &q.by, &statement, site)
            })
            .chain(peers)
            .collect();
        let link = if links.is_empty() {
            Pred::True
        } else {
            Pred::And(links)
        };
        let entity = self.ent_of[&q.related];
        match q.kind {
            QuantifierKind::Tally(_) => unreachable!("a tally is built above"),
            QuantifierKind::Has => Pred::Exists {
                entity,
                body: Box::new(Pred::And(vec![link, conds])),
            },
            QuantifierKind::None => Pred::Forall {
                entity,
                body: Box::new(implies(link, Pred::Not(Box::new(conds)))),
            },
            QuantifierKind::Count { bound, n } => Pred::Count {
                entity,
                body: Box::new(Pred::And(vec![link, conds])),
                op: count_op(bound),
                n,
            },
        }
    }

    /// The total of `q` compared as `tally` says. `rows` builds the count of the rows one side of
    /// it reads, a `RelatedQuantifier` with that side's conditions alone, each row at
    /// `At::Bound(depth)`: the rows a total reads are the ones a count would.
    pub(super) fn tally(
        &mut self,
        q: &RelatedQuantifier,
        tally: &TallyCmp,
        binding: &Binding,
        depth: u8,
        site: &Site,
        rows: impl Fn(&mut Self, &RelatedQuantifier) -> Pred,
    ) -> Pred {
        let mut addends = Vec::new();
        for (i, side) in tally.sides().enumerate() {
            let counted = RelatedQuantifier {
                kind: QuantifierKind::Count {
                    bound: CountBound::Exactly,
                    n: 1,
                },
                conditions: q.conditions[side.conditions.clone()].to_vec(),
                ..q.clone()
            };
            let Pred::Count { body, .. } = rows(self, &counted) else {
                unreachable!("a count builds a count")
            };
            let amount = match &side.column {
                None => None,
                Some(column) => match self.added(q.related, column, At::Bound(depth), site) {
                    Some(term) => Some(term),
                    None => return Pred::True,
                },
            };
            addends.push(Addend {
                of: *body,
                amount,
                minus: i == 1,
            });
        }
        let than = match &tally.than {
            TallyThan::Rows(_) => Some(Term::Int(0)),
            TallyThan::Int(n) => Some(Term::Int(*n)),
            TallyThan::Column(c) => {
                at_of(binding, c.entity).and_then(|at| self.added(c.entity, &c.column, at, site))
            }
        };
        let Some(than) = than else {
            return Pred::True;
        };
        Pred::Total(Box::new(Total {
            entity: self.ent_of[&q.related],
            addends,
            op: cmp_op(tally.op),
            than,
        }))
    }

    /// A number column of a total. `None` with the reason reported: one without a var, or a
    /// calculated one that reads a column with a null.
    fn added(&mut self, ek: EntityKey, column: &str, at: At, site: &Site) -> Option<Term> {
        let (term, domain) = self.read_slot(ek, column, at, site)?;
        if domain.is_numeric() && !domain.has_null() {
            return Some(term);
        }
        self.diag(
            vec![ek],
            StateDiag::UnsupportedComparison {
                comparison: format!("a total of {}.{column}", self.model.entities[ek].id),
                reason: "it can be null, and a total adds up numbers".to_string(),
                site: site.clone(),
            },
        );
        None
    }

    /// `.same(col, ..)`, `.below(col)` and `.above(col)` of `q`: the counted row at `other` is not
    /// the body's row at `own`, and it holds an equal, a lower or a higher value in each column.
    /// Under `.same` alone the two are as two rows that break `@unique(col, ..)`. A key's columns
    /// compare the row the key names, so a key over several columns is listed whole. A null
    /// equals nothing and is neither lower nor higher. Empty without such a call.
    fn peer_values(&mut self, q: &RelatedQuantifier, own: At, other: At, site: &Site) -> Vec<Pred> {
        let model = self.model;
        let ek = q.related;
        let mut parts = Vec::new();
        // A new row is not present before the step, so no counted row is it.
        if !q.peers.is_empty() && !matches!(own, At::Next(_)) {
            parts.push(Pred::Cmp(Term::Index(other), CmpOp::Ne, Term::Index(own)));
        }
        let mut keys: Vec<FkId> = Vec::new();
        let same = |c: &String| (q.peers.iter()).any(|p| p.cmp == PeerCmp::Same && p.column == *c);
        for PeerColumn { cmp, column } in &q.peers {
            let op = match cmp {
                PeerCmp::Same => CmpOp::Eq,
                PeerCmp::Below => CmpOp::Lt,
                PeerCmp::Above => CmpOp::Gt,
            };
            let key = model
                .column_fk(ek, column)
                .filter(|(_, fk)| fk.columns.iter().all(|(c, _)| same(c)));
            if let Some((fk, _)) = key {
                if keys.contains(&fk) {
                    continue;
                }
                if let Some(var) = self.owner_var(fk) {
                    keys.push(fk);
                    let slot = |at| Term::Slot { var, at };
                    if let Domain::Instance { optional: true, .. } =
                        self.ts.vars[var.index()].domain
                    {
                        parts.push(Pred::Cmp(slot(own), CmpOp::Ne, Term::Lit(Value::NULL)));
                    }
                    parts.push(Pred::Cmp(slot(other), CmpOp::Eq, slot(own)));
                    continue;
                }
            }
            let there = self.read_slot(ek, column, other, site);
            let here = self.read_slot(ek, column, own, site);
            if let (Some(there), Some(here)) = (there, here) {
                parts.push(columns_cmp(&self.ts, there, op, here));
            } else {
                let entity = &model.entities[ek].id;
                self.diag(
                    vec![ek],
                    StateDiag::UnsupportedComparison {
                        comparison: format!(".{}({column}) on {entity}", cmp.method()),
                        reason: format!("{column} has no value the checks keep, or is one column of a key over several, which `.same` lists whole"),
                        site: site.clone(),
                    },
                );
            }
        }
        parts
    }

    pub(super) fn quantifiers(&mut self) {
        let model = self.model;
        for (i, c) in model.quantifier_constraints.iter().enumerate() {
            let q = &c.quantifier;
            let site = Site::new(ModelRef::Quantifier(i), &q.site);
            let anchor: Binding = vec![(c.anchor, At::Bound(0))];
            let guards = self.cross_all(&c.guards, &anchor, &site);
            let mut premises = vec![premise(
                vec![guards.clone()],
                cross_display(model, &c.guards),
            )];
            // `none` says something only of rows of the related entity; `has` asks for one.
            if matches!(q.kind, QuantifierKind::None | QuantifierKind::Tally(_)) {
                let related = Pred::Exists {
                    entity: self.ent_of[&q.related],
                    body: Box::new(Pred::True),
                };
                let text = format!("some {} row beside it", model.entities[q.related].id);
                premises.push(premise(vec![related], text));
            }
            if let QuantifierKind::Count { bound, n } = q.kind {
                premises.extend(self.count_premise(q.related, bound, n));
                let rule = format!("Quantifier_{}_{i}", model.entities[c.anchor].id);
                self.count_above_bound((&rule, false), q.related, bound, n, &site);
            }
            let when = format!(
                "{} when ({})",
                model.entities[c.anchor].id,
                cross_display(model, &c.guards)
            );
            let related = &model.entities[q.related].id;
            let mut constraint = match &q.kind {
                QuantifierKind::Tally(tally) => {
                    let show =
                        |c: &CrossEntityCondition| cross_display(model, std::slice::from_ref(c));
                    let total = crate::rules::tally_display(model, q, tally, show);
                    match c.guards.is_empty() {
                        true => total,
                        false => format!("{when} {total}"),
                    }
                }
                QuantifierKind::Count { n, .. } => {
                    format!("{when} {} {n} {related}", q.kind.method())
                }
                kind => format!("{when} {} {related}", kind.method()),
            };
            if !q.conditions.is_empty() && !matches!(q.kind, QuantifierKind::Tally(_)) {
                constraint.push_str(&format!(" where ({})", cross_display(model, &q.conditions)));
            }
            let inner = match &c.along {
                CrossConstraintScope::RelationPath { path, links, .. } => {
                    constraint.push_str(&format!(" along {}", entity_list(model, path)));
                    let chain = Chain {
                        segment: path,
                        keys: links,
                        owner: PathOwner::Rule {
                            constraint: &constraint,
                            scope: &[c.anchor],
                        },
                        site: &site,
                    };
                    self.quantified_along(q, &anchor, 1, chain, &site)
                }
                CrossConstraintScope::GlobalProduct => self.quantified(q, &anchor, 1, &site),
            };
            if let (QuantifierKind::Tally(tally), Pred::Total(total)) = (&q.kind, &inner) {
                premises.extend(self.limit_premise(q, tally, total, &guards));
            }
            let text = InvText::Quantifier {
                anchor: model.entities[c.anchor].id.clone(),
                related: model.entities[q.related].id.clone(),
                constraint,
            };
            self.push_invariant(
                "Quantifier",
                i,
                &anchor,
                (implies(guards, inner), premises),
                text,
                c.label.clone(),
                site,
            );
        }
    }
}

/// The comparison a counted quantifier makes of its count with `n`.
pub(super) fn count_op(bound: CountBound) -> CmpOp {
    match bound {
        CountBound::AtMost => CmpOp::Le,
        CountBound::AtLeast => CmpOp::Ge,
        CountBound::Exactly => CmpOp::Eq,
    }
}

impl Builder<'_> {
    /// The premise of a count that only more than `n` rows can break (`at_most`, a range's
    /// high end): some state has `n + 1` rows of `related`, linked or not. When the bounds
    /// give `related` `n` slots or fewer, no state has them, and the text says which count
    /// lifts the bound. `None` for `at_least` and `exactly`, which fewer rows break.
    pub(super) fn count_premise(
        &self,
        related: EntityKey,
        bound: CountBound,
        n: u8,
    ) -> Option<Premise> {
        if bound != CountBound::AtMost {
            return None;
        }
        let id = &self.model.entities[related].id;
        let entity = self.ent_of[&related];
        let rows = u16::from(n) + 1;
        let slots = self.ts.slots(entity);
        let mut text = format!("{rows} rows of {id}");
        if slots < usize::from(rows) {
            text.push_str(&format!(
                " ({id} has {slots} slot{}; --instances {id}={rows} gives it {rows})",
                if slots == 1 { "" } else { "s" }
            ));
        }
        // No `u8` count is 256, and no bound reaches it: the premise is never met.
        let pred = match u8::try_from(rows) {
            Ok(rows) => Pred::Count {
                entity,
                body: Box::new(Pred::True),
                op: CmpOp::Ge,
                n: rows,
            },
            Err(_) => Pred::Not(Box::new(Pred::True)),
        };
        Some(Premise { pred, text })
    }

    /// The premise of a limit on a total: some state the rule applies in has a total at the limit.
    /// Where none has, the rows or the numbers of the run are too few to pass it. `None` for `==`
    /// and `!=`, which are no limit.
    fn limit_premise(
        &self,
        q: &RelatedQuantifier,
        tally: &TallyCmp,
        total: &Total,
        guards: &Pred,
    ) -> Option<Premise> {
        let beside = |op| match &total.than {
            Term::Int(n) => Term::Int(arith(op, *n, 1)),
            than => Term::Arith(Box::new(Arith {
                column: String::new(),
                lhs: than.clone(),
                op,
                rhs: Term::Int(1),
            })),
        };
        let (op, than) = match total.op {
            CmpOp::Le => (CmpOp::Ge, total.than.clone()),
            CmpOp::Lt => (CmpOp::Ge, beside(ArithOp::Sub)),
            CmpOp::Ge => (CmpOp::Le, total.than.clone()),
            CmpOp::Gt => (CmpOp::Le, beside(ArithOp::Add)),
            CmpOp::Eq | CmpOp::Ne => return None,
        };
        let model = self.model;
        let show = |c: &CrossEntityCondition| cross_display(model, std::slice::from_ref(c));
        let id = &model.entities[q.related].id;
        let slots = self.ts.slots(total.entity);
        let text = format!(
            "{} at its limit ({id} has {slots} slot{}; --instances {id}={} gives it more)",
            crate::rules::tally_display(model, q, tally, show),
            if slots == 1 { "" } else { "s" },
            slots + 1
        );
        let at_limit = Pred::Total(Box::new(Total {
            op,
            than,
            ..total.clone()
        }));
        let pred = Pred::And(vec![guards.clone(), at_limit]);
        Some(Premise { pred, text })
    }

    /// `CountAboveBound` on a count that needs `n` rows (`at_least`, `exactly`) of an entity
    /// the bounds give fewer slots: every state the rule applies in breaks it, or the
    /// condition (`guard`) holds in none.
    pub(super) fn count_above_bound(
        &mut self,
        (rule, guard): (&str, bool),
        related: EntityKey,
        bound: CountBound,
        n: u8,
        site: &Site,
    ) {
        let slots = self.ts.slots(self.ent_of[&related]);
        if bound == CountBound::AtMost || usize::from(n) <= slots {
            return;
        }
        let entity = self.model.entities[related].id.clone();
        self.diag(
            vec![related],
            StateDiag::CountAboveBound {
                rule: rule.to_string(),
                guard,
                entity,
                n,
                slots: id8(slots),
                site: site.clone(),
            },
        );
    }
}
