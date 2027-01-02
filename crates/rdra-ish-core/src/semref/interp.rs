//! The reference interpreter: a subset of the language read straight from the
//! `SemanticModel`, explored by brute force. It imports nothing from `lifecycle`: no
//! `TransitionSystem`, `Domain`, `Value`, `Pred`, evaluator, move generator, cone, packing or
//! symmetry. Its specification is docs/state-derivation.md ("The transition system") and
//! D1 to D16 of docs/theory/semantics.md, not `lifecycle/build`.
//!
//! A state is a `Vec` per entity of a `Row` per slot, each value a plain enum with `i64`
//! integers and Enum values by name, and each owner a parent slot or `None`, so no width can
//! wrap and no encoding can merge two values. Everything outside the subset is refused by
//! `RefModel::read` with a reason.
//!
//! In the subset:
//! - entities with Enum, Bool and Int columns (Money, Decimal, Date and DateTime read as
//!   Int), each with or without `@null` and `@default`; a `@null` column of any other type
//!   (null or present); a String column without `@null` has no variable and is never read.
//!   By D2 an Int-typed column is a number only where something writes or compares a number
//!   to it (`numbers`); otherwise it is null or present under `@null`, and has no variable
//!   without it;
//! - variation columns (D2): the variation's values, null first under `@null`; base the
//!   `@default`, else null under `@null`, else the first value (D3); a pre-existing slot
//!   starts at any value (D4, clause 2), and a created row forks over every value of a
//!   variation column the step does not write (D8). A variation column no construct names has
//!   no variable; an unguarded `chooses` does not name it (the builder's `Named`), a guarded
//!   one does;
//! - `chooses(UC, E.c)` (every value) and `chooses(UC, E.c, v)` lines, each with or without
//!   `.when(Cond)`, on a created or updated row (D8);
//! - `relate` keys of shape N:1, 1:N and 1:1, with child-side ranges, `.optional()` and any
//!   `.on_delete`, at most one key between two entities and none from an entity to itself:
//!   the owner of each child slot (D2), its start by Any, Identity or Base (D4), the parent a
//!   created child is bound to (D7), the delete guard of D9, and the rules `MinCard_*`,
//!   `MaxCard_*`, `Unique_<Child>_<role>` and `DanglingKey_*` (D16). A key's columns have no
//!   variable: the owner stands for them;
//! - `creates`, `updates` and `deletes` of one entity per use case, or of two entities one key
//!   joins (one transaction group, D6): a created child of the other row takes it as its owner,
//!   an updated child must belong to it (beside an update or delete of the parent) or moves to
//!   it (beside its create; under `.optional()`, only an unlinked one); an entity no use case
//!   creates is pre-existing;
//! - split use cases (D10): direct writes in several transaction groups, each of one entity or
//!   two one key joins, in the order `tx.rs` gives them (which the build runs as steps too).
//!   Each group is an action `<UC>_<n>`, the use case's guards on the first; each row a step
//!   before the last writes carries a run mark per split use case (`Row::runs`): a step binds
//!   a row it does not create only in no run, binds one row of each entity an earlier step
//!   wrote whose mark is its number (`Earlier`, present or not), and leaves every row it binds
//!   at the next mark, or none after the last step; a later update or delete of an entity
//!   writes the row of it the run holds, which took the use case's lines when first written;
//! - `invokes(UC, Api)` where every write of the use case is one of its APIs', a transaction
//!   group per API (D6);
//! - `sets(UC, E.c == v)` with `v` an Enum value, `true`/`false`, an Int in `0..=m`, `null`,
//!   or `present` (one successor per Int in `0..=m` on a nullable Int), with or without
//!   `.when(Cond)`;
//! - `sets(UC, E.c == E.c + k)` and `- k` on an Int column without `@null` of a row the step
//!   updates, without `.when` or `.role`: the value before the step plus `k`, and no
//!   successor where the sum is outside `0..=m` (D8);
//! - `transitions(UC, E.c, a -> b)` on an Enum column, with choices and `.when(Cond)`;
//! - copies `sets(UC, E.c == F.d)` between columns of one type, without `.when` or `.role`,
//!   from a row the step writes (after the step when it creates the row, before it
//!   otherwise) or the parent the written row names on its key (before the step); a value
//!   outside the column's domain leaves no successor (D8);
//! - `applies_to(Cond, UC)` and `.when(Cond)` whose `holds` body compares columns of one
//!   entity per atom: a row the step writes, a parent of one through its key, a child of one
//!   through its key, or an entity no key joins to the step's rows (any present row); a body
//!   that compares one entity may end in `.has`, `.none`, `.at_most`, `.at_least` or
//!   `.exactly`, counting on the pre-state the present rows the one key between the two links
//!   to the compared row, or every row when no key joins them (D5);
//! - a `holds` body with `.along(A, B, ..)`, or one ending in a brace `.along(A, B, {C, D})`,
//!   without `.role` or a quantifier (D6): one row per path entity, a node of a tree
//!   (`Node`): a path entity the step writes is that row; one that is the parent of a created
//!   row on a hop's key, or a parent row the step binds, is that row; every other one a
//!   witness, some present row of the pre-state; each entity linked by the key between them
//!   to the one before it, a braced entity to the one before the brace; an entity the body
//!   compares off the path is a node linked to none, read the same way (`At::Along`,
//!   `nodes_hold`);
//! - `after(UC).assert` (D17), read after every step of the use case's last action that
//!   changes the state: on a row the step binds (one it writes, one an earlier step of the
//!   run wrote, a parent it binds as a parameter), on the row a guard's `.along` path joins
//!   to one, existentially in the post-state, or on every present row (`After`,
//!   `RefModel::after_holds`); a broken one joins the violated set as `AfterAssert_<UC>_<i>`;
//! - the rules `forbidden`, `invariant(..).when(..).then(..)`, `required`, `exclusive` on one
//!   entity (with `.when(Cond)`), `@check`, and the quantifier rules
//!   `invariant(E).when(..).has/none/at_most/at_least/exactly(R ..)` (`Quantifier_<E>_<i>`);
//! - comparisons `==`, `!=`, `<`, `<=`, `>`, `>=`, `in`, `not in` of a column with a
//!   literal, `null`, `present`, or another column of the entity.
//!
//! Out (refused): N:M keys and junctions, several keys between two entities, a key from an
//! entity to itself, `@soft_delete`; `@unique`; a `@pk` checked as a unique set; `drives`;
//! `links`/`relinks`/`unlinks`; a copy from another row, or with `.when` or `.role`; direct
//! writes beside those of an API, a key between
//! rows that two steps of a run write, and a condition applied to an API; `triggers`; published entities;
//! `@derived`; `now` and the clock; multi-entity rules; `.along` on a rule or a quantifier,
//! and on a `holds` body beside a quantifier, or with an entity read on a witness that is
//! also a parent row the step reads; `.role`; a quantifier over the parent of a row the step
//! creates, or whose rows a key joins to another row the step binds; an `after` read that two guards' paths reach along different rows (the
//! build's error `AmbiguousAfterRead`);
//! a transaction group of entities no one key joins, a read of a row another step of the
//! run writes, and a use case that deletes a child beside any write of its parent or creates
//! one beside its parent's delete; two guards that read one row the step does not write, and a
//! guard read that several keys join to the step's rows or that a key joins to a parent row
//! the step reads; `sets`, `chooses` or a copy on a deleted row, and an addition or
//! `transitions` on a created or deleted row; and temporal
//! properties, which this interpreter does not evaluate (they read no state the subset leaves
//! out, so a model that has them is still compared on its state graph and rules, and the
//! columns they mention are named as D2 names them; a property that compares with `now` adds
//! the clock, and the harness skips the model).
//!
//! Readings it shares with the builder, so a fault there is not one this interpreter sees:
//! which Int-typed columns are numbers (`numbers` restates `build/naming.rs`'s rule from the
//! model), the rule names (`Forbidden_<E>_<i>` with `i` the rule's index among all
//! `forbidden` rules, `MinCard_<Child>_<role>` with the role or the parent id, and so on), the
//! key facts `analysis::fk` writes (`SemanticModel::foreign_keys`), and the parser and
//! `build_model`, which both sides read.

mod deep;

#[cfg(test)]
pub(crate) use deep::deep_cond;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::model::{
    CheckExpr, CmpOpModel, CmpRhs, ColumnType, ComparisonProp, ConditionKey, CrossCmpRhs,
    CrossConstraintScope, CrossEntityCondition, EffectValue, EntityCondition, EntityKey, Max, Min,
    NodeRef, Number, RelKind, RuleRef, SemanticModel, SetValue, TemporalExpr, TemporalFormula,
    TemporalRhs, UseCaseKey,
};
use crate::tx::{UcWrite, WriteKind};

/// One value of a column.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Val {
    Null,
    /// The value of a nullable column of a type the lifecycle reads only as null or not.
    Present,
    Bool(bool),
    Enum(String),
    Int(i64),
}

impl std::fmt::Display for Val {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Val::Null => write!(f, "null"),
            Val::Present => write!(f, "present"),
            Val::Bool(b) => write!(f, "{b}"),
            Val::Enum(s) => write!(f, "{s}"),
            Val::Int(n) => write!(f, "{n}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Ex {
    Absent,
    Present,
    Deleted,
}

/// One slot of an entity.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Row {
    pub ex: Ex,
    /// Per column of the entity, in declaration order.
    pub vals: Vec<Val>,
    /// Per key of the entity (`Ent::keys`): the parent slot it names, `None` when unlinked.
    pub owners: Vec<Option<usize>>,
    /// Per split use case (`RefModel::splits`), the row's run mark (D10): the last finished
    /// step of a pending run, `0` for none. An entity no step before the last writes keeps 0.
    pub runs: Vec<u8>,
}

/// Per entity of `RefModel::ents`, per slot.
pub type RState = Vec<Vec<Row>>;

#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Enum(Vec<String>),
    Bool,
    Int,
    /// null or present: a `@null` column of a type with no other lifecycle value.
    Opaque,
    /// A column typed by a `variation` that some construct names (D2): the variation's values;
    /// `Col::variation_vals` adds null under `@null`.
    Variation(Vec<String>),
    /// No variable: a String column without `@null`, a non-null Int-typed column nothing reads
    /// as a number, or a key column. Reading it is out of the subset.
    Unread,
}

#[derive(Clone, Debug)]
pub struct Col {
    pub name: String,
    pub ty: Ty,
    pub nullable: bool,
    pub base: Val,
    /// The integers of `numbers` in the column's `@range`: the ones a step leaves it with.
    /// `None` without a range, and for one with no such integer, which the run leaves out.
    pub range: Option<Vec<i64>>,
    /// The integers of an Int-typed column (D2): `0..=int_max` and the constants of the model there.
    pub numbers: Vec<i64>,
}

impl Col {
    /// Whether a step may leave the column with `v`: a null is in every range.
    fn takes(&self, v: &Val) -> bool {
        match (&self.range, v) {
            (Some(range), Val::Int(n)) => range.contains(n),
            _ => true,
        }
    }

    /// The values of a variation column, null first under `@null` (D2); `None` for any other.
    fn variation_vals(&self) -> Option<Vec<Val>> {
        let Ty::Variation(vs) = &self.ty else {
            return None;
        };
        let null = self.nullable.then_some(Val::Null);
        Some((null.into_iter().chain(vs.iter().cloned().map(Val::Enum))).collect())
    }
}

/// How the owner of a pre-existing child slot starts (D4, clause 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    /// At its base value.
    Base,
    /// Any parent slot, and `None` under `.optional()`.
    Any,
    /// Slot `i` under parent slot `i`.
    Identity,
}

/// One key of a child entity: its owner (D2).
#[derive(Clone, Debug)]
pub struct Key {
    /// The model's key, `SemanticModel::foreign_keys` index; it names the system's owner.
    pub fk: usize,
    pub parent: usize,
    pub optional: bool,
    start: Start,
    /// A delete of the parent waits until no present child names it (D9): `.on_delete` unset,
    /// `restrict` or `no_action`.
    restricts: bool,
}

impl Key {
    /// D3: unlinked under `.optional()`, else parent slot 0.
    pub fn base(&self) -> Option<usize> {
        match self.optional {
            true => None,
            false => Some(0),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Ent {
    pub name: String,
    pub cols: Vec<Col>,
    pub slots: usize,
    pub pre_existing: bool,
    /// The keys whose child this entity is.
    pub keys: Vec<Key>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug)]
enum Rhs {
    Lit(Val),
    /// `in` (`true`) or `not in` (`false`) these values.
    Set(bool, Vec<Val>),
    Col(usize),
}

/// A comparison on one row.
#[derive(Clone, Debug)]
struct Atom {
    col: usize,
    op: Op,
    rhs: Rhs,
}

#[derive(Clone, Debug)]
enum Expr {
    Atom(Atom),
    Not(Box<Expr>),
    And(Vec<Expr>),
    Or(Vec<Expr>),
}

/// How a quantifier compares its count of matching linked rows (D5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Count {
    /// `.has`: at least one.
    Has,
    /// `.none`: none.
    None,
    AtMost(usize),
    AtLeast(usize),
    Exactly(usize),
}

/// How a quantifier's rows link to the row it hangs off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Linked {
    /// The counted entity's key `k` names the row.
    Down(usize),
    /// The row's key `k` names the counted row.
    Up(usize),
    /// No key joins the two: every present row.
    Every,
}

/// `.has/.none/.at_most/.at_least/.exactly(R.c ..)`: the present rows of `ent` linked to a row
/// that match `body`, counted (D5).
#[derive(Clone, Debug)]
struct Quant {
    count: Count,
    ent: usize,
    linked: Linked,
    body: Expr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Create,
    Update,
    Delete,
}

/// Which row a guard's atoms on one entity read (D6, "Conditions as guards").
#[derive(Clone, Debug, PartialEq)]
enum At {
    /// The step's row `Act::params[i]`: on the post-state when created, else the pre-state.
    Param(usize),
    /// The parent row `Act::parents[j]` the step binds.
    Parent(usize),
    /// Some present row of `ent` whose key `key` names the slot of `Act::params[param]`.
    Child {
        ent: usize,
        key: usize,
        param: usize,
    },
    /// Some present row of `ent`, which no key joins to the step's rows.
    Free(usize),
    /// The `.along(..)` path `Act::paths[i]`, whose nodes carry the atoms.
    Along(usize),
}

/// A row an `.along(..)` path or an `after` reads that the step binds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Bind {
    /// The step's row `Act::params[i]`.
    Param(usize),
    /// The parent row `Act::parents[j]`.
    Parent(usize),
    /// The row of `RunStep::earlier[i]` an earlier step of the run wrote (D10 `Earlier`).
    Earlier(usize),
}

/// A row of a path read: one the step binds, or a witness, some present row of the entity.
#[derive(Clone, Copy, Debug, PartialEq)]
enum PathRow {
    Bound(Bind),
    Witness(usize),
}

/// How a node's row joins the row of the node it hangs off.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hop {
    /// That row's key `k` names this row.
    Up(usize),
    /// This row's key `k` names that row.
    Down(usize),
}

/// One row of a path read (D6 `.along`, D17): the row, the atoms on it, and the node it hangs
/// off, earlier in the list, with the key between them. Every witness is chosen at once: the
/// nodes hold when some present row for each witness links as `link` says and meets `body`.
#[derive(Clone, Debug)]
struct Node {
    row: PathRow,
    body: Expr,
    link: Option<(usize, Hop)>,
}

/// A `holds` body with `.along(..)` (language reference, "Conditions"), before the step binds
/// its rows: the path's entities, per entity after the first the index of the one it joins
/// from (the one before it, or for a braced entity of `.along(A, B, {C, D})` the one before
/// the brace, so that the entities before the brace are one row for every branch), and the
/// atoms per entity.
struct AlongBody {
    path: Vec<usize>,
    from: Vec<usize>,
    atoms: Vec<(usize, Expr)>,
}

impl AlongBody {
    /// The path entities from the one at `a` to the one at `b`, both included: up the tree
    /// `from` gives to their lowest common entity, then down.
    fn route(&self, a: usize, b: usize) -> Vec<usize> {
        let up = |mut i: usize| {
            let mut chain = vec![i];
            while i > 0 {
                i = self.from[i - 1];
                chain.push(i);
            }
            chain
        };
        let (mut x, mut y) = (up(a), up(b));
        while x.len() > 1 && y.len() > 1 && x[x.len() - 2] == y[y.len() - 2] {
            x.pop();
            y.pop();
        }
        y.pop();
        (x.into_iter().chain(y.into_iter().rev()))
            .map(|i| self.path[i])
            .collect()
    }
}

/// The atoms of a guard on one entity, the row they read, and the quantifiers that hang off
/// that row, read on the pre-state.
#[derive(Clone, Debug)]
struct Read {
    at: At,
    body: Expr,
    quants: Vec<Quant>,
}

/// A conjunction of reads.
type Guard = Vec<Read>;

/// One value a written column may take, under the guard of its line.
#[derive(Clone, Debug)]
struct Choice {
    val: Val,
    /// Present for a `.when` line or arm.
    guard: Option<Guard>,
    /// For an arm: the value the column must hold before the step.
    from: Option<Val>,
    /// A copy (`sets(UC, E.c == F.d)`): `val` is not read; the column takes column `col` of
    /// the row `at` (a row the step writes, after the step when it creates it and before
    /// otherwise, or the parent `Act::parents[j]` before the step), and the step has no
    /// successor when that value is outside the column's domain (D8).
    copy: Option<(At, usize)>,
    /// A copy that is an amount (`sets(UC, E.c == E.c - F.d)`): the column takes the value of the
    /// base plus `times` times what the copy reads, and the step has no successor when the sum is
    /// outside the numbers of the column (D8).
    sum: Option<Added>,
}

