//! What the service layer needs of a store (docs/design/codegen-skeletons.md): per entity the
//! operations the use cases call, and per action how its rows and lists are loaded, the states
//! it runs from, and which values the service gives. Computed once from the IR, so the three
//! printers agree.

use std::collections::{BTreeMap, BTreeSet};

pub(super) mod batch;
pub(super) mod computed;
pub(super) mod go;
pub(super) mod reads_check;
pub(super) mod rust;
pub mod skeleton;
pub(super) mod ts;
pub mod unlocked;

use rdra_ish_core::model::TypeDetail;

use super::ir::{
    AddedRow, ArgCheck, Assigned, CmpOp, ContractDecl, DomainModel, Expected, Expr, Field,
    FieldType, FnDecl, InputType, Move, Operand, OutKind, PortDecl, PortEntity, PortMethod,
    RecordDecl, Scalar, SumDecl, VariantDecl,
};

/// The names the service layer declares once per module, claimed after the model's names.
const NAMES: [&str; 14] = [
    "Db",
    "StoreTx",
    "TestDb",
    "Stores",
    "RunStore",
    "ServicePort",
    "CheckStores",
    // TypeScript's stand-in for a function of a skeleton nobody has written.
    "Unwritten",
    // Rust's commit store over a transaction, and what the check of the stores needs of one.
    "TxCommit",
    "StoreCheck",
    // Rust's stores of a call that adds several rows.
    "TxBatch",
    "TxRows",
    "TxHeld",
    "TxWrite",
];

/// The section of what only tests call.
const TESTS: &str = "// ── Service tests: what checks the stores and the transactions ──\n\n";

/// Everything the printers print the service layer from.
pub(super) struct Service<'d> {
    pub port: &'d PortDecl,
    pub entities: Vec<EntityStore<'d>>,
    pub actions: Vec<ActionPlan<'d>>,
}

impl Service<'_> {
    /// Whether some action loads a row of `e` as a value of `ty`, and writes it or not.
    pub fn loaded(&self, e: &EntityStore<'_>, ty: &str, writes: bool) -> bool {
        (self.actions.iter())
            .filter(|a| a.writes(self, e) == writes)
            .flat_map(|a| &a.fns[0].rows)
            .any(|r| r.entity == e.port.entity && e.loaded_as(&r.ty) == ty)
    }

    fn entity(&self, name: &str) -> &EntityStore<'_> {
        (self.entities.iter())
            .find(|e| e.port.entity == name)
            .expect("the port names every entity of its methods")
    }

    /// Whether `field` is the whole key of `entity`.
    fn is_key(&self, entity: &str, field: &Field) -> bool {
        let key = self.entity(entity).port.key.column();
        key.is_some_and(|k| k.wire == field.wire)
    }

    /// Whether some call finds a row of `parent` by a key of the row of `child` it loaded
    /// ([`super::ir::RowParam::named_by`]).
    fn names(&self, child: &str, parent: &str) -> bool {
        self.actions.iter().any(|a| {
            let rows = &a.fns[0].rows;
            rows.iter().any(|r| {
                let by = r.named_by.as_ref();
                r.entity == parent && by.is_some_and(|by| rows[by.row].entity == child)
            })
        })
    }

    /// The place of each entity in the order rows are locked: a parent before its children, since
    /// a call that holds a parent goes on to its children. Where a call finds the parent by the
    /// child, every call locks the child first. Those of a cycle keep their order.
    fn ranks(&self) -> Vec<usize> {
        let below = |child: &EntityStore<'_>, parent: &EntityStore<'_>| {
            if self.names(&parent.port.entity, &child.port.entity) {
                return child.port.entity != parent.port.entity;
            }
            child.port.entity != parent.port.entity
                && !self.names(&child.port.entity, &parent.port.entity)
                && (child.port.columns.iter())
                    .any(|c| matches!(&c.ty, FieldType::Id(ty) if *ty == parent.port.key.ty))
        };
        let mut ranks: Vec<Option<usize>> = vec![None; self.entities.len()];
        for rank in 0..ranks.len() {
            let waiting = || (0..ranks.len()).filter(|e| ranks[*e].is_none());
            let free = waiting()
                .find(|e| !waiting().any(|p| below(&self.entities[*e], &self.entities[p])));
            let next = free.or_else(|| waiting().next()).expect("an entity waits");
            ranks[next] = Some(rank);
        }
        ranks.into_iter().flatten().collect()
    }
}

/// The store of one entity: `load`, `insert` and `all` always (the tests call all three), the
/// rest where a use case needs it.
pub(super) struct EntityStore<'d> {
    pub port: &'d PortEntity,
    /// The states, for an entity whose writes name the state the row must still be in.
    pub sum: Option<&'d SumDecl>,
    /// The record, for an entity whose record has a row type of its own ([`RecordDecl::row`]).
    pub record: Option<&'d RecordDecl>,
    /// The columns rows are looked up by.
    pub finders: Vec<&'d Field>,
    /// Per finder that some rows are left out of, by its column, the states of the others
    /// ([`counting`]).
    pub counting: BTreeMap<String, Vec<String>>,
    /// The finders, by column, whose condition no row held by [`ActionPlan::holds`] guards against
    /// a row that joins: the store locks the table.
    pub guarded: BTreeSet<String>,
    /// The finders, by column, whose rows some call changes, so that the store locks them for it.
    pub changed: BTreeSet<String>,
    /// Whether some action reads every row for a condition.
    pub whole: bool,
    /// Whether some action keeps rows from being added below a row of it ([`ActionPlan::holds`]).
    pub hold: bool,
    pub update: bool,
    pub delete: bool,
    /// Whether the id of a deleted row names no other row, so that the store keeps it. A key over
    /// several columns is a fact that may hold again: a student enrolls, withdraws, and enrolls again.
    pub buries: bool,
    /// Whether some action loads a row by its id and leaves it as it is ([`ActionPlan::writes`]).
    pub read: bool,
    /// Whether some action creates a row whose id the store numbers ([`ActionPlan::numbered`]).
    pub numbers: bool,
    /// What the calls that add several rows do with its rows.
    pub batch: Option<batch::Batch>,
    /// The finders that a call asks for the rows below each row of a list: the store may have a
    /// lookup of all the values in one statement.
    pub lookups: Vec<&'d Field>,
    /// Whether some action holds the rows of a list: the store may hold them in one statement.
    pub hold_many: bool,
}

impl EntityStore<'_> {
    /// Whether the id of a deleted row may name another one.
    pub fn again(&self) -> bool {
        self.delete && !self.buries
    }

    /// The states whose rows a finder leaves out, by its column.
    pub fn left_out(&self, finder: &Field) -> Vec<&str> {
        let (Some(sum), Some(counting)) = (self.sum, self.counting.get(&finder.wire)) else {
            return Vec::new();
        };
        let states = sum.variants.iter().map(|v| v.value.wire.as_str());
        states
            .filter(|s| !counting.iter().any(|c| c == s))
            .collect()
    }

    /// What the doc of a finder says of a call that changes the rows it returns.
    pub fn changed_doc(&self, finder: &Field) -> &'static str {
        match self.changed.contains(&finder.wire) {
            true => " A call changes the rows: lock each for a write, in the order of their ids, or two calls can each wait for the other.",
            false => "",
        }
    }

    /// What the doc of a finder says of the rows it may leave out.
    pub fn left_out_doc(&self, finder: &Field) -> String {
        let states = self.left_out(finder);
        let Some(sum) = self.sum.filter(|_| !states.is_empty()) else {
            return String::new();
        };
        format!(
            " It may leave out those whose `{}` is {}: they count in no condition, and no use case takes them back to where they would.",
            sum.tag.wire,
            or(&states)
        )
    }

    /// Whether a store may have members on several rows.
    pub fn several(&self) -> bool {
        self.batch.is_some() || !self.lookups.is_empty() || self.hold_many
    }

    /// The key a row is held by: the lists hold rows by a key of one column alone.
    pub fn held_by(&self) -> &Field {
        self.port
            .key
            .column()
            .expect("a held row has one key column")
    }

    /// The type a row that a core takes as `ty` is loaded as: a state's type is one variant of
    /// the state type.
    pub fn loaded_as(&self, ty: &str) -> &String {
        match self.domain_type() {
            Some(domain) if ty != self.port.ty => domain,
            _ => &self.port.ty,
        }
    }

    /// The domain type its rows convert to: `None` for a record that is its own row.
    pub fn domain_type(&self) -> Option<&String> {
        (self.sum.map(|s| &s.name)).or(self.record.map(|r| &r.name))
    }
}

/// The doc of the method that loads a row its use case leaves as it is: what it returns when
/// there is no row, and the method that stands in for it.
fn read_doc(none: &str, load: &str) -> String {
    format!("The row with this id, or {none}, for a use case that leaves the row as it is. Keep it from being changed or deleted until the transaction ends (`SELECT .. FOR SHARE`). A store without it runs {load}.")
}

