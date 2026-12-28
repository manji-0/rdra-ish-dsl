//! The key facts `relate` yields. `analysis::fk` writes them once; every consumer reads them.

use super::{
    ColumnType, EffectValue, EntityKey, ModelColumn, NodeRef, RelKind, SemanticModel, SetValue,
    UseCaseKey,
};
use crate::location::LocatedSpan;
use crate::tx::{infer_usecase_transactions, WriteKind};
use std::collections::BTreeSet;

/// Index into `SemanticModel::foreign_keys`. Stable for the life of the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FkId(u32);

impl FkId {
    pub(crate) fn at(index: usize) -> Self {
        FkId(u32::try_from(index).expect("fewer than 2^32 foreign keys"))
    }

    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// How a column names a row of the parent both sides of a key comparison are about
/// (`SemanticModel::key_comparison`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParentRef {
    /// The row this key links to.
    Key(FkId),
    /// The row that holds the column.
    Row,
}

/// How many rows one side of a key relates to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Multiplicity {
    pub min: Min,
    pub max: Max,
    /// At most this many: the high end of a child-side range `lo..hi` with `hi` from 2 to
    /// 255, which the lifecycle checks as `MaxCard_*`. `None` for `*` and `1`.
    pub most: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Min {
    #[default]
    Zero,
    One,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Max {
    One,
    Many,
}

/// `.on_delete(..)` / `.on_update(..)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefAction {
    Cascade,
    Restrict,
    SetNull,
    SetDefault,
    NoAction,
}

impl RefAction {
    pub const ALL: [RefAction; 5] = [
        RefAction::Cascade,
        RefAction::Restrict,
        RefAction::SetNull,
        RefAction::SetDefault,
        RefAction::NoAction,
    ];

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.as_str() == text)
    }

    /// The spelling the DSL accepts, which CSV, JSON Schema and `list` print.
    pub fn as_str(self) -> &'static str {
        match self {
            RefAction::Cascade => "cascade",
            RefAction::Restrict => "restrict",
            RefAction::SetNull => "set_null",
            RefAction::SetDefault => "set_default",
            RefAction::NoAction => "no_action",
        }
    }
}

/// The one key fact of a relate whose child holds the key (N:1, 1:N, 1:1). An N:M with
/// `.via(J)` yields its two facts through the junction's N:1 relates.
#[derive(Clone, Debug)]
pub struct ForeignKey {
    pub child: EntityKey,
    pub parent: EntityKey,
    /// `.role(x)`. `None` names the key after its parent: column `{parent}_{pk}` and owner
    /// `{child}._owner_{parent}`. `(child, role)` is unique among a child's keys.
    pub role: Option<String>,
    /// `(child column, parent key column)` pairs in parent key order, one per parent key
    /// column. Empty when `analysis::fk` rejected the key (`DuplicateRelateRole`,
    /// `MissingPk`, `FkConflict`, a `.key(..)` error).
    pub columns: Vec<(String, String)>,
    /// Children per parent: `max == One` is a 1:1; `min == One` is a child-side range
    /// `1..*` / `1..1`, which the lifecycle checks as `MinCard_*`.
    pub children: Multiplicity,
    /// Parents per child: `Zero` is `.optional()`, a nullable key.
    pub parent_min: Min,
    pub on_delete: Option<RefAction>,
    pub on_update: Option<RefAction>,
    /// Index into `SemanticModel::relations` of the relate that yields it.
    pub relation: usize,
    pub site: Option<LocatedSpan>,
}

impl ForeignKey {
    /// The role, or the parent id when `.role` is absent.
    pub fn role_or<'a>(&'a self, parent_id: &'a str) -> &'a str {
        self.role.as_deref().unwrap_or(parent_id)
    }

    pub fn optional(&self) -> bool {
        self.parent_min == Min::Zero
    }

    pub fn unique(&self) -> bool {
        self.children.max == Max::One
    }

    /// Whether the database rejects deleting a parent that a child still names: `restrict`,
    /// `no_action`, or no `.on_delete`, the SQL default the export leaves in place.
    pub fn delete_rejected(&self) -> bool {
        matches!(
            self.on_delete,
            None | Some(RefAction::Restrict | RefAction::NoAction)
        )
    }
}