/// The rest of a `Choice` that adds an amount to a column.
#[derive(Clone, Debug)]
struct Added {
    /// Where the sum starts, read as the amount is; the column's own value before the step
    /// without one.
    base: Option<(At, usize)>,
    times: i64,
}

/// A row the step writes.
#[derive(Clone, Debug)]
struct Param {
    ent: usize,
    kind: Kind,
    /// D10: the row an earlier step of the run wrote, which the use case's lines changed then.
    again: bool,
}

/// A parent row the step only reads, on key `key` of `Act::params[param]` (D7 `Parent`).
#[derive(Clone, Debug, PartialEq)]
struct ParentParam {
    param: usize,
    key: usize,
}

/// The key between the step's two rows: `child`'s key `key` names `parent`.
#[derive(Clone, Copy, Debug)]
struct Link {
    child: usize,
    key: usize,
    parent: usize,
}

#[derive(Clone, Debug)]
struct Act {
    name: String,
    params: Vec<Param>,
    parents: Vec<ParentParam>,
    link: Option<Link>,
    guard: Guard,
    /// Per written column of a param, the values it may take.
    writes: Vec<(usize, usize, Vec<Choice>)>,
    /// For a step of a split use case (D10): which, and its place in the run.
    run: Option<RunStep>,
    /// The `.along(..)` paths of its guards (`At::Along`).
    paths: Vec<Vec<Node>>,
    /// The parents (`Act::parents`) the step binds as a parameter (D7 `Parent`): a created
    /// row's, and a copy's source. Another parent is a guard's read, which the build reads as
    /// a witness the key links.
    binds: Vec<usize>,
}

/// Step `step` (0-based) of split use case `split` (`RefModel::splits`).
#[derive(Clone, Debug)]
struct RunStep {
    split: usize,
    step: usize,
    last: bool,
    /// The entity of each row earlier steps wrote that this one does not write again: the step
    /// binds a row of it whose mark is `step` (`Earlier`, present or not).
    earlier: Vec<usize>,
}

#[derive(Clone, Debug)]
enum Body {
    /// Holds on every present row of the entity.
    Row(usize, Expr),
    /// Every present parent slot has a present child on the key (`child`, `key`).
    MinCard(usize, usize),
    /// No present parent slot has more than `most` present children on the key.
    MaxCard(usize, usize, usize),
    /// No two present children name one parent slot.
    Unique(usize, usize),
    /// Every present child names a present parent, or none under `.optional()`.
    Dangling(usize, usize),
    /// On every present row of the entity where the guard holds, the quantifier holds.
    Quant(usize, Expr, Quant),
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub name: String,
    body: Body,
}

/// `after(UC).assert(ψ)` (D17): `ψ` holds after every step of the use case's last action that
/// changes the state, read on the post-state.
#[derive(Clone, Debug)]
pub struct After {
    /// `AfterAssert_<UC>_<i>`.
    pub name: String,
    /// The last action of the use case, by index in `RefModel::acts`.
    act: usize,
    /// The rows the step binds that `ψ` reads, and the rows a guard's `.along` path joins to
    /// them, each with its atoms: every witness chosen at once.
    nodes: Vec<Node>,
    /// The entities read on every present row, with their atoms: universally bound, outside
    /// the witnesses.
    every: Vec<(usize, Expr)>,
}

/// The rows one step binds: its rows' slots (`Act::params`), its parents' (`Act::parents`),
/// and per entity an earlier step of the run wrote (`RunStep::earlier`), the row it binds.
#[derive(Clone, Debug, Default)]
struct Binding {
    params: Vec<usize>,
    parents: Vec<usize>,
    earlier: Vec<usize>,
}

/// The subset of a model at one bound.
#[derive(Clone, Debug)]
pub struct RefModel {
    pub ents: Vec<Ent>,
    acts: Vec<Act>,
    pub rules: Vec<Rule>,
    /// The use cases split into several transaction groups (D10), by id: a row's
    /// `Row::runs` follow this order.
    pub splits: Vec<String>,
    pub afters: Vec<After>,
}

/// The explored graph. A state's id is its index in `states`.
pub struct Explored {
    /// Every reachable state, each once.
    pub states: Vec<RState>,
    /// The ids of the initial states.
    pub initial: Vec<usize>,
    /// The use cases the edges name, by id.
    pub acts: Vec<String>,
    /// `(from, use case, to)`, by id.
    pub edges: BTreeSet<(usize, usize, usize)>,
    /// The rules some reachable state breaks, and the `after` assertions some step breaks.
    pub violated: BTreeSet<String>,
}

type Why = String;

fn out<T>(why: impl Into<String>) -> Result<T, Why> {
    Err(why.into())
}

/// Every pick of one member from each list, the first list varying slowest.
fn product(lists: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut acc: Vec<Vec<usize>> = vec![Vec::new()];
    for list in lists {
        acc = (acc.iter())
            .flat_map(|pre| {
                list.iter().map(move |x| {
                    let mut v = pre.clone();
                    v.push(*x);
                    v
                })
            })
            .collect();
    }
    acc
}

impl RefModel {
    /// The subset of `model` with `slots(entity id)` slots per entity and Int values
    /// `0..=int_max`; `Err` names the first construct outside the subset.
    pub fn read(
        model: &SemanticModel,
        slots: impl Fn(&str) -> usize,
        int_max: i64,
    ) -> Result<RefModel, Why> {
        Reader {
            model,
            int_max,
            ent_of: HashMap::new(),
            numeric: HashSet::new(),
            constants: HashMap::new(),
            named: Default::default(),
        }
        .read(slots)
    }

    /// The rows of entity `e` that a cone leaving `e` out reads: present for a pre-existing
    /// entity, else absent, every column and owner at its base value (D3).
    pub fn left_out_rows(&self, e: usize) -> Vec<Row> {
        let e = &self.ents[e];
        let ex = if e.pre_existing {
            Ex::Present
        } else {
            Ex::Absent
        };
        let row = Row {
            ex,
            vals: e.cols.iter().map(|c| c.base.clone()).collect(),
            owners: e.keys.iter().map(Key::base).collect(),
            runs: vec![0; self.splits.len()],
        };
        vec![row; e.slots]
    }

    /// The owners slot `i` of entity `e` may start with on key `k` (D4, clause 3).
    fn starts(&self, e: usize, k: usize, i: usize) -> Vec<Option<usize>> {
        let (ent, key) = (&self.ents[e], &self.ents[e].keys[k]);
        match (ent.pre_existing, key.start) {
            (false, _) | (true, Start::Base) => vec![key.base()],
            (true, Start::Identity) => vec![Some(i)],
            (true, Start::Any) => {
                let none = key.optional.then_some(None);
                let slots = self.ents[key.parent].slots;
                none.into_iter().chain((0..slots).map(Some)).collect()
            }
        }
    }

    /// The values a slot of entity `e` may start with in column `c` (D4, clause 2): any value
    /// of a variation column on a pre-existing slot, else the base value.
    fn start_vals(&self, e: usize, c: usize) -> Vec<Val> {
        let (ent, col) = (&self.ents[e], &self.ents[e].cols[c]);
        match (col.variation_vals(), ent.pre_existing) {
            (Some(vals), true) => vals,
            _ => vec![col.base.clone()],
        }
    }

    /// How many initial states there are, saturating: the product of the owners each slot
    /// may start with, computed without listing the states.
    pub fn initial_count(&self) -> usize {
        let mut n: usize = 1;
        for (e, ent) in self.ents.iter().enumerate() {
            for k in 0..ent.keys.len() {
                for i in 0..ent.slots {
                    n = n.saturating_mul(self.starts(e, k, i).len());
                }
            }
            for c in 0..ent.cols.len() {
                for _ in 0..ent.slots {
                    n = n.saturating_mul(self.start_vals(e, c).len());
                }
            }
        }
        n
    }

    /// Whether `s` is an initial state as a system that holds owner `k` of entity `e` only
    /// where `held(e, k)` sees it: every row as D4 starts it, each held owner one its slot may
    /// start with and every other owner at its base value. Decides membership without
    /// listing the states.
    pub fn admits_initial(&self, s: &RState, held: impl Fn(usize, usize) -> bool) -> bool {
        (self.ents.iter().enumerate()).all(|(e, ent)| {
            let rows = self.left_out_rows(e);
            (rows.iter().zip(&s[e]).enumerate()).all(|(i, (base, row))| {
                row.ex == base.ex
                    && row.runs == base.runs
                    && (row.vals.iter().enumerate()).all(|(c, v)| self.start_vals(e, c).contains(v))
                    && (0..ent.keys.len()).all(|k| match held(e, k) {
                        true => self.starts(e, k, i).contains(&row.owners[k]),
                        false => row.owners[k] == base.owners[k],
                    })
            })
        })
    }

    /// The initial states (D4): every component at its base value, every slot of a
    /// pre-existing entity present, and each owner of a pre-existing child by its start, the
    /// choices independent per slot. There are `initial_count` of them.
    pub fn initial_states(&self) -> BTreeSet<RState> {
        let mut states: Vec<RState> = vec![Vec::new()];
        for (e, ent) in self.ents.iter().enumerate() {
            let rows = self.left_out_rows(e);
            // Per slot, per key: the owners it may start with.
            let mut picks: Vec<Vec<Row>> = Vec::new();
            for (i, row) in rows.into_iter().enumerate() {
                let mut options = vec![row];
                for c in 0..ent.cols.len() {
                    let vals = self.start_vals(e, c);
                    options = (options.iter())
                        .flat_map(|r| {
                            vals.iter().map(move |v| {
                                let mut r = r.clone();
                                r.vals[c] = v.clone();
                                r
                            })
                        })
                        .collect();
                }
                for k in 0..ent.keys.len() {
                    let starts = self.starts(e, k, i);
                    options = (options.iter())
                        .flat_map(|r| {
                            starts.iter().map(move |o| {
                                let mut r = r.clone();
                                r.owners[k] = *o;
                                r
                            })
                        })
                        .collect();
                }
                picks.push(options);
            }
            let mut next = Vec::new();
            for s in &states {
                let mut partial: Vec<Vec<Row>> = vec![Vec::new()];
                for options in &picks {
                    partial = (partial.iter())
                        .flat_map(|p| {
                            options.iter().map(move |r| {
                                let mut p = p.clone();
                                p.push(r.clone());
                                p
                            })
                        })
                        .collect();
                }
                for rows in partial {
                    let mut s = s.clone();
                    s.push(rows);
                    next.push(s);
                }
            }
            states = next;
        }
        states.into_iter().collect()
    }

    /// Every step from `s`: the use case, and the state it leads to, by action then binding.
    pub fn steps(&self, s: &RState) -> Vec<(String, RState)> {
        (self.acts.iter())
            .flat_map(|act| {
                (self.successors(act, s).into_iter()).map(move |t| (act.name.clone(), t))
            })
            .collect()
    }

    /// Every state one step of use case `name` leads to from `s`; `None` when no use case of
    /// the subset has that name.
    pub fn steps_of(&self, name: &str, s: &RState) -> Option<Vec<RState>> {
        let act = self.acts.iter().find(|a| a.name == name)?;
        Some(self.successors(act, s))
    }

    /// Whether `s` breaks rule `name`; `None` when no rule has that name.
    pub fn breaks(&self, name: &str, s: &RState) -> Option<bool> {
        let r = self.rules.iter().find(|r| r.name == name)?;
        Some(self.broken(&r.body, s))
    }

    fn broken(&self, body: &Body, s: &RState) -> bool {
        let present = |row: &&Row| row.ex == Ex::Present;
        // Per present parent slot of the key, its present children.
        let children = |c: usize, k: usize| -> Vec<usize> {
            let p = self.ents[c].keys[k].parent;
            (0..self.ents[p].slots)
                .filter(|&j| s[p][j].ex == Ex::Present)
                .map(|j| {
                    (s[c].iter().filter(present))
                        .filter(|row| row.owners[k] == Some(j))
                        .count()
                })
                .collect()
        };
        match body {
            Body::Row(e, x) => s[*e].iter().filter(present).any(|row| !holds(x, row)),
            Body::MinCard(c, k) => children(*c, *k).contains(&0),
            Body::MaxCard(c, k, most) => children(*c, *k).iter().any(|n| n > most),
            Body::Unique(c, k) => {
                let named: Vec<usize> = (s[*c].iter().filter(present))
                    .filter_map(|row| row.owners[*k])
                    .collect();
                let distinct: BTreeSet<usize> = named.iter().copied().collect();
                distinct.len() != named.len()
            }
            Body::Dangling(c, k) => {
                let key = &self.ents[*c].keys[*k];
                s[*c]
                    .iter()
                    .filter(present)
                    .any(|row| match row.owners[*k] {
                        Some(j) => s[key.parent][j].ex != Ex::Present,
                        None => !key.optional,
                    })
            }
            Body::Quant(e, guard, q) => (s[*e].iter().enumerate()).any(|(j, row)| {
                row.ex == Ex::Present && holds(guard, row) && !quant_holds(q, s, row, j)
            }),
        }
    }

    /// Explores every reachable state; `None` past `cap` states.
    pub fn explore(&self, cap: usize) -> Option<Explored> {
        if self.initial_count() > cap {
            return None;
        }
        let mut ids: HashMap<RState, usize> = HashMap::new();
        let mut states: Vec<RState> = Vec::new();
        for s in self.initial_states() {
            ids.insert(s.clone(), states.len());
            states.push(s);
        }
        if states.len() > cap {
            return None;
        }
        let initial = (0..states.len()).collect();
        let mut edges = BTreeSet::new();
        let mut broken_afters = BTreeSet::new();
        let mut at = 0;
        while at < states.len() {
            let s = states[at].clone();
            for (a, act) in self.acts.iter().enumerate() {
                for (b, t) in self.moves(act, &s) {
                    // D17: a step that changes nothing is not checked.
                    for after in self.afters.iter().filter(|x| x.act == a && t != s) {
                        if !self.after_holds(after, act, &b, &t) {
                            broken_afters.insert(after.name.clone());
                        }
                    }
                    let to = match ids.get(&t) {
                        Some(&id) => id,
                        None => {
                            if states.len() == cap {
                                return None;
                            }
                            ids.insert(t.clone(), states.len());
                            states.push(t);
                            states.len() - 1
                        }
                    };
                    edges.insert((at, a, to));
                }
            }
            at += 1;
        }
        let violated = (self.rules.iter())
            .filter(|r| states.iter().any(|s| self.broken(&r.body, s)))
            .map(|r| r.name.clone())
            .chain(broken_afters)
            .collect();
        Some(Explored {
            states,
            initial,
            acts: self.acts.iter().map(|a| a.name.clone()).collect(),
            edges,
            violated,
        })
    }

    /// Every state one step of `act` leads to from `s`: one per binding of its rows (D7) and
    /// per choice (D8).
    fn successors(&self, act: &Act, s: &RState) -> Vec<RState> {
        self.moves(act, s).into_iter().map(|(_, t)| t).collect()
    }

    /// `successors`, each with the rows the step binds.
    fn moves(&self, act: &Act, s: &RState) -> Vec<(Binding, RState)> {
        let slots: Vec<Vec<usize>> = (act.params.iter())
            .map(|p| {
                let rows = &s[p.ent];
                match p.kind {
                    // The lowest absent slot (D7): a deleted slot is never reused.
                    Kind::Create => (rows.iter().position(|r| r.ex == Ex::Absent))
                        .into_iter()
                        .collect(),
                    // D10: a step binds a row it does not create only in no run, or, when an
                    // earlier step of its run wrote one, that row.
                    Kind::Update | Kind::Delete => (0..rows.len())
                        .filter(|&k| rows[k].ex == Ex::Present)
                        .filter(|&k| {
                            act.run.as_ref().is_none_or(|r| {
                                let at = if p.again { r.step } else { 0 };
                                usize::from(rows[k].runs[r.split]) == at
                            })
                        })
                        .collect(),
                }
            })
            .collect();
        // D10: per entity an earlier step wrote, the rows that step left: mark `step`.
        let earlier: Vec<Vec<usize>> = (act.run.iter())
            .flat_map(|r| {
                r.earlier.iter().map(move |&x| {
                    (0..s[x].len())
                        .filter(|&j| usize::from(s[x][j].runs[r.split]) == r.step)
                        .collect()
                })
            })
            .collect();
        let mut out = Vec::new();
        for bound in product(&slots) {
            // A created child's parent is any present slot; an existing child's is its owner,
            // which must be present.
            let parents: Vec<Vec<usize>> = (act.parents.iter())
                .map(|pp| {
                    let p = &act.params[pp.param];
                    let key = &self.ents[p.ent].keys[pp.key];
                    let present = |q: &usize| s[key.parent][*q].ex == Ex::Present;
                    match p.kind {
                        Kind::Create => (0..self.ents[key.parent].slots).filter(present).collect(),
                        Kind::Update | Kind::Delete => (s[p.ent][bound[pp.param]].owners[pp.key])
                            .filter(present)
                            .into_iter()
                            .collect(),
                    }
                })
                .collect();
            let mut posts = Vec::new();
            for read in product(&parents) {
                let mut these = Vec::new();
                self.bound_successors(act, s, &bound, &read, &mut these);
                posts.extend(these.into_iter().map(|t| (read.clone(), t)));
            }
            let Some(r) = &act.run else {
                out.extend(posts.into_iter().map(|(parents, t)| {
                    let params = bound.clone();
                    let b = Binding {
                        params,
                        parents,
                        earlier: Vec::new(),
                    };
                    (b, t)
                }));
                continue;
            };
            // Every row the step binds takes the next mark, or none after the last step.
            let next = if r.last {
                0
            } else {
                u8::try_from(r.step + 1).expect("few steps")
            };
            for (parents, mut t) in posts {
                for (p, &k) in act.params.iter().zip(&bound) {
                    t[p.ent][k].runs[r.split] = next;
                }
                for pick in product(&earlier) {
                    // Two rows of one entity the run wrote are two rows.
                    let rows: Vec<(usize, usize)> = (act.params.iter().zip(&bound))
                        .filter(|(p, _)| p.again)
                        .map(|(p, &k)| (p.ent, k))
                        .chain(r.earlier.iter().copied().zip(pick.iter().copied()))
                        .collect();
                    if (rows.iter().enumerate()).any(|(i, x)| rows[..i].contains(x)) {
                        continue;
                    }
                    let mut t = t.clone();
                    for (&x, &j) in r.earlier.iter().zip(&pick) {
                        t[x][j].runs[r.split] = next;
                    }
                    let b = Binding {
                        params: bound.clone(),
                        parents: parents.clone(),
                        earlier: pick,
                    };
                    out.push((b, t));
                }
            }
        }
        out
    }

