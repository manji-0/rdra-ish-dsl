//! The names of an action's inputs. Its functions agree on them, since one contract method passes
//! them all.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use super::super::snake;
use super::super::type_ident;

/// `(entity, column)`.
type Column = (String, String);

/// The input that passes a column is `{entity}_{column}`, the entity in snake_case, unless two of
/// the action, or one and a row, a mark or an event it takes, are one name in camelCase: `id` and
/// `id_` of one entity, or `line_id` of `Order` beside `id` of `OrderLine`. Those are known once
/// the action is lowered, so it is lowered again with [`Self::apart`], if that gives any.
#[derive(Default)]
pub(super) struct InputNames {
    /// The names of the inputs that cannot have the plain one.
    numbered: BTreeMap<Column, String>,
    inputs: RefCell<BTreeSet<Column>>,
    /// The names of the marks, the events and the rows.
    taken: RefCell<BTreeSet<String>>,
}

fn plain((entity, column): &Column) -> String {
    format!("{}_{column}", snake(entity))
}

impl InputNames {
    /// The name of the input that passes `column` of `entity`, which a function takes.
    pub(super) fn of_input(&self, entity: &str, column: &str) -> String {
        let name = self.name(entity, column);
        let of = (entity.to_string(), column.to_string());
        self.inputs.borrow_mut().insert(of);
        name
    }

    /// The same name, of an input that a function may not take.
    pub(super) fn name(&self, entity: &str, column: &str) -> String {
        let of = (entity.to_string(), column.to_string());
        if let Some(name) = self.numbered.get(&of) {
            return name.clone();
        }
        let name = plain(&of);
        let inputs = self.inputs.borrow();
        // Two inputs stay two until they have names of their own.
        if inputs
            .iter()
            .any(|other| *other != of && plain(other) == name)
            && !inputs.contains(&of)
        {
            return format!("{entity}.{column}");
        }
        name
    }

    pub(super) fn take(&self, names: Vec<String>) {
        self.taken.borrow_mut().extend(names);
    }

    /// The names to lower the action again with, or `None` where every plain name is one of its
    /// own.
    pub(super) fn apart(self) -> Option<Self> {
        let mut inputs: Vec<(String, Column)> = (self.inputs.into_inner().into_iter())
            .map(|of| (plain(&of), of))
            .collect();
        // Of two, the shorter has no `_` of its own and keeps its name.
        inputs.sort_by_key(|(name, of)| (name.len(), name.clone(), of.clone()));
        let mut used: BTreeSet<String> =
            self.taken.borrow().iter().map(|n| type_ident(n)).collect();
        let mut clashes = Vec::new();
        for (name, of) in inputs {
            if !used.insert(type_ident(&name)) {
                clashes.push((name, of));
            }
        }
        if clashes.is_empty() {
            return None;
        }
        let mut numbered = BTreeMap::new();
        for (name, of) in clashes {
            let base = name.trim_end_matches('_');
            let free = (2..)
                .map(|n| format!("{base}_{n}"))
                .find(|name| used.insert(type_ident(name)))
                .expect("a number is free");
            numbered.insert(of, free);
        }
        Some(Self {
            numbered,
            ..Self::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names the inputs have in the end, in the order of `columns`.
    fn names(columns: &[(&str, &str)], taken: &[&str]) -> Vec<String> {
        let first = InputNames::default();
        for (entity, column) in columns {
            first.of_input(entity, column);
        }
        first.take(taken.iter().map(|n| (*n).to_string()).collect());
        let names = first.apart().unwrap_or_default();
        let of = |(entity, column): &(&str, &str)| names.name(entity, column);
        columns.iter().map(of).collect()
    }

    #[test]
    fn two_columns_are_two_inputs() {
        assert_eq!(
            names(&[("Box", "id"), ("Box", "v")], &[]),
            ["box_id", "box_v"]
        );
        let id = names(&[("Box", "id_"), ("Box", "id")], &[]);
        assert_eq!(id, ["box_id_2", "box_id"]);
        let line = [("Order", "line_id"), ("OrderLine", "id")];
        let line = names(&line, &[]);
        assert_ne!(line[0], line[1]);
        // A number that another column has, and a name of a row.
        let taken = [("Box", "id"), ("Box", "id_"), ("Box", "id_2")];
        assert_eq!(
            names(&taken, &[])
                .into_iter()
                .collect::<BTreeSet<_>>()
                .len(),
            3
        );
        assert_ne!(names(&[("Box", "id")], &["box_id"]), ["box_id"]);
    }
}
