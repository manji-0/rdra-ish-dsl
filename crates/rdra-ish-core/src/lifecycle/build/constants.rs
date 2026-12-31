//! The constants of the model in the numbers a run explores. A run holds `0..=int_max` in every
//! number column; a rule on `fee >= 500` or a step that sets `fee` to 500 then says nothing at
//! those numbers. So a column holds as well each constant past `int_max` that the model compares
//! it with or writes to it, and the numbers beside it. They are the numbers themselves, so a
//! counterexample shows 500.
//!
//! Columns that a copy, a comparison or a sum joins are one group and have the same numbers: a copied
//! fee is 500 only where its source can be, and a total passes 50,000 only where an amount does.
//! A calculated column joins the ones it is worked out from: `amount - used` is 500 only where an
//! amount is.
//!
//! One number on each side of a constant tells a column from it. Two columns that are compared
//! with each other can both be past it, `second > 500, top > second`, so a group has one more
//! number on each side for each pair of its columns that the model compares.

use std::collections::{BTreeSet, HashMap};

use super::naming::Named;
use crate::lifecycle::types::{Domain, Ints};
use crate::model::{EntityKey, ModelColumn, SemanticModel};

pub(crate) type Column = (EntityKey, String);

/// Which numbers a group of columns leaves out, for want of room in a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cut {
    /// It has one number on each side of a constant, and none more for its compared columns.
    Pairs,
    /// It has no number beside its constants.
    Beside,
}

/// The constants a system is built with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Constants {
    /// The numbers past `int_max` of each number column that has some.
    pub(super) columns: HashMap<Column, BTreeSet<i64>>,
    /// `0..=int_max` and the constants of every column.
    pub ints: Ints,
    /// The columns of a group that leaves some out.
    pub(super) cut: HashMap<Column, Cut>,
    int_max: u8,
}

impl Constants {
    pub fn of(model: &SemanticModel, int_max: u8) -> Constants {
        Named::collect(model).constants(model, int_max)
    }

    /// The constants of two models whose columns `same` pairs, `low`'s first: what either says of a
    /// column holds of the one it is paired with, and the domains of both are the same.
    pub fn of_both(
        (low, high): (&SemanticModel, &SemanticModel),
        same: &[(Column, Column)],
        int_max: u8,
    ) -> (Constants, Constants) {
        let named = [Named::collect(low), Named::collect(high)];
        let sides = [(&named[0], low), (&named[1], high)];
        let mut both = constants(&sides, same, int_max).into_iter();
        let (mut l, mut h) = both.next().zip(both.next()).expect("two models");
        let all = Ints::with(int_max, l.ints.iter().chain(h.ints.iter()));
        l.ints = all.clone();
        h.ints = all;
        (l, h)
    }

    /// The numbers a run explores in a number column.
    pub(super) fn of_column(&self, column: &Column) -> Ints {
        let past = self.columns.get(column).into_iter().flatten();
        Ints::with(self.int_max, past.copied())
    }
}

/// The largest number TLC reads.
const MOST: i64 = i32::MAX as i64;

/// A column of one of the models.
type Node = (usize, Column);

/// The constants of `models`, whose columns `same` pairs across the first two.
fn constants(
    models: &[(&Named, &SemanticModel)],
    same: &[(Column, Column)],
    int_max: u8,
) -> Vec<Constants> {
    let mut out: Vec<Constants> = (models.iter())
        .map(|_| Constants {
            columns: HashMap::new(),
            ints: Ints::up_to(int_max),
            cut: HashMap::new(),
            int_max,
        })
        .collect();
    for group in groups(models, same) {
        let group = Group {
            models,
            columns: &group,
        };
        let (numbers, cut) = group.numbers(int_max);
        if numbers.is_empty() {
            continue;
        }
        for (side, column) in group.columns {
            // A calculated column has no value of its own: it only hands on what a rule says of it.
            let held = declared(models[*side].1, column).is_some_and(|c| c.derived_expr.is_none());
            if held {
                out[*side].columns.insert(column.clone(), numbers.clone());
                out[*side].cut.extend(cut.map(|c| (column.clone(), c)));
            }
        }
    }
    for c in &mut out {
        c.ints = Ints::with(int_max, c.columns.values().flatten().copied());
    }
    out
}

fn declared<'m>(model: &'m SemanticModel, (ek, name): &Column) -> Option<&'m ModelColumn> {
    model.entities[*ek].columns.iter().find(|c| c.name == *name)
}

