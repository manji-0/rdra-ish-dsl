//! What `check --code=run` calls each function of `reads.*` with, and the answer it must give. The
//! answer is worked out here from the model, so a statement that is wrong differs from it.
//!
//! The rows of a read are made for it. One row meets everything the read asks for. Others differ
//! from it in one column each: another tenant, the edges of a range, a null, a deleted row. The rest
//! differ in the columns of the sort, with nulls and ties, so that a page begins at each of them.
//!
//! The HTTP check (`codegen::http`) asks a handler for the same list, on rows made the same way
//! ([`listed`]).

pub(in super::super) mod print;

use std::cmp::Ordering;

use rdra_ish_core::model::{
    Aggregate, CheckExpr, CmpRhs, ComparisonProp, EffectValue, EntityCondition, Number, OrderKey,
    Page,
};

use super::super::ir::{DomainModel, Field, FieldType, Limit, Scalar};
use super::super::limit::LARGEST_INT;
use super::computed::{self, NULL};
use super::flat;
use crate::sql::{
    Asks, DeclaredRead, Dialect, StoreColumn, StoreTable, StoreTables, Unique, ValueType,
};

/// The most rows that differ in the columns of the sort alone.
const MOST_SORTED: usize = 27;

/// The most rows tried for one that meets the conditions.
const MOST_TRIED: usize = 20_000;

/// The most rows tried for one that the rules of the model allow, in place of one they forbid.
const MOST_MENDED: usize = 4_096;

/// The most rows that meet the conditions of a read and are held to the rules.
const MOST_BASES: usize = 64;

/// The most rows of a list that a handler is asked for: they have to be on its first page.
pub(in super::super) const MOST_LISTED: usize = 10;

/// The number of rows of a page that holds them all.
const ALL: usize = 100;

/// The number of values of a column that no row needs more of.
const MOST_VALUES: i64 = 1_000;

/// `units(k)`, a number of units of `scale` digits, or where the limit refuses some of those the
/// `k`-th number it takes.
fn within(limit: &Option<Limit>, scale: u32, units: impl Fn(i64) -> i64, k: usize) -> i64 {
    let k = i64::try_from(k).expect("a row's number");
    let Some(limit @ Limit::Range(range)) = limit else {
        return units(k);
    };
    let takes = |n: i64| limit.takes(&in_units(n, scale));
    if takes(units(0)) && takes(units(MOST_VALUES)) {
        return units(k);
    }
    // The units a bound holds, and the next where the bound itself is between two.
    let end = |bound: &Option<Number>, inside: i64| {
        let text = bound.as_ref()?.to_string();
        let (whole, digits) = text.split_once('.').unwrap_or((&text, ""));
        let digits: String = digits
            .chars()
            .chain(std::iter::repeat('0'))
            .take(scale as usize)
            .collect();
        let n: i64 = format!("{whole}{digits}").parse().ok()?;
        [n, n.checked_add(inside)?].into_iter().find(|n| takes(*n))
    };
    let (low, high) = match (end(&range.min, 1), end(&range.max, -1)) {
        (Some(low), Some(high)) => (low, high),
        (Some(low), None) => (low, low.saturating_add(MOST_VALUES).min(LARGEST_INT)),
        (None, Some(high)) => (high.saturating_sub(MOST_VALUES).max(-LARGEST_INT), high),
        (None, None) => return units(k),
    };
    low + k % (high.saturating_sub(low).clamp(0, MOST_VALUES) + 1)
}