/// A set of columns no two rows of an entity share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UniqueKey {
    pub columns: Vec<String>,
    pub source: UniqueSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UniqueSource {
    /// `@unique(a, b)` on the entity.
    Declared,
    /// The two key columns of an N:M junction.
    Junction(FkId, FkId),
    /// The columns of a composite 1:1 key. A single-column one stays on the column.
    OneToOne(FkId),
}

/// The key a join between two entities follows: [`SemanticModel::join_key`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Join {
    /// No key joins the two entities.
    Unrelated,
    Key(FkId),
    /// Several keys join them, and no `.role(role)` names exactly one. Holds the candidates.
    Ambiguous(Vec<FkId>),
}

impl SemanticModel {
    /// The name `.role(..)` picks a key by: its role, or the parent id when it has none.
    pub fn key_role<'a>(&'a self, fk: &'a ForeignKey) -> &'a str {
        fk.role_or(&self.entities[fk.parent].id)
    }

    /// Whether `.role(selector)` names `fk`. Case-insensitive, so `.role(Order)` names the key
    /// whose default role is `order`.
    pub fn key_named(&self, fk: &ForeignKey, selector: &str) -> bool {
        self.key_role(fk).eq_ignore_ascii_case(selector)
    }

    /// Every key between `a` and `b`, in either direction.
    pub fn keys_between(
        &self,
        a: EntityKey,
        b: EntityKey,
    ) -> impl Iterator<Item = (FkId, &ForeignKey)> {
        self.foreign_keys().filter(move |(_, fk)| {
            (fk.child, fk.parent) == (a, b) || (fk.child, fk.parent) == (b, a)
        })
    }

    /// The one rule every join follows (`.along`, `.has`/`.none`, a `holds` body, a copy
    /// source): one key between `a` and `b` is the join; among several, the one a selector
    /// in `by` names; otherwise the join is ambiguous.
    pub fn join_key(&self, a: EntityKey, b: EntityKey, by: &[String]) -> Join {
        let between: Vec<(FkId, &ForeignKey)> = self.keys_between(a, b).collect();
        let named: Vec<FkId> = between
            .iter()
            .filter(|(_, fk)| by.iter().any(|s| self.key_named(fk, s)))
            .map(|&(id, _)| id)
            .collect();
        match (between.as_slice(), named.as_slice()) {
            ([], _) => Join::Unrelated,
            ([(id, _)], _) | (_, [id]) => Join::Key(*id),
            (_, []) => Join::Ambiguous(between.iter().map(|&(id, _)| id).collect()),
            (_, named) => Join::Ambiguous(named.to_vec()),
        }
    }

    pub fn foreign_keys(&self) -> impl Iterator<Item = (FkId, &ForeignKey)> {
        self.foreign_keys
            .iter()
            .enumerate()
            .map(|(i, fk)| (FkId::at(i), fk))
    }

    /// The shortest chain of keys from one of `from` to `to`, both ends included.
    pub fn key_path(&self, from: &[EntityKey], to: EntityKey) -> Option<Vec<EntityKey>> {
        let mut prev: Vec<(EntityKey, Option<EntityKey>)> =
            from.iter().map(|&e| (e, None)).collect();
        let mut frontier: Vec<EntityKey> = from.to_vec();
        while !frontier.is_empty() && !prev.iter().any(|(e, _)| *e == to) {
            let mut next = Vec::new();
            for &at in &frontier {
                for (_, fk) in self.foreign_keys() {
                    let other = match (fk.child == at, fk.parent == at) {
                        (true, _) => fk.parent,
                        (_, true) => fk.child,
                        _ => continue,
                    };
                    if !prev.iter().any(|(e, _)| *e == other) {
                        prev.push((other, Some(at)));
                        next.push(other);
                    }
                }
            }
            frontier = next;
        }
        let mut path = vec![to];
        let mut at = to;
        while let (_, Some(p)) = prev.iter().find(|(e, _)| *e == at)? {
            path.push(*p);
            at = *p;
        }
        path.reverse();
        Some(path)
    }