/// The columns of `models` that joins connect, each group by itself.
fn groups(models: &[(&Named, &SemanticModel)], same: &[(Column, Column)]) -> Vec<BTreeSet<Node>> {
    let mut joins: HashMap<Node, Vec<Node>> = HashMap::new();
    let mut nodes: BTreeSet<Node> = BTreeSet::new();
    let mut join = |a: Node, b: Node| {
        joins.entry(a.clone()).or_default().push(b.clone());
        joins.entry(b).or_default().push(a);
    };
    for (side, (named, _)) in models.iter().enumerate() {
        nodes.extend(named.numeric.iter().map(|c| (side, c.clone())));
        nodes.extend(named.literals.iter().map(|(c, _)| (side, c.clone())));
        for [a, b] in &named.joined {
            join((side, a.clone()), (side, b.clone()));
        }
    }
    for (l, h) in same {
        join((0, l.clone()), (1, h.clone()));
    }
    let mut out = Vec::new();
    while let Some(first) = nodes.pop_first() {
        let mut group = BTreeSet::from([first.clone()]);
        let mut left = vec![first];
        while let Some(at) = left.pop() {
            for next in joins.get(&at).into_iter().flatten() {
                if group.insert(next.clone()) {
                    nodes.remove(next);
                    left.push(next.clone());
                }
            }
        }
        out.push(group);
    }
    out
}

/// Columns that joins connect.
struct Group<'a> {
    models: &'a [(&'a Named, &'a SemanticModel)],
    columns: &'a BTreeSet<Node>,
}

impl Group<'_> {
    /// The numbers past `int_max` that every column of the group has, and what is left out: the
    /// first of these sets that a value has room for beside null and `0..=int_max`.
    fn numbers(&self, int_max: u8) -> (BTreeSet<i64>, Option<Cut>) {
        let pairs = self.compared();
        let mut sets = vec![(1 + pairs, None)];
        if pairs > 0 {
            sets.push((1, Some(Cut::Pairs)));
        }
        for (beside, cut) in sets {
            let numbers = self.beside(int_max, beside);
            if Domain::admits(1 + usize::from(int_max) + 1 + numbers.len()) {
                return (numbers, cut);
            }
        }
        (self.beside(int_max, 0), Some(Cut::Beside))
    }

    /// How many pairs of its columns the model compares; a column of two rows is a pair too.
    fn compared(&self) -> i64 {
        let models = self.models.iter().enumerate();
        let pairs = models.flat_map(|(side, (named, _))| {
            let within = move |[a, _]: &&[Column; 2]| self.columns.contains(&(side, a.clone()));
            named.compared.iter().filter(within)
        });
        pairs.count() as i64
    }

    /// Its constants past `int_max`, each literal with the `beside` numbers on either side of it.
    fn beside(&self, int_max: u8, beside: i64) -> BTreeSet<i64> {
        let top = i64::from(int_max);
        let mut out = BTreeSet::new();
        for (side, column) in self.columns {
            let (named, model) = &self.models[*side];
            let literals = named.literals.iter().filter(|(c, _)| c == column);
            for (_, n) in literals {
                // Of a literal at the top the numbers past it are missing alone: `fee > 5`.
                if *n >= top {
                    out.extend(n - beside..=n + beside);
                }
            }
            if !named.numeric.contains(column) {
                continue;
            }
            let Some(c) = declared(model, column) else {
                continue;
            };
            out.extend(default_number(c));
            // A range that holds some of `0..=int_max` is explored there.
            let held = |n: i64| c.range.as_ref().and_then(|r| r.explored([n]));
            let lowest = c.range.as_ref().and_then(|r| r.lowest());
            if let Some((low, high)) = lowest.filter(|n| *n > top).and_then(held) {
                let ends = [low, low + 1, high.unwrap_or(low)];
                out.extend(ends.into_iter().filter(|n| held(*n).is_some()));
            }
        }
        out.retain(|n| *n > top && *n <= MOST);
        out
    }
}

/// The integer a `@default` gives.
fn default_number(c: &ModelColumn) -> Option<i64> {
    c.default_val.as_deref()?.parse().ok()
}

impl Named {
    /// The numbers past `int_max` of each number column that has some.
    pub fn constants(&self, model: &SemanticModel, int_max: u8) -> Constants {
        let mut one = constants(&[(self, model)], &[], int_max);
        one.pop().expect("one model")
    }

    /// The integers the model writes: beside a number column, or as its `@default`.
    pub fn written(&self, model: &SemanticModel) -> BTreeSet<i64> {
        let default = |c: &Column| default_number(declared(model, c)?);
        let literals = self.literals.iter().map(|(_, n)| *n);
        (self.numeric.iter().filter_map(default))
            .chain(literals)
            .collect()
    }
}