/// The text of a number of units of `scale` digits.
fn in_units(units: i64, scale: u32) -> String {
    if scale == 0 {
        return units.to_string();
    }
    let unit = 10u64.pow(scale);
    let (sign, n) = (if units < 0 { "-" } else { "" }, units.unsigned_abs());
    let text = format!("{sign}{}.{:02$}", n / unit, n % unit, scale as usize);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// What a read is called with, and on what rows.
pub(super) struct Case {
    /// The statement that stores the rows.
    pub insert: String,
    /// What a call returns of each row, as [`shown`], or the one number of an aggregate; each once.
    pub answers: Vec<String>,
    /// Whether the read says the order of its rows.
    pub ordered: bool,
    pub calls: Vec<Call>,
}

pub(super) struct Call {
    /// The value of each parameter of the first statement.
    pub given: Vec<String>,
    /// Whether it is called before the rows are stored.
    pub on_none: bool,
    pub want: Vec<Want>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Want {
    /// One of [`Case::answers`].
    Answer(usize),
    /// Where a page ends.
    EndOfPage,
}

/// A row of the entity: a text per column, as the traces spell it.
pub(in super::super) type Row = Vec<String>;

/// The case of `read`, or `None` where no row can be made for it.
pub(super) fn case(
    domain: &DomainModel,
    tables: &StoreTables,
    read: &DeclaredRead,
) -> Option<Case> {
    let fields = &domain.flat_row(&read.entity).1[..];
    let columns = stored_columns(domain, fields)?;
    let table = &tables.tables[&read.entity];
    let plan = Plan {
        domain,
        dialect: tables.dialect,
        table: Some(table),
        fields,
        columns,
        asks: &read.asks,
        rules: None,
        nulls: Vec::new(),
    };
    let base = plan.base()?;
    let near = plan.near(&base);
    let asked = plan.asked(&base, &near)?;
    let mut rows = Vec::new();
    for likes in near.into_iter().chain(plan.sorted(&base, &asked)) {
        likes
            .into_iter()
            .find(|row| plan.add(&mut rows, row, &asked));
    }
    Some(plan.case(read, &rows, asked))
}

/// The columns with the type that is stored, an id's own; `None` where one is stored as several.
fn stored_columns(domain: &DomainModel, fields: &[Field]) -> Option<Vec<Field>> {
    (fields.iter())
        .map(|f| match &flat(domain, f)[..] {
            [one] => Some(one.clone()),
            _ => None,
        })
        .collect()
}

/// What the model says of each row of an entity by itself.
pub(in super::super) enum RowRule<'m> {
    /// Every condition holds.
    Required(&'m [EntityCondition]),
    /// Not all of them hold.
    Forbidden(&'m [EntityCondition]),
    /// At most one of them holds.
    Exclusive(&'m [EntityCondition]),
    /// Where the first all hold, the second do.
    Implied(&'m [EntityCondition], &'m [EntityCondition]),
    Check(&'m CheckExpr),
}

impl RowRule<'_> {
    fn conditions(&self) -> impl Iterator<Item = &EntityCondition> {
        let (a, b): (&[EntityCondition], &[EntityCondition]) = match self {
            RowRule::Required(all) | RowRule::Forbidden(all) | RowRule::Exclusive(all) => {
                (all, &[])
            }
            RowRule::Implied(when, then) => (when, then),
            RowRule::Check(_) => (&[], &[]),
        };
        a.iter().chain(b)
    }

    fn comparisons(&self) -> Vec<&ComparisonProp> {
        let of_check = match self {
            RowRule::Check(expr) => expr.comparisons(),
            _ => Vec::new(),
        };
        let of_rows = self.conditions().filter_map(|c| match c {
            EntityCondition::Comparison(p) => Some(p),
            EntityCondition::Equals { .. } => None,
        });
        of_rows.chain(of_check).collect()
    }

    /// Whether the row alone decides it.
    pub fn reads_no_clock(&self) -> bool {
        self.comparisons().iter().all(|c| c.rhs != CmpRhs::Now)
    }

    fn columns(&self) -> Vec<String> {
        let mut out: Vec<String> = self.conditions().map(|c| c.column().to_string()).collect();
        for c in self.comparisons() {
            out.push(c.lhs_column.clone());
            if let CmpRhs::Column(other) = &c.rhs {
                out.push(other.clone());
            }
        }
        out
    }

    fn allows(&self, domain: &DomainModel, fields: &[Field], row: &Row) -> bool {
        let holds = |c: &EntityCondition| computed::meets(domain, fields, row, c);
        match self {
            RowRule::Required(all) => all.iter().all(holds),
            RowRule::Forbidden(all) => !all.iter().all(holds),
            RowRule::Exclusive(all) => all.iter().filter(|c| holds(c)).count() <= 1,
            RowRule::Implied(when, then) => !when.iter().all(holds) || then.iter().all(holds),
            RowRule::Check(expr) => computed::passes(domain, fields, row, expr),
        }
    }
}

/// A list that a handler is asked for, and the rows it reads.
pub(in super::super) struct Listed {
    /// In the reverse of the order they are read in, which a scan of the store keeps.
    pub rows: Vec<Row>,
    pub requests: Vec<Listing>,
    /// What a handler may leave out and still answer each request.
    pub untold: Vec<String>,
}

/// One request for a list.
pub(in super::super) struct Listing {
    /// The value of each column of `Asks::equal`.
    pub equal: Vec<String>,
    /// The places in [`Listed::rows`] of what it lists, in the order of the read.
    pub found: Vec<usize>,
}

/// The rows of `entity` for a list that `asks` describes, each one that `rules` allow, or `None`
/// where none meets both. The database of the service is not known here, so nothing hangs on where
/// it sorts a null or the values of an enum. `marker` is the column of a deleted row, which the
/// stores hold none of, and `links` are those that name another row of `entity`: null where that
/// may be.
pub(in super::super) fn listed(
    domain: &DomainModel,
    entity: &str,
    asks: &Asks,
    rules: &[RowRule<'_>],
    marker: Option<&str>,
    links: &[String],
) -> Option<Listed> {
    let fields = &domain.flat_row(entity).1[..];
    let mut plan = Plan {
        domain,
        dialect: Dialect::Postgres,
        table: None,
        fields,
        columns: stored_columns(domain, fields)?,
        asks,
        rules: Some(rules),
        nulls: Vec::new(),
    };
    let read = plan.filters();
    let nulls = (0..fields.len()).filter(|at| {
        links.contains(&fields[*at].wire) && fields[*at].nullable && !read.contains(at)
    });
    plan.nulls = nulls.collect();
    let base = plan.base()?;
    let near = plan.near(&base);
    let asked = plan.asked(&base, &near)?;
    if !plan.reads(&base, &asked) {
        return None;
    }
    // The last ones sort like others: they have a place among the few that a page holds.
    let mut sorted = plan.sorted(&base, &asked);
    let last = sorted.split_off(sorted.len().min(MOST_LISTED - 4));
    let sorted = sorted.into_iter().chain(last.into_iter().rev());
    let meets = |row: &Row, c| computed::meets(domain, fields, row, c);
    let live = |row: &Row| {
        let mut marks = (asks.fixed.iter()).filter(|c| Some(c.column()) == marker);
        marks.all(|c| meets(row, c))
    };
    let mut rows = Vec::new();
    for likes in near.into_iter().chain(sorted) {
        let read = rows.iter().filter(|r| plan.reads(r, &asked)).count();
        likes.into_iter().find(|row| {
            let listed = asks.fixed.iter().all(|c| meets(row, c));
            live(row)
                && !(listed && plan.hangs_on_database(row, &base))
                && !(read == MOST_LISTED && plan.reads(row, &asked))
                && plan.add(&mut rows, row, &asked)
        });
    }
    rows.sort_by(|a, b| plan.sort(b, a));
    let place = |row: &Row| rows.iter().position(|r| r == row).expect("one of them");
    let others = plan.others(&rows, &asked);
    let requests: Vec<Listing> = std::iter::once(asked.clone())
        .chain(others)
        .map(|asked| Listing {
            found: plan.found(&rows, &asked).into_iter().map(place).collect(),
            equal: asked.equal,
        })
        .filter(|listing| listing.found.len() <= MOST_LISTED)
        .collect();
    Some(Listed {
        untold: plan.untold(&rows, &requests, &asked),
        rows,
        requests,
    })
}

/// The row of `entity` that has `key`, the `n`-th of those that rows of a list belong to: null
/// where it may be, and `first` gives the value a column starts with.
pub(in super::super) fn parent(
    domain: &DomainModel,
    entity: &str,
    key: &[(String, String)],
    rules: &[RowRule<'_>],
    first: &dyn Fn(&str) -> Option<String>,
    n: usize,
) -> Option<Row> {
    let fields = &domain.flat_row(entity).1[..];
    let names: Vec<String> = key.iter().map(|(name, _)| name.clone()).collect();
    let asks = Asks {
        equal: names.clone(),
        fixed: Vec::new(),
        range: None,
        order: Vec::new(),
        page: None,
        aggregate: None,
        key: names,
        uniques: Vec::new(),
    };
    let plan = Plan {
        domain,
        dialect: Dialect::Postgres,
        table: None,
        fields,
        columns: stored_columns(domain, fields)?,
        asks: &asks,
        rules: Some(rules),
        nulls: Vec::new(),
    };
    let row = (plan.columns.iter().enumerate()).map(|(at, column)| {
        let given = key.iter().find(|(name, _)| *name == column.wire);
        match given {
            Some((_, text)) => text.clone(),
            None if column.nullable => NULL.to_string(),
            None => (plan.few(at))
                .and_then(|few| first(&column.wire).filter(|v| few.contains(v)))
                .unwrap_or_else(|| plan.value(at, n)),
        }
    });
    plan.computed(row.collect())
}

/// The values a call reads by: one per column of `Asks::equal`, and the range.
#[derive(Clone)]
struct Asked {
    equal: Vec<String>,
    range: Option<[String; 2]>,
}

struct Plan<'a> {
    domain: &'a DomainModel,
    dialect: Dialect,
    /// `None` for a check that writes no statement.
    table: Option<&'a StoreTable>,
    fields: &'a [Field],
    /// The same with the type that is stored: an id's own.
    columns: Vec<Field>,
    asks: &'a Asks,
    /// What holds of every row where a handler reads them, which may refuse one that breaks it. The
    /// times are of whole seconds then.
    rules: Option<&'a [RowRule<'a>]>,
    /// Columns that hold null in every row.
    nulls: Vec<usize>,
}

impl Plan<'_> {
    fn at(&self, column: &str) -> usize {
        (self.columns.iter())
            .position(|c| c.wire == column)
            .expect("a read names columns of its entity")
    }

    fn stored(&self, at: usize) -> &StoreColumn {
        let table = self
            .table
            .expect("a check that writes statements has a table");
        &table.columns[&self.columns[at].wire]
    }

    fn is_key(&self, at: usize) -> bool {
        self.asks.key.contains(&self.columns[at].wire)
    }

    /// Whether two rows may not hold one value in the column, alone or with others.
    fn is_unique(&self, at: usize) -> bool {
        let name = &self.columns[at].wire;
        let uniques = &self.asks.uniques;
        self.is_key(at) || uniques.iter().any(|u| u.columns.contains(name))
    }

    /// Whether an index of the table refuses one of the two rows.
    fn clash(&self, a: &Row, b: &Row) -> bool {
        let asks = self.asks;
        let same = |columns: &[String]| {
            let same = |at: usize| match [&a[at], &b[at]].map(String::as_str) {
                [NULL, _] | [_, NULL] => false,
                [a, b] => self.compare(at, a, b).is_eq(),
            };
            !columns.is_empty() && columns.iter().all(|c| same(self.at(c)))
        };
        let held = |filter: &[EntityCondition]| {
            let held = |c| [a, b].map(|r| computed::meets(self.domain, self.fields, r, c));
            filter.iter().all(|c| held(c) == [true; 2])
        };
        let clashes = |u: &Unique| same(&u.columns) && held(&u.filter);
        same(&asks.key) || asks.uniques.iter().any(clashes)
    }

    /// The columns that say what those of `names` hold, each once.
    fn sources<'n>(&self, names: impl Iterator<Item = &'n String>) -> Vec<usize> {
        let mut out = Vec::new();
        for at in names.flat_map(|n| computed::sources(self.fields, self.at(n))) {
            if !out.contains(&at) {
                out.push(at);
            }
        }
        out
    }

    /// The columns that say which rows the read is of, the ones every call shares first.
    fn filters(&self) -> Vec<usize> {
        let asks = self.asks;
        let compared = asks.fixed.iter().filter_map(|c| match c {
            EntityCondition::Comparison(p) => match &p.rhs {
                CmpRhs::Column(c) => Some(c),
                _ => None,
            },
            EntityCondition::Equals { .. } => None,
        });
        let fixed: Vec<String> = asks.fixed.iter().map(|c| c.column().to_string()).collect();
        self.sources(
            (fixed.iter().chain(compared))
                .chain(&asks.equal)
                .chain(&asks.range),
        )
    }

    /// The values of a type that has few.
    fn few(&self, at: usize) -> Option<Vec<String>> {
        match &self.columns[at].ty {
            FieldType::Scalar(Scalar::Bool) => Some(vec!["false".into(), "true".into()]),
            FieldType::Enum(name) => {
                let e = self.domain.enums.iter().find(|e| e.name == *name)?;
                Some(e.values.iter().map(|v| v.wire.clone()).collect())
            }
            _ => None,
        }
    }

    /// The `k`-th value of the column, each above the one before, and starting over where its
    /// `@range` holds no more. The order of the first ones is not that of their texts.
    fn value(&self, at: usize, k: usize) -> String {
        if let Some(few) = self.few(at) {
            return few[k % few.len()].clone();
        }
        let column = &self.columns[at];
        let detail = &column.detail;
        match &column.ty {
            FieldType::Scalar(Scalar::Int) => {
                let units = |k| 8 + k;
                in_units(within(&column.limit, 0, units, k), 0)
            }
            FieldType::Scalar(Scalar::Money | Scalar::Decimal) => {
                let scale = detail.scale.unwrap_or(2);
                let small = detail.precision.is_some_and(|p| p < scale + 2);
                let units = |k| match scale {
                    _ if small => 1 + k,
                    0 => 8 + k,
                    1 => 89 + 5 * k,
                    _ => (890 + 55 * k) * 10i64.pow(scale - 2),
                };
                in_units(within(&column.limit, scale, units, k), scale)
            }
            FieldType::Scalar(Scalar::Date) => {
                let day = 8 + k;
                format!(
                    "{}-{:02}-{:02}",
                    2026 + day / 336,
                    1 + day % 336 / 28,
                    1 + day % 28
                )
            }
            FieldType::Scalar(Scalar::DateTime) => match k {
                0 if self.rules.is_some() => "2026-01-09T23:59:59Z".to_string(),
                _ if self.rules.is_some() => {
                    format!("2026-01-10T00:{:02}:{:02}Z", (k - 1) / 60, (k - 1) % 60)
                }
                0 => "2026-01-09T23:59:59.5Z".to_string(),
                1 => "2026-01-10T00:00:00Z".to_string(),
                2 => "2026-01-10T00:00:00.5Z".to_string(),
                3 => "2026-01-10T00:00:00.500001Z".to_string(),
                _ => format!("2026-01-10T00:{:02}:{:02}Z", (k - 3) / 60, (k - 3) % 60),
            },
            ty => {
                let is_format =
                    matches!(&column.limit, Some(Limit::Text { format, .. }) if format.is_some());
                let text = match detail.length {
                    // One length for the texts an `@` ends: databases differ in where it sorts.
                    _ if is_format => format!("s{:03}", 8 + k),
                    Some(1) => (k % 10).to_string(),
                    Some(2) => format!("{:02}", (8 + k) % 100),
                    _ => format!("s{:02}", 8 + k),
                };
                match &column.limit {
                    Some(limit) => limit.fit(ty, text, k),
                    None => text,
                }
            }
        }
    }

    /// The value as a call spells it: another text of an amount or of a time than the one stored.
    fn spelled(&self, at: usize, text: &str) -> String {
        match self.columns[at].ty {
            FieldType::Scalar(Scalar::Money | Scalar::Decimal) => {
                format!("{text}{}", if text.contains('.') { "0" } else { ".0" })
            }
            FieldType::Scalar(Scalar::DateTime) => {
                // The same instant nine hours to the east.
                let number = |from: usize| -> usize {
                    text[from..from + 2].parse().expect("a time of `value`")
                };
                let (day, hour) = (number(8), number(11) + 9);
                format!(
                    "{}{:02}T{:02}{}+09:00",
                    &text[..8],
                    day + hour / 24,
                    hour % 24,
                    text[13..].trim_end_matches('Z')
                )
            }
            _ => text.to_string(),
        }
    }

    /// The `n`-th row for the check, whatever it is read by. Columns of one type differ in it, and
    /// its key is after the key of some rows before it and before the others'.
    fn filler(&self, n: usize) -> Row {
        (0..self.columns.len())
            .map(|at| match self.columns[at].nullable {
                true if (n + at) % 4 == 3 => NULL.to_string(),
                _ if self.is_unique(at) && self.few(at).is_none() => {
                    // Not in one order in two columns.
                    self.value(at, (n * [37, 53, 71, 19, 83, 29, 61, 43][at % 8] + 3) % 101)
                }
                _ => self.value(at, (n + at) % 7),
            })
            .collect()
    }

    /// With the values the database computes, or `None` where it refuses one.
    fn taken(&self, mut row: Row) -> Option<Row> {
        for at in &self.nulls {
            row[*at] = NULL.to_string();
        }
        let row = computed::compute(self.domain, self.fields, row)?;
        let taken = |(c, v): (&Field, &String)| {
            v == NULL || c.limit.as_ref().is_none_or(|limit| limit.takes(v))
        };
        self.columns.iter().zip(&row).all(taken).then_some(row)
    }

    /// [`Self::taken`], with other values in the columns that no call reads by where a rule
    /// forbids the row.
    fn computed(&self, row: Row) -> Option<Row> {
        self.taken(row).and_then(|row| self.ruled(row))
    }

    /// `row`, or one like it that every rule allows: another value in the columns of the rules,
    /// one of the sort last. `None` where none of those tried is allowed.
    fn ruled(&self, row: Row) -> Option<Row> {
        let rules = self.rules.unwrap_or_default();
        let allowed = |row: &Row| {
            let mut rules = rules.iter();
            rules.all(|rule| rule.allows(self.domain, self.fields, row))
        };
        if allowed(&row) {
            return Some(row);
        }
        let filters = self.filters();
        let named: Vec<String> = rules.iter().flat_map(RowRule::columns).collect();
        let mut free = self.sources(named.iter());
        free.retain(|at| !self.is_key(*at) && !filters.contains(at));
        let sorts = |at: &usize| {
            let name = &self.columns[*at].wire;
            self.asks.order.iter().any(|k| k.column == *name)
        };
        // A null, or a value in its place, before a state.
        free.sort_by_key(|at| (sorts(at), !self.columns[*at].nullable));
        let values = free.iter().map(|at| {
            let null = self.columns[*at].nullable.then(|| NULL.to_string());
            let others = (self.few(*at)).unwrap_or_else(|| {
                let own = |k| self.value(*at, k);
                (0..4).map(own).collect()
            });
            let mut values = vec![row[*at].clone()];
            values.extend(null.into_iter().chain(others));
            values
        });
        let values: Vec<Vec<String>> = values.collect();
        let total = (values.iter()).fold(1usize, |n, v| n.saturating_mul(v.len()));
        (1..total.min(MOST_MENDED)).find_map(|mut n| {
            let mut row = row.clone();
            for (at, values) in free.iter().zip(&values) {
                row[*at].clone_from(&values[n % values.len()]);
                n /= values.len();
            }
            self.taken(row).filter(allowed)
        })
    }

    /// The values to try in a column that says which rows the read is of.
    fn candidates(&self, at: usize) -> Vec<String> {
        let mut out: Vec<String> = match self.few(at) {
            Some(few) => few,
            None => (0..6).map(|k| self.value(at, k)).collect(),
        };
        let numbers = matches!(
            self.columns[at].ty,
            FieldType::Scalar(Scalar::Int | Scalar::Money | Scalar::Decimal)
        );
        if numbers {
            for n in self.asks.fixed.iter().flat_map(numbers_of) {
                out.extend([-1, 0, 1].map(|by| n.saturating_add(by).to_string()));
            }
        }
        if self.columns[at].nullable {
            out.push(NULL.to_string());
        }
        let limit = &self.columns[at].limit;
        out.retain(|v| v == NULL || limit.as_ref().is_none_or(|limit| limit.takes(v)));
        let mut seen = Vec::new();
        out.retain(|v| !seen.contains(v) && (seen.push(v.clone()), true).1);
        out
    }

    /// A row that meets the conditions the read has at every call, and holds a value in each
    /// column a call gives one of. Where no row can meet them the conditions are left out: every
    /// answer is then empty.
    fn base(&self) -> Option<Row> {
        let mut row: Row = (0..self.columns.len())
            .map(|at| self.value(at, 2))
            .collect();
        let asks = self.asks;
        let given: Vec<usize> = asks
            .equal
            .iter()
            .chain(&asks.range)
            .map(|c| self.at(c))
            .collect();
        let held = |row: &Row| {
            let row = self.taken(row.clone())?;
            given.iter().all(|at| row[*at] != NULL).then_some(row)
        };
        let good = |row: &Row| {
            let meets = |row: &Row, c| computed::meets(self.domain, self.fields, row, c);
            held(row).filter(|row| asks.fixed.iter().all(|c| meets(row, c)))
        };
        let any = held(&row).and_then(|row| self.ruled(row));
        let at = self.filters();
        // From the middle one, so that a range has rows on both sides.
        let values = at.iter().map(|at| {
            let mut values = self.candidates(*at);
            let middle = values.iter().position(|v| *v == row[*at]);
            values.rotate_left(middle.unwrap_or(0));
            values
        });
        let values: Vec<Vec<String>> = values.collect();
        // The row as it is, then every other, the first column first.
        let first = good(&row).and_then(|row| self.ruled(row));
        let total = (values.iter()).fold(1usize, |n, v| n.saturating_mul(v.len()));
        let found = first.or_else(|| {
            let met = (0..total.min(MOST_TRIED)).filter_map(|mut n| {
                for (at, values) in at.iter().zip(&values) {
                    row[*at] = values[n % values.len()].clone();
                    n /= values.len();
                }
                good(&row)
            });
            met.take(MOST_BASES).find_map(|row| self.ruled(row))
        });
        found.or(any)
    }

    /// `base`, and rows that differ from it in one column that says which rows the read is of. Any
    /// row of a list does.
    fn near(&self, base: &Row) -> Vec<Vec<Row>> {
        let filters = self.filters();
        // Which rows a sum is of shows only where they hold a number.
        let summed = match &self.asks.aggregate {
            Some(Aggregate::Sum(column)) => self.sources([column].into_iter()),
            _ => Vec::new(),
        };
        let mut out = vec![vec![base.clone()]];
        for at in &filters {
            // Two at the edges of a range: a page may begin after one.
            let is_range = (self.asks.range.as_ref()).is_some_and(|c| self.at(c) == *at);
            for value in self.candidates(*at) {
                if value == base[*at] {
                    continue;
                }
                for _ in 0..1 + usize::from(is_range) {
                    let from = out.len();
                    let likes = (from..from + 7).map(|n| {
                        let mut row = self.filler(n);
                        for at in summed.iter().filter(|at| self.columns[**at].nullable) {
                            row[*at] = self.value(*at, n % 7);
                        }
                        for at in &filters {
                            row[*at].clone_from(&base[*at]);
                        }
                        row[*at].clone_from(&value);
                        self.computed(row)
                    });
                    out.push(likes.flatten().collect());
                }
            }
        }
        out
    }

    /// What the first call reads by, so that it finds `base` and leaves some of `near` out.
    fn asked(&self, base: &Row, near: &[Vec<Row>]) -> Option<Asked> {
        let asks = self.asks;
        let range = match &asks.range {
            None => None,
            Some(range) => {
                let at = self.at(range);
                let near = near.iter().flatten().map(|r| &r[at]);
                let mut values: Vec<&String> = near.filter(|v| *v != NULL).collect();
                values.sort_by(|a, b| self.compare(at, a, b));
                values.dedup();
                let own = values.iter().position(|v| **v == base[at])?;
                let to = *values.get(own + 2).or(values.get(own + 1))?;
                Some([values[own.saturating_sub(1)].clone(), to.clone()])
            }
        };
        Some(Asked {
            equal: asks
                .equal
                .iter()
                .map(|c| base[self.at(c)].clone())
                .collect(),
            range,
        })
    }

    /// Rows that are read as `base` is and differ in the columns of the sort. Any row of a list does.
    fn sorted(&self, base: &Row, asked: &Asked) -> Vec<Vec<Row>> {
        let filters = self.filters();
        // Whether no two rows that are read hold one value in the column.
        let is_alone = |at: usize| {
            let sorted = |c: &String| self.asks.order.iter().any(|k| k.column == *c);
            let told = |c: &String| self.at(c) == at || filters.contains(&self.at(c)) && !sorted(c);
            let uniques = &self.asks.uniques;
            let of = |u: &&Unique| u.columns.contains(&self.columns[at].wire);
            uniques
                .iter()
                .filter(of)
                .any(|u| u.columns.iter().all(told))
        };
        let order = self.asks.order.iter().map(|k| &k.column);
        let of_sort: Vec<(usize, Vec<String>)> = (self.sources(order).into_iter())
            .filter(|at| !self.is_key(*at) && (!is_alone(*at) || self.few(*at).is_some()))
            .map(|at| {
                let values = if filters.contains(&at) {
                    let mut found = self.candidates(at);
                    found.retain(|v| {
                        let mut row = base.clone();
                        row[at].clone_from(v);
                        self.computed(row).is_some_and(|r| self.reads(&r, asked))
                    });
                    found
                } else {
                    // A null, and values before and after those of `near`, whose texts are in
                    // another order.
                    let null = self.columns[at].nullable.then(|| NULL.to_string());
                    let others = [0, 7, 2].map(|k| self.value(at, k));
                    let few = self.few(at);
                    null.into_iter()
                        .chain(few.unwrap_or(others.to_vec()))
                        .collect()
                };
                let is_enum = matches!(self.columns[at].ty, FieldType::Enum(_));
                let mut values = values;
                if self.rules.is_some() {
                    // As `hangs_on_database` leaves the others out.
                    let open = is_enum || base[at] == NULL;
                    values.retain(|v| *v == base[at] || *v != NULL && !open);
                }
                (at, values.into_iter().take(3).collect::<Vec<_>>())
            })
            .filter(|(_, values)| !values.is_empty())
            .collect();
        let all = of_sort
            .iter()
            .fold(1usize, |n, (_, v)| n.saturating_mul(v.len()));
        // Which value each column of the sort has.
        let picks: Vec<Vec<usize>> = if all <= MOST_SORTED {
            (0..all)
                .map(|n| {
                    // Not in the order of the sort.
                    let mut n = n * 11 % all;
                    let digits = of_sort.iter().rev().map(|(_, values)| {
                        let digit = n % values.len();
                        n /= values.len();
                        digit
                    });
                    let mut digits: Vec<usize> = digits.collect();
                    digits.reverse();
                    digits
                })
                .collect()
        } else {
            // Rows that are alike up to a column of the sort, and the other way round after it.
            (0..of_sort.len())
                .flat_map(|at| (0..3).map(move |value| (at, value)))
                .map(|(at, value)| {
                    let place = |i: usize| match i.cmp(&at) {
                        Ordering::Less => 1,
                        Ordering::Equal => value,
                        Ordering::Greater => 2 - value,
                    };
                    let values = of_sort.iter().enumerate();
                    values.map(|(i, (_, v))| place(i) % v.len()).collect()
                })
                .collect()
        };
        // More that the sort alone does not tell from others.
        let again = [0, picks.len() / 2].into_iter().cycle();
        let again = again.take(7usize.saturating_sub(picks.len()).max(3));
        let again: Vec<Vec<usize>> = again.map(|i| picks[i].clone()).collect();
        let rows = (picks.into_iter().chain(again).enumerate())
            .filter_map(|(n, pick)| {
                let mut row = self.filler(40 + n);
                for at in &filters {
                    row[*at].clone_from(&base[*at]);
                }
                for ((at, values), value) in of_sort.iter().zip(pick) {
                    row[*at].clone_from(&values[value]);
                }
                self.computed(row)
            })
            .collect::<Vec<Row>>();
        if self.asks.key.len() < 2 {
            return rows.into_iter().map(|row| vec![row]).collect();
        }
        // Rows whose keys differ in one of their columns alone, with one sort and with others.
        let keys = (0..self.columns.len()).filter(|at| self.is_key(*at) && !filters.contains(at));
        let keys: Vec<usize> = keys.collect();
        let uniques = (0..self.columns.len())
            .filter(|at| self.is_unique(*at) && !keys.contains(at) && !filters.contains(at));
        let uniques: Vec<usize> = uniques.collect();
        let alike = |row: &Row, key: &Row, at: usize, k: usize| {
            let mut row = row.clone();
            for at in &keys {
                row[*at].clone_from(&key[*at]);
            }
            row[at] = self.value(at, k);
            // The table may refuse a second row of a value beside the key: then a null, or another.
            let [mut without, mut other] = [row.clone(), row.clone()];
            for at in &uniques {
                if self.columns[*at].nullable {
                    without[*at] = NULL.to_string();
                }
                if self.few(*at).is_none() {
                    other[*at] = self.value(*at, 300 + k + *at);
                }
            }
            [row, without, other].map(|row| self.computed(row))
        };
        let mut more = Vec::new();
        for at in &keys {
            for row in rows.first().into_iter().chain(rows.last()) {
                more.extend([1, 200].map(|k| alike(row, row, *at, k)));
            }
            let others = rows.iter().skip(1).zip([203, 201, 202]);
            more.extend(others.map(|(row, k)| {
                let [row, without, other] = alike(row, &rows[0], *at, k);
                [row, other, without]
            }));
        }
        let more = more
            .into_iter()
            .map(|likes| likes.into_iter().flatten().collect());
        rows.into_iter().map(|row| vec![row]).chain(more).collect()
    }

    /// Whether the sort tells every two rows apart.
    fn is_total(&self) -> bool {
        let asks = self.asks;
        let told = |c| asks.equal.contains(c) || asks.order.iter().any(|k| k.column == *c);
        !asks.key.is_empty() && asks.key.iter().all(told)
    }

    /// Adds `row`, unless the table refuses it beside another, or the read does not say which of it and another comes
    /// first. Returns whether it did.
    fn add(&self, rows: &mut Vec<Row>, row: &Row, asked: &Asked) -> bool {
        let sorted = !self.asks.order.is_empty() && !self.is_total();
        let tied = |r: &Row| sorted && self.reads(r, asked) && self.sort(r, row) == Ordering::Equal;
        if rows.iter().any(|r| self.clash(r, row))
            || self.reads(row, asked) && rows.iter().any(tied)
        {
            return false;
        }
        rows.push(row.clone());
        true
    }

    /// The order of two values, neither a null.
    fn compare(&self, at: usize, a: &str, b: &str) -> Ordering {
        match &self.columns[at].ty {
            FieldType::Scalar(Scalar::Int | Scalar::Money | Scalar::Decimal) => {
                computed::compare_numbers(a, b)
            }
            // PostgreSQL has a type for each enum, which sorts as it is declared.
            FieldType::Enum(_) if self.table.is_some() && self.stored(at).bare.starts_with('"') => {
                let values = self.few(at).unwrap_or_default();
                let place = |v: &str| values.iter().position(|known| known == v);
                place(a).cmp(&place(b))
            }
            FieldType::Scalar(Scalar::DateTime) => padded(a).cmp(&padded(b)),
            _ => a.cmp(b),
        }
    }

    /// The order of two rows by the sort of the read.
    fn sort(&self, a: &Row, b: &Row) -> Ordering {
        let each = self.asks.order.iter().map(|k| {
            let at = self.at(&k.column);
            let above = match self.dialect {
                Dialect::Postgres => Ordering::Greater,
                Dialect::Sqlite => Ordering::Less,
            };
            let order = match (a[at] == NULL, b[at] == NULL) {
                (true, true) => Ordering::Equal,
                (true, false) => above,
                (false, true) => above.reverse(),
                (false, false) => self.compare(at, &a[at], &b[at]),
            };
            if k.desc {
                order.reverse()
            } else {
                order
            }
        });
        each.fold(Ordering::Equal, Ordering::then)
    }

    /// Whether the place of `row` in the list may differ between databases: by a null or an enum in
    /// the sort, but for the one value that `base` has too.
    fn hangs_on_database(&self, row: &Row, base: &Row) -> bool {
        self.asks.order.iter().any(|k| {
            let at = self.at(&k.column);
            let is_null = [&row[at], &base[at]].iter().any(|v| *v == NULL);
            let is_enum = matches!(self.columns[at].ty, FieldType::Enum(_));
            (is_null || is_enum) && row[at] != base[at]
        })
    }

    /// What no answer of `requests` hangs on: a key of the sort, or a condition.
    fn untold(&self, rows: &[Row], requests: &[Listing], asked: &Asked) -> Vec<String> {
        let asks = self.asks;
        let mut out = Vec::new();
        for (i, key) in asks.order.iter().enumerate() {
            let same = |a: &Row, b: &Row, k: &OrderKey| {
                let at = self.at(&k.column);
                a[at] == b[at]
                    || a[at] != NULL && b[at] != NULL && {
                        self.compare(at, &a[at], &b[at]).is_eq()
                    }
            };
            let told = requests.iter().any(|listing| {
                let pairs = listing.found.windows(2).map(|p| (&rows[p[0]], &rows[p[1]]));
                let mut pairs = pairs.filter(|(a, b)| !same(a, b, key));
                pairs.any(|(a, b)| asks.order[..i].iter().all(|k| same(a, b, k)))
            });
            if !told {
                out.push(format!("the sort by {}", key.column));
            }
        }
        let equal = |row: &Row, i: usize| {
            let at = self.at(&asks.equal[i]);
            row[at] != NULL && self.compare(at, &row[at], &asked.equal[i]).is_eq()
        };
        let fixed =
            |row: &Row, i: usize| computed::meets(self.domain, self.fields, row, &asks.fixed[i]);
        // Whether a row breaks one of them alone.
        let told = |at: usize, of_equal: bool| {
            rows.iter().any(|row| {
                (0..asks.equal.len()).all(|i| equal(row, i) != (of_equal && i == at))
                    && (0..asks.fixed.len()).all(|i| fixed(row, i) == (of_equal || i != at))
            })
        };
        for (i, column) in asks.equal.iter().enumerate() {
            if !told(i, true) {
                out.push(format!("the filter by {column}"));
            }
        }
        for (i, condition) in asks.fixed.iter().enumerate() {
            if !told(i, false) {
                out.push(format!("the condition on {}", condition.column()));
            }
        }
        out
    }

    /// Whether the read is of `row` when it is called with `asked`.
    fn reads(&self, row: &Row, asked: &Asked) -> bool {
        let asks = self.asks;
        let equal = |(c, value): (&String, &String)| {
            let at = self.at(c);
            row[at] != NULL && self.compare(at, &row[at], value) == Ordering::Equal
        };
        let within = (asks.range.iter().zip(&asked.range)).all(|(c, [from, to])| {
            let at = self.at(c);
            row[at] != NULL
                && self.compare(at, &row[at], from) != Ordering::Less
                && self.compare(at, &row[at], to) == Ordering::Less
        });
        within
            && asks.equal.iter().zip(&asked.equal).all(equal)
            && (asks.fixed.iter()).all(|c| computed::meets(self.domain, self.fields, row, c))
    }

    /// `asked` with one value of `.by` changed each, which must change the answer.
    fn others(&self, rows: &[Row], asked: &Asked) -> Vec<Asked> {
        let mut others: Vec<Asked> = Vec::new();
        for (i, column) in self.asks.equal.iter().enumerate() {
            let at = self.at(column);
            let held = rows.iter().map(|r| r[at].clone());
            // Where no other row can hold the rest, a value that none has.
            let other = held
                .chain(self.candidates(at))
                .find(|v| v != NULL && self.compare(at, v, &asked.equal[i]) != Ordering::Equal);
            if let Some(other) = other {
                let mut more = asked.clone();
                more.equal[i] = other;
                others.push(more);
            }
        }
        others
    }

    /// The rows that the read is of, in its order.
    fn found<'r>(&self, rows: &'r [Row], asked: &Asked) -> Vec<&'r Row> {
        let mut found: Vec<&Row> = rows.iter().filter(|r| self.reads(r, asked)).collect();
        found.sort_by(|a, b| self.sort(a, b));
        found
    }

    fn case(&self, read: &DeclaredRead, rows: &[Row], asked: Asked) -> Case {
        let asks = self.asks;
        let mut others = self.others(rows, &asked);
        if let Some([from, _]) = &asked.range {
            others.push(Asked {
                range: Some([from.clone(), from.clone()]),
                ..asked.clone()
            });
        }
        let pages: [&[[usize; 2]]; 3] = match asks.page {
            None => [&[[ALL, 0]]; 3],
            Some(Page::Cursor) => [&[[3, 0]], &[[1, 0], [3, 0], [ALL, 0]], &[[2, 0]]],
            Some(Page::Offset) => [
                &[[3, 0]],
                &[[3, 0], [3, 3], [ALL, 1], [3, ALL]],
                &[[ALL, 0]],
            ],
        };
        let mut answers = Vec::new();
        let mut calls = Vec::new();
        let mut call = |rows: &[Row], asked: &Asked, page: &[usize; 2]| {
            let answered = self.answer(read, rows, asked, *page);
            let want = answered.into_iter().map(|answer| match answer {
                None => Want::EndOfPage,
                Some(text) => {
                    let known = answers.iter().position(|a| *a == text);
                    Want::Answer(known.unwrap_or_else(|| {
                        answers.push(text);
                        answers.len() - 1
                    }))
                }
            });
            calls.push(Call {
                on_none: rows.is_empty(),
                want: want.collect(),
                given: self.given(read, asked, *page),
            });
        };
        for page in pages[0] {
            call(&[], &asked, page);
        }
        for page in pages[1] {
            call(rows, &asked, page);
        }
        for asked in &others {
            for page in pages[2] {
                call(rows, asked, page);
            }
        }
        Case {
            insert: self.insert(rows),
            answers,
            ordered: !asks.order.is_empty() || self.is_total(),
            calls,
        }
    }

    /// The values of the first statement's parameters.
    fn given(
        &self,
        read: &DeclaredRead,
        asked: &Asked,
        [limit, offset]: [usize; 2],
    ) -> Vec<String> {
        let asks = self.asks;
        let [mut of_range, mut of_rows] = [0, 0];
        let params = read.statements[0].params.iter();
        let values = params.map(|p| match &p.ty {
            ValueType::Column { column, .. } => {
                let equal = asks.equal.iter().position(|c| c == column && p.name == *c);
                let text = match (equal, &asked.range) {
                    (Some(i), _) => &asked.equal[i],
                    (None, Some(range)) => {
                        of_range += 1;
                        &range[of_range - 1]
                    }
                    (None, None) => unreachable!("a parameter of a column that nothing bounds"),
                };
                self.spelled(self.at(column), text)
            }
            _ => {
                of_rows += 1;
                [limit, offset][of_rows - 1].to_string()
            }
        });
        values.collect()
    }

    /// What the pages from the first on return: a text for each row, and `None` where one ends.
    fn answer(
        &self,
        read: &DeclaredRead,
        rows: &[Row],
        asked: &Asked,
        [limit, offset]: [usize; 2],
    ) -> Vec<Option<String>> {
        let asks = self.asks;
        let found = self.found(rows, asked);
        match &asks.aggregate {
            Some(Aggregate::Count) => return vec![Some(found.len().to_string())],
            Some(Aggregate::Sum(column)) => {
                let at = self.at(column);
                let mut values = found.iter().map(|r| r[at].as_str()).filter(|v| *v != NULL);
                let sum = values.clone().next().map(|_| computed::sum(&mut values));
                return vec![Some(sum.unwrap_or("null".to_string()))];
            }
            None => {}
        }
        let texts: Vec<String> = found.iter().map(|r| self.shown(read, r)).collect();
        if read.cursor.is_empty() {
            let paged = asks.page.is_some();
            let limit = if paged { limit } else { texts.len() };
            let mut texts: Vec<String> = texts.into_iter().skip(offset).take(limit).collect();
            if asks.order.is_empty() {
                texts.sort();
            }
            return texts.into_iter().map(Some).collect();
        }
        let mut out = Vec::new();
        for page in 0.. {
            let texts: Vec<&String> = texts.iter().skip(page * limit).take(limit).collect();
            out.extend(texts.iter().map(|t| Some(t.to_string())));
            out.push(None);
            if texts.len() < limit {
                break;
            }
        }
        out
    }

    /// The columns of `row` that the read returns.
    fn shown(&self, read: &DeclaredRead, row: &Row) -> String {
        let columns: Vec<usize> = if read.whole {
            (0..self.columns.len()).collect()
        } else {
            let asked = read.statements[0].result[..read.asked].iter();
            asked
                .map(|r| match &r.ty {
                    ValueType::Column { column, .. } => self.at(column),
                    _ => unreachable!("a row holds columns"),
                })
                .collect()
        };
        let texts = columns.iter().map(|at| match row[*at].as_str() {
            NULL => "null",
            text => text,
        });
        texts.collect::<Vec<_>>().join(", ")
    }

    /// The statement that stores `rows`, each value as the stores write it.
    fn insert(&self, rows: &[Row]) -> String {
        // In the reverse of the order they are read in, which a scan of the table keeps.
        let mut rows: Vec<&Row> = rows.iter().collect();
        rows.sort_by(|a, b| self.sort(b, a));
        let schema = match self.dialect {
            Dialect::Postgres => "pg_temp.",
            Dialect::Sqlite => "",
        };
        let written: Vec<usize> = (0..self.columns.len())
            .filter(|at| self.stored(*at).computed.is_none())
            .collect();
        let names: Vec<&str> = written
            .iter()
            .map(|at| self.stored(*at).name.as_str())
            .collect();
        let lines: Vec<String> = (rows.iter())
            .map(|row| {
                let values = written.iter().map(|at| self.literal(*at, &row[*at]));
                format!("({})", values.collect::<Vec<_>>().join(", "))
            })
            .collect();
        format!(
            "INSERT INTO {schema}{} ({}) VALUES\n{}",
            self.table
                .expect("a check that writes statements has a table")
                .name,
            names.join(", "),
            lines.join(",\n")
        )
    }

    fn literal(&self, at: usize, text: &str) -> String {
        let stored = self.stored(at);
        if text == NULL {
            return "NULL".to_string();
        }
        let quoted = format!("'{}'", text.replace('\'', "''"));
        if stored.utc {
            return format!("'{}Z'", padded(text));
        }
        match self.columns[at].ty {
            FieldType::Scalar(Scalar::Int) => text.to_string(),
            FieldType::Scalar(Scalar::Bool) => text.to_uppercase(),
            FieldType::Scalar(Scalar::Money | Scalar::Decimal) => text.to_string(),
            FieldType::Scalar(Scalar::DateTime) => stored.write.replace("{}", &quoted),
            _ if self.dialect == Dialect::Postgres => format!("{quoted}::{}", stored.bare),
            _ => quoted,
        }
    }
}