    pub fn foreign_key(&self, id: FkId) -> &ForeignKey {
        &self.foreign_keys[id.index()]
    }

    /// How `lhs == rhs` compares two rows of one parent, when at least one side is a
    /// single-column key and the other is a key to the same parent column, or that column
    /// itself: `Request.approver_id == Request.requester_id`, `User.id == Request.requester_id`.
    /// `None` for any other pair of columns, which compares by value.
    pub fn key_comparison(
        &self,
        lhs: (EntityKey, &str),
        rhs: (EntityKey, &str),
    ) -> Option<(ParentRef, ParentRef)> {
        // The key a column is, with the parent column its values are taken from.
        let key = |(entity, column)| match self.column_fk(entity, column)? {
            (id, fk) if fk.columns.len() == 1 => Some((id, (fk.parent, fk.columns[0].1.as_str()))),
            _ => None,
        };
        match (key(lhs), key(rhs)) {
            (Some((l, a)), Some((r, b))) if a == b => Some((ParentRef::Key(l), ParentRef::Key(r))),
            (Some((l, a)), _) if a == rhs => Some((ParentRef::Key(l), ParentRef::Row)),
            (_, Some((r, b))) if b == lhs => Some((ParentRef::Row, ParentRef::Key(r))),
            _ => None,
        }
    }

    /// The key a column of `entity` belongs to, if it is a key column.
    pub fn column_fk(&self, entity: EntityKey, column: &str) -> Option<(FkId, &ForeignKey)> {
        self.foreign_keys().find(|(_, fk)| {
            fk.child == entity && fk.columns.iter().any(|(child, _)| child == column)
        })
    }

    /// Composite unique sets of `entity`: the declared ones, then each junction pair and
    /// composite 1:1 key that no declared set already covers. Single-column `@unique` stays
    /// on the column.
    pub fn unique_keys(&self, entity: EntityKey) -> Vec<UniqueKey> {
        let mut keys: Vec<UniqueKey> = self.entities[entity]
            .unique_constraints
            .iter()
            .map(|columns| UniqueKey {
                columns: columns.clone(),
                source: UniqueSource::Declared,
            })
            .collect();
        let junctions = self
            .junction_keys
            .iter()
            .filter(|&&(junction, ..)| junction == entity)
            .map(|&(_, a, b)| (vec![a, b], UniqueSource::Junction(a, b)));
        let one_to_one = self
            .foreign_keys()
            .filter(|(_, fk)| fk.child == entity && fk.unique() && fk.columns.len() > 1)
            .map(|(id, _)| (vec![id], UniqueSource::OneToOne(id)));
        for (ids, source) in junctions.chain(one_to_one) {
            let mut columns: Vec<String> = ids
                .iter()
                .flat_map(|&id| self.foreign_key(id).columns.iter().map(|(c, _)| c.clone()))
                .collect();
            columns.sort();
            let covered = keys.iter().any(|key| {
                let mut declared = key.columns.clone();
                declared.sort();
                declared == columns
            });
            if !covered {
                keys.push(UniqueKey { columns, source });
            }
        }
        keys
    }

    /// The `@soft_delete` column that a `deletes` of `entity` marks, where the row stays in the
    /// database: a `Bool`, or a nullable date or time. `None` where the delete removes the row:
    /// without such a column, and where some use case writes the column itself. There the mark is
    /// that use case's, a row that has it is still present, and `deletes` is what removes it for
    /// good. `None` too where nothing deletes `entity`.
    pub fn delete_marker(&self, entity: EntityKey) -> Option<&ModelColumn> {
        let marker = (self.entities[entity].columns.iter()).find(|c| c.is_soft_delete)?;
        let markable = match marker.col_type {
            ColumnType::Bool => true,
            ColumnType::Date | ColumnType::DateTime => marker.is_nullable,
            _ => false,
        };
        let is = |e: EntityKey, column: &str| e == entity && column == marker.name;
        let written = marker.derived_expr.is_some()
            || (self.column_effects.iter()).any(|e| is(e.entity, &e.column))
            || (self.column_choices.iter()).any(|c| is(c.entity, &c.column))
            || (self.proposition_effects.iter()).any(|p| is(p.entity, &p.prop.lhs_column));
        let deleted = (self.relations.iter())
            .any(|r| r.kind == RelKind::Deletes && r.to == NodeRef::Entity(entity));
        (deleted && markable && !written).then_some(marker)
    }