    /// The successors of `act` from `s` with its rows at slots `bound` and its parent rows at
    /// `read`.
    fn bound_successors(
        &self,
        act: &Act,
        s: &RState,
        bound: &[usize],
        read: &[usize],
        out: &mut Vec<RState>,
    ) {
        let pre: Vec<&Row> = (act.params.iter().zip(bound))
            .map(|(p, &k)| &s[p.ent][k])
            .collect();
        if let Some(l) = act.link {
            let owner = pre[l.child].owners[l.key];
            let key = &self.ents[act.params[l.child].ent].keys[l.key];
            match (act.params[l.child].kind, act.params[l.parent].kind) {
                (Kind::Create, _) => {}
                // An existing child moves to a created parent; under `.optional()` only an
                // unlinked one (D8).
                (_, Kind::Create) => {
                    if key.optional && owner.is_some() {
                        return;
                    }
                }
                // An existing child must belong to the parent the step also writes.
                _ => {
                    if owner != Some(bound[l.parent]) {
                        return;
                    }
                }
            }
        }
        // D9: no present child names a deleted slot on a key that restricts the delete, apart
        // from a child the same step deletes.
        for (i, p) in act.params.iter().enumerate() {
            if p.kind != Kind::Delete {
                continue;
            }
            for (x, xe) in self.ents.iter().enumerate() {
                for (k, key) in xe.keys.iter().enumerate() {
                    if key.parent != p.ent || !self.restricts(x, k) {
                        continue;
                    }
                    let deleted_here = |j: usize| {
                        (act.params.iter().zip(bound))
                            .any(|(q, &b)| q.ent == x && q.kind == Kind::Delete && b == j)
                    };
                    let named = (s[x].iter().enumerate()).any(|(j, row)| {
                        row.ex == Ex::Present && row.owners[k] == Some(bound[i]) && !deleted_here(j)
                    });
                    if named {
                        return;
                    }
                }
            }
        }
        let start: Vec<Row> = (act.params.iter().zip(&pre))
            .map(|(p, pre)| {
                let ent = &self.ents[p.ent];
                let base = || ent.cols.iter().map(|c| c.base.clone()).collect();
                match p.kind {
                    Kind::Create => Row {
                        ex: Ex::Present,
                        vals: base(),
                        owners: ent.keys.iter().map(Key::base).collect(),
                        runs: vec![0; self.splits.len()],
                    },
                    // A deleted row keeps its keys (language reference, "Deleting a parent").
                    Kind::Delete => Row {
                        ex: Ex::Deleted,
                        vals: base(),
                        owners: pre.owners.clone(),
                        runs: pre.runs.clone(),
                    },
                    Kind::Update => (*pre).clone(),
                }
            })
            .collect();
        let mut start = start;
        for (pp, q) in act.parents.iter().zip(read) {
            if act.params[pp.param].kind == Kind::Create {
                start[pp.param].owners[pp.key] = Some(*q);
            }
        }
        if let Some(l) = act.link {
            let kinds = (act.params[l.child].kind, act.params[l.parent].kind);
            if kinds.0 == Kind::Create || kinds.1 == Kind::Create {
                start[l.child].owners[l.key] = Some(bound[l.parent]);
            }
        }
        // Each written column's choices, each the product of the others'.
        let mut posts: Vec<(Vec<Row>, Vec<&Choice>)> = vec![(start, Vec::new())];
        for (param, col, options) in &act.writes {
            let mut next = Vec::new();
            for (rows, taken) in &posts {
                for o in options {
                    if (o.from.as_ref()).is_some_and(|f| *f != pre[*param].vals[*col]) {
                        continue;
                    }
                    let mut rows = rows.clone();
                    rows[*param].vals[*col] = o.val.clone();
                    let mut taken = taken.clone();
                    taken.push(o);
                    next.push((rows, taken));
                }
            }
            posts = next;
        }
        // D8: a created row forks over the values of each variation column no line writes.
        for (i, p) in act.params.iter().enumerate() {
            if p.kind != Kind::Create {
                continue;
            }
            for (c, col) in self.ents[p.ent].cols.iter().enumerate() {
                let Some(vals) = col.variation_vals() else {
                    continue;
                };
                if act.writes.iter().any(|(q, wc, _)| *q == i && *wc == c) {
                    continue;
                }
                posts = (posts.into_iter())
                    .flat_map(|(rows, taken)| {
                        (vals.iter().cloned())
                            .map(|v| {
                                let mut rows = rows.clone();
                                rows[i].vals[c] = v;
                                (rows, taken.clone())
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect();
            }
        }
        // D8: a copy reads its source after the step for a created row and before it otherwise;
        // a value outside the column's domain leaves no successor.
        let posts: Vec<(Vec<Row>, Vec<&Choice>)> = (posts.into_iter())
            .filter_map(|(mut rows, taken)| {
                for ((i, c, _), o) in act.writes.iter().zip(&taken) {
                    let Some((at, sc)) = &o.copy else { continue };
                    let source = |at: &At, sc: usize| match at {
                        At::Param(q) => match act.params[*q].kind {
                            Kind::Create => rows[*q].vals[sc].clone(),
                            _ => pre[*q].vals[sc].clone(),
                        },
                        At::Parent(j) => {
                            let pp = &act.parents[*j];
                            let p = self.ents[act.params[pp.param].ent].keys[pp.key].parent;
                            s[p][read[*j]].vals[sc].clone()
                        }
                        _ => unreachable!("the reader binds a copy's source"),
                    };
                    let v = source(at, *sc);
                    let v = match &o.sum {
                        None => v,
                        Some(Added { base, times }) => {
                            let before = match base {
                                Some((at, bc)) => source(at, *bc),
                                None => pre[*i].vals[*c].clone(),
                            };
                            let (Val::Int(before), Val::Int(n)) = (before, &v) else {
                                unreachable!("the reader takes Int columns only");
                            };
                            let sum = before + times * n;
                            if !self.ents[act.params[*i].ent].cols[*c]
                                .numbers
                                .contains(&sum)
                            {
                                return None;
                            }
                            Val::Int(sum)
                        }
                    };
                    let col = &self.ents[act.params[*i].ent].cols[*c];
                    if (v == Val::Null && !col.nullable) || !col.takes(&v) {
                        return None;
                    }
                    rows[*i].vals[*c] = v;
                }
                Some((rows, taken))
            })
            .collect();
        for (post, taken) in posts {
            let ctx = Ctx {
                act,
                s,
                bound,
                read,
                pre: &pre,
                post: &post,
            };
            let mut guards =
                std::iter::once(&act.guard).chain(taken.iter().filter_map(|o| o.guard.as_ref()));
            if guards.all(|g| self.guard_holds(g, &ctx)) {
                let mut t = s.clone();
                for ((p, &k), row) in act.params.iter().zip(bound).zip(post) {
                    t[p.ent][k] = row;
                }
                out.push(t);
            }
        }
    }

    /// Whether a delete of a parent on key `k` of entity `x` waits for its children (D9).
    fn restricts(&self, x: usize, k: usize) -> bool {
        self.ents[x].keys[k].restricts
    }

    fn guard_holds(&self, g: &Guard, c: &Ctx) -> bool {
        // The atoms on a row, and the quantifiers hanging off it on the pre-state: a row the
        // step creates is not among the counted rows, and one it updates is read as it was.
        let on = |r: &Read, row: &Row, pre: &Row, slot: usize| {
            holds(&r.body, row) && r.quants.iter().all(|q| quant_holds(q, c.s, pre, slot))
        };
        g.iter().all(|r| match &r.at {
            At::Param(i) => {
                let row = match c.act.params[*i].kind {
                    Kind::Create => &c.post[*i],
                    Kind::Update | Kind::Delete => c.pre[*i],
                };
                on(r, row, c.pre[*i], c.bound[*i])
            }
            At::Parent(j) => {
                let pp = &c.act.parents[*j];
                let parent = self.ents[c.act.params[pp.param].ent].keys[pp.key].parent;
                let row = &c.s[parent][c.read[*j]];
                on(r, row, row, c.read[*j])
            }
            At::Child { ent, key, param } => (c.s[*ent].iter().enumerate()).any(|(j, row)| {
                row.ex == Ex::Present
                    && row.owners[*key] == Some(c.bound[*param])
                    && on(r, row, row, j)
            }),
            At::Free(e) => (c.s[*e].iter().enumerate())
                .any(|(j, row)| row.ex == Ex::Present && on(r, row, row, j)),
            // A row the step binds as an atom on it reads it; a witness in the pre-state.
            At::Along(p) => {
                let bound = |b: Bind| -> (usize, &Row) {
                    match b {
                        Bind::Param(i) => match c.act.params[i].kind {
                            Kind::Create => (c.bound[i], &c.post[i]),
                            Kind::Update | Kind::Delete => (c.bound[i], c.pre[i]),
                        },
                        Bind::Parent(j) => {
                            let pp = &c.act.parents[j];
                            let parent = self.ents[c.act.params[pp.param].ent].keys[pp.key].parent;
                            (c.read[j], &c.s[parent][c.read[j]])
                        }
                        Bind::Earlier(_) => unreachable!("a guard reads no earlier row"),
                    }
                };
                nodes_hold(&c.act.paths[*p], c.s, &bound)
            }
        })
    }

    /// Whether `after` holds after a step of `act` that binds `b` and leads to `t` (D17): on
    /// the rows the step binds, read in `t`, with some witness for each row a guard's path
    /// joins to them, present and linked in `t`; and on every present row of each other
    /// entity it reads. Those are bound outside the witnesses, so the assert holds vacuously
    /// when one of them has no present row.
    fn after_holds(&self, after: &After, act: &Act, b: &Binding, t: &RState) -> bool {
        let present = |e: usize| t[e].iter().filter(|row| row.ex == Ex::Present);
        if after
            .every
            .iter()
            .any(|(e, _)| present(*e).next().is_none())
        {
            return true;
        }
        let bound = |x: Bind| -> (usize, &Row) {
            let (e, slot) = match x {
                Bind::Param(i) => (act.params[i].ent, b.params[i]),
                Bind::Parent(j) => {
                    let pp = &act.parents[j];
                    let key = &self.ents[act.params[pp.param].ent].keys[pp.key];
                    (key.parent, b.parents[j])
                }
                Bind::Earlier(i) => {
                    let r = act.run.as_ref().expect("an earlier row of a split step");
                    (r.earlier[i], b.earlier[i])
                }
            };
            (slot, &t[e][slot])
        };
        (after.every.iter()).all(|(e, x)| present(*e).all(|row| holds(x, row)))
            && nodes_hold(&after.nodes, t, &bound)
    }

    /// `s` as text: `Item#1{present, n=3, Shop=#2}` per slot.
    pub fn show(&self, s: &RState) -> String {
        let mut parts = Vec::new();
        for (e, rows) in self.ents.iter().zip(s) {
            for (k, row) in rows.iter().enumerate() {
                let ex = match row.ex {
                    Ex::Absent => "absent",
                    Ex::Present => "present",
                    Ex::Deleted => "deleted",
                };
                let mut cols: Vec<String> = (e.cols.iter().zip(&row.vals))
                    .filter(|(c, _)| c.ty != Ty::Unread)
                    .map(|(c, v)| format!("{}={v}", c.name))
                    .collect();
                for (key, owner) in e.keys.iter().zip(&row.owners) {
                    let to = match owner {
                        Some(q) => format!("#{}", q + 1),
                        None => "null".into(),
                    };
                    cols.push(format!("{}={to}", self.ents[key.parent].name));
                }
                parts.push(format!("{}#{}{{{ex}, {}}}", e.name, k + 1, cols.join(", ")));
            }
        }
        parts.join(" ")
    }
}

/// What a guard reads in one binding of a step.
struct Ctx<'a> {
    act: &'a Act,
    s: &'a RState,
    bound: &'a [usize],
    read: &'a [usize],
    pre: &'a [&'a Row],
    post: &'a [Row],
}

/// Whether some choice of a present row of `s` for each witness of `nodes` links every node to
/// the one it hangs off and meets every node's atoms; `bound` gives the slot and row of a row
/// the step binds. A backtracking search over the nodes in order.
fn nodes_hold<'a>(nodes: &[Node], s: &'a RState, bound: &dyn Fn(Bind) -> (usize, &'a Row)) -> bool {
    fn go<'a>(
        nodes: &[Node],
        s: &'a RState,
        bound: &dyn Fn(Bind) -> (usize, &'a Row),
        chosen: &mut Vec<(usize, &'a Row)>,
    ) -> bool {
        let Some(node) = nodes.get(chosen.len()) else {
            return true;
        };
        let candidates: Vec<(usize, &Row)> = match node.row {
            PathRow::Bound(b) => vec![bound(b)],
            PathRow::Witness(e) => (s[e].iter().enumerate())
                .filter(|(_, row)| row.ex == Ex::Present)
                .collect(),
        };
        for (slot, row) in candidates {
            let linked = match node.link {
                None => true,
                Some((n, hop)) => {
                    let (to, to_row) = chosen[n];
                    match hop {
                        Hop::Up(k) => to_row.owners[k] == Some(slot),
                        Hop::Down(k) => row.owners[k] == Some(to),
                    }
                }
            };
            if linked && holds(&node.body, row) {
                chosen.push((slot, row));
                if go(nodes, s, bound, chosen) {
                    return true;
                }
                chosen.pop();
            }
        }
        false
    }
    go(nodes, s, bound, &mut Vec::new())
}

/// Whether quantifier `q` holds of the row `row` at slot `slot` in `s`: it counts the present
/// rows of its entity linked to that row that match its body (D5; an unlinked owner links
/// nothing).
fn quant_holds(q: &Quant, s: &RState, row: &Row, slot: usize) -> bool {
    let n = (s[q.ent].iter().enumerate())
        .filter(|(j, r)| {
            r.ex == Ex::Present
                && match q.linked {
                    Linked::Down(k) => r.owners[k] == Some(slot),
                    Linked::Up(k) => row.owners[k] == Some(*j),
                    Linked::Every => true,
                }
                && holds(&q.body, r)
        })
        .count();
    match q.count {
        Count::Has => n >= 1,
        Count::None => n == 0,
        Count::AtMost(k) => n <= k,
        Count::AtLeast(k) => n >= k,
        Count::Exactly(k) => n == k,
    }
}

fn holds(e: &Expr, row: &Row) -> bool {
    match e {
        Expr::Atom(a) => atom(a, row),
        Expr::Not(x) => !holds(x, row),
        Expr::And(xs) => xs.iter().all(|x| holds(x, row)),
        Expr::Or(xs) => xs.iter().any(|x| holds(x, row)),
    }
}

/// Language reference, "Null": null equals only null, is unequal to every value, and is
/// never ordered; two columns are equal only when both are present and equal.
fn atom(a: &Atom, row: &Row) -> bool {
    let x = &row.vals[a.col];
    match &a.rhs {
        Rhs::Lit(v) => against(x, a.op, v),
        Rhs::Set(within, vs) => vs.iter().any(|v| equal_lit(x, v)) == *within,
        Rhs::Col(c) => {
            let y = &row.vals[*c];
            let both = *x != Val::Null && *y != Val::Null;
            match a.op {
                Op::Eq => both && x == y,
                Op::Ne => !(both && x == y),
                op => match (x, y) {
                    (Val::Int(p), Val::Int(q)) => ordered(*p, op, *q),
                    _ => false,
                },
            }
        }
    }
}

fn equal_lit(x: &Val, v: &Val) -> bool {
    match v {
        Val::Present => *x != Val::Null,
        v => x == v,
    }
}

fn against(x: &Val, op: Op, v: &Val) -> bool {
    match op {
        Op::Eq => equal_lit(x, v),
        Op::Ne => !equal_lit(x, v),
        op => match (x, v) {
            (Val::Int(p), Val::Int(q)) => ordered(*p, op, *q),
            _ => false,
        },
    }
}

fn ordered(p: i64, op: Op, q: i64) -> bool {
    match op {
        Op::Lt => p < q,
        Op::Le => p <= q,
        Op::Gt => p > q,
        Op::Ge => p >= q,
        Op::Eq => p == q,
        Op::Ne => p != q,
    }
}

struct Reader<'m> {
    model: &'m SemanticModel,
    int_max: i64,
    ent_of: HashMap<EntityKey, usize>,
    /// The Int-typed columns read as numbers (`numbers`).
    numeric: HashSet<(EntityKey, String)>,
    /// The numbers past `int_max` of each Int-typed column that has some (`constants`).
    constants: HashMap<(EntityKey, String), Vec<i64>>,
    /// The columns some construct of the subset reads or writes, by entity and column index:
    /// a variation column none names has no variable (D2).
    named: std::cell::RefCell<HashSet<(usize, usize)>>,
}

/// A use case's writes: per entity it writes, how; and its `applies_to` guards.
/// Per transaction group, in transaction order (D6, D10), the entities it writes and how.
type Writes = BTreeMap<UseCaseKey, (Vec<Vec<(EntityKey, Kind)>>, Vec<ConditionKey>)>;

impl Reader<'_> {
    fn read(mut self, slots: impl Fn(&str) -> usize) -> Result<RefModel, Why> {
        let m = self.model;
        self.refuse_lists()?;
        // After the refusals, so a model outside the subset costs only them.
        let said = numbers(m);
        self.constants = constants(m, &said, self.int_max);
        self.numeric = said.columns;
        let writes = self.writes()?;
        if !m.publication.is_empty() {
            return out("exposes/shares");
        }
        for (i, (key, _)) in m.entities.iter().enumerate() {
            self.ent_of.insert(key, i);
        }
        let writes_as = |k: EntityKey, kind: Kind| {
            (writes.values()).any(|(gs, _)| gs.iter().any(|ws| ws.contains(&(k, kind))))
        };
        let created = |k: EntityKey| writes_as(k, Kind::Create);
        let deleted = |k: EntityKey| writes_as(k, Kind::Delete);
        let mut ents = Vec::new();
        for (key, e) in &m.entities {
            if !e.unique_constraints.is_empty() || m.filtered_uniques(key).next().is_some() {
                return out("@unique");
            }
            if created(key) && m.primary_key_is_checkable(key) {
                return out("a @pk checked as a unique set");
            }
            let mut keys = Vec::new();
            let mut key_cols: HashSet<&str> = HashSet::new();
            for (id, fk) in m.foreign_keys().filter(|(_, fk)| fk.child == key) {
                if fk.parent == key {
                    return out("a key from an entity to itself");
                }
                if fk.columns.is_empty() {
                    return out("a key the analysis rejected");
                }
                if m.keys_between(fk.child, fk.parent).count() > 1 {
                    return out("several keys between two entities");
                }
                key_cols.extend(fk.columns.iter().map(|(c, _)| c.as_str()));
                let child_slots = slots(&e.id);
                let parent = &m.entities[fk.parent];
                let parent_slots = slots(&parent.id);
                // D4, clause 3.
                let start = if created(key) || (fk.optional() && created(fk.parent)) {
                    Start::Base
                } else if fk.unique() || fk.children.min == Min::One {
                    if child_slots > parent_slots {
                        return out("an Identity start with more child slots than parent slots");
                    }
                    Start::Identity
                } else {
                    Start::Any
                };
                // D9: the delete guard, and `DanglingKey_*` beside it.
                let restricts = fk.delete_rejected();
                keys.push((
                    Key {
                        fk: id.index(),
                        parent: self.ent_of[&fk.parent],
                        optional: fk.optional(),
                        start,
                        restricts,
                    },
                    fk,
                ));
            }
            let mut cols = Vec::new();
            for c in &e.columns {
                if c.is_soft_delete {
                    return out("@soft_delete");
                }
                // D2: a key column has no variable; the owner stands for it.
                if key_cols.contains(c.name.as_str()) {
                    cols.push(Col {
                        name: c.name.clone(),
                        ty: Ty::Unread,
                        nullable: c.is_nullable,
                        base: Val::Null,
                        range: None,
                        numbers: Vec::new(),
                    });
                    continue;
                }
                let numeric = self.numeric.contains(&(key, c.name.clone()));
                cols.push(self.column(key, c, numeric)?);
            }
            ents.push(Ent {
                name: e.id.clone(),
                cols,
                slots: slots(&e.id),
                pre_existing: !created(key),
                keys: keys.into_iter().map(|(k, _)| k).collect(),
            });
        }
        per_start(m, &self.ent_of, &ents)?;
        let mut acts = Vec::new();
        let mut splits = Vec::new();
        for (uc, (groups, guards)) in &writes {
            if let [ws] = groups.as_slice() {
                acts.push(self.action(&ents, *uc, ws, guards, &[], &[])?);
                continue;
            }
            // D10: one action per group, `<UC>_<n>`; the use case's guards on step 1.
            let split = splits.len();
            let id = m.use_cases[*uc].id.clone();
            splits.push(id.clone());
            let ent = |k: &EntityKey| self.ent_of[k];
            let mut held: Vec<usize> = Vec::new();
            for (n, ws) in groups.iter().enumerate() {
                let foreign: Vec<usize> = (groups.iter().enumerate())
                    .filter(|(o, _)| *o != n)
                    .flat_map(|(_, g)| g.iter().map(|(k, _)| ent(k)))
                    .filter(|x| !ws.iter().any(|(k, _)| ent(k) == *x))
                    .collect();
                // A row the run holds is the one a later update or delete writes.
                let mut earlier = held.clone();
                let mut again = Vec::new();
                for (k, kind) in ws {
                    let row = earlier.iter().rposition(|x| *x == ent(k));
                    match row {
                        Some(i) if *kind != Kind::Create => {
                            earlier.remove(i);
                            again.push(ent(k));
                        }
                        _ => held.push(ent(k)),
                    }
                }
                let none = Vec::new();
                let g = if n == 0 { guards } else { &none };
                let mut act = self.action(&ents, *uc, ws, g, &foreign, &again)?;
                act.name = format!("{id}_{}", n + 1);
                if m.use_cases.values().any(|u| u.id == act.name) {
                    return out("a step name a use case takes");
                }
                act.run = Some(RunStep {
                    split,
                    step: n,
                    last: n + 1 == groups.len(),
                    earlier,
                });
                acts.push(act);
            }
        }
        let mut rules = self.rules(&ents)?;
        self.key_rules(&ents, &created, &deleted, &mut rules);
        let afters = self.afters(&ents, &acts, &writes)?;
        // D2: a variation column no construct names has no variable; it holds its base. A
        // temporal property names each column it mentions, though this interpreter does not
        // evaluate it.
        for (k, col) in property_columns(m) {
            let e = self.ent_of[&k];
            if let Some(c) = ents[e].cols.iter().position(|x| x.name == col) {
                self.named.borrow_mut().insert((e, c));
            }
        }
        let named = self.named.borrow();
        for (e, ent) in ents.iter_mut().enumerate() {
            for (c, col) in ent.cols.iter_mut().enumerate() {
                if matches!(col.ty, Ty::Variation(_)) && !named.contains(&(e, c)) {
                    col.ty = Ty::Unread;
                }
            }
        }
        for act in &mut acts {
            act.writes
                .retain(|(i, c, _)| ents[act.params[*i].ent].cols[*c].ty != Ty::Unread);
        }
        // A rule name another rule or a property id takes is renamed apart by the build
        // (`_2`, `_3`, ..), a reading of the names this interpreter does not restate.
        let mut taken: HashSet<&str> = (m.temporal_properties.iter())
            .map(|p| p.id.as_str())
            .collect();
        if !rules.iter().all(|r| taken.insert(r.name.as_str())) {
            return out("a rule name another rule or a property takes");
        }
        Ok(RefModel {
            ents,
            acts,
            rules,
            splits,
            afters,
        })
    }

    /// Each `after(UC).assert` on a use case that writes (D17), read on the use case's last
    /// action. An entity it reads that the action binds is read on that row: one it writes,
    /// one an earlier step of the run wrote, or one parent it binds as a parameter. Any other
    /// entity is read on the row the `.along(..)` path of a guard of the use case joins to
    /// such a row, from the bound entity nearest it on the path (the one before it on a tie),
    /// every row past that one a witness linked hop by hop; segments that agree on a prefix
    /// share its witnesses. With no such path it is read on every present row, and with two
    /// paths of different rows the build reports the error `AmbiguousAfterRead`.
    fn afters(&self, ents: &[Ent], acts: &[Act], writes: &Writes) -> Result<Vec<After>, Why> {
        let m = self.model;
        let mut afters = Vec::new();
        for (i, ta) in m.temporal_assertions.iter().enumerate() {
            let Some((groups, guards)) = writes.get(&ta.anchor) else {
                continue;
            };
            let id = &m.use_cases[ta.anchor].id;
            let last = match groups.len() {
                1 => id.clone(),
                n => format!("{id}_{n}"),
            };
            let a = (acts.iter().position(|x| x.name == last)).expect("an action per use case");
            let act = &acts[a];
            // The entities it reads, in order, each with its atoms.
            let mut reads: Vec<(usize, Vec<Expr>)> = (ta.scope.iter())
                .map(|k| (self.ent_of[k], Vec::new()))
                .collect();
            for c in &ta.requireds {
                let (e, x) = self.cross(ents, c)?;
                match reads.iter_mut().find(|(y, _)| *y == e) {
                    Some((_, xs)) => xs.push(x),
                    None => reads.push((e, vec![x])),
                }
            }
            let bind = |x: usize| -> Result<Option<Bind>, Why> {
                if let Some(i) = act.params.iter().position(|p| p.ent == x) {
                    return Ok(Some(Bind::Param(i)));
                }
                let earlier = act.run.as_ref().map_or(&[][..], |r| &r.earlier[..]);
                if let Some(i) = earlier.iter().position(|&y| y == x) {
                    return Ok(Some(Bind::Earlier(i)));
                }
                let parents: Vec<usize> = (act.binds.iter().copied())
                    .filter(|&j| {
                        let pp = &act.parents[j];
                        ents[act.params[pp.param].ent].keys[pp.key].parent == x
                    })
                    .collect();
                match parents.as_slice() {
                    [] => Ok(None),
                    [j] => Ok(Some(Bind::Parent(*j))),
                    _ => out("an after read of an entity two parent rows bind"),
                }
            };
            let mut nodes: Vec<Node> = Vec::new();
            // Per node, the path entities from its bound row to it: a node per prefix.
            let mut prefixes: Vec<Vec<usize>> = Vec::new();
            let mut every = Vec::new();
            for (e, xs) in reads {
                let body = Expr::And(xs);
                if let Some(b) = bind(e)? {
                    nodes.push(Node {
                        row: PathRow::Bound(b),
                        body,
                        link: None,
                    });
                    prefixes.push(vec![e]);
                    continue;
                }
                let mut segments: Vec<Vec<usize>> = Vec::new();
                for &c in guards {
                    let Some(along) = self.along_body(ents, c)? else {
                        continue;
                    };
                    let Some(t) = along.path.iter().position(|&x| x == e) else {
                        continue;
                    };
                    let mut bound = Vec::new();
                    for (i, &x) in along.path.iter().enumerate() {
                        if i != t && bind(x)?.is_some() {
                            bound.push(i);
                        }
                    }
                    // The route from the bound path entity nearest `e`, the one earlier on the
                    // path on a tie; on a branching path it goes through the entity before
                    // the brace.
                    let nearest = (bound.into_iter())
                        .map(|i| along.route(i, t))
                        .min_by_key(Vec::len);
                    let Some(segment) = nearest else {
                        continue;
                    };
                    if !segments.contains(&segment) {
                        segments.push(segment);
                    }
                }
                let segment = match segments.as_slice() {
                    [] => {
                        every.push((e, body));
                        continue;
                    }
                    [one] => one.clone(),
                    _ => return out("an after read two guard paths reach along different rows"),
                };
                // The bound row the segment starts at, then a witness per hop, shared with a
                // segment that agrees on the prefix.
                let start = segment[0];
                let mut at = match prefixes.iter().position(|p| *p == [start]) {
                    Some(n) => n,
                    None => {
                        let b = bind(start)?.expect("a segment starts at a bound row");
                        nodes.push(Node {
                            row: PathRow::Bound(b),
                            body: Expr::And(Vec::new()),
                            link: None,
                        });
                        prefixes.push(vec![start]);
                        nodes.len() - 1
                    }
                };
                for h in 1..segment.len() {
                    let prefix = &segment[..=h];
                    at = match prefixes.iter().position(|p| p == prefix) {
                        Some(n) => n,
                        None => {
                            nodes.push(Node {
                                row: PathRow::Witness(segment[h]),
                                body: Expr::And(Vec::new()),
                                link: Some((at, hop(ents, segment[h - 1], segment[h])?)),
                            });
                            prefixes.push(prefix.to_vec());
                            nodes.len() - 1
                        }
                    };
                }
                nodes[at].body = match std::mem::replace(&mut nodes[at].body, Expr::And(Vec::new()))
                {
                    Expr::And(mut xs) => {
                        xs.push(body);
                        Expr::And(xs)
                    }
                    x => Expr::And(vec![x, body]),
                };
            }
            afters.push(After {
                name: format!("AfterAssert_{id}_{i}"),
                act: a,
                nodes,
                every,
            });
        }
        Ok(afters)
    }

    /// Every model list the subset leaves out is empty.
    fn refuse_lists(&self) -> Result<(), Why> {
        let m = self.model;
        let lists = [
            ("drives", m.proposition_effects.len()),
            ("links/relinks/unlinks", m.links.len()),
            (
                "a multi-entity forbidden",
                m.cross_forbidden_constraints.len(),
            ),
            ("a multi-entity invariant", m.cross_entity_invariants.len()),
            ("counted triggers", m.counted_triggers.len()),
            ("an .apart() write", m.apart_writes.len()),
            ("a .many() create", m.many_creates.len()),
            ("an .each() update", m.each_updates.len()),
            (
                "a write by a role",
                m.use_cases
                    .keys()
                    .map(|uc| m.role_updates(uc).count())
                    .sum(),
            ),
            ("a junction", m.junction_keys.len()),
        ];
        match lists.iter().find(|(_, n)| *n > 0) {
            Some((why, _)) => out(*why),
            None => Ok(()),
        }
    }

    /// Per use case that writes: each entity it writes and how, and its `applies_to` guards.
    fn writes(&self) -> Result<Writes, Why> {
        let m = self.model;
        let mut crud: BTreeMap<UseCaseKey, Vec<(EntityKey, Kind)>> = BTreeMap::new();
        let mut guards: BTreeMap<UseCaseKey, Vec<ConditionKey>> = BTreeMap::new();
        let mut invoking: BTreeSet<UseCaseKey> = BTreeSet::new();
        for r in &m.relations {
            let kind = match r.kind {
                RelKind::Creates => Kind::Create,
                RelKind::Updates => Kind::Update,
                RelKind::Deletes => Kind::Delete,
                RelKind::AppliesTo => {
                    match (&r.from, &r.to) {
                        (NodeRef::Condition(c), NodeRef::UseCase(uc)) => {
                            guards.entry(*uc).or_default().push(*c)
                        }
                        (NodeRef::Condition(_), NodeRef::System(_)) => {}
                        _ => return out("applies_to on something other than a use case"),
                    }
                    continue;
                }
                RelKind::Triggers => return out("triggers"),
                RelKind::Invokes => {
                    let (NodeRef::UseCase(uc), NodeRef::Api(_)) = (&r.from, &r.to) else {
                        return out("invokes on something other than a use case and an API");
                    };
                    invoking.insert(*uc);
                    continue;
                }
                RelKind::Compensates => return out("compensates"),
                RelKind::RelateManyToMany => return out("an N:M relate"),
                // The key facts of `SemanticModel::foreign_keys`, read with the entities.
                RelKind::RelateOneToOne | RelKind::RelateOneToMany | RelKind::RelateManyToOne => {
                    continue
                }
                // Lifecycle facts read from their own lists, or no lifecycle fact at all.
                RelKind::Transitions
                | RelKind::Guards
                | RelKind::Combines
                | RelKind::Raises
                | RelKind::Performs
                | RelKind::Reads
                | RelKind::Displays
                | RelKind::Shows
                | RelKind::Navigates
                | RelKind::Contains
                | RelKind::Belongs
                | RelKind::HasPermission
                | RelKind::RequiresPermission
                | RelKind::RequiresMedium
                | RelKind::Motivates
                | RelKind::Achieves
                | RelKind::Decides
                | RelKind::Precedes
                | RelKind::Branches
                | RelKind::Excepts
                | RelKind::Repeats
                | RelKind::Covers
                | RelKind::Request
                | RelKind::Response
                | RelKind::ErrorResponse
                | RelKind::Qualifies
                | RelKind::Constrains
                | RelKind::MapsField
                | RelKind::Owns => continue,
            };
            match (&r.from, &r.to) {
                (NodeRef::UseCase(uc), NodeRef::Entity(e)) => {
                    crud.entry(*uc).or_default().push((*e, kind))
                }
                // Read with the use cases that invoke it, below.
                (NodeRef::Api(_), NodeRef::Entity(_)) => {}
                _ => return out("a create/update/delete not from a use case to an entity"),
            }
        }
        // The build refuses it (`ConflictingEffects`).
        if crud
            .values()
            .any(|ws| (ws.iter()).any(|(e, k)| ws.iter().any(|(other, l)| other == e && l != k)))
        {
            return out("a use case that writes one entity by two of creates, updates and deletes");
        }
        for ce in &m.column_effects {
            crud.entry(ce.origin)
                .or_default()
                .push((ce.entity, Kind::Update));
        }
        for st in &m.state_transitions {
            crud.entry(st.usecase)
                .or_default()
                .push((st.entity, Kind::Update));
        }
        // A `chooses` writes its entity as a `sets` does.
        for ch in &m.column_choices {
            crud.entry(ch.origin)
                .or_default()
                .push((ch.entity, Kind::Update));
        }
        let txs = crate::tx::infer_usecase_transactions(m);
        let mut writes = BTreeMap::new();
        // D6: a use case that invokes APIs, read where all its writes are theirs.
        for uc in invoking {
            let direct = crud.remove(&uc).unwrap_or_default();
            let Some(utx) = txs.iter().find(|t| t.usecase == uc) else {
                continue;
            };
            if direct.iter().any(|(_, k)| *k != Kind::Update)
                || utx.writes().any(|w| w.via_api.is_none())
            {
                return out("a use case that writes beside the APIs it invokes");
            }
            let mut groups = Vec::new();
            for g in utx.groups() {
                let ws: Vec<(EntityKey, Kind)> = (g.ordered_writes.iter())
                    .map(|w| {
                        let kind = match w.kind {
                            WriteKind::Creates => Kind::Create,
                            WriteKind::Updates => Kind::Update,
                            WriteKind::Deletes => Kind::Delete,
                        };
                        (w.entity, kind)
                    })
                    .collect();
                match ws.as_slice() {
                    [_] => {}
                    [(a, _), (b, _)] if m.keys_between(*a, *b).count() == 1 => {}
                    _ => return out("a transaction group of entities no one key joins"),
                }
                // The build refuses it (`ConflictingEffects`).
                let lines = |w: &UcWrite| {
                    let from = w.via_api.map(NodeRef::Api);
                    (m.relations.iter())
                        .filter(|r| {
                            Some(&r.from) == from.as_ref()
                                && r.to == NodeRef::Entity(w.entity)
                                && matches!(
                                    r.kind,
                                    RelKind::Creates | RelKind::Updates | RelKind::Deletes
                                )
                        })
                        .count()
                };
                if g.ordered_writes.iter().any(|w| lines(w) > 1) {
                    return out("an API that writes one entity by two lines");
                }
                groups.push(ws);
            }
            // D7: a key between rows two steps write joins the later one's to the run's.
            let steps = |k: EntityKey| {
                let at = move |(n, ws): (usize, &Vec<(EntityKey, Kind)>)| {
                    ws.iter().any(|(e, _)| *e == k).then_some(n)
                };
                groups.iter().enumerate().filter_map(at).collect::<Vec<_>>()
            };
            let written: BTreeSet<EntityKey> = groups.iter().flatten().map(|(e, _)| *e).collect();
            let across = |a: EntityKey, b: EntityKey| {
                m.keys_between(a, b).next().is_some()
                    && (steps(a) != steps(b) || steps(a).len() > 1)
            };
            if (written.iter()).any(|a| written.iter().any(|b| a < b && across(*a, *b))) {
                return out("a key between rows that two steps of a run write");
            }
            writes.insert(uc, (groups, guards.remove(&uc).unwrap_or_default()));
        }
        for (uc, ws) in crud {
            let ents: BTreeSet<EntityKey> = ws.iter().map(|(e, _)| *e).collect();
            let mut per = Vec::new();
            for e in &ents {
                let creates = ws.contains(&(*e, Kind::Create));
                let deletes = ws.contains(&(*e, Kind::Delete));
                per.push(match (creates, deletes) {
                    (true, _) => (*e, Kind::Create),
                    (false, true) => (*e, Kind::Delete),
                    (false, false) => (*e, Kind::Update),
                });
            }
            let joined = |a: EntityKey, b: EntityKey| m.keys_between(a, b).count() == 1;
            let groups = match per.as_slice() {
                [_] => vec![per],
                // D6: two rows one key joins are one transaction group.
                [(a, _), (b, _)] if joined(*a, *b) => vec![per],
                // D10: a split use case, its groups in the order `tx.rs` gives them, which the
                // build runs as steps too.
                _ => {
                    let utx = (txs.iter())
                        .find(|t| t.usecase == uc)
                        .ok_or("a use case with no transaction groups")?;
                    let mut groups = Vec::new();
                    for g in utx.groups() {
                        let mut ws = Vec::new();
                        for w in &g.ordered_writes {
                            let kind = (per.iter())
                                .find(|(e, _)| *e == w.entity)
                                .ok_or("a transaction write the use case does not make")?
                                .1;
                            ws.push((w.entity, kind));
                        }
                        match ws.as_slice() {
                            [_] => {}
                            [(a, _), (b, _)] if joined(*a, *b) => {}
                            _ => return out("a transaction group of entities no one key joins"),
                        }
                        groups.push(ws);
                    }
                    if groups.iter().map(Vec::len).sum::<usize>() != per.len() {
                        return out("a write in no transaction group or in several");
                    }
                    groups
                }
            };
            let g = guards.remove(&uc).unwrap_or_default();
            writes.insert(uc, (groups, g));
        }
        if guards.keys().any(|uc| !m.use_cases.contains_key(*uc)) {
            return out("a guard on an unknown use case");
        }
        Ok(writes)
    }

    fn column(
        &self,
        ek: EntityKey,
        c: &crate::model::ModelColumn,
        numeric: bool,
    ) -> Result<Col, Why> {
        if c.derived_expr.is_some() {
            return out("@derived");
        }
        if c.is_unique && !c.is_pk {
            return out("@unique");
        }
        if c.default_fn.is_some() || c.on_update.is_some() || c.is_version {
            return out("@default(now()), @on_update or @version");
        }
        let ty = match &c.col_type {
            ColumnType::Int
            | ColumnType::Money
            | ColumnType::Decimal
            | ColumnType::Date
            | ColumnType::DateTime
                if numeric =>
            {
                Ty::Int
            }
            // D2: an Int-typed column nothing reads as a number is null or present.
            ColumnType::Int
            | ColumnType::Money
            | ColumnType::Decimal
            | ColumnType::Date
            | ColumnType::DateTime
                if c.is_nullable =>
            {
                Ty::Opaque
            }
            ColumnType::Int
            | ColumnType::Money
            | ColumnType::Decimal
            | ColumnType::Date
            | ColumnType::DateTime => Ty::Unread,
            ColumnType::Bool => Ty::Bool,
            ColumnType::Enum(vs) => Ty::Enum(vs.clone()),
            ColumnType::String if c.is_nullable => Ty::Opaque,
            ColumnType::String => Ty::Unread,
            ColumnType::Variation(vk) => {
                let values = (self.model.variations.get(*vk))
                    .map(|v| v.value_names())
                    .unwrap_or_default();
                if values.is_empty() {
                    Ty::Unread
                } else {
                    // D3: the `@default`, else null under `@null`, else the first value.
                    let default = (c.default_val.as_deref()).and_then(|d| enum_value(&values, d));
                    let base = match default {
                        Some(v) => Val::Enum(v),
                        None if c.is_nullable => Val::Null,
                        None => Val::Enum(values[0].clone()),
                    };
                    if !c.check_constraints.is_empty() {
                        return out("@check on a variation column");
                    }
                    return Ok(Col {
                        name: c.name.clone(),
                        ty: Ty::Variation(values),
                        nullable: c.is_nullable,
                        base,
                        range: None,
                        numbers: Vec::new(),
                    });
                }
            }
        };
        let numbers: Vec<i64> = match self.constants.get(&(ek, c.name.clone())) {
            Some(past) => (0..=self.int_max).chain(past.iter().copied()).collect(),
            None => (0..=self.int_max).collect(),
        };
        let range = (c.range.as_ref())
            .filter(|_| ty == Ty::Int)
            .map(|range| {
                (numbers.iter().copied())
                    .filter(|n| range.contains(&Number::from(*n)))
                    .collect::<Vec<_>>()
            })
            .filter(|held| !held.is_empty());
        // D3: an unset number is the lowest of its range.
        let unset = Val::Int(range.as_ref().map_or(0, |held| held[0]));
        let base = match (&c.default_val, c.is_nullable) {
            _ if ty == Ty::Unread => Val::Null,
            (Some(d), true) if d == "null" => Val::Null,
            // D3: a `@default` that is no integer gives the unset value; the front end
            // refuses `@default(null)` on a non-null Enum and Bool.
            (Some(d), false) if d == "null" && ty == Ty::Int => unset,
            (Some(_), _) if ty == Ty::Opaque => Val::Present,
            (Some(d), _) => self
                .literal(&ty, c.is_nullable, &numbers, &parse_default(d))?
                .ok_or_else(|| format!("@default({d}) on {}", c.name))?,
            (None, true) => Val::Null,
            (None, false) => match &ty {
                Ty::Enum(vs) => Val::Enum(vs[0].clone()),
                Ty::Bool => Val::Bool(false),
                Ty::Int => unset,
                Ty::Opaque | Ty::Unread | Ty::Variation(_) => Val::Null,
            },
        };
        if !c.check_constraints.is_empty() && ty == Ty::Unread {
            return out("@check on a String column");
        }
        Ok(Col {
            name: c.name.clone(),
            ty,
            nullable: c.is_nullable,
            base,
            range,
            numbers,
        })
    }

    /// The value a literal stands for in a column of `ty`; `None` when it is not one of the
    /// column's values (`present` is not a single value).
    fn literal(
        &self,
        ty: &Ty,
        nullable: bool,
        numbers: &[i64],
        v: &EffectValue,
    ) -> Result<Option<Val>, Why> {
        Ok(match (ty, v) {
            (_, EffectValue::Null) => nullable.then_some(Val::Null),
            (Ty::Enum(vs) | Ty::Variation(vs), EffectValue::EnumVariant(name)) => {
                enum_value(vs, name).map(Val::Enum)
            }
            (Ty::Bool, EffectValue::Bool(b)) => Some(Val::Bool(*b)),
            (Ty::Int, EffectValue::Int(n)) => numbers.contains(n).then_some(Val::Int(*n)),
            (Ty::Unread, _) => return out("a column with no variable is read"),
            _ => None,
        })
    }

    /// A literal of a comparison, which may lie outside the column's values.
    fn compared(&self, ty: &Ty, v: &EffectValue) -> Result<Val, Why> {
        Ok(match (ty, v) {
            (Ty::Unread, _) => return out("a column with no variable is read"),
            (_, EffectValue::Null) => Val::Null,
            (_, EffectValue::Present) => Val::Present,
            (Ty::Enum(vs) | Ty::Variation(vs), EffectValue::EnumVariant(name)) => {
                match enum_value(vs, name) {
                    Some(v) => Val::Enum(v),
                    None => return out(format!("{name} is no value of its column")),
                }
            }
            (Ty::Bool, EffectValue::Bool(b)) => Val::Bool(*b),
            (Ty::Int, EffectValue::Int(n)) => Val::Int(*n),
            _ => return out(format!("a comparison with {v:?} of another type")),
        })
    }

    fn col_index(&self, ents: &[Ent], e: usize, name: &str) -> Result<usize, Why> {
        match ents[e].cols.iter().position(|c| c.name == name) {
            Some(i) if ents[e].cols[i].ty == Ty::Unread => out("a column with no variable is read"),
            Some(i) => {
                self.named.borrow_mut().insert((e, i));
                Ok(i)
            }
            None => out(format!("{name} is no column of {}", ents[e].name)),
        }
    }

    fn cmp(
        &self,
        ents: &[Ent],
        e: usize,
        lhs: &str,
        op: CmpOpModel,
        rhs: Rhs0<'_>,
    ) -> Result<Expr, Why> {
        let col = self.col_index(ents, e, lhs)?;
        let ty = &ents[e].cols[col].ty;
        let op1 = match op {
            CmpOpModel::Eq | CmpOpModel::In => Op::Eq,
            CmpOpModel::Ne | CmpOpModel::NotIn => Op::Ne,
            CmpOpModel::Lt => Op::Lt,
            CmpOpModel::Le => Op::Le,
            CmpOpModel::Gt => Op::Gt,
            CmpOpModel::Ge => Op::Ge,
        };
        if op.is_ordered() && *ty != Ty::Int {
            return out("an ordered comparison of a column that is not Int");
        }
        let rhs = match rhs {
            Rhs0::Value(v) => Rhs::Lit(self.compared(ty, v)?),
            Rhs0::Int(n) if *ty == Ty::Int => Rhs::Lit(Val::Int(n)),
            Rhs0::Int(_) => return out("an Int literal compared with a column that is not Int"),
            Rhs0::Values(vs) => {
                let vals = vs
                    .iter()
                    .map(|v| self.compared(ty, v))
                    .collect::<Result<_, _>>()?;
                Rhs::Set(op == CmpOpModel::In, vals)
            }
            Rhs0::Column(c) => {
                let other = self.col_index(ents, e, c)?;
                // The build refuses it (`UnsupportedComparison`).
                if other == col {
                    return out("a comparison of a column with itself");
                }
                if ents[e].cols[other].ty != *ty || *ty == Ty::Opaque {
                    return out("a comparison of two columns of different types");
                }
                Rhs::Col(other)
            }
            Rhs0::Now => return out("now"),
        };
        if matches!(rhs, Rhs::Set(..)) != matches!(op, CmpOpModel::In | CmpOpModel::NotIn) {
            return out("in/not in without a value list");
        }
        Ok(Expr::Atom(Atom { col, op: op1, rhs }))
    }

    fn prop(&self, ents: &[Ent], e: usize, p: &ComparisonProp) -> Result<Expr, Why> {
        let rhs = match &p.rhs {
            CmpRhs::Column(c) => Rhs0::Column(c),
            CmpRhs::IntLit(n) => Rhs0::Int(*n),
            CmpRhs::Now => Rhs0::Now,
            CmpRhs::Value(v) => Rhs0::Value(v),
            CmpRhs::Values(vs) => Rhs0::Values(vs),
        };
        self.cmp(ents, e, &p.lhs_column, p.op, rhs)
    }

    fn local(&self, ents: &[Ent], e: usize, conds: &[EntityCondition]) -> Result<Vec<Expr>, Why> {
        conds
            .iter()
            .map(|c| match c {
                EntityCondition::Equals { column, value } => {
                    self.cmp(ents, e, column, CmpOpModel::Eq, Rhs0::Value(value))
                }
                EntityCondition::Comparison(p) => self.prop(ents, e, p),
            })
            .collect()
    }

    /// A comparison of a multi-entity form, and the entity it reads.
    fn cross(&self, ents: &[Ent], c: &CrossEntityCondition) -> Result<(usize, Expr), Why> {
        if c.columns().any(|c| c.given) {
            return out("a condition on a given value");
        }
        Ok(match c {
            CrossEntityCondition::Equals { column, value } => {
                let e = self.ent_of[&column.entity];
                let x = self.cmp(ents, e, &column.column, CmpOpModel::Eq, Rhs0::Value(value))?;
                (e, x)
            }
            CrossEntityCondition::Comparison(p) => {
                let e = self.ent_of[&p.lhs.entity];
                let rhs = match &p.rhs {
                    CrossCmpRhs::Column(c) if c.entity == p.lhs.entity => Rhs0::Column(&c.column),
                    CrossCmpRhs::Column(_) => {
                        return out("a comparison of columns of two entities")
                    }
                    CrossCmpRhs::IntLit(n) => Rhs0::Int(*n),
                    CrossCmpRhs::Now => Rhs0::Now,
                    CrossCmpRhs::Value(v) => Rhs0::Value(v),
                    CrossCmpRhs::Values(vs) => Rhs0::Values(vs),
                };
                (e, self.cmp(ents, e, &p.lhs.column, p.op, rhs)?)
            }
            CrossEntityCondition::Row { entity } => (self.ent_of[entity], Expr::And(Vec::new())),
            CrossEntityCondition::Mark { .. } => return out("a run or raised mark"),
        })
    }

    /// The conjunction of `conds`, every one on entity `e`.
    fn on_one(&self, ents: &[Ent], e: usize, conds: &[CrossEntityCondition]) -> Result<Expr, Why> {
        let mut xs = Vec::new();
        for c in conds {
            let (x, atom) = self.cross(ents, c)?;
            if x != e {
                return out("a quantifier or rule condition on another entity");
            }
            xs.push(atom);
        }
        Ok(Expr::And(xs))
    }

    /// The quantifier `q` hanging off a row of entity `x`: linked through the one key between
    /// `x` and the counted entity, or every row when none joins them (the counted row is its
    /// own instance, also of `x`'s entity).
    fn quant(
        &self,
        ents: &[Ent],
        x: usize,
        q: &crate::model::RelatedQuantifier,
    ) -> Result<Quant, Why> {
        use crate::model::{CountBound, QuantifierKind};
        if !q.by.is_empty() {
            return out("a quantifier with .role");
        }
        if !q.peers.is_empty() {
            return out("a quantifier with .same, .below or .above");
        }
        let r = self.ent_of[&q.related];
        let down = ents[r].keys.iter().position(|k| k.parent == x);
        let up = ents[x].keys.iter().position(|k| k.parent == r);
        let linked = match (r == x, down, up) {
            (true, ..) | (false, None, None) => Linked::Every,
            (false, Some(k), None) => Linked::Down(k),
            (false, None, Some(k)) => Linked::Up(k),
            (false, Some(_), Some(_)) => return out("a quantifier two keys join"),
        };
        let n = usize::from;
        let count = match q.kind {
            QuantifierKind::Tally(_) => return out("a sum, or a count beside a column"),
            QuantifierKind::Has => Count::Has,
            QuantifierKind::None => Count::None,
            QuantifierKind::Count { bound, n: k } => match bound {
                CountBound::AtMost => Count::AtMost(n(k)),
                CountBound::AtLeast => Count::AtLeast(n(k)),
                CountBound::Exactly => Count::Exactly(n(k)),
            },
        };
        Ok(Quant {
            count,
            ent: r,
            linked,
            body: self.on_one(ents, r, &q.conditions)?,
        })
    }

    /// The comparisons of `cond`'s `holds` body, each with the entity it reads, grouped by
    /// entity in the order they first appear; a body with quantifiers compares one entity,
    /// and they hang off its row.
    #[allow(clippy::type_complexity)]
    fn body(
        &self,
        ents: &[Ent],
        cond: ConditionKey,
    ) -> Result<Vec<(usize, Expr, Vec<Quant>)>, Why> {
        let Some(body) = &self.model.conditions[cond].body else {
            return Ok(Vec::new());
        };
        if !body.by.is_empty() || !matches!(body.along, CrossConstraintScope::GlobalProduct) {
            return out("a holds body with .along/.role");
        }
        let mut groups: Vec<(usize, Vec<Expr>)> = Vec::new();
        for c in &body.conds {
            let (e, atom) = self.cross(ents, c)?;
            match groups.iter_mut().find(|(x, _)| *x == e) {
                Some((_, xs)) => xs.push(atom),
                None => groups.push((e, vec![atom])),
            }
        }
        let mut quants = Vec::new();
        if !body.quantifiers.is_empty() {
            let [(x, _)] = groups.as_slice() else {
                return out("a quantified holds body that compares no entity or several");
            };
            for q in &body.quantifiers {
                quants.push(self.quant(ents, *x, q)?);
            }
        }
        Ok(groups
            .into_iter()
            .map(|(e, xs)| (e, Expr::And(xs), std::mem::take(&mut quants)))
            .collect())
    }

    /// The comparisons of `cond`'s `holds` body, every one on entity `e` (a rule's `.when`).
    fn local_body(&self, ents: &[Ent], e: usize, cond: ConditionKey) -> Result<Vec<Expr>, Why> {
        let mut out_ = Vec::new();
        for (x, body, quants) in self.body(ents, cond)? {
            if x != e {
                return out("a holds body that reads another entity");
            }
            if !quants.is_empty() {
                return out("a rule's .when with a quantifier");
            }
            out_.push(body);
        }
        Ok(out_)
    }

    fn action(
        &self,
        ents: &[Ent],
        uc: UseCaseKey,
        ws: &[(EntityKey, Kind)],
        guards: &[ConditionKey],
        foreign: &[usize],
        again: &[usize],
    ) -> Result<Act, Why> {
        let m = self.model;
        let params: Vec<Param> = (ws.iter())
            .map(|(k, kind)| Param {
                ent: self.ent_of[k],
                kind: *kind,
                again: again.contains(&self.ent_of[k]),
            })
            .collect();
        let param_of = |k: EntityKey| params.iter().position(|p| p.ent == self.ent_of[&k]);
        // The key between two written rows, and which way it runs.
        let mut link = None;
        if let [a, b] = params.as_slice() {
            let find = |c: usize, p: usize| ents[c].keys.iter().position(|k| k.parent == p);
            let (child, key, parent) = match (find(a.ent, b.ent), find(b.ent, a.ent)) {
                (Some(k), _) => (0, k, 1),
                (None, Some(k)) => (1, k, 0),
                (None, None) => return out("two written rows no key joins"),
            };
            match (params[child].kind, params[parent].kind) {
                (Kind::Create, Kind::Create | Kind::Update) => {}
                (Kind::Update, Kind::Create | Kind::Update | Kind::Delete) => {}
                _ => return out("a use case that deletes a child beside a write of its parent, or creates one beside its parent's delete"),
            }
            link = Some(Link { child, key, parent });
        }
        let mut b = ActBuilder {
            ents,
            params: &params,
            parents: Vec::new(),
            reads: Vec::new(),
            quants: Vec::new(),
            foreign,
            paths: Vec::new(),
            witnesses: Vec::new(),
        };
        // D7: a created child's parent on a mandatory key it does not take from the step.
        for (i, p) in params.iter().enumerate() {
            if p.kind != Kind::Create {
                continue;
            }
            for (k, key) in ents[p.ent].keys.iter().enumerate() {
                let linked = link.is_some_and(|l| l.child == i && l.key == k);
                if !linked && !key.optional {
                    b.parents.push(ParentParam { param: i, key: k });
                }
            }
        }
        let mut guard = Vec::new();
        for c in guards {
            guard.extend(self.guard(ents, &mut b, *c)?);
        }
        let mut writes: BTreeMap<(usize, usize), Vec<Choice>> = BTreeMap::new();
        let mut sets: BTreeMap<(usize, usize), Vec<bool>> = BTreeMap::new();
        // D10: a line writes the run's row once, in the first step that writes the row.
        let in_step =
            |k: EntityKey| ws.iter().any(|(e, _)| *e == k) && !again.contains(&self.ent_of[&k]);
        let dated = |ce: &&crate::model::ColumnEffect| matches!(ce.value, SetValue::Time { .. });
        if (m.column_effects.iter())
            .filter(dated)
            .any(|ce| ce.origin == uc)
        {
            return out("a sets of a date from the clock");
        }
        for ce in (m.column_effects.iter()).filter(|ce| ce.origin == uc && in_step(ce.entity)) {
            let SetValue::Value(v) = &ce.value else {
                continue;
            };
            let i = param_of(ce.entity).ok_or("a sets of an entity the use case does not write")?;
            let e = params[i].ent;
            let col = self.col_index(ents, e, &ce.column)?;
            let c = &ents[e].cols[col];
            let vals = match (v, &c.ty, c.nullable) {
                (EffectValue::Present, Ty::Int, true) => {
                    c.numbers.iter().copied().map(Val::Int).collect()
                }
                (EffectValue::Present, Ty::Opaque, true) => vec![Val::Present],
                (EffectValue::Present, ..) => {
                    return out("present on a column that is not a nullable Int or String")
                }
                (v, ty, nullable) => match self.literal(ty, nullable, &c.numbers, v)? {
                    Some(x) => vec![x],
                    None => {
                        return out(format!(
                            "sets {} == {v:?}: no value of the column at this bound",
                            ce.column
                        ))
                    }
                },
            };
            if params[i].kind == Kind::Delete {
                return out("sets on a deleted row");
            }
            let g = match ce.guard {
                Some(c) => Some(self.guard(ents, &mut b, c)?),
                None => None,
            };
            sets.entry((i, col)).or_default().push(g.is_some());
            let options = writes.entry((i, col)).or_default();
            options.extend(vals.into_iter().map(|val| Choice {
                val,
                guard: g.clone(),
                from: None,
                copy: None,
                sum: None,
            }));
        }
        if sets
            .values()
            .any(|lines| lines.len() > 1 && lines.contains(&false))
        {
            return out("an unguarded sets beside another sets of the column");
        }
        // D8: `sets(UC, E.c == E.c + k)`: one arm per value whose sum `0..=m` holds, from the
        // value to the sum, so the step has no successor where the sum leaves the range.
        for ce in (m.column_effects.iter()).filter(|ce| ce.origin == uc && in_step(ce.entity)) {
            let SetValue::Add(k) = ce.value else {
                continue;
            };
            if ce.guard.is_some() || !ce.by.is_empty() {
                return out("an addition with .when or .role");
            }
            let i = param_of(ce.entity).ok_or("a sets of an entity the use case does not write")?;
            if params[i].kind != Kind::Update {
                return out("an addition on a created or deleted row");
            }
            let e = params[i].ent;
            let col = self.col_index(ents, e, &ce.column)?;
            let c = &ents[e].cols[col];
            if c.ty != Ty::Int || c.nullable {
                return out("an addition to a column that is not an Int without @null");
            }
            if writes.contains_key(&(i, col)) {
                return out("an addition beside another write of the column");
            }
            let arms = c.numbers.iter().filter_map(|&v| {
                let sum = v.checked_add(k).filter(|s| c.numbers.contains(s))?;
                Some(Choice {
                    val: Val::Int(sum),
                    guard: None,
                    from: Some(Val::Int(v)),
                    copy: None,
                    sum: None,
                })
            });
            writes.insert((i, col), arms.collect());
        }
        for st in (m.state_transitions.iter()).filter(|st| st.usecase == uc && in_step(st.entity)) {
            let i = param_of(st.entity)
                .ok_or("a transitions of an entity the use case does not write")?;
            if params[i].kind != Kind::Update {
                return out("transitions on a created or deleted row");
            }
            let e = params[i].ent;
            let col = self.col_index(ents, e, &st.column)?;
            if sets.contains_key(&(i, col)) {
                return out("transitions and sets on one column");
            }
            let Ty::Enum(vs) = &ents[e].cols[col].ty else {
                return out("transitions on a column that is not an Enum");
            };
            let (Some(from), Some(to)) = (enum_value(vs, &st.from), enum_value(vs, &st.to)) else {
                return out("a transitions arm outside the column's values");
            };
            let g = match st.guard {
                Some(c) => Some(self.guard(ents, &mut b, c)?),
                None => None,
            };
            writes.entry((i, col)).or_default().push(Choice {
                val: Val::Enum(to),
                guard: g,
                from: Some(Val::Enum(from)),
                copy: None,
                sum: None,
            });
        }
        // D8: `chooses` forks the column over the values it lists, each under its `.when`, or
        // over every value of its domain.
        for ch in (m.column_choices.iter()).filter(|ch| ch.origin == uc && in_step(ch.entity)) {
            let i =
                param_of(ch.entity).ok_or("a chooses of an entity the use case does not write")?;
            if params[i].kind == Kind::Delete {
                return out("chooses on a deleted row");
            }
            let e = params[i].ent;
            // D2: only a guarded value names the column, which its guard reads on the
            // successor; a column no other construct names has no variable, and its
            // `chooses` writes nothing (`read` drops the write).
            let guarded = ch.values.iter().any(|v| v.guard.is_some());
            let named = self.named.borrow().clone();
            let col = self.col_index(ents, e, &ch.column)?;
            if !guarded {
                *self.named.borrow_mut() = named;
            }
            let c = &ents[e].cols[col];
            // The caller gives any value of the column's domain, null among them where it may be.
            let null = c.nullable.then_some(Val::Null);
            let domain: Vec<Val> = match &c.ty {
                Ty::Variation(_) => c.variation_vals().expect("a variation column"),
                Ty::Bool => (null.into_iter())
                    .chain([Val::Bool(false), Val::Bool(true)])
                    .collect(),
                Ty::Int => (null.into_iter())
                    .chain(c.numbers.iter().copied().map(Val::Int))
                    .collect(),
                Ty::Opaque => vec![Val::Null, Val::Present],
                // The state holds no such column, so the write shows nowhere.
                Ty::Unread => continue,
                Ty::Enum(_) => return out("chooses on an inline Enum"),
            };
            if writes.contains_key(&(i, col)) {
                return out("chooses beside another write of the column");
            }
            let mut options = Vec::new();
            if ch.values.is_empty() {
                options.extend(domain.into_iter().map(|val| Choice {
                    val,
                    guard: None,
                    from: None,
                    copy: None,
                    sum: None,
                }));
            }
            for cv in &ch.values {
                let listed = match &c.ty {
                    Ty::Variation(vs) => enum_value(vs, &cv.value),
                    _ => return out("a listed chooses value on a column that is not a variation"),
                };
                let Some(v) = listed else {
                    return out("a chooses value outside the variation");
                };
                let g = match cv.guard {
                    Some(c) => Some(self.guard(ents, &mut b, c)?),
                    None => None,
                };
                options.push(Choice {
                    val: Val::Enum(v),
                    guard: g,
                    from: None,
                    copy: None,
                    sum: None,
                });
            }
            writes.insert((i, col), options);
        }
        // D8: copies, after every other write, so a copy beside another write of its column
        // is refused rather than ordered.
        let mut copied = Vec::new();
        for ce in (m.column_effects.iter()).filter(|ce| ce.origin == uc && in_step(ce.entity)) {
            if ce.value.sources().next().is_none() {
                continue;
            }
            if ce.guard.is_some() || !ce.by.is_empty() {
                return out("a copy with .when or .role");
            }
            let i = param_of(ce.entity).ok_or("a sets of an entity the use case does not write")?;
            let e = params[i].ent;
            if params[i].kind == Kind::Delete {
                return out("a copy on a deleted row");
            }
            let on_own = matches!(ce.value, SetValue::AddColumn { base: None, .. });
            if on_own && params[i].kind == Kind::Create {
                return out("an addition on a created row");
            }
            let col = self.col_index(ents, e, &ce.column)?;
            if writes.contains_key(&(i, col)) {
                return out("a copy beside another write of the column");
            }
            let mut read = Vec::new();
            for src in ce.value.sources() {
                let x = self.ent_of[&src.entity];
                let had = b.parents.len();
                let at = b.at(x)?;
                let created_child = |pp: &ParentParam| params[pp.param].kind == Kind::Create;
                match &at {
                    At::Param(_) => {}
                    // A created child's parent on an optional key is not bound to the step: the
                    // build refuses such a copy (`UnboundCopySource`).
                    At::Parent(j) if b.parents.len() > had && created_child(&b.parents[*j]) => {
                        return out("a copy from the parent of a created child on an optional key")
                    }
                    At::Parent(_) => {}
                    _ => return out("a copy from a row the step does not bind"),
                }
                let scol = self.col_index(ents, x, &src.column)?;
                let (t, f) = (&ents[e].cols[col].ty, &ents[x].cols[scol].ty);
                let same = match (t, f) {
                    (Ty::Int, Ty::Int) | (Ty::Bool, Ty::Bool) | (Ty::Opaque, Ty::Opaque) => true,
                    (Ty::Enum(a), Ty::Enum(b)) | (Ty::Variation(a), Ty::Variation(b)) => a == b,
                    _ => false,
                };
                if !same {
                    return out("a copy between columns of different types");
                }
                copied.push((i, col, at.clone(), scol));
                read.push((at, scol));
            }
            let from = read.pop();
            let sum = match ce.value {
                SetValue::AddColumn { minus, .. } => Some(Added {
                    base: read.pop(),
                    times: if minus { -1 } else { 1 },
                }),
                _ => None,
            };
            writes.insert(
                (i, col),
                vec![Choice {
                    val: Val::Null,
                    guard: None,
                    from: None,
                    copy: from,
                    sum,
                }],
            );
        }
        // A copy from a column the step also copies would need an order between them.
        for (_, _, at, scol) in &copied {
            if let At::Param(q) = at {
                if copied.iter().any(|(i, c, ..)| i == q && c == scol) {
                    return out("a copy from a column the step copies");
                }
            }
        }
        for ((i, col), options) in &mut writes {
            let c = &ents[params[*i].ent].cols[*col];
            options.retain(|o| o.copy.is_some() || c.takes(&o.val));
        }
        b.check()?;
        let copies_parent = |j: usize| copied.iter().any(|(.., at, _)| *at == At::Parent(j));
        if !b.paths.is_empty() && (0..b.parents.len()).any(copies_parent) {
            return out("an .along guard beside a copy from a parent");
        }
        let ActBuilder { parents, paths, .. } = b;
        let binds = (0..parents.len())
            .filter(|&j| params[parents[j].param].kind == Kind::Create || copies_parent(j))
            .collect();
        Ok(Act {
            name: m.use_cases[uc].id.clone(),
            parents,
            params,
            link,
            guard,
            writes: (writes.into_iter())
                .map(|((i, col), cs)| (i, col, cs))
                .collect(),
            run: None,
            paths,
            binds,
        })
    }

    /// The guard `cond`'s `holds` body gives a step: its reads, or with `.along(..)` its path.
    fn guard(&self, ents: &[Ent], b: &mut ActBuilder, cond: ConditionKey) -> Result<Guard, Why> {
        match self.along_body(ents, cond)? {
            Some(along) => Ok(vec![b.along(&along)?]),
            None => b.resolve(self.body(ents, cond)?),
        }
    }

    /// The path of `cond`'s `holds` body with `.along(..)`, plain or ending in a brace, and its
    /// atoms per entity; `None` for a body without it.
    fn along_body(&self, ents: &[Ent], cond: ConditionKey) -> Result<Option<AlongBody>, Why> {
        let Some(body) = &self.model.conditions[cond].body else {
            return Ok(None);
        };
        let CrossConstraintScope::RelationPath {
            path, branches, by, ..
        } = &body.along
        else {
            return Ok(None);
        };
        if !body.by.is_empty() {
            return out("a holds body with .role");
        }
        if !by.is_empty() {
            return out("an .along path with .role");
        }
        if !body.quantifiers.is_empty() {
            return out("a quantified holds body with .along");
        }
        let path: Vec<usize> = path.iter().map(|k| self.ent_of[k]).collect();
        if path.len() < 2 {
            return out("an .along path of one entity");
        }
        if (1..path.len()).any(|i| path[..i].contains(&path[i])) {
            return out("an .along path that names an entity twice");
        }
        // A braced entity joins from the entity before the brace, any other from the one
        // before it.
        let brace = path.len() - branches;
        let from = (1..path.len())
            .map(|i| if i >= brace { brace - 1 } else { i - 1 })
            .collect();
        let mut atoms: Vec<(usize, Vec<Expr>)> = Vec::new();
        for c in &body.conds {
            let (e, x) = self.cross(ents, c)?;
            match atoms.iter_mut().find(|(y, _)| *y == e) {
                Some((_, xs)) => xs.push(x),
                None => atoms.push((e, vec![x])),
            }
        }
        let atoms = (atoms.into_iter())
            .map(|(e, xs)| (e, Expr::And(xs)))
            .collect();
        Ok(Some(AlongBody { path, from, atoms }))
    }

    fn rules(&self, ents: &[Ent]) -> Result<Vec<Rule>, Why> {
        let m = self.model;
        let mut rules = Vec::new();
        let ent = |k: EntityKey| self.ent_of[&k];
        let when = |r: RuleRef, e: usize| -> Result<Vec<Expr>, Why> {
            let mut out = Vec::new();
            for g in m.rule_guards.iter().filter(|g| g.rule == r) {
                out.extend(self.local_body(ents, e, g.condition)?);
            }
            Ok(out)
        };
        for (i, r) in m.forbidden_constraints.iter().enumerate() {
            let e = ent(r.entity);
            let mut conds = self.local(ents, e, &r.conditions)?;
            conds.extend(when(RuleRef::Forbidden(i), e)?);
            rules.push(Rule {
                name: format!("Forbidden_{}_{i}", ents[e].name),
                body: Body::Row(e, Expr::Not(Box::new(Expr::And(conds)))),
            });
        }
        for (i, r) in m.entity_invariants.iter().enumerate() {
            let e = ent(r.entity);
            let mut guards = self.local(ents, e, &r.guards)?;
            guards.extend(when(RuleRef::Invariant(i), e)?);
            let then = self.local(ents, e, &r.requireds)?;
            rules.push(Rule {
                name: format!("Inv_{}_{i}", ents[e].name),
                body: Body::Row(
                    e,
                    Expr::Or(vec![
                        Expr::Not(Box::new(Expr::And(guards))),
                        Expr::And(then),
                    ]),
                ),
            });
        }
        for (i, r) in m.required_constraints.iter().enumerate() {
            let e = ent(r.entity);
            rules.push(Rule {
                name: format!("Required_{}_{i}", ents[e].name),
                body: Body::Row(e, Expr::And(self.local(ents, e, &r.conditions)?)),
            });
        }
        for (i, r) in m.exclusive_constraints.iter().enumerate() {
            let e = ent(r.entity);
            let conds = self.local(ents, e, &r.conditions)?;
            let mut pairs = Vec::new();
            for x in 0..conds.len() {
                for y in x + 1..conds.len() {
                    pairs.push(Expr::And(vec![conds[x].clone(), conds[y].clone()]));
                }
            }
            rules.push(Rule {
                name: format!("Exclusive_{}_{i}", ents[e].name),
                body: Body::Row(e, Expr::Not(Box::new(Expr::Or(pairs)))),
            });
        }
        for (i, r) in m.quantifier_constraints.iter().enumerate() {
            if !matches!(r.along, CrossConstraintScope::GlobalProduct) {
                return out("a quantifier rule with .along");
            }
            let e = ent(r.anchor);
            let mut guards = vec![self.on_one(ents, e, &r.guards)?];
            guards.extend(when(RuleRef::Quantifier(i), e)?);
            rules.push(Rule {
                name: format!("Quantifier_{}_{i}", ents[e].name),
                body: Body::Quant(e, Expr::And(guards), self.quant(ents, e, &r.quantifier)?),
            });
        }
        for (key, entity) in &m.entities {
            let e = ent(key);
            for c in &entity.columns {
                for (i, check) in c.check_constraints.iter().enumerate() {
                    rules.push(Rule {
                        name: format!("Check_{}_{}_{i}", entity.id, c.name),
                        body: Body::Row(e, self.check(ents, e, &check.expr)?),
                    });
                }
            }
        }
        Ok(rules)
    }

    /// The rules each key adds (D16; state-derivation.md, "Checks"), named
    /// `<Kind>_<Child>_<role>` with the key's role or its parent's id.
    fn key_rules(
        &self,
        ents: &[Ent],
        created: &impl Fn(EntityKey) -> bool,
        deleted: &impl Fn(EntityKey) -> bool,
        rules: &mut Vec<Rule>,
    ) {
        let m = self.model;
        for (c, ent) in ents.iter().enumerate() {
            for (k, key) in ent.keys.iter().enumerate() {
                let fk = (m.foreign_keys())
                    .find(|(id, _)| id.index() == key.fk)
                    .map(|(_, fk)| fk)
                    .expect("a key the reader took from the model");
                let name = |kind: &str| format!("{kind}_{}_{}", ent.name, m.key_role(fk));
                if fk.unique() {
                    rules.push(Rule {
                        name: name("Unique"),
                        body: Body::Unique(c, k),
                    });
                }
                if fk.children.min == Min::One {
                    rules.push(Rule {
                        name: name("MinCard"),
                        body: Body::MinCard(c, k),
                    });
                }
                if let (Some(most), Max::Many) = (fk.children.most, fk.children.max) {
                    rules.push(Rule {
                        name: name("MaxCard"),
                        body: Body::MaxCard(c, k, usize::from(most)),
                    });
                }
                // None for a pre-existing child of a created parent on a mandatory key, which
                // starts naming a parent slot that is absent (D4); under `.optional()` it starts
                // unlinked.
                let child_pre = !created(fk.child);
                let absent_start = child_pre && created(fk.parent) && !key.optional;
                if key.restricts && deleted(fk.parent) && !absent_start {
                    rules.push(Rule {
                        name: name("DanglingKey"),
                        body: Body::Dangling(c, k),
                    });
                }
            }
        }
    }

    fn check(&self, ents: &[Ent], e: usize, x: &CheckExpr) -> Result<Expr, Why> {
        Ok(match x {
            CheckExpr::Cmp(p) => self.prop(ents, e, p)?,
            CheckExpr::Not(a) => Expr::Not(Box::new(self.check(ents, e, a)?)),
            CheckExpr::And(a, b) => {
                Expr::And(vec![self.check(ents, e, a)?, self.check(ents, e, b)?])
            }
            CheckExpr::Or(a, b) => Expr::Or(vec![self.check(ents, e, a)?, self.check(ents, e, b)?]),
        })
    }
}

/// Resolves which row each guard of one action reads (D6, "Conditions as guards").
struct ActBuilder<'a> {
    ents: &'a [Ent],
    params: &'a [Param],
    /// The entities other steps of the run write: a read of one is refused (D10 binds it as
    /// an `Earlier` row, which this interpreter does not read).
    foreign: &'a [usize],
    parents: Vec<ParentParam>,
    /// Every `Child` and `Free` read, to check once all parents are known.
    reads: Vec<At>,
    /// Per quantifier, the entity it hangs off and the entity it counts.
    quants: Vec<(usize, usize)>,
    /// The `.along(..)` paths read so far (`Act::paths`).
    paths: Vec<Vec<Node>>,
    /// The entities of `.along` paths read on a witness, to check once all parents are known.
    witnesses: Vec<usize>,
}