/// The time without its `Z` and with six digits of a second, whose text sorts as the time does.
fn padded(time: &str) -> String {
    let (whole, fraction) =
        (time.trim_end_matches('Z').split_once('.')).unwrap_or((time.trim_end_matches('Z'), ""));
    format!("{whole}.{fraction:0<6}")
}

/// The numbers `condition` compares with.
fn numbers_of(condition: &EntityCondition) -> Vec<i64> {
    let of = |v: &EffectValue| match v {
        EffectValue::Int(n) => Some(*n),
        _ => None,
    };
    match condition {
        EntityCondition::Equals { value, .. } => of(value).into_iter().collect(),
        EntityCondition::Comparison(p) => match &p.rhs {
            CmpRhs::IntLit(n) => vec![*n],
            CmpRhs::Value(v) => of(v).into_iter().collect(),
            CmpRhs::Values(all) => all.iter().filter_map(of).collect(),
            CmpRhs::Column(_) | CmpRhs::Now => Vec::new(),
        },
    }
}

/// A function of `reads.*` as its caller names it.
pub(super) struct Called {
    pub fun: String,
    /// The type of what it reads by.
    pub query: Option<String>,
    /// The member of `query` for each parameter of the first statement, with the column a value is
    /// of, or `None` for a number of rows.
    pub given: Vec<(String, Option<Field>)>,
    /// The member that takes the end of the page before, and its type.
    pub after: Option<(String, String)>,
    pub answer: Answer,
}