    /// The `@soft_delete` column of `entity`, when the unique set `columns` holds only among
    /// the rows it does not mark: a declared set, and a key a relate makes (1:1, junction) where
    /// `deletes` marks the row (`delete_marker`), whose key a new row may then take. One a
    /// foreign key references, and every set of an entity without a marker that tells a live
    /// row (a `Bool`, or a nullable column) hold over all rows: `None`.
    pub fn live_marker(&self, entity: EntityKey, columns: &[String]) -> Option<&ModelColumn> {
        let same = |set: &mut dyn Iterator<Item = &String>| {
            set.collect::<BTreeSet<_>>() == columns.iter().collect::<BTreeSet<_>>()
        };
        let marker = (self.entities[entity].columns.iter()).find(|c| c.is_soft_delete)?;
        let referenced = (self.foreign_keys())
            .any(|(_, fk)| fk.parent == entity && same(&mut fk.columns.iter().map(|(_, p)| p)));
        let relate = self.foreign_keys().any(|(_, fk)| {
            fk.child == entity && fk.unique() && same(&mut fk.columns.iter().map(|(c, _)| c))
        });
        let junction = (self.unique_keys(entity).iter())
            .any(|u| u.source != UniqueSource::Declared && same(&mut u.columns.iter()));
        let tells = marker.is_nullable || marker.col_type == ColumnType::Bool;
        let every_row = (relate || junction) && self.delete_marker(entity).is_none();
        (tells && !referenced && !every_row).then_some(marker)
    }

    /// Whether the lifecycle can check the primary key of `entity` as a unique set: every
    /// column is a foreign key's, an Enum, a Bool, a variation's, or a number or a date every
    /// creating use case sets to a literal, and the key is no 1:1 key, which has a rule of its
    /// own. Any other number is not modelled as fresh per row: a created row starts at the
    /// column's base value, so two rows would seem to share it.
    pub fn primary_key_is_checkable(&self, entity: EntityKey) -> bool {
        let e = &self.entities[entity];
        let held = |name: &String| {
            self.column_fk(entity, name).is_some()
                || e.columns.iter().any(|c| {
                    c.name == *name
                        && matches!(
                            c.col_type,
                            ColumnType::Enum(_) | ColumnType::Bool | ColumnType::Variation(_)
                        )
                })
                || self.creators_write(entity, name, |v| matches!(v, SetValue::Value(_)))
        };
        let one_to_one = self.foreign_keys().any(|(_, fk)| {
            fk.child == entity
                && fk.unique()
                && fk.columns.len() == e.primary_key.len()
                && fk.columns.iter().all(|(c, _)| e.primary_key.contains(c))
        });
        !e.primary_key.is_empty() && e.primary_key.iter().all(held) && !one_to_one
    }

    /// Whether some use case creates rows of `entity` and each that does has a `sets` of
    /// `column` with no `.when` and a value `counts` takes, so no row keeps the base value.
    pub fn creators_write(
        &self,
        entity: EntityKey,
        column: &str,
        counts: impl Fn(&SetValue) -> bool,
    ) -> bool {
        let writers: BTreeSet<_> = (self.column_effects.iter())
            .filter(|e| e.entity == entity && e.column == column)
            .filter(|e| e.guard.is_none() && counts(&e.value))
            .map(|e| e.origin)
            .collect();
        self.creators_are_in(entity, &writers)
    }

    /// Whether some use case creates rows of `entity` and `usecases` holds each that does.
    fn creators_are_in(&self, entity: EntityKey, usecases: &BTreeSet<UseCaseKey>) -> bool {
        // Few columns have a writer, and the inference reads the whole model.
        !usecases.is_empty() && {
            let creators = self.creators(entity);
            !creators.is_empty() && creators.is_subset(usecases)
        }
    }

