//! `index(Entity, a, b.desc).where(...)` and `unique(Entity, a).where(...)`: the indexes the
//! `@index` and `@unique` annotations have no room for.

use super::{EntityCondition, EntityKey, OrderKey, SemanticModel};

/// An index declared by a statement: with a direction per column, over some of the rows, or
/// both.
#[derive(Debug, Clone)]
pub struct DeclaredIndex {
    pub entity: EntityKey,
    /// `unique(...)`: no two rows that `filter` holds for agree on every column. Its columns
    /// all ascend and its filter is not empty.
    pub unique: bool,
    pub columns: Vec<OrderKey>,
    /// `.where(...)`: the rows the index holds. Empty for every row.
    pub filter: Vec<EntityCondition>,
    pub site: Option<crate::location::LocatedSpan>,
}

impl DeclaredIndex {
    pub fn column_names(&self) -> Vec<String> {
        self.columns.iter().map(|k| k.column.clone()).collect()
    }

    /// The filter after the column list in a message: ` where status == active`.
    pub fn filter_text(&self) -> String {
        match self.filter.as_slice() {
            [] => String::new(),
            filter => format!(" where {}", EntityCondition::display_all(filter)),
        }
    }

    /// The columns and, for an index of some rows, what its filter compares:
    /// `email_where_status`.
    pub fn stem(&self) -> String {
        let shown = |k: &OrderKey| match k.desc {
            true => format!("{}_desc", k.column),
            false => k.column.clone(),
        };
        let mut names: Vec<String> = self.columns.iter().map(shown).collect();
        if !self.filter.is_empty() {
            names.push("where".to_string());
            names.extend(self.filter.iter().map(|c| c.column().to_string()));
        }
        names.join("_")
    }
}

impl SemanticModel {
    /// The `unique(...).where(...)` rules on `entity`, each with its position in
    /// `declared_indexes` and the name `check` gives it, `Unique_Member_email_where_status`. A
    /// second one over the same columns has `_2` after it.
    pub fn filtered_uniques(
        &self,
        entity: EntityKey,
    ) -> impl Iterator<Item = (usize, String, &DeclaredIndex)> {
        let of_entity = move |(_, d): &(usize, &DeclaredIndex)| d.unique && d.entity == entity;
        self.declared_indexes
            .iter()
            .enumerate()
            .filter(of_entity)
            .map(move |(i, d)| {
                let stem = d.stem();
                let earlier = (self.declared_indexes[..i].iter())
                    .filter(|o| o.unique && o.entity == entity && o.stem() == stem)
                    .count();
                let mut name = format!("Unique_{}_{stem}", self.entities[entity].id);
                if earlier > 0 {
                    name.push_str(&format!("_{}", earlier + 1));
                }
                (i, name, d)
            })
    }
}