/// The doc of the method that keeps rows from being added below a row.
const HOLD_DOC: &str = "Keeps every other transaction from adding a row that refers to the row with this id, until the transaction ends (`SELECT .. FOR UPDATE`, where a foreign key refers to it): a condition reads all of them. A store may leave it out where transactions are serializable or run one at a time.";

/// What a store's method that holds several rows does. `hold`: the one that holds a row.
fn hold_many_doc(hold: &str) -> String {
    format!("Holds the rows with these ids as `{hold}` holds one, in one statement, in the order of their ids. A store without it runs `{hold}` for each.")
}

/// One method of a store, as its language prints it.
pub(super) struct Member {
    pub doc: String,
    pub name: String,
    /// Name and type.
    pub params: Vec<(String, String)>,
    /// What it returns when the store does not fail.
    pub ok: String,
}

impl Member {
    fn new(doc: &str, name: &str, params: &[(&str, String)], ok: &str) -> Self {
        Member {
            doc: doc.to_string(),
            name: name.to_string(),
            params: (params.iter())
                .map(|(n, ty)| ((*n).to_string(), ty.clone()))
                .collect(),
            ok: ok.to_string(),
        }
    }
}

/// One action: a port method, and what comes before its transition function.
pub(super) struct ActionPlan<'d> {
    pub method: &'d PortMethod,
    pub contract: &'d ContractDecl,
    /// Its functions, one per combination of source states.
    pub fns: Vec<&'d FnDecl>,
    /// Per row: the state types it may run from, in the order of the functions; `None` for a
    /// record.
    pub sources: Vec<Option<Vec<&'d str>>>,
    pub lists: Vec<RowList>,
    /// The inputs that are the id of a row it creates: the store numbers one the service leaves
    /// out.
    pub numbered: Vec<Numbered<'d>>,
    /// The steps that add rows to its call (`creates(..).many()`).
    pub more: Vec<MoreRows>,
}

/// The list of further rows a call takes: each runs the step [`Service::actions`]`[plan]` in the
/// call's transaction.
#[derive(Clone, Copy)]
pub(super) struct MoreRows {
    pub plan: usize,
    /// The place of the call's own action.
    pub of: usize,
}

/// The parent row of a call, which each further row adds to: the call returns it as the last
/// row leaves it.
pub(super) struct Total<'d> {
    /// The function of the call, which its dispatcher's outcome may wrap the result of.
    pub call: &'d FnDecl,
    /// The field of the call's result, snake_case.
    pub field: &'d str,
    /// Per function of the step, the field of its result.
    pub from: Vec<(&'d FnDecl, &'d str)>,
}

impl MoreRows {
    pub fn step<'s, 'd>(&self, service: &'s Service<'d>) -> &'s ActionPlan<'d> {
        &service.actions[self.plan]
    }

    /// What the step adds.
    pub fn row<'d>(&self, service: &Service<'d>) -> &'d AddedRow {
        (self.step(service).method.adds.as_ref()).expect("a step that adds a row")
    }

    /// The list among the values, snake_case.
    pub fn field(&self, service: &Service<'_>) -> String {
        format!("more_{}_rows", super::snake(&self.row(service).child))
    }

    /// The type of one row of the list.
    pub fn ty(&self, domain: &DomainModel, service: &Service<'_>) -> String {
        name(domain, &format!("{}Row", self.step(service).method.name))
    }

    /// The rows the step loads but the parent and the rows the parent belongs to, by their place
    /// among its rows.
    pub fn given_rows(&self, service: &Service<'_>) -> Vec<usize> {
        let at = self.row(service).at;
        (0..self.step(service).method.rows.len())
            .filter(|r| *r != at && self.of_call(service, *r).is_none())
            .collect()
    }

    /// The rows it names of each entity, by their places among the step's rows, in the order the
    /// step loads them, with whether it writes them.
    pub fn prefetched(&self, service: &Service<'_>) -> Vec<(usize, Vec<usize>, bool)> {
        let step = self.step(service);
        let given = self.given_rows(service);
        let mut out: Vec<(usize, Vec<usize>, bool)> = Vec::new();
        for r in step.load_order(service) {
            if !given.contains(&r) {
                continue;
            }
            let of = (service.entities.iter())
                .position(|e| e.port.entity == step.fns[0].rows[r].entity)
                .expect("the port names every entity of its methods");
            match out.iter_mut().find(|(e, ..)| *e == of) {
                Some((_, rows, _)) => rows.push(r),
                None => out.push((of, vec![r], step.writes(service, &service.entities[of]))),
            }
        }
        out
    }

    /// The row of the call's own action that the step's row `r` is: one the parent has a key to,
    /// such as the customer whose credit limits an order's total.
    pub fn of_call(&self, service: &Service<'_>, r: usize) -> Option<usize> {
        let at = self.row(service).at;
        let step = self.step(service).fns[0];
        let key = step.checks.iter().find_map(|c| match c {
            ArgCheck::Link {
                child,
                child_field,
                parent,
                ..
            } if (*child, *parent) == (at, r) => Some(&child_field.wire),
            _ => None,
        })?;
        let call = service.actions[self.of].fns[0];
        (call.outputs.iter())
            .filter_map(|o| match &o.kind {
                OutKind::Row { fields, .. } => Some(fields),
                OutKind::Deleted { .. } => None,
            })
            .flatten()
            .find_map(|(f, a)| match a {
                Assigned::ParentId { row, .. }
                    if f.wire == *key && call.rows[*row].entity == step.rows[r].entity =>
                {
                    Some(*row)
                }
                _ => None,
            })
    }

    /// Where the step writes the parent row, which it does to add to it. `None` too where the
    /// call can leave the parent in one of several state types.
    pub fn total<'d>(&self, service: &Service<'d>) -> Option<Total<'d>> {
        let (step, at) = (self.step(service), self.row(service).at);
        let written = |f: &'d FnDecl, param: Option<usize>| {
            (f.outputs.iter()).find_map(|o| match &o.kind {
                OutKind::Row { ty, .. } if Some(o.param) == param => Some((o.name.as_str(), ty)),
                _ => None,
            })
        };
        let from: Vec<(&FnDecl, &str, &String)> = (step.fns.iter())
            .map(|f| written(f, f.rows[at].param).map(|(name, ty)| (*f, name, ty)))
            .collect::<Option<_>>()?;
        let [call] = service.actions[self.of].fns[..] else {
            return None;
        };
        let ty = from.first()?.2;
        let (field, _) = (call.outputs.iter())
            .filter(|o| call.expected(o) == Expected::Absent)
            .find_map(|o| match &o.kind {
                OutKind::Row { ty: t, .. } if t == ty => Some((o.name.as_str(), t)),
                _ => None,
            })?;
        (from.iter().all(|(.., t)| *t == ty)).then(|| Total {
            call,
            field,
            from: from.into_iter().map(|(f, name, _)| (f, name)).collect(),
        })
    }

    pub fn doc(&self, service: &Service<'_>) -> String {
        let doc = format!(
            "The {} rows of the call after its first, each stored in the same transaction.",
            self.row(service).child
        );
        let written = self.written(service);
        if written.is_empty() {
            return doc;
        }
        format!(
            "{doc} Give the first and these in the order of their {} ids: two calls that lock the same rows in different orders can deadlock.",
            written.join(" and ")
        )
    }

    /// The entities of the given rows the step writes.
    fn written(&self, service: &Service<'_>) -> Vec<String> {
        let f = self.step(service).fns[0];
        (self.given_rows(service).into_iter())
            .filter(|r| {
                f.outputs.iter().any(|o| {
                    matches!(o.kind, OutKind::Row { .. }) && Some(o.param) == f.rows[*r].param
                })
            })
            .map(|r| f.rows[r].entity.clone())
            .collect()
    }
}

/// The input that is a new row's id, and the entity of the row.
pub(super) struct Numbered<'d> {
    /// snake_case, as the port method names it.
    pub input: &'d str,
    pub entity: &'d str,
}