pub(super) enum Answer {
    Count,
    /// The sum, null for no row.
    Sum(Field),
    Rows {
        /// The type of a row: one of `reads.*`, or as [`super::skeleton`] marks one of the domain.
        ty: String,
        /// Its members, each with the column it holds.
        members: Vec<(String, Field)>,
    },
}

impl Answer {
    /// What `read` returns. `member` gives the member for a column of an entity that has a name
    /// and may be null.
    pub fn of(
        read: &DeclaredRead,
        domain: &DomainModel,
        mut member: impl FnMut(&str, &str, &str, bool) -> (String, Field),
    ) -> Self {
        let sum = |r: &crate::sql::ResultColumn| match &r.ty {
            ValueType::Sum { entity, column } => Some((entity.clone(), column.clone())),
            _ => None,
        };
        match &read.asks.aggregate {
            Some(Aggregate::Count) => Self::Count,
            Some(Aggregate::Sum(_)) => {
                let (entity, column) = (read.statements[0].result.iter())
                    .find_map(sum)
                    .expect("the result of a sum");
                Self::Sum(member(&entity, &column, "sum", true).1)
            }
            None => {
                let ty = String::new();
                let members = if read.whole {
                    let columns = domain.flat_row(&read.entity).1.iter();
                    columns
                        .map(|f| member(&read.entity, &f.wire, &f.wire, f.nullable))
                        .collect()
                } else {
                    (read.statements[0].result[..read.asked].iter())
                        .map(|r| match &r.ty {
                            ValueType::Column { entity, column } => {
                                member(entity, column, &r.name, r.nullable)
                            }
                            other => unreachable!("a row of a read holds columns, not {other:?}"),
                        })
                        .collect()
                };
                Self::Rows { ty, members }
            }
        }
    }
}

