//! The state vars of a system: one per entity column, one owner slot per foreign key, and the clock.

use std::collections::{HashMap, HashSet};

use super::Builder;
use crate::lifecycle::build::naming;
use crate::lifecycle::diag::{RangeLeftOut, StateDiag};
use crate::lifecycle::types::{
    Action, ActionOrigin, Birth, CmpOp, Domain, Effect, EntId, EntityDecl, Guard, GuardWhy,
    ModelRef, Pred, Site, Start, Term, Value, VarId, VarKind,
};
use crate::model::{ColumnType, DefaultFn, EntityKey, Min, ModelColumn, UseCaseKey};
use crate::tx::{infer_usecase_transactions, WriteKind};

/// The domain and base value of an Enum or variation column: its `default`, else null under
/// `@null`, else the first value.
fn named_values(values: Vec<String>, nullable: bool, default: Option<&str>) -> (Domain, Value) {
    let (domain, unset) = if nullable {
        (Domain::NullableEnum(values), Value::NULL)
    } else {
        let domain = Domain::Enum(values);
        let first = domain.of_variant(0);
        (domain, first)
    };
    let base = default.and_then(|d| domain.of_name(d)).unwrap_or(unset);
    (domain, base)
}

impl Builder<'_> {
    pub(super) fn entities(&mut self) {
        let model = self.model;
        let mut creators: HashMap<EntityKey, HashSet<UseCaseKey>> = HashMap::new();
        for utx in infer_usecase_transactions(model) {
            for w in utx.writes().filter(|w| w.kind == WriteKind::Creates) {
                creators.entry(w.entity).or_default().insert(utx.usecase);
            }
        }
        let created: HashSet<EntityKey> = creators.keys().copied().collect();
        let mut keys: Vec<EntityKey> = model
            .entities
            .keys()
            .filter(|ek| !model.publication.is_published(*ek))
            .collect();
        keys.sort_by(|a, b| model.entities[*a].id.cmp(&model.entities[*b].id));
        for (i, &ek) in keys.iter().enumerate() {
            self.ent_of.insert(ek, EntId::at(i));
        }
        for &ek in &keys {
            let e = self.ent_of[&ek];
            let birth = if created.contains(&ek) {
                Birth::Created
            } else {
                Birth::PreExisting
            };
            let exists = self.push_var(
                VarKind::Exists(e),
                Domain::Existence,
                Value::ABSENT,
                Site::bare(ModelRef::Entity(ek)),
            );
            let mut columns = Vec::new();
            for col in &model.entities[ek].columns {
                if let Some(var) = self.column_var(e, ek, col, birth) {
                    columns.push(var);
                    self.variation_default(ek, col, var, creators.get(&ek));
                }
            }
            for key in naming::driven_props(model, ek) {
                let var = self.push_var(
                    VarKind::Prop {
                        entity: e,
                        key: key.clone(),
                    },
                    Domain::Bool,
                    Value::FALSE,
                    Site::bare(ModelRef::Entity(ek)),
                );
                self.prop_var.insert((e, key), var);
                columns.push(var);
            }
            if birth == Birth::PreExisting {
                self.diag(vec![ek], StateDiag::NoCreationPath);
            }
            let entity = &model.entities[ek];
            self.ts.entities.push(EntityDecl {
                key: ek,
                id: entity.id.clone(),
                label: entity.label.clone(),
                birth,
                slots: self.bounds.of(&entity.id),
                exists,
                columns,
                owners: Vec::new(),
            });
        }
        self.owner_vars();
    }

    fn column_var(
        &mut self,
        e: EntId,
        ek: EntityKey,
        col: &ModelColumn,
        birth: Birth,
    ) -> Option<VarId> {
        let model = self.model;
        if model.column_fk(ek, &col.name).is_some() {
            // A relate's foreign key is the owner var, not a state column.
            return None;
        }
        if col.derived_expr.is_some() {
            // Its readers substitute the expression; nothing writes it.
            self.derived_date(ek, col);
            return None;
        }
        let key = (ek, col.name.clone());
        // A row created without a default holds null in a `@null` column, as the SQL
        // export's nullable column does; a `@default(null)` names that null.
        let default = col
            .default_val
            .as_deref()
            .filter(|d| !(col.is_nullable && *d == "null"));
        let (domain, base, variation) = match &col.col_type {
            ColumnType::Enum(values) => {
                let (domain, base) = named_values(values.clone(), col.is_nullable, default);
                (domain, base, false)
            }
            ColumnType::Bool => {
                let domain = if col.is_nullable {
                    Domain::NullableBool
                } else {
                    Domain::Bool
                };
                let base = match default {
                    Some(d) => domain.of_bool(d.eq_ignore_ascii_case("true")),
                    None if col.is_nullable => Value::NULL,
                    None => domain.of_bool(false),
                };
                (domain, base, false)
            }
            ColumnType::Variation(vk) => {
                if !self.named.any.contains(&key) {
                    return None;
                }
                let values = model.variations.get(*vk)?.value_names();
                if values.is_empty() {
                    return None;
                }
                let (domain, base) = named_values(values, col.is_nullable, default);
                (domain, base, true)
            }
            ColumnType::Int
            | ColumnType::Money
            | ColumnType::Decimal
            | ColumnType::Date
            | ColumnType::DateTime
                if self.named.numeric.contains(&key) =>
            {
                let ints = self.ts.ints.clone();
                let domain = match col.is_nullable {
                    true => Domain::NullableInt(ints),
                    false => Domain::Int(ints),
                };
                let lowest = self.explored_range(e, ek, col).map_or(0, |(min, _)| min);
                let unset = if col.is_nullable {
                    Value::NULL
                } else {
                    domain.of_number(lowest).unwrap_or(Value(0))
                };
                // A default that is no integer (`"9.99"`, a date) is schema text; it starts unset.
                let base = match col.default_val.as_deref().map(str::parse::<i64>) {
                    Some(Ok(n)) => domain.of_number(n).unwrap_or_else(|| {
                        let site = Site::bare(ModelRef::Column {
                            entity: ek,
                            column: col.name.clone(),
                        });
                        self.out_of_bounds(n, &site, ek);
                        unset
                    }),
                    _ => unset,
                };
                (domain, base, false)
            }
            _ if col.is_nullable => {
                // `@default(now())` / `@default(uuid())` fills the column at creation.
                let present = col.default_val.as_deref().is_some_and(|d| d != "null")
                    || col.default_fn.is_some();
                (
                    Domain::Nullable,
                    if present { Value::PRESENT } else { Value::NULL },
                    false,
                )
            }
            _ => return None,
        };
        // A value is a `u8`: a column with more than 256 values would wrap its top values
        // onto its first ones (null, for a nullable one) in every literal, default, and choice.
        let values = domain.column_values().unwrap_or(0);
        if !Domain::admits(values) {
            let site = Site::bare(ModelRef::Column {
                entity: ek,
                column: col.name.clone(),
            });
            self.diag(
                vec![ek],
                StateDiag::DomainTooLarge {
                    column: col.name.clone(),
                    values,
                    int: domain.is_numeric(),
                    site,
                },
            );
            // No var: nothing then lists its values, and a value past a byte never exists.
            return None;
        }
        let var = self.push_var(
            VarKind::Column {
                entity: e,
                column: col.name.clone(),
                lifecycle: model.is_lifecycle_column(ek, &col.name),
                variation,
            },
            domain,
            base,
            Site::bare(ModelRef::Column {
                entity: ek,
                column: col.name.clone(),
            }),
        );
        if variation && birth == Birth::PreExisting {
            self.ts.vars[var.index()].start = Start::Any;
        }
        let domain = &self.ts.vars[var.index()].domain;
        if domain.names().is_some() {
            let ends = col
                .end_values
                .iter()
                .filter_map(|v| domain.of_name(v))
                .collect();
            self.ts.vars[var.index()].ends = ends;
        }
        let constants = self
            .constants
            .get(&(ek, col.name.clone()))
            .into_iter()
            .flatten();
        let decl = &mut self.ts.vars[var.index()];
        (decl.numbers).extend(constants.filter_map(|n| decl.domain.of_number(*n)));
        self.col_var.insert((e, col.name.clone()), var);
        Some(var)
    }

    /// The numbers a run explores in a number column.
    fn numbers_of(&self, ek: EntityKey, column: &str) -> Vec<i64> {
        let constants = self.constants.get(&(ek, column.to_string())).into_iter();
        (0..=i64::from(self.bounds.int_max))
            .chain(constants.flatten().copied())
            .collect()
    }

    /// The integers the steps keep the column `col` of `e` in: its `@range` within the numbers
    /// a run explores. `RangeNotExplored` says what the run leaves out.
    fn explored_range(
        &mut self,
        e: EntId,
        ek: EntityKey,
        col: &ModelColumn,
    ) -> Option<(i64, Option<i64>)> {
        let range = col.range.as_ref()?;
        let int_max = self.bounds.int_max;
        let explored = range.explored(self.numbers_of(ek, &col.name));
        let left_out = if explored.is_none() {
            Some(RangeLeftOut::All)
        } else if range.takes_negatives() {
            Some(RangeLeftOut::Negative)
        } else {
            (range.cuts_fractions(int_max)).then_some(RangeLeftOut::Fractions)
        };
        if let Some(left_out) = left_out {
            let diag = StateDiag::RangeNotExplored {
                column: format!("{}.{}", self.model.entities[ek].id, col.name),
                range: range.to_string(),
                max: int_max,
                left_out,
                site: Site::bare(ModelRef::Column {
                    entity: ek,
                    column: col.name.clone(),
                }),
            };
            self.diag(vec![ek], diag);
        }
        let explored = explored?;
        self.ranges.insert((e, col.name.clone()), explored);
        Some(explored)
    }

    /// `DefaultOnVariationIgnored` for a variation column with a `@default`, whose start is
    /// any value of the variation, unless every use case that creates the entity (`creators`)
    /// sets the column, so no row takes the start the `@default` names.
    fn variation_default(
        &mut self,
        ek: EntityKey,
        col: &ModelColumn,
        var: VarId,
        creators: Option<&HashSet<UseCaseKey>>,
    ) {
        let model = self.model;
        let (ColumnType::Variation(_), Some(value)) = (&col.col_type, &col.default_val) else {
            return;
        };
        let sets = |uc: &UseCaseKey| {
            model
                .column_effects
                .iter()
                .any(|ce| ce.origin == *uc && ce.entity == ek && ce.column == col.name)
        };
        if creators.is_some_and(|ucs| ucs.iter().all(sets)) {
            return;
        }
        let site = self.ts.vars[var.index()].site.clone();
        self.diag(
            vec![ek],
            StateDiag::DefaultOnVariationIgnored {
                column: col.name.clone(),
                value: value.clone(),
                created: creators.is_some(),
                site,
            },
        );
    }

    /// One owner var per foreign key. An `.optional()` key's owner starts and may stay
    /// unlinked (`null`). A pre-existing child starts linked: an N:1 child to any parent slot
    /// (or unlinked, when optional), a 1:1 child or the child of a `1..*` key to the parent
    /// slot of its own index. Under a
    /// created parent that slot is absent at the start, so an optional child starts unlinked
    /// and a mandatory one draws `PreExistingChildOfCreatedParent`.
    fn owner_vars(&mut self) {
        for (id, fk) in self.model.foreign_keys() {
            let (Some(&c), Some(&p)) = (self.ent_of.get(&fk.child), self.ent_of.get(&fk.parent))
            else {
                continue;
            };
            let child_pre = self.ts.entities[c.index()].birth == Birth::PreExisting;
            let parent_created = self.ts.entities[p.index()].birth == Birth::Created;
            let mut start = match (child_pre, parent_created && fk.optional()) {
                (false, _) | (true, true) => Start::Base,
                // Under a minimum of one child per parent, with as many child slots as
                // parent slots, every start that holds is a permutation of the identity.
                (true, false) if fk.unique() || fk.children.min == Min::One => Start::Identity,
                (true, false) => Start::Any,
            };
            let slots = |e: EntId| self.ts.entities[e.index()].slots;
            if start == Start::Identity && slots(c) != slots(p) {
                let model = self.model;
                self.diag(
                    vec![fk.child],
                    StateDiag::IdentityStartSlots {
                        parent: model.entities[fk.parent].id.clone(),
                        child_slots: slots(c).get(),
                        parent_slots: slots(p).get(),
                        site: Site::new(ModelRef::Relation(fk.relation), &fk.site),
                    },
                );
                // An error stops every export and verify; `check` still explores, from any
                // parent slot, so no start names a slot the parent does not have.
                start = Start::Any;
            }
            if child_pre && parent_created && !fk.optional() {
                let model = self.model;
                self.diag(
                    vec![fk.child],
                    StateDiag::PreExistingChildOfCreatedParent {
                        parent: model.entities[fk.parent].id.clone(),
                        site: Site::new(ModelRef::Relation(fk.relation), &fk.site),
                    },
                );
            }
            let var = self.push_var(
                VarKind::Owner {
                    child: c,
                    parent: p,
                    fk: id,
                    role: fk.role.clone(),
                },
                Domain::Instance {
                    parent: p,
                    optional: fk.optional(),
                },
                Value(0),
                Site::new(ModelRef::Relation(fk.relation), &fk.site),
            );
            self.ts.vars[var.index()].start = start;
            self.ts.entities[c.index()].owners.push(var);
            self.owners.push((var, c, p));
        }
    }

    /// Whether a step creates a row with a `@default(now())` that a rule reads as a date.
    fn starts_at_now(&self) -> bool {
        self.col_var.iter().any(|((e, column), var)| {
            let entity = &self.ts.entities[e.index()];
            entity.birth == Birth::Created
                && self.ts.vars[var.index()].domain.is_numeric()
                && (self.model.entities[entity.key].columns.iter())
                    .any(|c| c.name == *column && c.default_fn == Some(DefaultFn::Now))
        })
    }

    pub(super) fn clock(&mut self) {
        if self.named.reads_now || self.starts_at_now() {
            let var = self.push_var(
                VarKind::Now,
                Domain::Int(self.ts.ints.clone()),
                Value(0),
                Site::bare(ModelRef::Synthesized),
            );
            self.ts.now = Some(var);
        }
    }

    pub(super) fn tick(&self) -> Option<Action> {
        self.ts.now?;
        Some(Action {
            name: "Tick".to_string(),
            source: crate::lifecycle::types::ActId::at(0),
            origin: ActionOrigin::Clock,
            site: Site::bare(ModelRef::Synthesized),
            params: Vec::new(),
            guards: vec![Guard {
                pred: Pred::Cmp(
                    Term::Now,
                    CmpOp::Lt,
                    Term::Int(i64::from(self.bounds.int_max)),
                ),
                why: GuardWhy::Clock,
                site: Site::bare(ModelRef::Synthesized),
            }],
            effects: vec![Effect::Tick],
        })
    }
}