impl<'d> ActionPlan<'d> {
    /// The entity whose store numbers the input `name`.
    pub fn numbered_by(&self, name: &str) -> Option<&'d str> {
        (self.numbered.iter())
            .find(|n| n.input == name)
            .map(|n| n.entity)
    }

    /// Whether it is a step of another action's call, which nothing runs by itself.
    pub fn added(&self) -> bool {
        self.method.adds.is_some()
    }

    /// Whether the store can give every value the model leaves open.
    pub fn all_numbered(&self) -> bool {
        self.method.choices.is_empty() && self.numbered.len() == self.values().count()
    }

    /// Whether its call may write, delete or mark a stored row of `e`. A row it creates is not
    /// one it loads.
    pub fn writes(&self, service: &Service<'d>, e: &EntityStore<'_>) -> bool {
        // The further rows of a call are stored in its transaction.
        let call = (service.actions.iter()).filter(|a| {
            a.method.action == self.method.action
                || (a.method.usecase == self.method.usecase && (a.added() || self.added()))
        });
        call.flat_map(|a| &a.fns).any(|f| {
            let marked = (f.marks_out.iter())
                .filter_map(|m| f.rows.iter().find(|r| r.param == Some(m.param)))
                .any(|r| r.entity == e.port.entity);
            marked
                || (f.each.iter().flat_map(|e| e.lists()))
                    .any(|list| f.row(list.elem).entity == e.port.entity)
                || (f.outputs.iter()).any(|o| match &o.kind {
                    OutKind::Deleted { row, .. } => f.row(*row).entity == e.port.entity,
                    OutKind::Row { ty, .. } => is_of(e, ty) && f.expected(o) != Expected::Absent,
                })
        })
    }

    /// Whether its call runs over stores that keep what it writes until its end, since it may
    /// write many rows ([`batch`]).
    pub fn batched(&self) -> bool {
        !self.more.is_empty() || self.fns.iter().any(|f| f.each.is_some())
    }

    /// Whether a function of it changes rows of the list `l`.
    fn changes(&self, l: &RowList) -> bool {
        (self.fns.iter().filter_map(|f| Some((f, f.each.as_ref()?))))
            .any(|(f, each)| each.lists().any(|x| f.inputs[x.input].name == l.name))
    }

    /// Whether the rows of `l` that `source` names are loaded in the order of their ids, each
    /// once: two calls that change the same rows then do not wait for each other.
    pub fn in_order(&self, l: &RowList, source: &Source) -> bool {
        matches!(source, Source::Key { from, .. } if self.several(from)) && self.changes(l)
    }

    /// Whether it loads rows of `e` by their ids.
    fn loads(&self, e: &EntityStore<'_>) -> bool {
        let of = |entity: &str| entity == e.port.entity;
        self.fns[0].rows.iter().any(|r| of(&r.entity))
            || (self.lists.iter().filter(|l| of(&l.entity)))
                .flat_map(|l| &l.sources)
                .any(|s| matches!(s, Source::Key { .. }))
    }

    /// Its rows in the order it loads them: that of [`Service::ranks`], the same in every action,
    /// so two calls that lock the same rows do not wait for each other.
    pub fn load_order(&self, service: &Service<'d>) -> Vec<usize> {
        let rows = &self.fns[0].rows;
        let ranks = service.ranks();
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_by_key(|r| {
            let of = |e: &EntityStore<'_>| e.port.entity == rows[*r].entity;
            service.entities.iter().position(of).map(|e| ranks[e])
        });
        order
    }

    /// [`Self::load_order`] as the steps of the load. A row that another names comes after that one,
    /// and the rows of one step, all of one entity, load in the order of their ids.
    pub fn load_steps(&self, service: &Service<'d>) -> Vec<Vec<usize>> {
        let rows = &self.fns[0].rows;
        let mut waiting = self.load_order(service);
        let mut steps: Vec<Vec<usize>> = Vec::new();
        while !waiting.is_empty() {
            let ready = |r: &usize| {
                let by = rows[*r].named_by.as_ref();
                by.is_none_or(|by| !waiting.contains(&by.row))
            };
            let next = *(waiting.iter().find(|r| ready(r))).expect("a key is of a row before it");
            let beside: Vec<usize> = (waiting.iter().copied())
                .filter(|r| ready(r) && rows[*r].entity == rows[next].entity)
                .collect();
            let step = match beside.iter().any(|r| rows[*r].named_by.is_some()) {
                true => beside,
                false => vec![next],
            };
            waiting.retain(|r| !step.contains(r));
            steps.push(step);
        }
        steps
    }

    /// Whether the id of another row of the call is a column of row `r`.
    pub fn names_a_row(&self, r: usize) -> bool {
        (self.fns[0]
            .rows
            .iter()
            .filter_map(|row| row.named_by.as_ref()))
        .any(|by| by.row == r)
    }

    /// Whose rows keep the lists' rows from changing in number until the call commits.
    ///
    /// A lock on the rows found says nothing of a row another call adds. Every row of a list
    /// refers to the row it was looked up by, so holding that one is enough. A list whose entity the
    /// call writes too is held for another reason: two calls on rows of one parent would each lock
    /// their own and then wait for the other's.
    pub fn holds(&self, service: &Service<'d>) -> Holds {
        let mut holds = Holds {
            rows: vec![false; self.fns[0].rows.len()],
            lists: vec![false; self.lists.len()],
        };
        // Each list stands after those it is loaded from.
        for (i, l) in self.lists.iter().enumerate().rev() {
            let store = service.entity(&l.entity);
            if !(l.closed || holds.lists[i] || self.writes(service, store)) {
                continue;
            }
            for source in &l.sources {
                if let Source::Column { from, value, .. } = source {
                    if !service.is_key(self.entity_of(*from), value) {
                        continue;
                    }
                    match from {
                        From::Row(r) => holds.rows[*r] = true,
                        From::List(l) => holds.lists[*l] = true,
                    }
                }
            }
        }
        holds
    }

    fn entity_of(&self, from: From) -> &str {
        match from {
            From::Row(r) => &self.fns[0].rows[r].entity,
            From::List(l) => &self.lists[l].entity,
        }
    }

    /// The states row `r` may be in, when they are not all its entity has.
    pub fn narrowed(&self, domain: &'d DomainModel, r: usize) -> Option<Vec<&'d VariantDecl>> {
        let states = self.sources[r].as_ref()?;
        let sum = (domain.sums.iter()).find(|s| s.entity == self.fns[0].rows[r].entity)?;
        (states.len() < sum.variants.len()).then(|| {
            (sum.variants.iter())
                .filter(|v| states.contains(&v.name.as_str()))
                .collect()
        })
    }

    /// Whether the service gives values: an input the model leaves open, or a choice.
    pub fn open(&self) -> bool {
        self.values().next().is_some() || !self.method.choices.is_empty()
    }

    /// The inputs the service gives, without the versions the caller saw.
    fn values(&self) -> impl Iterator<Item = &'d super::ir::PortInput> {
        self.method.inputs.iter().filter(|i| i.seen.is_none())
    }
}

/// A list of related rows an action's conditions range over, and where its rows come from.
pub(super) struct RowList {
    /// The functions' input, snake_case.
    pub name: String,
    pub entity: String,
    /// The row type.
    pub ty: String,
    pub sources: Vec<Source>,
    /// Whether a row that joins the list can turn a condition that held, or change a value.
    pub closed: bool,
    /// The states of the rows that a condition can depend on; `None` for an entity without states.
    pub states: Option<BTreeSet<String>>,
}

/// The rows an action holds ([`ActionPlan::holds`]): by its loaded rows, and by its lists, whose
/// every row is held.
pub(super) struct Holds {
    pub rows: Vec<bool>,
    pub lists: Vec<bool>,
}

/// Rows a condition can depend on: a row outside every source of its list changes no
/// condition, since the conditions hold or fail for it whatever it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Source {
    /// The row whose key the column `value` of `from` holds.
    Key { from: From, value: Field },
    /// The rows whose column `column` holds the column `value` of `from`.
    Column {
        column: String,
        from: From,
        value: Field,
    },
    /// Every row: no key links the list to a row the action loads.
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum From {
    /// A row the action loads by id.
    Row(usize),
    /// Each row of an earlier list.
    List(usize),
}

/// The core an action calls: the dispatcher, or its one function.
pub(super) struct Core<'d> {
    /// The PascalCase name.
    pub name: &'d str,
    pub args: Vec<CoreArg<'d>>,
}