impl ActBuilder<'_> {
    /// The reads of a body's atoms, grouped by entity.
    fn resolve(&mut self, groups: Vec<(usize, Expr, Vec<Quant>)>) -> Result<Guard, Why> {
        let mut g = Vec::new();
        for (x, body, quants) in groups {
            let at = self.at(x)?;
            for q in &quants {
                // A created row's owner is the step's, not the pre-state's.
                let created = matches!(at, At::Param(i) if self.params[i].kind == Kind::Create);
                if created && matches!(q.linked, Linked::Up(_)) {
                    return out("a quantifier over the parent of a row the step creates");
                }
                self.quants.push((x, q.ent));
            }
            if matches!(at, At::Child { .. } | At::Free(_)) {
                // Atoms on one such entity share one row within a body; two bodies that read
                // it are outside the subset.
                if self.reads.contains(&at) {
                    return out("two guards that read one row the step does not write");
                }
                self.reads.push(at.clone());
            }
            g.push(Read { at, body, quants });
        }
        Ok(g)
    }

    fn at(&mut self, x: usize) -> Result<At, Why> {
        if self.foreign.contains(&x) {
            return out("a read of a row another step of the run writes");
        }
        if let Some(i) = self.params.iter().position(|p| p.ent == x) {
            return Ok(At::Param(i));
        }
        // A parent of a written row, through its key.
        let up: Vec<(usize, usize)> = (self.params.iter().enumerate())
            .flat_map(|(i, p)| {
                (self.ents[p.ent].keys.iter().enumerate())
                    .filter(move |(_, k)| k.parent == x)
                    .map(move |(k, _)| (i, k))
            })
            .collect();
        // A child of a written row, through its key.
        let down: Vec<(usize, usize)> = (self.ents[x].keys.iter().enumerate())
            .filter_map(|(k, key)| {
                let i = self.params.iter().position(|p| p.ent == key.parent)?;
                Some((k, i))
            })
            .collect();
        match (up.as_slice(), down.as_slice()) {
            ([(i, k)], []) => {
                let pp = ParentParam { param: *i, key: *k };
                let j = match self.parents.iter().position(|p| *p == pp) {
                    Some(j) => j,
                    None => {
                        self.parents.push(pp);
                        self.parents.len() - 1
                    }
                };
                Ok(At::Parent(j))
            }
            ([], [(k, i)]) => Ok(At::Child {
                ent: x,
                key: *k,
                param: *i,
            }),
            ([], []) => Ok(At::Free(x)),
            _ => out("a guard read that several keys join to the step's rows"),
        }
    }

    /// The read of a `holds` body along a path (D6), plain or branching: one node per path
    /// entity, each but the first linked to the node `from` names by the one key between
    /// them, and no other link. A path entity the step writes is its row. Any other is the
    /// parent row the step binds for it: a created row's parent on the key of a hop from it
    /// (bound as D7 binds the parent a guard reads, on an `.optional()` key too), on a
    /// mandatory key, or the parent a guard reads; with none, a witness, some present row of
    /// the pre-state.
    fn along(&mut self, along: &AlongBody) -> Result<Read, Why> {
        let AlongBody { path, from, atoms } = along;
        // An entity the body compares off the path is a node of its own, linked to none.
        let mut ents = path.clone();
        ents.extend(atoms.iter().map(|(e, _)| *e).filter(|e| !path.contains(e)));
        if ents.iter().any(|x| self.foreign.contains(x)) {
            return out("a read of a row another step of the run writes");
        }
        let param = |x: usize| self.params.iter().position(|p| p.ent == x);
        let mut links = vec![None];
        for (i, &f) in from.iter().enumerate() {
            links.push(Some((f, hop(self.ents, path[f], path[i + 1])?)));
        }
        // A hop from a row the step creates to its parent binds that parent, unless the
        // parent is the other row the step writes, which the key between them names (D7).
        for (n, link) in links.iter().enumerate() {
            let Some((f, h)) = *link else { continue };
            let (child, key, parent) = match h {
                Hop::Up(k) => (f, k, n),
                Hop::Down(k) => (n, k, f),
            };
            if param(path[parent]).is_some() {
                continue;
            }
            let created = param(path[child]).filter(|&i| self.params[i].kind == Kind::Create);
            if let Some(i) = created {
                let pp = ParentParam { param: i, key };
                if !self.parents.contains(&pp) {
                    self.parents.push(pp);
                }
            }
        }
        let mut nodes: Vec<Node> = Vec::new();
        for (n, &x) in ents.iter().enumerate() {
            let row = match param(x) {
                Some(i) => PathRow::Bound(Bind::Param(i)),
                None => self.parent_row(x)?,
            };
            let body = (atoms.iter().find(|(e, _)| *e == x))
                .map_or(Expr::And(Vec::new()), |(_, b)| b.clone());
            nodes.push(Node {
                row,
                body,
                link: links.get(n).copied().flatten(),
            });
        }
        self.paths.push(nodes);
        Ok(Read {
            at: At::Along(self.paths.len() - 1),
            body: Expr::And(Vec::new()),
            quants: Vec::new(),
        })
    }

    /// A path entity the step does not write: the one parent row of that entity the step
    /// binds, or a witness, which `check` refuses once a parent row of the entity is bound.
    fn parent_row(&mut self, x: usize) -> Result<PathRow, Why> {
        let of = |pp: &ParentParam| self.ents[self.params[pp.param].ent].keys[pp.key].parent;
        let found: Vec<usize> = (0..self.parents.len())
            .filter(|&j| of(&self.parents[j]) == x)
            .collect();
        let created = (found.iter())
            .filter(|&&j| self.params[self.parents[j].param].kind == Kind::Create)
            .count();
        match found.as_slice() {
            [] => {
                self.witnesses.push(x);
                Ok(PathRow::Witness(x))
            }
            [j] => Ok(PathRow::Bound(Bind::Parent(*j))),
            _ if created > 1 => out("an .along path entity two created rows have as parent"),
            _ => out("an .along entity that several parent rows of the step could be"),
        }
    }

    /// A `Child` or `Free` read has no key to a parent row the step reads: such a read is
    /// joined to it, a reading this interpreter does not restate.
    fn check(&self) -> Result<(), Why> {
        let parent_ents: BTreeSet<usize> = (self.parents.iter())
            .map(|pp| self.ents[self.params[pp.param].ent].keys[pp.key].parent)
            .collect();
        if (self.witnesses.iter()).any(|x| parent_ents.contains(x)) {
            return out(
                "an .along entity read on any row that is also a parent row the step reads",
            );
        }
        for at in &self.reads {
            let x = match at {
                At::Child { ent, .. } | At::Free(ent) => *ent,
                _ => continue,
            };
            let joined = (self.ents[x].keys.iter()).any(|k| parent_ents.contains(&k.parent))
                || (parent_ents.iter()).any(|&p| self.ents[p].keys.iter().any(|k| k.parent == x));
            if joined {
                return out("a guard read that a key joins to a parent row the step reads");
            }
        }
        // A counted entity is joined to no row the step binds but the one it hangs off.
        let bound: BTreeSet<usize> = (self.params.iter().map(|p| p.ent))
            .chain(parent_ents.iter().copied())
            .collect();
        for &(x, r) in &self.quants {
            let joined = (bound.iter().filter(|&&b| b != x && b != r)).any(|&b| {
                self.ents[r].keys.iter().any(|k| k.parent == b)
                    || self.ents[b].keys.iter().any(|k| k.parent == r)
            });
            if joined {
                return out("a quantifier whose rows a key joins to another row the step binds");
            }
        }
        Ok(())
    }
}

