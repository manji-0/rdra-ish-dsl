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
//!
//! What the steps make of the numbers the model writes is in the run too (`Group::worked`): 300 and
//! 250 add up to 550, and a count goes from 0 to its 20.

use std::collections::{BTreeSet, HashMap};

use super::naming::Named;
use crate::lifecycle::types::{Domain, Ints};
use crate::model::{EffectValue, EntityKey, ModelColumn, SemanticModel, SetValue};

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
            same,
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
    same: &'a [(Column, Column)],
    columns: &'a BTreeSet<Node>,
}

/// The most numbers past `int_max` that a group takes from its steps.
const MOST_WORKED: usize = 64;

impl Group<'_> {
    /// The numbers past `int_max` that every column of the group has, and what is left out: the
    /// first of these sets that a value has room for beside null and `0..=int_max`.
    fn numbers(&self, int_max: u8) -> (BTreeSet<i64>, Option<Cut>) {
        let pairs = self.compared();
        let mut sets = vec![(1 + pairs, None)];
        if pairs > 0 {
            sets.push((1, Some(Cut::Pairs)));
        }
        let fits = |n: usize| Domain::admits(1 + usize::from(int_max) + 1 + n);
        if let Some(worked) = self.worked(int_max) {
            let numbers = &self.beside(int_max, 1 + pairs) | &worked;
            if fits(numbers.len()) {
                return (numbers, None);
            }
        }
        for (beside, cut) in sets {
            let numbers = self.beside(int_max, beside);
            if fits(numbers.len()) {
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

    /// The numbers past `int_max` that the columns hold when no caller chooses one: the least sets
    /// that hold where each column starts and each integer a `sets` writes to it, and that a copy, an
    /// addition and a subtraction do not leave. A number past the greatest constant of the group is added
    /// to no other, so a count goes one step past it. `None` for a group with no constant from
    /// `int_max` up, and where they are more than `MOST_WORKED`.
    fn worked(&self, int_max: u8) -> Option<BTreeSet<i64>> {
        let top = i64::from(int_max);
        let literals = self.columns.iter().flat_map(|(side, column)| {
            let literals = self.models[*side].0.literals.iter();
            literals.filter(move |(c, _)| c == column).map(|(_, n)| *n)
        });
        let most = (literals.filter(|n| *n >= top))
            .chain(self.beside(int_max, 0))
            .max()?;
        let mut held: HashMap<Node, BTreeSet<i64>> = HashMap::new();
        for node in self.columns {
            held.insert(node.clone(), self.starts(node));
        }
        loop {
            let mut more: Vec<(Node, BTreeSet<i64>)> = Vec::new();
            for (side, (_, model)) in self.models.iter().enumerate() {
                for ce in &model.column_effects {
                    let to = (side, (ce.entity, ce.column.clone()));
                    let Some(own) = held.get(&to) else { continue };
                    let of = |r: &crate::model::QualifiedModelColumnRef| {
                        let from = held.get(&(side, (r.entity, r.column.clone())));
                        from.into_iter().flatten().copied()
                    };
                    let add = |a: i64, b: i64| (a.max(b) <= most).then_some(a + b);
                    let got: BTreeSet<i64> = match &ce.value {
                        SetValue::Copy(from) => of(from).collect(),
                        SetValue::Add(k) if *k < 0 => own.iter().map(|n| n + k).collect(),
                        SetValue::Add(k) => own.iter().filter_map(|n| add(*n, *k)).collect(),
                        SetValue::AddColumn {
                            base,
                            amount,
                            minus,
                        } => {
                            let base: Vec<i64> = match base {
                                Some(base) => of(base).collect(),
                                None => own.iter().copied().collect(),
                            };
                            let by = |n: i64| {
                                of(amount).filter_map(move |a| match minus {
                                    true => Some(n - a),
                                    false => add(n, a),
                                })
                            };
                            base.into_iter().flat_map(by).collect()
                        }
                        SetValue::Value(_) | SetValue::Time { .. } => continue,
                    };
                    more.push((to, got));
                }
            }
            for (l, h) in self.same {
                let (l, h) = ((0, l.clone()), (1, h.clone()));
                if let (Some(a), Some(b)) = (held.get(&l), held.get(&h)) {
                    let both = a | b;
                    more.extend([(l, both.clone()), (h, both)]);
                }
            }
            let mut grown = false;
            for (node, got) in more {
                let range = declared(self.models[node.0].1, &node.1).and_then(|c| c.range.as_ref());
                let takes = |n: &i64| {
                    (0..=MOST).contains(n) && range.is_none_or(|r| r.contains(&(*n).into()))
                };
                let own = held.get_mut(&node).expect("a column of the group");
                for n in got.into_iter().filter(takes) {
                    grown |= own.insert(n);
                }
            }
            let past: BTreeSet<i64> = (held.values().flatten().copied())
                .filter(|n| *n > top)
                .collect();
            if past.len() > MOST_WORKED {
                return None;
            }
            if !grown {
                return Some(past);
            }
        }
    }

    /// Where a column starts, and the integers a `sets` writes to it. A calculated column holds none.
    fn starts(&self, (side, column): &Node) -> BTreeSet<i64> {
        let (named, model) = &self.models[*side];
        let of = declared(model, column).filter(|c| c.derived_expr.is_none());
        let Some(c) = of.filter(|_| named.numeric.contains(column)) else {
            return BTreeSet::new();
        };
        let lowest = || match c.is_nullable {
            true => None,
            false => Some(c.range.as_ref().map_or(0, |r| r.lowest().unwrap_or(0))),
        };
        let writes = model
            .column_effects
            .iter()
            .filter_map(|ce| match &ce.value {
                SetValue::Value(EffectValue::Int(n)) => {
                    ((ce.entity, &ce.column) == (column.0, &column.1)).then_some(*n)
                }
                _ => None,
            });
        (default_number(c).or_else(lowest).into_iter())
            .chain(writes)
            .filter(|n| (0..=MOST).contains(n))
            .collect()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::tests::model_from as model;

    fn column(model: &SemanticModel, entity: &str, name: &str) -> Column {
        let (ek, _) = (model.entities.iter())
            .find(|(_, e)| e.id == entity)
            .expect("the entity");
        (ek, name.to_string())
    }

    /// The model above names the limit, the one below counts to it: each count is in both.
    #[test]
    fn the_columns_a_refinement_pairs_have_the_same_numbers() {
        let low = model(
            "entity Try \"t\" { id: Int @pk  done: Int @default(0) }\nusecase Add \"a\"\nusecase Go \"g\"\ncreates(Add, Try)\nupdates(Go, Try)\nsets(Go, Try.done == Try.done + 1)\n",
        );
        let high = model(
            "entity Job \"j\" { id: Int @pk  tries: Int @default(0) }\nusecase Add \"a\"\ncreates(Add, Job)\nforbidden(Job, tries > 20)\n",
        );
        let (l, h) = (column(&low, "Try", "done"), column(&high, "Job", "tries"));
        let alone = Constants::of(&low, 5).of_column(&l);
        assert_eq!(alone.to_string(), "0..5");
        let same = [(l.clone(), h.clone())];
        let (of_low, of_high) = Constants::of_both((&low, &high), &same, 5);
        assert_eq!(of_low.of_column(&l).to_string(), "0..5, 6..21");
        assert_eq!(of_low.of_column(&l), of_high.of_column(&h));
    }

    /// The steps give the same numbers in any order, and all of them or none.
    #[test]
    fn the_numbers_of_the_steps_do_not_depend_on_their_order() {
        let of = |steps: &[&str], limit: u32| {
            let head = "entity Sum \"s\" { id: Int @pk  a: Int @default(0)  b: Int @default(0) }\nusecase Add \"a\"\nusecase P \"p\"\nusecase Q \"q\"\nusecase R \"r\"\ncreates(Add, Sum)\nupdates(P, Sum)\nupdates(Q, Sum)\nupdates(R, Sum)\n";
            let m = model(&format!(
                "{head}{}\nforbidden(Sum, a > {limit})\n",
                steps.join("\n")
            ));
            let all = Constants::of(&m, 5);
            let [a, b] = ["a", "b"].map(|c| all.of_column(&column(&m, "Sum", c)));
            assert_eq!(a, b);
            a.to_string()
        };
        let mut steps = [
            "sets(P, Sum.a == Sum.a + 100)",
            "sets(Q, Sum.b == Sum.a)",
            "sets(R, Sum.b == Sum.b - 30)",
        ];
        let some = of(&steps, 250);
        assert!(some.contains("70") && some.contains("270"), "{some}");
        steps.reverse();
        assert_eq!(of(&steps, 250), some);
        // 100 at a time to 9,000 is more than 64 numbers.
        assert_eq!(of(&steps, 9_000), "0..5, 8999..9001");
        steps.reverse();
        assert_eq!(of(&steps, 9_000), "0..5, 8999..9001");
    }
}