pub(super) enum CoreArg<'d> {
    /// A loaded row, as the type the core takes.
    Row(usize, &'d str),
    /// A run mark of the type `decl`, by the port's id argument `name`.
    Mark {
        name: &'d str,
        decl: &'d super::ir::MarkDecl,
    },
    /// The event, or the version the caller saw: an argument of the call.
    Called(&'d str),
    /// A list of related rows, by its index in [`ActionPlan::lists`].
    List(usize),
    /// A value the service gives.
    Given(&'d str),
}

pub(super) fn core<'d>(domain: &'d DomainModel, a: &ActionPlan<'d>) -> Core<'d> {
    let first = a.fns[0];
    let of = |name: &'d str, ty: &'d str| {
        if let Some(r) = first.rows.iter().position(|r| r.name == name) {
            CoreArg::Row(r, ty)
        } else if let Some(mark) = first.marks_in.iter().find(|m| m.name == name) {
            let decl = (domain.marks.iter())
                .find(|d| d.name == mark.ty)
                .expect("a mark argument has a mark type");
            CoreArg::Mark { name, decl }
        } else if first.event_in.as_ref().is_some_and(|e| e.name == name) {
            CoreArg::Called(name)
        } else if let Some(l) = a.lists.iter().position(|l| l.name == name) {
            CoreArg::List(l)
        } else if (a.method.inputs.iter()).any(|i| i.name == name && i.seen.is_some()) {
            CoreArg::Called(name)
        } else {
            CoreArg::Given(name)
        }
    };
    let dispatcher = domain
        .dispatchers
        .iter()
        .find(|d| d.name == format!("Run{}", a.method.name));
    match dispatcher {
        Some(d) => Core {
            name: &d.name,
            args: (d.rows.iter().chain(&d.marks))
                .map(|(n, ty)| of(n, ty))
                .chain(d.inputs.iter().map(|i| of(&i.name, "")))
                .chain(d.choices.iter().map(|(n, ty)| of(n, ty)))
                .collect(),
        },
        None => Core {
            name: &first.name,
            args: (first.rows.iter().map(|r| of(&r.name, &r.ty)))
                .chain(first.marks_in.iter().map(|m| of(&m.name, &m.ty)))
                .chain(first.event_in.iter().map(|e| of(&e.name, &e.ty)))
                .chain(first.inputs.iter().map(|i| of(&i.name, "")))
                .collect(),
        },
    }
}

/// The event an action runs on, when the model remembers the raise: the port holds the
/// events a triggered use case reads.
pub(super) fn raised<'d>(port: &PortDecl, a: &ActionPlan<'d>) -> Option<&'d super::ir::EventIn> {
    (a.fns[0].event_in.as_ref()).filter(|e| port.events.iter().any(|p| p.ty == e.ty))
}

/// The names of Rust's check of each store.
pub(super) fn check_names(domain: &DomainModel) -> Vec<super::DerivedName> {
    let entities = domain.port.iter().flat_map(|p| &p.entities);
    let name = |e: &super::ir::PortEntity| super::DerivedName {
        key: format!("service:check:{}", e.entity),
        name: format!("Check{}Store", super::type_ident(&e.entity)),
        by: format!("the check of the store of {}", e.entity),
    };
    entities.map(name).collect()
}

/// The key of the type parameter of TypeScript's entries for what an `allow` refuses with.
pub(super) const TS_REFUSAL: &str = "ts:refusal";

/// The key of the type parameter of Rust's entries for the database.
pub(super) const RUST_DB: &str = "rust:db";

/// The derived names of the layer: the shared ones, one store per entity, and the values,
/// context and entry of each action.
pub(super) fn derived_names(domain: &DomainModel) -> Vec<super::DerivedName> {
    let Some(port) = &domain.port else {
        return Vec::new();
    };
    let of = |name: String, by: String| super::DerivedName {
        key: format!("service:{name}"),
        name,
        by,
    };
    let mut names: Vec<_> = NAMES
        .iter()
        .map(|n| of((*n).to_string(), "the service layer".to_string()))
        .collect();
    for e in &port.entities {
        // By the entity: the store of an entity `Run` is not the one of the run marks.
        names.push(super::DerivedName {
            key: format!("service:store:{}", e.entity),
            name: format!("{}Store", super::type_ident(&e.entity)),
            by: format!("the store of {}", e.entity),
        });
    }
    for m in &port.methods {
        for name in [
            format!("{}Context", m.name),
            format!("{}Values", m.name),
            // Go's constructor of the values.
            format!("New{}Values", m.name),
            format!("Execute{}", m.name),
            // Rust's entry that asks a function first, for an action that leaves no value open.
            format!("Execute{}If", m.name),
            // One of the rows a step adds to a call.
            format!("{}Row", m.name),
        ] {
            names.push(of(name, format!("the service layer of {}", m.action)));
        }
    }
    names
}

/// The name claimed for `base`.
pub(super) fn name(domain: &DomainModel, base: &str) -> String {
    domain
        .derived(&format!("service:{base}"))
        .unwrap_or(base)
        .to_string()
}

/// The name of the store of `e`.
fn store_name(domain: &DomainModel, e: &EntityStore<'_>) -> String {
    match domain.derived(&format!("service:store:{}", e.port.entity)) {
        Some(name) => name.to_string(),
        None => format!("{}Store", super::type_ident(&e.port.entity)),
    }
}

/// The type that checks the store of `e` in Rust.
fn check_type(domain: &DomainModel, e: &EntityStore<'_>) -> String {
    (domain.derived(&format!("service:check:{}", e.port.entity))).map_or_else(
        || format!("Check{}Store", super::type_ident(&e.port.entity)),
        str::to_string,
    )
}

/// `CheckStores` as the module declares it, in PascalCase; Rust's is snake_case.
pub(super) fn check_name(domain: &DomainModel) -> String {
    name(domain, "CheckStores")
}

/// The name of the function that makes the conformance port of a database.
pub(super) fn port_name(domain: &DomainModel) -> String {
    name(domain, "ServicePort")
}

/// The name of the TypeScript function that stands in for one nobody has written.
pub(super) fn unwritten_name(domain: &DomainModel) -> String {
    super::ts::fn_name(&name(domain, "Unwritten"))
}

/// The service layer of `domain`: `None` for a model with no contract to run.
pub(super) fn service(domain: &DomainModel) -> Option<Service<'_>> {
    let port = domain.port.as_ref().filter(|p| !p.methods.is_empty())?;
    let actions: Vec<ActionPlan<'_>> = port
        .methods
        .iter()
        .enumerate()
        .map(|(i, method)| {
            let fns: Vec<&FnDecl> = (domain.fns.iter())
                .filter(|f| f.action == method.action)
                .collect();
            ActionPlan {
                method,
                contract: (port.contracts.iter())
                    .find(|c| c.methods.contains(&i))
                    .expect("every method is of a contract"),
                sources: sources(&fns),
                lists: lists(port, &domain.sums, &fns),
                numbered: numbered(domain, port, method, &fns),
                more: (port.methods.iter().enumerate())
                    .filter(|(_, m)| m.adds.is_some() && m.usecase == method.usecase)
                    .filter(|_| method.adds.is_none())
                    .map(|(plan, _)| MoreRows { plan, of: i })
                    .collect(),
                fns,
            }
        })
        .collect();
    let entities = port
        .entities
        .iter()
        .map(|e| {
            let mut store = EntityStore {
                port: e,
                sum: domain.sums.iter().find(|s| s.entity == e.entity),
                record: domain.record_with_row(&e.entity),
                finders: Vec::new(),
                counting: BTreeMap::new(),
                guarded: BTreeSet::new(),
                changed: BTreeSet::new(),
                whole: false,
                hold: false,
                update: false,
                delete: false,
                buries: false,
                read: false,
                numbers: (actions.iter().flat_map(|a| &a.numbered)).any(|n| n.entity == e.entity),
                batch: None,
                lookups: Vec::new(),
                hold_many: false,
            };
            let lists = actions.iter().flat_map(|a| &a.lists);
            for source in lists
                .filter(|l| l.entity == e.entity)
                .flat_map(|l| &l.sources)
            {
                if let Source::Column { column, .. } = source {
                    let field = column_of(e, column).expect("a finder reads a column");
                    if !store.finders.iter().any(|f| f.wire == field.wire) {
                        store.finders.push(field);
                    }
                }
            }
            store.finders.sort_by(|a, b| a.wire.cmp(&b.wire));
            store.changed = (actions.iter())
                .flat_map(|a| a.lists.iter().filter(|l| a.changes(l)))
                .filter(|l| l.entity == e.entity)
                .flat_map(|l| &l.sources)
                .filter_map(|s| match s {
                    Source::Column { column, .. } => Some(column.clone()),
                    _ => None,
                })
                .collect();
            store.counting = (store.finders.iter())
                .filter_map(|f| {
                    let of = |l: &&RowList| {
                        let by = |s: &Source| matches!(s, Source::Column { column, .. } if *column == f.wire);
                        l.entity == e.entity && l.sources.iter().any(by)
                    };
                    let lists = actions.iter().flat_map(|a| &a.lists).filter(of);
                    Some((f.wire.clone(), counting(e, store.sum?, lists)?))
                })
                .collect();
            store.lookups = (store.finders.iter().copied())
                .filter(|f| {
                    actions.iter().any(|a| {
                        (a.lists.iter().filter(|l| l.entity == e.entity))
                            .flat_map(|l| &l.sources)
                            .any(|s| {
                                matches!(s, Source::Column { column, from, .. }
                                    if *column == f.wire && a.several(from))
                            })
                    })
                })
                .collect();
            for (f, o) in domain
                .fns
                .iter()
                .flat_map(|f| f.outputs.iter().map(move |o| (f, o)))
            {
                let expected = f.expected(o);
                let written = match &o.kind {
                    OutKind::Deleted { row, .. } => f.row(*row).entity == e.entity,
                    OutKind::Row { ty, .. } => is_of(&store, ty),
                };
                if !written || expected == Expected::Absent {
                    continue;
                }
                match &o.kind {
                    OutKind::Deleted { .. } => store.delete = true,
                    OutKind::Row { .. } => store.update = true,
                }
                // A function that writes a row of a state type takes it in one state, so every
                // such write names the state the row must still be in.
                assert!(store.sum.is_none() || expected != Expected::Present);
            }
            store.update |= (domain.fns.iter().flat_map(|f| f.each.iter().map(move |e| (f, e))))
                .any(|(f, each)| each.lists().any(|l| f.row(l.elem).entity == e.entity));
            // A row that is marked as deleted keeps its key.
            store.buries = store.delete && (e.key.column().is_some() || e.marker.is_some());
            store
        })
        .collect();
    let mut service = Service {
        port,
        entities,
        actions,
    };
    let read: Vec<bool> = (service.entities.iter())
        .map(|e| {
            (service.actions.iter())
                .filter(|a| !a.writes(&service, e))
                .any(|a| a.loads(e))
        })
        .collect();
    for (e, read) in service.entities.iter_mut().zip(read) {
        e.read = read;
    }
    guard_lists(&mut service);
    let batches = batch::plan(&service);
    for (e, batch) in service.entities.iter_mut().zip(batches) {
        e.batch = batch;
    }
    Some(service)
}