/// How a row of entity `to` joins the row of `from` before it on a path: the one key between
/// them, either way.
fn hop(ents: &[Ent], from: usize, to: usize) -> Result<Hop, Why> {
    let up = ents[from].keys.iter().position(|k| k.parent == to);
    let down = ents[to].keys.iter().position(|k| k.parent == from);
    match (up, down) {
        (Some(k), None) => Ok(Hop::Up(k)),
        (None, Some(k)) => Ok(Hop::Down(k)),
        (None, None) => out("an .along hop no key joins"),
        (Some(_), Some(_)) => out("an .along hop no one key joins"),
    }
}

/// The right-hand side of a comparison, from either model form.
enum Rhs0<'a> {
    Value(&'a EffectValue),
    Int(i64),
    Values(&'a [EffectValue]),
    Column(&'a str),
    Now,
}

/// What `entity X @per(Parent)` means, read off this interpreter's own entities rather than
/// taken from `analysis::per` (docs/theory/semantics.md, "Entities per parent"): `X` is
/// pre-existing, has as many slots as `Parent`, starts slot `i` under parent slot `i` on a
/// mandatory 1:1 key (D4, Identity), and its `status` is an Enum whose first value and base
/// are `none`. So every initial state has exactly one present `X` row per parent slot, at
/// `none`, linked to it. A model the expansion gives anything else is refused, with a reason
/// that starts `@per`, which the `@per` sweep counts as a failure.
fn per_start(
    m: &SemanticModel,
    ent_of: &HashMap<EntityKey, usize>,
    ents: &[Ent],
) -> Result<(), Why> {
    for pk in &m.per_keys {
        let (x, parent) = (&ents[ent_of[&pk.entity]], ent_of[&pk.parent]);
        let fail = |what: &str| out(format!("@per on {}: {what}", x.name));
        if !x.pre_existing {
            return fail("created or deleted");
        }
        if x.slots != ents[parent].slots {
            return fail("other slots than its parent");
        }
        let key = x.keys.iter().find(|k| k.fk == pk.fk.index());
        let identity =
            key.is_some_and(|k| k.parent == parent && !k.optional && k.start == Start::Identity);
        let unique = m.foreign_keys[pk.fk.index()].unique();
        if !identity || !unique {
            return fail("no mandatory 1:1 key with an Identity start");
        }
        let status = x.cols.iter().find(|c| c.name == "status");
        let starts = status.is_some_and(|c| match &c.ty {
            Ty::Enum(vs) => {
                vs.first().is_some_and(|v| v == "none") && c.base == Val::Enum("none".into())
            }
            _ => false,
        });
        if !starts {
            return fail("no status that starts at `none`");
        }
    }
    Ok(())
}

/// The declared value `name` names, matched exactly or else ignoring ASCII case.
fn enum_value(values: &[String], name: &str) -> Option<String> {
    (values.iter().find(|v| *v == name))
        .or_else(|| values.iter().find(|v| v.eq_ignore_ascii_case(name)))
        .cloned()
}

/// A `@default` as written: `true`, `false`, an integer, or an Enum value.
fn parse_default(d: &str) -> EffectValue {
    match d {
        "true" => EffectValue::Bool(true),
        "false" => EffectValue::Bool(false),
        _ => match d.parse::<i64>() {
            Ok(n) => EffectValue::Int(n),
            Err(_) => EffectValue::EnumVariant(d.to_string()),
        },
    }
}

/// The columns the temporal properties mention: each atom's column and the column on its
/// right, and the columns of `unchanged`. D2 names every one of them. The reading is
/// `build/naming.rs`'s, written again here from the model; the reference does not call it.
fn property_columns(m: &SemanticModel) -> Vec<(EntityKey, &str)> {
    let mut out = Vec::new();
    for p in &m.temporal_properties {
        if let TemporalFormula::Unchanged { columns, .. } = &p.formula {
            out.extend(columns.iter().map(|c| (c.entity, c.column.as_str())));
        }
        let mut stack: Vec<&TemporalExpr> = p.formula.exprs();
        while let Some(x) = stack.pop() {
            match x {
                TemporalExpr::Atom(a) => {
                    out.push((a.entity, a.column.as_str()));
                    if let TemporalRhs::Column { entity, column } = &a.rhs {
                        out.push((*entity, column.as_str()));
                    }
                }
                TemporalExpr::Not(y) => stack.push(y),
                TemporalExpr::And(y, z) | TemporalExpr::Or(y, z) => {
                    stack.push(y);
                    stack.push(z);
                }
            }
        }
    }
    out
}

/// The Int-typed columns something reads or writes as a number: an Int literal written or
/// compared, an ordered comparison, or a comparison with another Int-typed column, in a
/// `sets`, a rule, a `@check`, an applied or `.when` condition body, or a property. D2 makes
/// every other `@null` Int-typed column null or present. The reading is `build/naming.rs`'s,
/// written again here from the model; the reference does not call it.
fn numbers(m: &SemanticModel) -> Said {
    let mut out = Said::default();
    let int_typed = |e: EntityKey, col: &str| {
        m.entities[e].columns.iter().any(|c| {
            c.name == col
                && matches!(
                    c.col_type,
                    ColumnType::Int
                        | ColumnType::Money
                        | ColumnType::Decimal
                        | ColumnType::Date
                        | ColumnType::DateTime
                )
        })
    };
    for ce in &m.column_effects {
        match &ce.value {
            SetValue::Value(v) => out.value(ce.entity, &ce.column, v),
            SetValue::Add(_) => out.num(ce.entity, &ce.column),
            SetValue::AddColumn { .. } => {
                out.num(ce.entity, &ce.column);
                for source in ce.value.sources() {
                    out.num(source.entity, &source.column);
                }
            }
            _ => {}
        }
        for source in ce.value.sources() {
            out.same((ce.entity, &ce.column), (source.entity, &source.column));
        }
    }
    let rules = (m.forbidden_constraints.iter())
        .chain(&m.required_constraints)
        .chain(&m.exclusive_constraints)
        .map(|r| (r.entity, &r.conditions))
        .chain(
            (m.entity_invariants.iter())
                .flat_map(|r| [(r.entity, &r.guards), (r.entity, &r.requireds)]),
        );
    for (e, conds) in rules {
        for c in conds {
            match c {
                EntityCondition::Equals { column, value } => out.value(e, column, value),
                EntityCondition::Comparison(p) => local_prop(e, p, &mut out),
            }
        }
    }
    for (e, entity) in &m.entities {
        for c in &entity.columns {
            for check in &c.check_constraints {
                for p in check.expr.comparisons() {
                    local_prop(e, p, &mut out);
                }
            }
        }
    }
    let quantified = (m.quantifier_constraints.iter())
        .flat_map(|q| q.guards.iter().chain(&q.quantifier.conditions));
    for c in quantified {
        cross_numbers(c, &int_typed, &mut out);
    }
    let applied = (m.relations.iter()).filter_map(|r| match (&r.kind, &r.from) {
        (RelKind::AppliesTo, NodeRef::Condition(c)) => Some(*c),
        _ => None,
    });
    let whens = (m.column_effects.iter().filter_map(|c| c.guard))
        .chain(m.state_transitions.iter().filter_map(|t| t.guard))
        .chain(m.rule_guards.iter().map(|g| g.condition))
        .chain((m.column_choices.iter()).flat_map(|c| c.values.iter().filter_map(|v| v.guard)));
    for ck in applied.chain(whens) {
        let Some(body) = &m.conditions[ck].body else {
            continue;
        };
        for c in body.read_conditions() {
            cross_numbers(c, &int_typed, &mut out);
        }
    }
    let mut stack: Vec<&TemporalExpr> = (m.temporal_properties.iter())
        .flat_map(|p| p.formula.exprs())
        .collect();
    while let Some(x) = stack.pop() {
        match x {
            TemporalExpr::Atom(a) => match &a.rhs {
                TemporalRhs::Value(v) if !a.op.is_ordered() || is_int(v) => {
                    out.value(a.entity, &a.column, v)
                }
                TemporalRhs::Values(vs) => {
                    vs.iter().for_each(|v| out.value(a.entity, &a.column, v))
                }
                TemporalRhs::Column { entity, column } => {
                    for (e, col) in [(a.entity, &a.column), (*entity, column)] {
                        if a.op.is_ordered() || int_typed(e, col) {
                            out.num(e, col);
                        }
                    }
                    out.against((a.entity, &a.column), (*entity, column));
                }
                _ => out.num(a.entity, &a.column),
            },
            TemporalExpr::Not(y) => stack.push(y),
            TemporalExpr::And(y, z) | TemporalExpr::Or(y, z) => {
                stack.push(y);
                stack.push(z);
            }
        }
    }
    out
}

/// What the model says of its Int-typed columns.
#[derive(Default)]
struct Said {
    columns: HashSet<(EntityKey, String)>,
    /// Each literal beside the column it is written to or compared with.
    literals: Vec<((EntityKey, String), i64)>,
    /// Column pairs that a copy, a sum or a comparison joins.
    same: Vec<((EntityKey, String), (EntityKey, String))>,
    /// The unordered pairs of `same` that a comparison joins.
    against: HashSet<BTreeSet<(EntityKey, String)>>,
}

impl Said {
    fn num(&mut self, e: EntityKey, col: &str) {
        self.columns.insert((e, col.to_string()));
    }

    fn value(&mut self, e: EntityKey, col: &str, v: &EffectValue) {
        if let EffectValue::Int(n) = v {
            self.num(e, col);
            self.literals.push(((e, col.to_string()), *n));
        }
    }

    fn same(&mut self, a: (EntityKey, &str), b: (EntityKey, &str)) {
        self.same
            .push(((a.0, a.1.to_string()), (b.0, b.1.to_string())));
    }

    fn against(&mut self, a: (EntityKey, &str), b: (EntityKey, &str)) {
        self.same(a, b);
        let pair = [a, b].map(|(e, c)| (e, c.to_string()));
        self.against.insert(BTreeSet::from(pair));
    }
}

/// D2: `W`, the numbers past `top` the columns of `group` hold when no caller chooses one. `k` is
/// the greatest constant: an addition reads no number past it. `None` where they are more than 64.
fn worked(
    m: &SemanticModel,
    numeric: &HashSet<(EntityKey, String)>,
    group: &[(EntityKey, String)],
    k: i64,
    top: i64,
) -> Option<BTreeSet<i64>> {
    // Each pair is a number and the place in `group` of the column that holds it.
    let mut held: BTreeSet<(usize, i64)> = BTreeSet::new();
    let place = |e: EntityKey, c: &str| group.iter().position(|(x, y)| *x == e && y == c);
    let column = |at: usize| {
        let (e, name) = &group[at];
        let column = m.entities[*e].columns.iter().find(|c| c.name == *name);
        column.filter(|c| c.derived_expr.is_none() && numeric.contains(&group[at]))
    };
    for at in 0..group.len() {
        let Some(c) = column(at) else { continue };
        let given = c.default_val.as_deref().and_then(|d| d.parse::<i64>().ok());
        let least = c.range.as_ref().and_then(|r| r.min.as_ref()?.whole());
        let first = (least.unwrap_or(0).max(0)..).take(2).find(|n| {
            let range = c.range.as_ref();
            range.is_none_or(|r| r.min.is_none() || r.contains(&Number::from(*n)))
        });
        let start = given.or(first.filter(|_| !c.is_nullable));
        held.extend(start.map(|n| (at, n)));
    }
    for ce in &m.column_effects {
        if let (SetValue::Value(EffectValue::Int(n)), Some(at)) =
            (&ce.value, place(ce.entity, &ce.column))
        {
            held.extend(column(at).map(|_| (at, *n)));
        }
    }
    held.retain(|(_, n)| (0..=i64::from(i32::MAX)).contains(n));
    let mut new: Vec<(usize, i64)> = held.iter().copied().collect();
    while !new.is_empty() {
        let past: BTreeSet<i64> = held.iter().map(|(_, n)| *n).filter(|n| *n > top).collect();
        if past.len() > 64 {
            return None;
        }
        let in_column = |at: usize| held.iter().filter(move |(c, _)| *c == at).map(|(_, n)| *n);
        new.clear();
        for ce in &m.column_effects {
            let Some(to) = place(ce.entity, &ce.column) else {
                continue;
            };
            let mut give = |n: i64| {
                let range = column(to).and_then(|c| c.range.as_ref());
                let takes = range.is_none_or(|r| r.contains(&Number::from(n)));
                if takes && (0..=i64::from(i32::MAX)).contains(&n) && !held.contains(&(to, n)) {
                    new.push((to, n));
                }
            };
            let sum = |x: i64, y: i64| (x <= k && y <= k).then_some(x + y);
            match &ce.value {
                SetValue::Copy(s) => {
                    let from = place(s.entity, &s.column).into_iter().flat_map(in_column);
                    from.for_each(give);
                }
                SetValue::Add(by) => {
                    let all = in_column(to).filter_map(|n| match *by < 0 {
                        true => Some(n + by),
                        false => sum(n, *by),
                    });
                    all.for_each(give);
                }
                SetValue::AddColumn {
                    base,
                    amount,
                    minus,
                } => {
                    let x = match base {
                        Some(b) => place(b.entity, &b.column),
                        None => Some(to),
                    };
                    let y = place(amount.entity, &amount.column);
                    let (Some(x), Some(y)) = (x, y) else { continue };
                    for x in in_column(x) {
                        for y in in_column(y) {
                            let n = if *minus { Some(x - y) } else { sum(x, y) };
                            n.into_iter().for_each(&mut give);
                        }
                    }
                }
                _ => {}
            }
        }
        held.extend(new.iter().copied());
    }
    let past = held.into_iter().map(|(_, n)| n).filter(|n| *n > top);
    Some(past.collect())
}

/// D2: the numbers past `m` a column holds. A literal `k >= m` of the column, or of one that
/// `same` leads to, gives the numbers from `k - d` to `k + d`, where `d` is one more than the pairs
/// of those columns that are compared; a `@default` gives itself; and a `@range` with
/// no integer in `0..=m` its two lowest and its highest. What the steps make of the numbers the
/// model writes (`worked`) is held too. Where a variable's 256 values do not hold all, those of the steps
/// go; then `d` is 1, and then 0. It is worked out here from the columns
/// outward, and calls nothing of `build/constants.rs`.
fn constants(m: &SemanticModel, said: &Said, top: i64) -> HashMap<(EntityKey, String), Vec<i64>> {
    let own = |at: &(EntityKey, String), d: i64| -> Vec<i64> {
        let literals = said.literals.iter().filter(|(c, k)| c == at && *k >= top);
        let mut own: Vec<i64> = literals.flat_map(|(_, k)| k - d..=k + d).collect();
        let column = m.entities[at.0].columns.iter().find(|c| c.name == at.1);
        if let Some(c) = column.filter(|_| said.columns.contains(at)) {
            own.extend(c.default_val.as_deref().and_then(|d| d.parse::<i64>().ok()));
            if let Some(range) = &c.range {
                let holds = |n: i64| range.contains(&Number::from(n));
                let least = (range.min.as_ref()).and_then(|min| min.whole());
                let least = least.map(|n| if holds(n) { n } else { n + 1 });
                if let Some(least) = least.filter(|n| *n > top && !(0..=top).any(holds)) {
                    let most = range.max.as_ref().and_then(|max| max.whole());
                    own.extend(
                        [least, least + 1, most.unwrap_or(least)]
                            .into_iter()
                            .filter(|n| holds(*n)),
                    );
                }
            }
        }
        own
    };
    let mut out = HashMap::new();
    let ends = said.same.iter().flat_map(|(a, b)| [a, b]);
    for start in said
        .columns
        .iter()
        .chain(said.literals.iter().map(|(c, _)| c))
        .chain(ends)
    {
        let mut group = vec![start.clone()];
        let mut i = 0;
        while let Some(at) = group.get(i).cloned() {
            for (a, b) in &said.same {
                for (x, y) in [(a, b), (b, a)] {
                    if *x == at && !group.contains(y) {
                        group.push(y.clone());
                    }
                }
            }
            i += 1;
        }
        let against = (said.against.iter()).filter(|pair| pair.iter().all(|c| group.contains(c)));
        let d = 1 + against.count() as i64;
        let past = |d: i64| {
            let all = group.iter().flat_map(|c| own(c, d));
            let past: BTreeSet<i64> = all
                .filter(|n| *n > top && *n <= i64::from(i32::MAX))
                .collect();
            past
        };
        // Null, `0..=top` and these have to fit.
        let fits = |past: &BTreeSet<i64>| top + 2 + past.len() as i64 <= 256;
        // A `@default` in the range is no constant.
        let line = |n: &i64| {
            *n > top
                || said
                    .literals
                    .iter()
                    .any(|(c, k)| k == n && group.contains(c))
        };
        let k = (group.iter().flat_map(|c| own(c, 0))).filter(line).max();
        let all = k.and_then(|k| {
            let mut all = worked(m, &said.columns, &group, k, top)?;
            all.extend(past(d));
            Some(all)
        });
        let past = (all.into_iter())
            .chain([d, 1].into_iter().map(past))
            .find(fits);
        let past = past.unwrap_or_else(|| {
            let alone = group.iter().flat_map(|c| own(c, 0));
            let held = |n: &i64| *n > top && *n <= i64::from(i32::MAX);
            alone.filter(held).collect()
        });
        let held = |c: &&crate::model::ModelColumn| c.name == start.1 && c.derived_expr.is_none();
        if !past.is_empty() && m.entities[start.0].columns.iter().any(|c| held(&c)) {
            out.insert(start.clone(), past.into_iter().collect());
        }
    }
    out
}

/// `numbers` for one comparison of a condition body or a quantifier rule.
fn cross_numbers(
    c: &CrossEntityCondition,
    int_typed: &impl Fn(EntityKey, &str) -> bool,
    out: &mut Said,
) {
    match c {
        CrossEntityCondition::Equals { column, value } => {
            out.value(column.entity, &column.column, value)
        }
        CrossEntityCondition::Comparison(p) => match &p.rhs {
            CrossCmpRhs::Column(o) => {
                for (e, col) in [(p.lhs.entity, &p.lhs.column), (o.entity, &o.column)] {
                    if p.op.is_ordered() || int_typed(e, col) {
                        out.num(e, col);
                    }
                }
                out.against((p.lhs.entity, &p.lhs.column), (o.entity, &o.column));
            }
            CrossCmpRhs::Value(v) => out.value(p.lhs.entity, &p.lhs.column, v),
            CrossCmpRhs::Values(vs) => {
                (vs.iter()).for_each(|v| out.value(p.lhs.entity, &p.lhs.column, v))
            }
            CrossCmpRhs::IntLit(n) => out.value(p.lhs.entity, &p.lhs.column, &EffectValue::Int(*n)),
            _ => out.num(p.lhs.entity, &p.lhs.column),
        },
        _ => {}
    }
}

fn is_int(v: &EffectValue) -> bool {
    matches!(v, EffectValue::Int(_))
}

/// `numbers` for one comparison of a rule or `@check` on entity `e`.
fn local_prop(e: EntityKey, p: &ComparisonProp, out: &mut Said) {
    match &p.rhs {
        CmpRhs::Value(v) => out.value(e, &p.lhs_column, v),
        CmpRhs::Values(vs) => vs.iter().for_each(|v| out.value(e, &p.lhs_column, v)),
        CmpRhs::IntLit(n) => out.value(e, &p.lhs_column, &EffectValue::Int(*n)),
        CmpRhs::Column(c) => {
            out.num(e, &p.lhs_column);
            out.num(e, c);
            out.against((e, &p.lhs_column), (e, c));
        }
        _ => out.num(e, &p.lhs_column),
    }
}