impl Called {
    /// Says of which type a row is, once it is known.
    pub fn returns(&mut self, row: &str) {
        if let Answer::Rows { ty, .. } = &mut self.answer {
            *ty = row.to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use rdra_ish_core::lifecycle::CheckRun;

    use super::{case, Case, Want};
    use crate::codegen::build_with;
    use crate::sql::{declared_reads, Dialect, StoreTables, Wire};

    /// The case of the one read of `Order`, over `columns`.
    fn case_of(columns: &str, read: &str) -> Case {
        let source = format!(
            "entity Order \"o\" {{\n  id: Int @pk\n{columns}\n}}\nusecase List \"l\"\n\
             usecase Add \"a\"\ncreates(Add, Order)\nreads(List, Order){read}\n"
        );
        let (ast, errors) = rdra_ish_syntax::parse(&source);
        assert!(errors.is_empty(), "{errors:?}");
        let (model, _) = rdra_ish_core::build_model(&ast);
        let domain = build_with(&model, Some(&CheckRun::DEFAULT), true, &|_| None).unwrap();
        let dialect = Dialect::Postgres;
        let tables = StoreTables::new(&model, dialect).unwrap();
        let reads = declared_reads(&model, dialect, Wire::Sqlx);
        case(&domain, &tables, &reads[0]).expect("a row can be made")
    }

    /// The rows of the `INSERT`, each as its values.
    fn rows(case: &Case) -> Vec<Vec<&str>> {
        let (_, rows) = case.insert.split_once("VALUES\n").unwrap();
        let rows = rows.lines().map(|l| l.trim_matches(['(', ')', ',']));
        rows.map(|l| l.split(", ").collect()).collect()
    }

    #[test]
    fn a_range_has_a_row_at_each_edge_and_beyond() {
        let case = case_of("  day: Date", ".range(day)");
        let [from, to] = [0, 1].map(|i| format!("'{}'::DATE", case.calls[1].given[i]));
        let days: Vec<&str> = rows(&case).iter().map(|r| r[1]).collect();
        assert!(days.contains(&from.as_str()), "{days:?}");
        assert!(days.contains(&to.as_str()), "{days:?}");
        assert!(days.iter().any(|d| **d < *from), "{days:?}");
        assert!(days.iter().any(|d| **d > *to), "{days:?}");
    }

    #[test]
    fn no_two_rows_hold_what_is_unique() {
        let case = case_of(
            "  code: String @unique\n  rank: Int @null",
            ".order(rank).page(cursor)",
        );
        let rows = rows(&case);
        let mut codes: Vec<&str> = rows.iter().map(|r| r[1]).collect();
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), rows.len());
        let tied = |row: &Vec<&str>| rows.iter().filter(|r| r[2] == row[2]).count() > 2;
        assert!(rows.iter().any(tied), "{rows:?}");
    }