/// The states of the rows of `e` that a condition over `lists` depends on, or can once a use case
/// has moved them: a row in another state stays out of every condition for good, so no call has to
/// read or lock it. `None` where that is every state.
fn counting<'l>(
    e: &PortEntity,
    sum: &SumDecl,
    lists: impl Iterator<Item = &'l RowList>,
) -> Option<Vec<String>> {
    let mut counting: BTreeSet<&String> = BTreeSet::new();
    for l in lists {
        counting.extend(l.states.as_ref()?);
    }
    let states = || sum.variants.iter().map(|v| &v.value.wire);
    let moves = || e.moves.iter().filter(|m| m.column == sum.tag.wire);
    let is = |at: &Option<String>, state: &String| at.as_ref().is_none_or(|s| s == state);
    loop {
        let back = |s: &&String| {
            let to = |m: &Move| counting.iter().any(|c| is(&m.to, c));
            !counting.contains(*s) && moves().any(|m| is(&m.from, s) && to(m))
        };
        let more: Vec<&String> = states().filter(back).collect();
        if more.is_empty() {
            break;
        }
        counting.extend(more);
    }
    // A finder of no state would find nothing, and is not asked for.
    let some = !sum.tag.nullable && !counting.is_empty() && counting.len() < sum.variants.len();
    some.then(|| states().filter(|s| counting.contains(s)).cloned().collect())
}

/// `` `a`, `b` or `c` ``.
fn or(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
    match quoted.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// What the doc of a lookup asks of the rows that are not there, where nothing but the lookup keeps
/// them out ([`EntityStore::guarded`], [`EntityStore::whole`]).
fn joins_doc(alone: bool) -> &'static str {
    match alone {
        true => " A condition can depend on there being no more: keep new rows out until the transaction ends too, by a lock on the table, or run every transaction at SERIALIZABLE.",
        false => "",
    }
}

/// What a store that is written by hand owes beside its required members. A row that they load with
/// `FOR UPDATE` keeps rows from being added below it, and one under a weaker lock needs the member
/// named `hold`.
fn hold_note(e: &EntityStore<'_>, hold: &str) -> String {
    match e.hold {
        true => format!(" Where a member takes a weaker lock than FOR UPDATE, write {hold} too, or run every transaction at SERIALIZABLE: without either, two calls at one time can break a condition of the model, or each wait for the other."),
        false => String::new(),
    }
}

/// The doc of the database: the isolation level that its transactions need.
fn isolation_doc(service: &Service<'_>) -> [String; 2] {
    let hold = match service.entities.iter().any(|e| e.hold) {
        true => {
            ", and leave out the member that holds a row only where all their locks are FOR UPDATE"
        }
        false => "",
    };
    [
        format!("Isolation: READ COMMITTED is enough for the conditions of the model, where the stores lock what the comments of their members say{hold}. It does not matter where transactions run one at a time."),
        "Run every transaction of the service at SERIALIZABLE where the stores do not lock so, or where a values function or an `allow` decides on a list that it reads itself, which a new row can still join. PostgreSQL finds such a conflict only between transactions that all run at that level. It then fails one of them with 40001, which has to run again.".to_string(),
    ]
}

/// What the function that a call asks in its transaction has to keep to, `asked` being its name.
/// `again`: whether the database runs it again by itself after a conflict.
fn asked_docs(asked: &str, db: &str, again: bool) -> [String; 2] {
    let again = match again {
        true => " It may run again for one call, after a conflict in the database.",
        false => "",
    };
    [
        format!("`{asked}` runs before the conditions are checked, while the rows it is given are locked: change nothing outside the database there, since the call can still be refused, and keep slow work out.{again}"),
        format!("A new row can join a list that `{asked}` reads itself, unless a condition of this use case locks it: `check --code` warns of one that is open over PostgreSQL (`CodeReadUnlocked`). Where `{asked}` decides on such a list, make the rule a condition of the model, or see the comment of `{db}` for the isolation level."),
    ]
}

/// Marks what the stores need to keep the lists' rows from changing in number.
fn guard_lists(service: &mut Service<'_>) {
    let mut hold = BTreeSet::new();
    let mut hold_many = BTreeSet::new();
    let mut whole = BTreeSet::new();
    let mut guarded = BTreeSet::new();
    for a in &service.actions {
        let holds = a.holds(service);
        let rows = holds.rows.iter().enumerate();
        hold.extend(
            (rows.filter(|(_, held)| **held)).map(|(r, _)| a.entity_of(From::Row(r)).to_string()),
        );
        for (l, held) in a.lists.iter().zip(&holds.lists) {
            if *held {
                hold.insert(l.entity.clone());
                // A row of a key is held before it is loaded, by itself.
                if l.sources.iter().any(|s| !matches!(s, Source::Key { .. })) {
                    hold_many.insert(l.entity.clone());
                }
            }
            for source in &l.sources {
                match source {
                    Source::All => {
                        whole.insert(l.entity.clone());
                    }
                    Source::Column {
                        column,
                        from,
                        value,
                    } if l.closed && !service.is_key(a.entity_of(*from), value) => {
                        guarded.insert((l.entity.clone(), column.clone()));
                    }
                    _ => {}
                }
            }
        }
    }
    for e in &mut service.entities {
        let entity = &e.port.entity;
        e.hold = hold.contains(entity);
        e.hold_many = hold_many.contains(entity);
        e.whole = whole.contains(entity);
        e.guarded = (guarded.iter())
            .filter(|(of, _)| of == entity)
            .map(|(_, column)| column.clone())
            .collect();
    }
}

/// The inputs of `method` that every function writes to the id column of a row it creates. A key
/// over several columns, one that is another entity's id, and one the use case `chooses` name
/// something the store cannot make up.
fn numbered<'d>(
    domain: &DomainModel,
    port: &'d PortDecl,
    method: &'d PortMethod,
    fns: &[&FnDecl],
) -> Vec<Numbered<'d>> {
    let creates = |f: &FnDecl, input: &str, e: &PortEntity| {
        let at = f.inputs.iter().position(|i| i.name == input);
        f.outputs.iter().any(|o| match &o.kind {
            OutKind::Row { ty, fields, .. } => {
                let of = (domain.sums.iter())
                    .find(|s| s.variants.iter().any(|v| v.name == *ty))
                    .map_or_else(
                        || {
                            e.ty == *ty
                                || domain
                                    .record_with_row(&e.entity)
                                    .is_some_and(|r| r.name == *ty)
                        },
                        |s| s.entity == e.entity,
                    );
                of && f.expected(o) == Expected::Absent
                    && fields.iter().any(|(field, value)| {
                        e.key.column().is_some_and(|k| k.wire == field.wire)
                            && matches!(value, Assigned::Input { input, .. } if Some(*input) == at)
                    })
            }
            OutKind::Deleted { .. } => false,
        })
    };
    (method.inputs.iter())
        .filter(|i| !i.nullable)
        .filter_map(|i| {
            let FieldType::Id(ty) = &i.ty else {
                return None;
            };
            let own = |e: &PortEntity| {
                (domain.ids.iter()).any(|id| id.name == *ty && id.entity == e.entity)
            };
            // No key without a number, or its text, has a next one.
            domain.numbering(ty)?;
            let e = (port.entities.iter()).find(|e| own(e))?;
            if e.key_given_in.contains(&method.usecase) {
                return None;
            }
            fns.iter()
                .all(|f| creates(f, &i.name, e))
                .then_some(Numbered {
                    input: &i.name,
                    entity: &e.entity,
                })
        })
        .collect()
}

/// Whether `ty` is the record of the store's entity, or one of its states.
fn is_of(store: &EntityStore<'_>, ty: &str) -> bool {
    match store.sum {
        Some(sum) => sum.variants.iter().any(|v| v.name == ty),
        None => store.domain_type().unwrap_or(&store.port.ty) == ty,
    }
}

