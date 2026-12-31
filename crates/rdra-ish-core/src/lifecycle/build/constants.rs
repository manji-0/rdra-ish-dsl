//! The constants of the model in the numbers a run explores. A run holds `0..=int_max` in every
//! number column; a rule on `fee >= 500` or a step that sets `fee` to 500 then says nothing at
//! those numbers. So a column holds as well each constant past `int_max` that the model compares
//! it with or writes to it, and the numbers beside it: one on each side of every line the model
//! draws. They are the numbers themselves, so a counterexample shows 500.
//!
//! Columns that a copy, a comparison or a sum joins have the constants of all of them: a copied
//! fee is 500 only where its source can be, and a total passes 50,000 only where an amount does.
//! A calculated column joins the ones it is worked out from: `amount - used` is 500 only where an
//! amount is.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::naming::Named;
use crate::lifecycle::types::{Domain, Ints};
use crate::model::{EntityKey, SemanticModel};

pub(crate) type Column = (EntityKey, String);
type OfColumns = HashMap<Column, BTreeSet<i64>>;

/// The constants a system is built with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Constants {
    /// The numbers past `int_max` of each number column that has some.
    pub(super) columns: OfColumns,
    /// `0..=int_max` and the constants of every column.
    pub ints: Ints,
    /// The columns whose values have no room for the numbers beside their constants, which are
    /// left out.
    pub(super) crowded: HashSet<Column>,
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
        let named = (Named::collect(low), Named::collect(high));
        let at = |beside: i64| {
            let (mut l, mut h) = (OfColumns::new(), OfColumns::new());
            loop {
                let held = (l.clone(), h.clone());
                l = named.0.constants_beside(low, int_max, beside, l);
                h = named.1.constants_beside(high, int_max, beside, h);
                for (a, b) in same {
                    let both: BTreeSet<i64> = (l.get(a).into_iter().chain(h.get(b)))
                        .flatten()
                        .copied()
                        .collect();
                    if !both.is_empty() {
                        l.insert(a.clone(), both.clone());
                        h.insert(b.clone(), both);
                    }
                }
                if held == (l.clone(), h.clone()) {
                    break;
                }
            }
            (l, h)
        };
        let ((l, h), (alone_l, alone_h)) = (at(1), at(0));
        let mut both = (
            Constants::new(l, alone_l, int_max),
            Constants::new(h, alone_h, int_max),
        );
        let all = Ints::with(int_max, both.0.ints.iter().chain(both.1.ints.iter()));
        both.0.ints = all.clone();
        both.1.ints = all;
        both
    }

    /// The constants of each column with the numbers beside them, and `alone` of a column whose
    /// values have no room for those. Joined columns have one set, so they take one side together.
    fn new(mut columns: OfColumns, mut alone: OfColumns, int_max: u8) -> Constants {
        let mut crowded = HashSet::new();
        for (column, past) in &mut columns {
            // Null and each number.
            if !Domain::admits(1 + usize::from(int_max) + 1 + past.len()) {
                *past = alone.remove(column).unwrap_or_default();
                crowded.insert(column.clone());
            }
        }
        Constants {
            ints: Ints::with(int_max, columns.values().flatten().copied()),
            columns,
            crowded,
            int_max,
        }
    }

    /// The numbers a run explores in a number column.
    pub(super) fn of_column(&self, column: &Column) -> Ints {
        let past = self.columns.get(column).into_iter().flatten();
        Ints::with(self.int_max, past.copied())
    }
}

/// The largest number TLC reads.
const MOST: i64 = i32::MAX as i64;

impl Named {
    /// The numbers past `int_max` of each number column that has some. Where the values of
    /// a column have no room for them all, its constants come without the numbers beside them.
    pub fn constants(&self, model: &SemanticModel, int_max: u8) -> Constants {
        let at = |beside| self.constants_beside(model, int_max, beside, OfColumns::new());
        Constants::new(at(1), at(0), int_max)
    }

    /// The integers the model writes: beside a number column, or as its `@default`.
    pub fn written(&self, model: &SemanticModel) -> BTreeSet<i64> {
        let default = |(ek, name): &Column| {
            let columns = &model.entities[*ek].columns;
            let column = columns.iter().find(|c| c.name == *name)?;
            column.default_val.as_deref()?.parse::<i64>().ok()
        };
        let literals = self.literals.iter().map(|(_, n)| *n);
        (self.numeric.iter().filter_map(default))
            .chain(literals)
            .collect()
    }

    /// The constants of each column, each literal with the `beside` numbers on either side of it, and
    /// those `of` gives.
    fn constants_beside(
        &self,
        model: &SemanticModel,
        int_max: u8,
        beside: i64,
        mut of: OfColumns,
    ) -> OfColumns {
        let top = i64::from(int_max);
        let mut put = |column: &Column, n: i64| {
            if n > top && n <= MOST {
                of.entry(column.clone()).or_default().insert(n);
            }
        };
        for (ek, entity) in &model.entities {
            for c in &entity.columns {
                let column = (ek, c.name.clone());
                if !self.numeric.contains(&column) {
                    continue;
                }
                if let Some(Ok(n)) = c.default_val.as_deref().map(str::parse::<i64>) {
                    put(&column, n);
                }
                // A range that holds some of `0..=int_max` is explored there.
                let held = |n: i64| c.range.as_ref().and_then(|r| r.explored([n]));
                let lowest = c.range.as_ref().and_then(|r| r.lowest());
                if let Some((low, high)) = lowest.filter(|n| *n > top).and_then(held) {
                    for n in [low, low + 1, high.unwrap_or(low)] {
                        if held(n).is_some() {
                            put(&column, n);
                        }
                    }
                }
            }
        }
        for (column, n) in &self.literals {
            // Of a literal at the top the number past it is missing alone: `fee > 5`.
            if *n >= top {
                (n - beside..=n + beside).for_each(|n| put(column, n));
            }
        }
        // Each pass takes the constants one join further.
        while !of.is_empty() {
            let mut more = false;
            for [a, b] in &self.joined {
                let all: BTreeSet<i64> = ([a, b].iter())
                    .filter_map(|c| of.get(*c))
                    .flatten()
                    .copied()
                    .collect();
                for c in [a, b] {
                    if !all.is_empty() && of.get(c) != Some(&all) {
                        of.insert(c.clone(), all.clone());
                        more = true;
                    }
                }
            }
            if !more {
                break;
            }
        }
        // A calculated column has no value of its own: it only hands on what a rule says of it.
        of.retain(|(ek, name), _| {
            let mut columns = model.entities[*ek].columns.iter();
            columns.any(|c| c.name == *name && c.derived_expr.is_none())
        });
        of
    }
}