    #[test]
    fn a_page_ends_after_its_rows_and_the_last_is_not_full() {
        let case = case_of("  rank: Int", ".order(rank).page(cursor)");
        let [none, one, ..] = &case.calls[..] else {
            panic!("calls on no rows and page by page");
        };
        assert!(none.on_none && none.want == [Want::EndOfPage]);
        let ends = one.want.iter().skip(1).step_by(2);
        assert!(ends.clone().all(|w| *w == Want::EndOfPage));
        assert_eq!(ends.count(), rows(&case).len());
        assert_eq!(one.want.last(), Some(&Want::EndOfPage));
    }

    #[test]
    fn a_condition_no_row_meets_is_called_and_finds_none() {
        let case = case_of("  rank: Int", ".where(rank > 5, rank < 3).count()");
        assert!(rows(&case).len() > 3);
        assert_eq!(case.answers, ["0"]);
    }

    /// The rows hold what the columns take, also where that is no value of the usual ones.
    #[test]
    fn rows_are_in_the_limits_of_the_columns() {
        let case = case_of(
            "  n: Int @range(-3..-1)\n  m: Money(8, 2) @range(1.005..1.03)\n  \
             e: String @format(email)\n  t: String(5..6)",
            ".order(n, m.desc).page(cursor)",
        );
        let rows = rows(&case);
        assert!(rows.len() > 5, "{rows:?}");
        for row in rows {
            let [n, m] = [1, 2].map(|at| row[at].parse::<f64>().unwrap());
            assert!((-3.0..=-1.0).contains(&n), "{row:?}");
            assert!((1.01..=1.03).contains(&m), "{row:?}");
            let [e, t] = [3, 4].map(|at| row[at].split('\'').nth(1).unwrap());
            assert_eq!(e.len(), "s000@example.com".len(), "{row:?}");
            assert_eq!(t.len(), 5, "{row:?}");
        }
    }
}