fn column_of<'d>(entity: &'d PortEntity, wire: &str) -> Option<&'d Field> {
    entity.columns.iter().find(|c| c.wire == wire)
}

fn sources<'d>(fns: &[&'d FnDecl]) -> Vec<Option<Vec<&'d str>>> {
    (0..fns[0].rows.len())
        .map(|r| {
            let mut states: Vec<&str> = Vec::new();
            for f in fns {
                f.rows[r].state.as_ref()?;
                if !states.contains(&f.rows[r].ty.as_str()) {
                    states.push(&f.rows[r].ty);
                }
            }
            Some(states)
        })
        .collect()
}

/// The lists the functions of one action take, each after the lists it is loaded from.
fn lists(port: &PortDecl, sums: &[SumDecl], fns: &[&FnDecl]) -> Vec<RowList> {
    // By name first: a source names the list it starts from by its place here.
    let mut found: Vec<RowList> = Vec::new();
    for f in fns {
        for input in &f.inputs {
            let InputType::Rows(ty) = &input.ty else {
                continue;
            };
            if found.iter().any(|l| l.name == input.name) {
                continue;
            }
            let entity = (port.entities.iter())
                .find(|e| e.ty == *ty)
                .expect("a list holds rows of an entity of the port");
            found.push(RowList {
                name: input.name.clone(),
                entity: entity.entity.clone(),
                ty: ty.clone(),
                sources: Vec::new(),
                closed: false,
                states: (sums.iter().any(|s| s.entity == entity.entity)).then(BTreeSet::new),
            });
        }
    }
    for f in fns {
        if let Some(each) = &f.each {
            // The matching rows, and those each of them names: one more changes what is written.
            let named = each.named.iter().map(|n| Expr::Exists {
                input: n.rows.input,
                elem: n.rows.elem,
                body: Box::new(n.key.clone()),
            });
            let body = std::iter::once(each.matches.clone()).chain(named).collect();
            let rows = Expr::Exists {
                input: each.rows.input,
                elem: each.rows.elem,
                body: Box::new(Expr::And(body)),
            };
            quantifiers(port, sums, f, &rows, None, &mut Vec::new(), &mut found);
        }
        let derived = f.outputs.iter().flat_map(|o| match &o.kind {
            OutKind::Row { fields, .. } => fields.as_slice(),
            OutKind::Deleted { .. } => &[],
        });
        for c in &f.conditions {
            quantifiers(
                port,
                sums,
                f,
                &c.expr,
                Some(true),
                &mut Vec::new(),
                &mut found,
            );
        }
        for (_, value) in derived {
            if let Assigned::Derived { expr, .. } = value {
                quantifiers(port, sums, f, expr, None, &mut Vec::new(), &mut found);
            }
        }
    }
    in_load_order(found)
}

/// Adds the source of each list `expr` ranges over; `bound` holds the enclosing quantifiers'
/// elements, as `(row of the expression, list)`. `must` is what `expr` has to be for the call to
/// go on, `None` when either value counts.
fn quantifiers(
    port: &PortDecl,
    sums: &[SumDecl],
    f: &FnDecl,
    expr: &Expr,
    must: Option<bool>,
    bound: &mut Vec<(usize, usize)>,
    found: &mut [RowList],
) {
    if let Expr::Total(t) = expr {
        for tally in t.tallies() {
            let of = (tally.input, tally.elem, &tally.of);
            read_list(port, sums, f, of, false, (true, None), bound, found);
        }
        return;
    }
    let (input, elem, body, neutral) = match expr {
        Expr::Not(x) => return quantifiers(port, sums, f, x, must.map(|m| !m), bound, found),
        Expr::And(xs) | Expr::Or(xs) => {
            for x in xs {
                quantifiers(port, sums, f, x, must, bound, found);
            }
            return;
        }
        Expr::Exists { input, elem, body }
        | Expr::Count {
            input, elem, body, ..
        } => (*input, *elem, body, false),
        Expr::Forall { input, elem, body } => (*input, *elem, body, true),
        _ => return,
    };
    // What one more element whose body holds, or for `forall` does not, can make the whole be.
    let (joins, of_body) = match expr {
        Expr::Exists { .. } => (Some(true), must),
        Expr::Forall { .. } => (Some(false), must),
        Expr::Count {
            op: CmpOp::Gt | CmpOp::Ge,
            ..
        } => (Some(true), must),
        Expr::Count {
            op: CmpOp::Lt | CmpOp::Le,
            ..
        } => (Some(false), must.map(|m| !m)),
        _ => (None, None),
    };
    let closed = joins.is_none() || must != joins;
    let of = (input, elem, &**body);
    read_list(port, sums, f, of, neutral, (closed, of_body), bound, found);
}

/// Adds the source of the list `input`, whose rows `elem` the expression asks `body` of. One that
/// leaves `body` at `neutral` does not count. `closed`: a row that joins the list can turn the
/// condition, or change a value.
#[allow(clippy::too_many_arguments)]
fn read_list(
    port: &PortDecl,
    sums: &[SumDecl],
    f: &FnDecl,
    (input, elem, body): (usize, usize, &Expr),
    neutral: bool,
    (closed, of_body): (bool, Option<bool>),
    bound: &mut Vec<(usize, usize)>,
    found: &mut [RowList],
) {
    let list = (found.iter())
        .position(|l| l.name == f.inputs[input].name)
        .expect("a quantifier ranges over a list input");
    let source = link(port, f, elem, body, neutral, bound, &found[list].entity);
    if !found[list].sources.contains(&source) {
        found[list].sources.push(source);
    }
    found[list].closed |= closed;
    let sum = sums.iter().find(|s| s.entity == found[list].entity);
    if let (Some(states), Some(sum)) = (&mut found[list].states, sum) {
        let counts = |state: &&VariantDecl| {
            let known = |e: &Expr| match e {
                Expr::EnumEq { row, field, value } => (*row == elem && field.wire == sum.tag.wire)
                    .then(|| value.wire == state.value.wire),
                _ => None,
            };
            settled(body, &known) != Some(neutral)
        };
        let counting = sum.variants.iter().filter(counts);
        states.extend(counting.map(|v| v.value.wire.clone()));
    }
    bound.push((elem, list));
    quantifiers(port, sums, f, body, of_body, bound, found);
    bound.pop();
}

/// The key that ties the element `elem` to a row already at hand, when an element without it
/// leaves `body` at `neutral`, so that the quantifier does not depend on it.
fn link(
    port: &PortDecl,
    f: &FnDecl,
    elem: usize,
    body: &Expr,
    neutral: bool,
    bound: &[(usize, usize)],
    entity: &str,
) -> Source {
    let entity_of = |name: &str| port.entities.iter().find(|e| e.entity == name);
    let mut keys = Vec::new();
    key_atoms(body, &mut keys);
    for atom in keys {
        let Expr::KeyEq {
            child,
            child_field,
            parent,
            parent_field,
        } = atom
        else {
            continue;
        };
        let (own, other, other_field) = if *child == elem {
            (child_field, *parent, parent_field)
        } else if *parent == elem {
            (parent_field, *child, child_field)
        } else {
            continue;
        };
        let from = if other < f.rows.len() {
            From::Row(other)
        } else if let Some((_, list)) = bound.iter().find(|(e, _)| *e == other) {
            From::List(*list)
        } else {
            continue;
        };
        if settled(body, &|e| (e == atom).then_some(false)) != Some(neutral) {
            continue;
        }
        // The flat row's column: a state may narrow it or hold none.
        let value = entity_of(&f.row(other).entity).and_then(|e| column_of(e, &other_field.wire));
        let (Some(value), Some(own_entity)) = (value, entity_of(entity)) else {
            continue;
        };
        let value = value.clone();
        return if own_entity.key.column().is_some_and(|k| k.wire == own.wire) {
            Source::Key { from, value }
        } else {
            Source::Column {
                column: own.wire.clone(),
                from,
                value,
            }
        };
    }
    Source::All
}

fn key_atoms<'e>(expr: &'e Expr, out: &mut Vec<&'e Expr>) {
    match expr {
        Expr::KeyEq { .. } => out.push(expr),
        Expr::Not(x) => key_atoms(x, out),
        Expr::And(xs) | Expr::Or(xs) => xs.iter().for_each(|x| key_atoms(x, out)),
        Expr::Exists { body, .. } | Expr::Forall { body, .. } | Expr::Count { body, .. } => {
            key_atoms(body, out);
        }
        Expr::Total(t) => t.tallies().for_each(|t| key_atoms(&t.of, out)),
        _ => {}
    }
}