    /// The use cases that create rows of `entity`.
    pub fn creators(&self, entity: EntityKey) -> BTreeSet<UseCaseKey> {
        (infer_usecase_transactions(self).into_iter())
            .filter(|utx| {
                utx.writes()
                    .any(|w| w.entity == entity && w.kind == WriteKind::Creates)
            })
            .map(|utx| utx.usecase)
            .collect()
    }

    /// Whether the caller of each use case that creates a row of `entity` gives one of `columns`,
    /// a number, a date or a `String`: `chooses(UC, E.col)`.
    pub fn creators_choose_one_of(&self, entity: EntityKey, columns: &[String]) -> bool {
        let open = |c: &&ModelColumn| {
            let finite = matches!(
                c.col_type,
                ColumnType::Enum(_) | ColumnType::Bool | ColumnType::Variation(_)
            );
            !finite && columns.contains(&c.name)
        };
        (self.entities[entity].columns.iter().filter(open)).any(|c| {
            let choosers = (self.column_choices.iter())
                .filter(|x| x.entity == entity && x.column == c.name)
                .map(|x| x.origin)
                .collect();
            self.creators_are_in(entity, &choosers)
        })
    }

    /// Whether two rows of `entity` can come to agree on `columns` only by a value a caller gives
    /// (`creators_choose_one_of`), so a service that refuses a value another row has keeps the set
    /// unique. `among` are the other columns that say which rows the set holds for, those of its
    /// `.where(...)`. A use case that brings an existing row to a value of the model's own, or
    /// back among those rows, makes two rows agree with nothing for its caller to change.
    pub fn callers_give_one_of(
        &self,
        entity: EntityKey,
        columns: &[String],
        among: &[String],
    ) -> bool {
        if !self.creators_choose_one_of(entity, columns) {
            return false;
        }
        let read = |column: &String| columns.contains(column) || among.contains(column);
        // A primary key covers the deleted rows too, so a restored row has its key all along.
        let key = &self.entities[entity].primary_key;
        let keyed = key.len() == columns.len() && key.iter().all(|c| columns.contains(c));
        let marker = (self.live_marker(entity, columns).filter(|_| !keyed)).map(|m| &m.name);
        let deletes = |value: &SetValue| {
            matches!(
                value.literal(),
                Some(EffectValue::Present | EffectValue::Bool(true))
            )
        };
        let set = (self.column_effects.iter())
            .filter(|e| e.entity == entity)
            .filter(|e| read(&e.column) || (marker == Some(&e.column) && !deletes(&e.value)))
            .map(|e| e.origin);
        let moved = (self.state_transitions.iter())
            .filter(|t| t.entity == entity && read(&t.column))
            .map(|t| t.usecase);
        let has_link = columns.iter().any(|c| self.column_fk(entity, c).is_some());
        let linked = (self.links.iter())
            .filter(|l| has_link && l.child == entity)
            .map(|l| l.origin);
        let writers: BTreeSet<_> = set.chain(moved).chain(linked).collect();
        let creators = self.creators(entity);
        writers.iter().all(|uc| {
            creators.contains(uc)
                || (self.column_choices.iter())
                    .any(|x| x.origin == *uc && x.entity == entity && columns.contains(&x.column))
        })
    }

    /// Whether each new row of `entity` gets a value of its own in one of `columns`: a
    /// `@generated` column no use case sets or `chooses`. The rows then differ in the set.
    pub fn issues_one_of(&self, entity: EntityKey, columns: &[String]) -> bool {
        (self.entities[entity].columns.iter())
            .filter(|c| c.generated.is_some() && columns.contains(&c.name))
            .any(|c| {
                let set = (self.column_effects.iter()).map(|e| (e.entity, &e.column));
                let given = (self.column_choices.iter()).map(|x| (x.entity, &x.column));
                !set.chain(given).any(|w| w == (entity, &c.name))
            })
    }
}