/// The value of `expr` where `known` gives the value of some of its atoms and nothing else is known; `None` when it depends
/// on the rest. A list may be empty, so a quantifier is settled only at the value an empty
/// list gives it.
fn settled(expr: &Expr, known: &dyn Fn(&Expr) -> Option<bool>) -> Option<bool> {
    if let Some(value) = known(expr) {
        return Some(value);
    }
    match expr {
        Expr::True => Some(true),
        Expr::False => Some(false),
        Expr::Not(x) => settled(x, known).map(|v| !v),
        Expr::And(xs) => {
            let values: Vec<_> = xs.iter().map(|x| settled(x, known)).collect();
            if values.contains(&Some(false)) {
                Some(false)
            } else {
                values.iter().all(|v| *v == Some(true)).then_some(true)
            }
        }
        Expr::Or(xs) => {
            let values: Vec<_> = xs.iter().map(|x| settled(x, known)).collect();
            if values.contains(&Some(true)) {
                Some(true)
            } else {
                values.iter().all(|v| *v == Some(false)).then_some(false)
            }
        }
        Expr::Exists { body, .. } => (settled(body, known) == Some(false)).then_some(false),
        Expr::Forall { body, .. } => (settled(body, known) == Some(true)).then_some(true),
        Expr::Count { body, op, n, .. } => {
            (settled(body, known) == Some(false)).then(|| op.holds(0, i64::from(*n)))
        }
        // Nothing counts on either side.
        Expr::Total(t) => {
            let none = t.tallies().all(|t| settled(&t.of, known) == Some(false));
            let right = match t.value() {
                None => Some(0),
                Some(Operand::Number { n, .. }) => Some(*n),
                Some(_) => None,
            };
            right.filter(|_| none).map(|n| t.op.holds(0, n))
        }
        _ => None,
    }
}

/// `found` with each list after those its sources start from. Lists that need each other are
/// loaded whole.
fn in_load_order(mut found: Vec<RowList>) -> Vec<RowList> {
    for l in &mut found {
        if l.sources.contains(&Source::All) || l.sources.is_empty() {
            l.sources = vec![Source::All];
        }
    }
    let starts = |l: &RowList| -> Vec<usize> {
        (l.sources.iter())
            .filter_map(|s| match s {
                Source::Key { from, .. } | Source::Column { from, .. } => Some(*from),
                Source::All => None,
            })
            .filter_map(|from| match from {
                From::List(i) => Some(i),
                From::Row(_) => None,
            })
            .collect()
    };
    let mut order: Vec<usize> = Vec::new();
    while order.len() < found.len() {
        let waiting: Vec<usize> = (0..found.len()).filter(|i| !order.contains(i)).collect();
        let ready =
            (waiting.iter()).find(|i| starts(&found[**i]).iter().all(|s| order.contains(s)));
        match ready {
            Some(i) => order.push(*i),
            None => found[waiting[0]].sources = vec![Source::All],
        }
    }
    let mut slots: Vec<Option<RowList>> = found.into_iter().map(Some).collect();
    let mut out: Vec<RowList> = (order.iter())
        .map(|i| slots[*i].take().expect("each list once"))
        .collect();
    let place = |i: usize| (order.iter().position(|o| *o == i)).expect("each list is placed");
    for source in out.iter_mut().flat_map(|l| &mut l.sources) {
        if let Source::Key { from, .. } | Source::Column { from, .. } = source {
            if let From::List(i) = from {
                *i = place(*i);
            }
        }
    }
    out
}

/// What the skeleton says of each value a values function returns: the name, its type, and the
/// columns the functions write it to.
pub(super) fn written_to(a: &ActionPlan<'_>, input: &str) -> Vec<String> {
    let mut out = Vec::new();
    for f in &a.fns {
        let Some(at) = f.inputs.iter().position(|i| i.name == input) else {
            continue;
        };
        for o in &f.outputs {
            let OutKind::Row { fields, .. } = &o.kind else {
                continue;
            };
            for (field, value) in fields {
                let to = format!("{}.{}", o.name, field.wire);
                if matches!(value, Assigned::Input { input, .. } if *input == at)
                    && !out.contains(&to)
                {
                    out.push(to);
                }
            }
        }
    }
    out
}

/// One line per version the caller saw, which `spelled` names: which one to pass.
pub(super) fn seen_docs(a: &ActionPlan<'_>, spelled: fn(&str) -> String) -> Vec<String> {
    (a.method.inputs.iter())
        .filter_map(|i| {
            let row = i.seen.as_ref()?;
            Some(format!(
                "`{}` is the version of {row} that the caller was shown: take it from the request. The version of a row read for this call always fits, so passing that one checks nothing.{}",
                spelled(&i.name),
                checked_by(a, &i.name)
            ))
        })
        .collect()
}

/// ` Checked by <condition> (<what it says>), ...`: what refuses the call for the value of `input`,
/// or nothing.
fn checked_by(a: &ActionPlan<'_>, input: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for f in &a.fns {
        let at = f.inputs.iter().position(|i| i.name == input);
        for c in at.into_iter().flat_map(|at| f.conditions_on(at)) {
            let label = super::one_line(&c.label).replace("*/", "* /");
            let line = format!("{} ({label})", c.id);
            if !out.contains(&line) {
                out.push(line);
            }
        }
    }
    match out.is_empty() {
        true => String::new(),
        false => format!(" Checked by {}.", out.join(", ")),
    }
}

/// The tag's enum type of a state entity.
pub(super) fn tag_enum(sum: &SumDecl) -> &str {
    match &sum.tag.ty {
        FieldType::Enum(name) => name,
        other => unreachable!("a tag column is an enum, not {other:?}"),
    }
}

/// How the values of one row to try a store with are chosen.
#[derive(Clone, Copy, PartialEq)]
enum Fill {
    /// The same whole number in every column, so a rule that orders two columns mostly holds.
    Same { nulls: bool },
    /// The same number too, but in the finest digits a column holds: cents, and a time of day.
    Fine,
    /// Another value in every column, rising along the columns or falling, for a store that takes
    /// one column for another.
    Apart { rising: bool },
    /// The same number in every column but this one, which holds a larger one. Of two columns that
    /// a rule orders, one can be the larger, whatever the rules on the others.
    One { at: usize },
}

/// Rows of `entity` to try its store with, in the traces' spelling, one value per column. Per
/// state: one row with every nullable column set and one with none, one with the finest digits
/// where a column has some, and two with another value in every column where two columns could be
/// taken for each other. Each such column is once the only one with its value. No two rows one
/// after the other have one key, nor do the last and the first: the check takes the next row for
/// one that is not there. No two at all have one where the store has finders, which the check
/// tries on a store that holds every row. The printed check leaves out those that break a rule of
/// the model.
pub(super) fn sample_rows(domain: &DomainModel, entity: &EntityStore<'_>) -> Vec<Vec<String>> {
    let states: Vec<Option<&VariantDecl>> = match entity.sum {
        Some(sum) => sum.variants.iter().map(Some).collect(),
        None => vec![None],
    };
    let tag = entity.sum.map(|sum| &sum.tag.wire);
    // A key over several columns can hold another entity's key, which is several values too. Each
    // with the place of its column in the row.
    let values: Vec<(usize, Field)> = (entity.port.columns.iter().enumerate())
        .flat_map(|(c, column)| flat(domain, column).into_iter().map(move |f| (c, f)))
        .collect();
    let wire = |c: usize| &entity.port.columns[c].wire;
    // A store writes the text of an enum's value, which two enums may share.
    let shares = |a: &FieldType, b: &FieldType| {
        let of = |ty: &FieldType| match ty {
            FieldType::Enum(name) => domain.enums.iter().find(|e| e.name == *name),
            _ => None,
        };
        let (Some(a), Some(b)) = (of(a), of(b)) else {
            return a == b;
        };
        (a.values.iter()).any(|v| b.values.iter().any(|w| v.wire == w.wire))
    };
    let alike = |i: usize| {
        let (c, f) = &values[i];
        let mut others = values.iter().enumerate();
        Some(wire(*c)) != tag
            && others.any(|(j, (d, g))| i != j && shares(&f.ty, &g.ty) && Some(wire(*d)) != tag)
    };
    let absent = |state: Option<&VariantDecl>, c: usize| {
        state.is_some_and(|s| s.always_null.iter().any(|f| f.wire == *wire(c)))
    };
    let mut fills = vec![Fill::Same { nulls: false }, Fill::Same { nulls: true }];
    if values.iter().any(|(_, f)| is_fine(domain, f)) {
        fills.push(Fill::Fine);
    }
    if (0..values.len()).any(alike) {
        fills.extend([true, false].map(|rising| Fill::Apart { rising }));
    }
    // A type of so few values that columns next to each other often hold one.
    let of_few = |at: usize| {
        let ty = &values[at].1.ty;
        matches!(ty, FieldType::Enum(_) | FieldType::Scalar(Scalar::Bool))
    };
    let mut plan: Vec<(Option<&VariantDecl>, Fill)> = (states.iter())
        .flat_map(|state| fills.iter().map(|fill| (*state, *fill)))
        .collect();
    let key = |c: usize| entity.port.key.parts.iter().any(|f| f.wire == *wire(c));
    for (at, (c, _)) in values.iter().enumerate() {
        // The store writes a column the same way in every state.
        let state = states.iter().find(|s| !absent(**s, *c));
        let own = entity.port.columns[*c].derived.is_none() && (!key(*c) || of_few(at));
        if let Some(state) = state.filter(|_| alike(at) && own) {
            plan.push((*state, Fill::One { at }));
        }
    }

    // The key columns hold the values `past` further on.
    let row = |k: usize, state: Option<&VariantDecl>, fill: Fill, past: usize| -> Vec<String> {
        let value = |c: usize, column: &Field| {
            if entity.port.marker.as_ref() == Some(&column.wire) {
                return if column.nullable { "~" } else { "false" }.to_string();
            }
            let shifted = past;
            let past = if key(c) { past } else { 0 };
            if let (Some(sum), Some(state)) = (entity.sum, state) {
                if column.wire == sum.tag.wire {
                    return state.value.wire.clone();
                }
            }
            let kept = state
                .is_some_and(|s| (s.fields.iter()).any(|f| f.wire == column.wire && !f.nullable));
            let null = column.nullable && !kept && fill == Fill::Same { nulls: true };
            if absent(state, c) || null {
                return "~".to_string();
            }
            let parts = values.iter().enumerate().filter(|(_, (d, _))| *d == c);
            let texts = parts.map(|(i, (_, f))| match fill {
                Fill::Same { .. } => sample(domain, f, k + past, false),
                Fill::Fine => sample(domain, f, k + past, true),
                // Beside a key, a value of few moves as the key does, so the two stay apart or alike.
                Fill::One { at } if at != i && of_few(i) => sample(domain, f, k + shifted, false),
                Fill::One { at } if at != i => sample(domain, f, k + past, false),
                // A number no other row has, for a unique index; and the next one where the type
                // has too few values for that.
                Fill::One { .. } if of_few(i) => sample(domain, f, k + 1 + shifted, false),
                Fill::One { .. } => sample(domain, f, plan.len() + k, false),
                Fill::Apart { rising } => {
                    let place = if rising { i } else { values.len() - i };
                    // Past the numbers of the other rows.
                    let n = 2 * plan.len() + k * (values.len() + 1) + place;
                    sample(domain, f, n + past, true)
                }
            });
            texts.collect::<Vec<_>>().join(",")
        };
        (entity.port.columns.iter().enumerate())
            .map(|(c, column)| value(c, column))
            .collect()
    };
    let columns = &entity.port.columns;
    let same_key = |a: &Vec<String>, b: &Vec<String>| {
        let mut keys = (0..columns.len()).filter(|c| key(*c)).peekable();
        keys.peek().is_some() && keys.all(|c| same_value(domain, &columns[c], &a[c], &b[c]))
    };
    let mut rows: Vec<Vec<String>> = Vec::new();
    for (i, (state, fill)) in plan.iter().enumerate() {
        let others = if entity.finders.is_empty() {
            // The last row stands beside the first.
            let first = rows.first().filter(|_| i + 1 == plan.len());
            rows.last().into_iter().chain(first).collect()
        } else {
            rows.iter().collect::<Vec<_>>()
        };
        // A key of few values comes back to one soon.
        let next = (0..others.len() + 4)
            .map(|past| row(i + 1, *state, *fill, past))
            .find(|row| !others.iter().any(|r| same_key(r, row)))
            .and_then(|row| computed::compute(domain, columns, row));
        rows.extend(next);
    }
    while rows.len() > 1 && same_key(&rows[0], &rows[rows.len() - 1]) {
        rows.pop();
    }
    rows
}

/// Whether the texts `a` and `b` are one value of `column`.
fn same_value(domain: &DomainModel, column: &Field, a: &str, b: &str) -> bool {
    let number = |text: &str| match text.split_once('.') {
        Some((whole, fraction)) => (
            whole.to_string(),
            fraction.trim_end_matches('0').to_string(),
        ),
        None => (text.to_string(), String::new()),
    };
    a == b || domain.is_decimal(&column.ty) && number(a) == number(b)
}

/// The columns `column` is: those of the key it holds, over several columns, or itself.
fn flat(domain: &DomainModel, column: &Field) -> Vec<Field> {
    match &column.ty {
        FieldType::Id(id) => match domain.id_parts(id) {
            Some(parts) => parts.iter().flat_map(|f| flat(domain, f)).collect(),
            None => {
                // A key to another entity stores what that entity's key declares.
                let mut own = column.clone();
                let key = (domain.port.iter().flat_map(|p| &p.entities))
                    .find(|e| e.key.ty == *id)
                    .and_then(|e| e.key.column());
                if let Some(key) = key.filter(|_| own.detail == TypeDetail::default()) {
                    own.detail = key.detail;
                    own.limit = own.limit.or_else(|| key.limit.clone());
                }
                own.ty = FieldType::Scalar(domain.id_repr(id));
                vec![own]
            }
        },
        _ => vec![column.clone()],
    }
}

/// Whether a column holds more than whole numbers or whole days.
fn is_fine(domain: &DomainModel, column: &Field) -> bool {
    match column.ty {
        FieldType::Scalar(Scalar::DateTime) => true,
        _ => domain.is_decimal(&column.ty) && column.detail.scale != Some(0),
    }
}

/// Whether the check of the stores compares a decimal number.
pub(super) fn checks_decimals(domain: &DomainModel) -> bool {
    let service = service(domain);
    let mut columns = (service.iter().flat_map(|s| &s.entities)).flat_map(|e| &e.port.columns);
    columns.any(|c| domain.is_decimal(&c.ty))
}

/// The `k`-th value of `column`, one of [`flat`], as the traces spell it, and in what the column
/// declares it can hold; `fine` has its finest digits too: the third is `3.03`, or `0.03` where
/// the column holds no whole number of that size. One outside the column's `@range`, length or
/// `@format` is another in it.
fn sample(domain: &DomainModel, column: &Field, k: usize, fine: bool) -> String {
    let text = open_sample(domain, column, k, fine);
    match &column.limit {
        Some(limit) => match column.detail.scale {
            Some(scale) if domain.is_decimal(&column.ty) => {
                limit.to_scale(limit.fit(&column.ty, text, k), scale, k)
            }
            _ => limit.fit(&column.ty, text, k),
        },
        None => text,
    }
}

/// [`sample`] by the type of `column` alone.
fn open_sample(domain: &DomainModel, column: &Field, k: usize, fine: bool) -> String {
    let detail = &column.detail;
    let day = || {
        let (year, month, day) = (2026 + k / 336, 1 + k % 336 / 28, 1 + k % 28);
        format!("{year}-{month:02}-{day:02}")
    };
    match &column.ty {
        FieldType::Scalar(Scalar::Money | Scalar::Decimal) => {
            let scale = detail.scale.unwrap_or(2);
            let whole = detail.precision.map(|p| p.saturating_sub(scale));
            let fits = whole.is_none_or(|n| k < 10usize.saturating_pow(n));
            if scale == 0 || (!fine && fits) {
                return k.to_string();
            }
            let unit = 10usize.saturating_pow(scale);
            let digits = scale as usize;
            let above = if fits { k } else { k / unit };
            format!("{above}.{:0digits$}", k % unit)
        }
        FieldType::Scalar(Scalar::Date) => day(),
        FieldType::Scalar(Scalar::DateTime) => {
            format!("{}T{}Z", day(), if fine { "07:08:09" } else { "00:00:00" })
        }
        FieldType::Scalar(Scalar::String) => {
            let text = format!("s{k}");
            match detail.length.map(|n| n as usize) {
                // The last digits, which tell the first rows apart.
                Some(n) if n < text.len() => text[text.len() - n..].to_string(),
                _ => text,
            }
        }
        ty => super::conformance::fuzzed(domain, ty, &None, k),
    }
}

/// One line per value the service gives: the columns it is written to, or what it chooses.
pub(super) fn value_docs(a: &ActionPlan<'_>) -> Vec<String> {
    let inputs = a.values().map(|i| {
        let to = written_to(a, &i.name);
        let checked = checked_by(a, &i.name);
        if i.clock {
            "The current time: read the clock once per call.".to_string()
        } else if to.is_empty() && checked.is_empty() {
            "Read by the conditions.".to_string()
        } else if to.is_empty() {
            checked.trim_start().to_string()
        } else if a.numbered_by(&i.name).is_some() {
            format!(
                "Written to {}. The store numbers one that is left out.{checked}",
                to.join(", ")
            )
        } else {
            format!("Written to {}.{checked}", to.join(", "))
        }
    });
    let choices = (a.method.choices.iter()).map(|_| "The state to move to.".to_string());
    inputs.chain(choices).collect()
}
