//! The stores of a call that adds several rows ([`super::super::batch`]), in Go.

use super::super::super::go::{doc, field_type, key_of};
use super::super::super::ir::Field;
use super::super::super::{string_literal, type_ident};
use super::super::batch::by_text;
use super::super::{tag_enum, ActionPlan, EntityStore, Member};
use super::{finder, holder, member, reader, signature, Cx};

/// What each of [`Cx::several_members`] is, by the name of its method.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Several {
    Load,
    Read,
    Insert,
    NextIds,
    Update,
    /// By the values of the column at this place of [`EntityStore::lookups`].
    Lookup(usize),
    Hold,
}

/// The function that runs `name` on a store of `e` that may not have it.
pub(super) fn several(name: &str, e: &EntityStore<'_>) -> String {
    format!("svc{name}{}", type_ident(&e.port.entity))
}

/// The type of the state a written row must still be in.
fn from_type(e: &EntityStore<'_>) -> String {
    e.sum
        .map_or("struct{}".to_string(), |sum| tag_enum(sum).to_string())
}

fn wrapper(e: &EntityStore<'_>) -> String {
    format!("svcBatch{}", type_ident(&e.port.entity))
}

/// The field of `svcBatch` that keeps the rows of `e`.
fn rows(e: &EntityStore<'_>) -> String {
    format!("rows{}", type_ident(&e.port.entity))
}

/// Whether the row `other` is in a state whose rows the lookup of `e` by `f` finds, in Go; `None`
/// where every state is one.
pub(super) fn counts(e: &EntityStore<'_>, f: &Field) -> Option<String> {
    let left_out = e.left_out(f);
    let sum = e.sum.filter(|_| !left_out.is_empty())?;
    let each = left_out
        .iter()
        .map(|s| format!("other.{} != {}", sum.tag.pascal, string_literal(s)));
    Some(each.collect::<Vec<_>>().join(" && "))
}

impl Cx<'_> {
    fn batched(&self) -> impl Iterator<Item = &EntityStore<'_>> {
        self.service.entities.iter().filter(|e| e.batch.is_some())
    }

    /// The methods on several rows that a store of `e` may have.
    pub(in super::super) fn several_members(&self, e: &EntityStore<'_>) -> Vec<Member> {
        self.several(e).into_iter().map(|(_, m)| m).collect()
    }

    fn several(&self, e: &EntityStore<'_>) -> Vec<(Several, Member)> {
        let batch = e.batch.unwrap_or_default();
        let ids = [("ids", format!("[]{}", e.port.key.ty))];
        let list = format!("[]{}", e.port.ty);
        let mut out = Vec::new();
        if batch.load {
            out.push((
                Several::Load,
                Member::new(
                    "returns the rows with these ids in one statement, locked in the order of their ids as Load locks one.",
                    "LoadMany",
                    &ids,
                    &list,
                ),
            ));
        }
        if batch.read {
            out.push((
                Several::Read,
                Member::new(
                    "returns the rows with these ids in one statement, kept as Read keeps one.",
                    "ReadMany",
                    &ids,
                    &list,
                ),
            ));
        }
        if batch.insert {
            out.push((
                Several::Insert,
                Member::new(
                    "stores new rows in one statement: false when one was refused as Insert refuses it, and the call then rolls back.",
                    "InsertMany",
                    &[("rows", list.clone())],
                    "bool",
                ),
            ));
        }
        if batch.number && e.numbers {
            out.push((
                Several::NextIds,
                Member::new(
                    "returns count ids for new rows in one statement, each as NextId returns one.",
                    "NextIds",
                    &[("count", "int".to_string())],
                    &format!("[]{}", e.port.key.ty),
                ),
            ));
        }
        if batch.update && e.update {
            let mut params = vec![("rows", list)];
            let still = match e.sum {
                Some(sum) => {
                    params.push(("from", format!("[]{}", tag_enum(sum))));
                    format!(
                        " where the {} of each is still the one of from",
                        sum.tag.wire
                    )
                }
                None => String::new(),
            };
            out.push((
                Several::Update,
                Member::new(
                    &format!("stores rows over the ones with their ids in one statement{still}: false when one was refused as Update refuses it, and the call then rolls back. No two have one id."),
                    "UpdateMany",
                    &params,
                    "bool",
                ),
            ));
        }
        for (i, f) in e.lookups.iter().enumerate() {
            let find = finder(&f.wire);
            out.push((
                Several::Lookup(i),
                Member::new(
                    &format!("returns every row whose {} is one of the values in one statement, held as {find} holds them.", f.wire),
                    &format!("{find}Many"),
                    &[("values", format!("[]{}", field_type(&f.ty)))],
                    &format!("[]{}", e.port.ty),
                ),
            ));
        }
        if e.hold_many {
            out.push((
                Several::Hold,
                Member::new(
                    "holds the rows with these ids as Hold holds one, in one statement, in the order of their ids.",
                    "HoldMany",
                    &ids,
                    "",
                ),
            ));
        }
        out
    }

    /// What runs a method on several rows of a store that may not have it.
    pub(super) fn print_several(&self, e: &EntityStore<'_>, out: &mut String) {
        let (store, id, row) = (self.store_name(e), &e.port.key.ty, &e.port.ty);
        for (kind, m) in self.several(e) {
            let fun = several(&m.name, e);
            let sig = signature(&m).replacen(
                "(ctx context.Context",
                &format!("(ctx context.Context, store {store}"),
                1,
            );
            let args: String = m.params.iter().map(|(n, _)| format!(", {n}")).collect();
            let each = match kind {
                Several::Load => "\treturn svcEach(ctx, ids, store.Load)\n".to_string(),
                Several::Read => format!(
                    "\treturn svcEach(ctx, ids, func(ctx context.Context, id {id}) (*{row}, error) {{\n\t\treturn {}(ctx, store, id)\n\t}})\n",
                    reader(e)
                ),
                Several::Insert => "\treturn svcAll(len(rows), func(i int) (bool, error) {\n\t\treturn store.Insert(ctx, rows[i])\n\t})\n".to_string(),
                Several::NextIds => "\treturn nil, nil\n".to_string(),
                Several::Update => format!(
                    "\treturn svcAll(len(rows), func(i int) (bool, error) {{\n\t\treturn store.Update(ctx, rows[i]{})\n\t}})\n",
                    if e.sum.is_some() { ", from[i]" } else { "" }
                ),
                Several::Hold => format!(
                    "\tfor _, id := range ids {{\n\t\tif err := {}(ctx, store, id); err != nil {{\n\t\t\treturn err\n\t\t}}\n\t}}\n\treturn nil\n",
                    holder(e)
                ),
                Several::Lookup(i) => format!(
                    "\tvar rows []{row}\n\tfor _, value := range values {{\n\t\tfound, err := store.{}(ctx, value)\n\t\tif err != nil {{\n\t\t\treturn nil, err\n\t\t}}\n\t\trows = append(rows, found...)\n\t}}\n\treturn rows, nil\n",
                    finder(&e.lookups[i].wire)
                ),
            };
            let has = match kind {
                Several::Hold => "ok && len(ids) > 1",
                Several::Lookup(_) => "ok && len(values) > 1",
                _ => "ok",
            };
            let what = match kind {
                Several::NextIds => "returns none where store has no NextIds: it numbers each row when it is written.".to_string(),
                Several::Lookup(_) => format!("runs {} of store, or one statement a value where it has none.", m.name),
                _ => format!("runs {} of store, or one statement a row where it has none.", m.name),
            };
            out.push_str(&doc(&fun, &[what], ""));
            out.push_str(&format!(
                "func {fun}{sig} {{\n\tif s, ok := store.(interface {{\n\t\t{0}{1}\n\t}}); {has} {{\n\t\treturn s.{0}(ctx{args})\n\t}}\n{each}}}\n\n",
                m.name,
                signature(&m)
            ));
        }
    }

    pub(super) fn print_batch(&self, out: &mut String) {
        if self.batched().next().is_none() {
            return;
        }
        out.push_str(ROWS);
        let mut fields = vec![super::Line::Cells(vec![self.stores.clone()])];
        let mut cell = |name: String, ty: &str| {
            fields.push(super::Line::Cells(vec![name, ty.to_string()]));
        };
        cell("pending".to_string(), "[]svcPending");
        cell("refused".to_string(), "bool");
        let mut made = String::new();
        for e in self.batched() {
            let kept = format!(
                "svcRows[{}, {}, {}]",
                e.port.key.ty,
                e.port.ty,
                from_type(e)
            );
            cell(rows(e), &format!("*{kept}"));
            made.push_str(&format!(
                "\tb.{3} = svcKept[{0}, {1}, {2}](func(row {1}) {0} {{\n\t\treturn {4}\n\t}})\n",
                e.port.key.ty,
                e.port.ty,
                from_type(e),
                rows(e),
                key_of(&e.port.key, |f| format!("row.{}", f.pascal)),
            ));
        }
        out.push_str(&doc(
            "svcBatch",
            &["holds the stores of a call that adds or changes several rows. They keep the rows the call reads and writes, so a further row reads again nothing the call has, and flush stores what the call wrote: one statement per table, in the order of the first write to each, where the store has the methods on several rows. A lookup by a column asks the database once per value.".to_string()],
            "",
        ));
        out.push_str(&super::struct_decl("svcBatch", &fields));
        out.push_str(&format!(
            "func svcBatched(stores {}) *svcBatch {{\n\tb := &svcBatch{{{0}: stores}}\n{made}\treturn b\n}}\n\n",
            self.stores
        ));
        out.push_str(BATCH);
        for e in self.batched() {
            self.print_over(e, out);
        }
    }

    /// The store of `e` over the rows a call keeps.
    fn print_over(&self, e: &EntityStore<'_>, out: &mut String) {
        let (ty, store, kept) = (wrapper(e), self.store_name(e), format!("s.b.{}", rows(e)));
        let at = type_ident(&e.port.entity);
        let raw = format!("s.{store}");
        out.push_str(&format!(
            "type {ty} struct {{\n\t{store}\n\tb *svcBatch\n}}\n\nfunc (b *svcBatch) of{at}() {ty} {{\n\treturn {ty}{{b.{}.{}(), b}}\n}}\n\nfunc (b *svcBatch) {1}() {store} {{\n\treturn b.of{at}()\n}}\n\n",
            self.stores,
            member(&e.port.entity)
        ));
        let mut method = |m: &Member, body: String| {
            out.push_str(&format!(
                "func (s {ty}) {}{} {{\n{body}}}\n\n",
                m.name,
                signature(m)
            ));
        };
        let from = if e.sum.is_some() {
            "from"
        } else {
            "struct{}{}"
        };
        let passed = |m: &Member| {
            let args: String = m.params.iter().map(|(n, _)| format!(", {n}")).collect();
            format!("{raw}.{}(ctx{args})", m.name)
        };
        let stored = |none: &str| {
            format!("\tif err := s.b.store(ctx); err != nil {{\n\t\treturn {none}, err\n\t}}\n")
        };
        for m in self.store_members(e) {
            let body = match m.name.as_str() {
                "Load" => format!("\treturn {kept}.load(ctx, id, true, {raw}.Load)\n"),
                "All" => format!(
                    "\treturn {kept}.lookup(svcLookup{{\"All\", nil}}, func({}) bool {{ return true }}, func() ([]{0}, error) {{\n\t\treturn {raw}.All(ctx)\n\t}})\n",
                    e.port.ty
                ),
                "Insert" => format!(
                    "\tnew := {kept}.insert(row)\n\tif new {{\n\t\ts.b.wrote({}, s.storeNew)\n\t}}\n\treturn new, nil\n",
                    string_literal(&format!("{} new", e.port.entity))
                ),
                "NextId" => format!(
                    "\tif id, ok := {kept}.nextId(); ok {{\n\t\treturn id, nil\n\t}}\n\t// Without a sequence the next id is one past those stored.\n\tif err := s.b.store(ctx); err != nil {{\n\t\tvar none {}\n\t\treturn none, err\n\t}}\n\treturn {}\n",
                    e.port.key.ty,
                    passed(&m)
                ),
                "Update" => format!(
                    "\tthere, known := {kept}.update(row, {from})\n\tif !known {{\n{}\t\treturn {}\n\t}}\n\tif there {{\n\t\ts.b.wrote({}, s.storeChanged)\n\t}}\n\treturn there, nil\n",
                    stored("false").replace("\n\t", "\n\t\t").replacen('\t', "\t\t", 1),
                    passed(&m),
                    string_literal(&format!("{} changed", e.port.entity))
                ),
                "Delete" => format!(
                    "{}\tdeleted, err := {}\n\tif deleted {{\n\t\t{kept}.delete(id)\n\t}}\n\treturn deleted, err\n",
                    stored("false"),
                    passed(&m)
                ),
                name => {
                    let f = (e.finders.iter())
                        .find(|f| finder(&f.wire) == name)
                        .expect("every other method is a lookup");
                    if by_text(self.domain, &f.ty) {
                        let matches = match f.nullable {
                            true => format!("row.{0} != nil && *row.{0} == value", f.pascal),
                            false => format!("row.{} == value", f.pascal),
                        };
                        format!(
                            "\treturn {kept}.lookup(svcLookup{{{}, value}}, func(row {row}) bool {{\n\t\treturn {matches}\n\t}}, func() ([]{row}, error) {{\n\t\treturn {}\n\t}})\n",
                            string_literal(name),
                            passed(&m),
                            row = e.port.ty
                        )
                    } else if e.changed.contains(&f.wire) {
                        format!(
                            "{}\trows, err := {}\n\tfor _, row := range rows {{\n\t\t{kept}.keep(row, true)\n\t}}\n\treturn rows, err\n",
                            stored("nil"),
                            passed(&m)
                        )
                    } else {
                        format!("{}\treturn {}\n", stored("nil"), passed(&m))
                    }
                }
            };
            method(&m, body);
        }
        for m in self.locking_members(e) {
            let body = if m.name == "Hold" {
                format!(
                    "\tif !{kept}.locks(id) {{\n\t\treturn nil\n\t}}\n\treturn {}(ctx, {raw}, id)\n",
                    holder(e)
                )
            } else {
                format!(
                    "\treturn {kept}.load(ctx, id, false, func(ctx context.Context, id {}) (*{}, error) {{\n\t\treturn {}(ctx, {raw}, id)\n\t}})\n",
                    e.port.key.ty,
                    e.port.ty,
                    reader(e)
                )
            };
            method(&m, body);
        }
        let members = self.several(e);
        for (kind, m) in &members {
            let (lock, one) = match kind {
                Several::Load => (true, "Load"),
                Several::Read => (false, "Read"),
                Several::Hold => {
                    let body = format!(
                        "\tvar free []{}\n\tfor _, id := range ids {{\n\t\tif {kept}.locks(id) {{\n\t\t\tfree = append(free, id)\n\t\t}}\n\t}}\n\treturn {}(ctx, {raw}, free)\n",
                        e.port.key.ty,
                        several(&m.name, e)
                    );
                    method(m, body);
                    continue;
                }
                Several::Lookup(_) => {
                    let body = format!(
                        "{}\treturn {}(ctx, {raw}, values)\n",
                        stored("nil"),
                        several(&m.name, e)
                    );
                    method(m, body);
                    continue;
                }
                _ => continue,
            };
            method(m, format!(
                "\terr := {kept}.ahead(ids, {lock}, func(ids []{}) ([]{}, error) {{\n\t\treturn {}(ctx, {raw}, ids)\n\t}})\n\tif err != nil {{\n\t\treturn nil, err\n\t}}\n\treturn svcEach(ctx, ids, s.{one})\n",
                e.port.key.ty,
                e.port.ty,
                several(&m.name, e)
            ));
        }
        let has = |kind: Several| members.iter().any(|(k, _)| *k == kind);
        let write = |name: &str, take: &str, one: String, many: Option<String>| {
            let many = many.map_or(String::new(), |many| {
                format!("\tif len(rows) > 1 {{\n\t\treturn {many}\n\t}}\n")
            });
            format!("func (s {ty}) {name}(ctx context.Context) (bool, error) {{\n\t{take}\n{many}\treturn svcAll(len(rows), func(i int) (bool, error) {{\n\t\treturn {raw}.{one}\n\t}})\n}}\n\n")
        };
        let new = write(
            "storeNew",
            &format!("rows := {kept}.takeNew()"),
            "Insert(ctx, rows[i])".to_string(),
            has(Several::Insert).then(|| format!("{}(ctx, {raw}, rows)", several("InsertMany", e))),
        );
        let changed = e.update.then(|| {
            let (names, one, many) = match e.sum {
                Some(_) => ("rows, from", ", from[i]", ", from"),
                None => ("rows, _", "", ""),
            };
            write(
                "storeChanged",
                &format!("{names} := {kept}.takeChanged()"),
                format!("Update(ctx, rows[i]{one})"),
                has(Several::Update)
                    .then(|| format!("{}(ctx, {raw}, rows{many})", several("UpdateMany", e))),
            )
        });
        out.push_str(&new);
        out.extend(changed);
    }

    /// The lines of `Execute..` that number the ids of the call's rows at once, `lists` being the
    /// variable of each list of further rows and its type.
    pub(super) fn numbered_ahead(
        &self,
        a: &ActionPlan<'_>,
        lists: &[(String, String)],
        batch: &str,
        failed: &str,
    ) -> String {
        let mut out = String::new();
        for e in (self.batched()).filter(|e| e.batch.is_some_and(|b| b.number)) {
            let own = |a: &ActionPlan<'_>| -> Vec<String> {
                (a.numbered.iter().filter(|n| n.entity == e.port.entity))
                    .map(|n| type_ident(n.input))
                    .collect()
            };
            let first = own(a);
            let mut none: Vec<String> = (first.iter())
                .map(|n| format!("given.{n} == nil"))
                .collect();
            let mut count: Vec<String> = Vec::new();
            for (more, (list, ty)) in a.more.iter().zip(lists) {
                for n in own(more.step(&self.service)) {
                    none.push(format!(
                        "svcNone({list}, func(row {ty}) bool {{ return row.Values.{n} != nil }})"
                    ));
                    count.push(format!("len({list})"));
                }
            }
            if count.is_empty() {
                continue;
            }
            let more = count.join(" + ");
            let all = match first.len() {
                0 => more,
                n => format!("{more} + {n}"),
            };
            // gofmt has no space around an operator in one operand of several.
            none.insert(0, format!("{} > 1", all.replace(" + ", "+")));
            let args = if all.contains(" + ") {
                all.replace(" + ", "+")
            } else {
                all
            };
            out.push_str(&format!(
                "\t\t\tif {} {{\n\t\t\t\tids, err := {}(ctx, {batch}.of{}().{}, {args})\n\t\t\t\tif err != nil {{\n\t\t\t\t\treturn given, {failed}\n\t\t\t\t}}\n\t\t\t\t{batch}.{}.numbered = ids\n\t\t\t}}\n",
                none.join(" && "),
                several("NextIds", e),
                type_ident(&e.port.entity),
                self.store_name(e),
                rows(e)
            ));
        }
        out
    }

    /// The line that loads what the further rows of `list` name before the first of them runs.
    pub(super) fn ahead(&self, e: &EntityStore<'_>, writes: bool, batch: &str) -> String {
        format!(
            "{batch}.of{}().{}",
            type_ident(&e.port.entity),
            if writes { "LoadMany" } else { "ReadMany" }
        )
    }

    /// Whether some call looks rows up below each row of a list.
    pub(super) fn looks_up(&self) -> bool {
        (self.service.entities.iter()).any(|e| !e.lookups.is_empty())
    }

    /// The value of [`CHECK_LOOKED_UP_FIELD`] for the finder `f` of the store `at` of `e`, after
    /// those before it.
    pub(super) fn lookup_check(&self, e: &EntityStore<'_>, f: &Field, at: &str) -> String {
        if !self.looks_up() {
            return String::new();
        }
        if e.lookups.iter().all(|l| l.wire != f.wire) {
            return ", nil".to_string();
        }
        let value = format!("row.{}", f.pascal);
        let add = match f.nullable {
            true => format!("\t\t\t\t\tif {value} != nil {{\n\t\t\t\t\t\tvalues = append(values, *{value})\n\t\t\t\t\t}}\n"),
            false => format!("\t\t\t\t\tvalues = append(values, {value})\n"),
        };
        let row = &e.port.ty;
        let call = format!(
            "{}(ctx, {at}, values)",
            several(&format!("{}Many", finder(&f.wire)), e)
        );
        let found = match counts(e, f) {
            None => format!("\t\t\t\treturn {call}\n"),
            // A store may leave the others out, or not; nil is a store without the member.
            Some(counts) => format!(
                "\t\t\t\tfound, err := {call}\n\t\t\t\tif found == nil {{\n\t\t\t\t\treturn nil, err\n\t\t\t\t}}\n\t\t\t\tcounts := []{row}{{}}\n\t\t\t\tfor _, other := range found {{\n\t\t\t\t\tif {counts} {{\n\t\t\t\t\t\tcounts = append(counts, other)\n\t\t\t\t\t}}\n\t\t\t\t}}\n\t\t\t\treturn counts, err\n"
            ),
        };
        format!(
            ", func(ctx context.Context, s {}, rows []{row}) ([]{row}, error) {{\n\t\t\t\tvar values []{}\n\t\t\t\tfor _, row := range rows {{\n{add}\t\t\t\t}}\n{found}\t\t\t}}",
            self.stores,
            field_type(&f.ty),
        )
    }

    /// The field `several` of the store check of `e`. `id` is the id of `row`, `at` its store.
    pub(super) fn several_checks(&self, e: &EntityStore<'_>, id: &str, at: &str) -> String {
        let (row, stores) = (&e.port.ty, &self.stores);
        let mut out = String::new();
        for (kind, m) in self.several(e) {
            let fun = several(&m.name, e);
            let list = format!("(ctx context.Context, s {stores}, rows []{row}");
            out.push_str(&match kind {
                Several::Load | Several::Read => format!(
                    "\t\t\t{}: func{list}) ([]{row}, error) {{\n\t\t\t\tvar ids []{}\n\t\t\t\tfor _, row := range rows {{\n\t\t\t\t\tids = append(ids, {id})\n\t\t\t\t}}\n\t\t\t\treturn {fun}(ctx, {at}, ids)\n\t\t\t}},\n",
                    if kind == Several::Load { "load" } else { "read" },
                    e.port.key.ty
                ),
                Several::Insert => format!("\t\t\tinsert: func{list}) (bool, error) {{\n\t\t\t\treturn {fun}(ctx, {at}, rows)\n\t\t\t}},\n"),
                Several::NextIds => {
                    let key = e.port.key.column().expect("a numbered id is of one column");
                    format!("\t\t\tnumber: func{list}) ([]{row}, error) {{\n\t\t\t\tids, err := {fun}(ctx, {at}, len(rows))\n\t\t\t\tif err != nil || len(ids) == 0 {{\n\t\t\t\t\treturn nil, err\n\t\t\t\t}}\n\t\t\t\tif len(ids) != len(rows) {{\n\t\t\t\t\treturn nil, fmt.Errorf(\"%d ids for %d rows\", len(ids), len(rows))\n\t\t\t\t}}\n\t\t\t\tvar out []{row}\n\t\t\t\tfor i, row := range rows {{\n\t\t\t\t\trow.{} = ids[i]\n\t\t\t\t\tout = append(out, row)\n\t\t\t\t}}\n\t\t\t\treturn out, nil\n\t\t\t}},\n", key.pascal)
                }
                // Beside its lookup, in `finders`.
                Several::Lookup(_) => String::new(),
                // What a lock does shows between two transactions alone.
                Several::Hold => String::new(),
                Several::Update => match e.sum {
                    Some(sum) => format!("\t\t\tupdate: func{list}, from []string) (bool, error) {{\n\t\t\t\tvar states []{0}\n\t\t\t\tfor _, f := range from {{\n\t\t\t\t\tstates = append(states, {0}(f))\n\t\t\t\t}}\n\t\t\t\treturn {fun}(ctx, {at}, rows, states)\n\t\t\t}},\n", tag_enum(sum)),
                    None => format!("\t\t\tupdate: func{list}, from []string) (bool, error) {{\n\t\t\t\treturn {fun}(ctx, {at}, rows)\n\t\t\t}},\n"),
                },
            });
        }
        if out.is_empty() {
            return out;
        }
        format!("\t\tseveral: svcSeveralCheck[{row}]{{\n{out}\t\t}},\n")
    }
}

const ROWS: &str = r#"// svcEach returns the row that load returns for each of ids, each once.
func svcEach[I comparable, R any](ctx context.Context, ids []I, load func(context.Context, I) (*R, error)) ([]R, error) {
	var rows []R
	seen := map[I]bool{}
	for _, id := range ids {
		if seen[id] {
			continue
		}
		seen[id] = true
		row, err := load(ctx, id)
		if err != nil {
			return nil, err
		}
		if row != nil {
			rows = append(rows, *row)
		}
	}
	return rows, nil
}

// svcAll runs write for each of count rows until one is refused.
func svcAll(count int, write func(i int) (bool, error)) (bool, error) {
	for i := 0; i < count; i++ {
		if ok, err := write(i); err != nil || !ok {
			return false, err
		}
	}
	return true, nil
}

// svcNone reports whether is is false for every one of rows.
func svcNone[R any](rows []R, is func(row R) bool) bool {
	for _, row := range rows {
		if is(row) {
			return false
		}
	}
	return true
}

// What of a row is not stored yet.
const (
	svcStored = iota
	svcNew
	svcChanged
)

// svcHeldRow is a row as the call leaves it: row is nil for one it deleted. A changed one must
// still be in the state from.
type svcHeldRow[R, F any] struct {
	row    *R
	locked bool
	write  int
	from   F
}

// svcLookup is a lookup by its method and its value.
type svcLookup struct {
	by    string
	value any
}

// svcRows holds the rows of one entity that a call has read or written. A database may take
// several texts for one id, so places may have a row by more than one.
type svcRows[I comparable, R, F any] struct {
	id       func(row R) I
	held     []*svcHeldRow[R, F]
	places   map[I]*svcHeldRow[R, F]
	lookups  map[svcLookup]map[*svcHeldRow[R, F]]bool
	locked   map[I]bool
	numbered []I
}

func svcKept[I comparable, R, F any](id func(row R) I) *svcRows[I, R, F] {
	return &svcRows[I, R, F]{
		id:      id,
		places:  map[I]*svcHeldRow[R, F]{},
		lookups: map[svcLookup]map[*svcHeldRow[R, F]]bool{},
		locked:  map[I]bool{},
	}
}

func (r *svcRows[I, R, F]) keep(row R, locked bool) *svcHeldRow[R, F] {
	id := r.id(row)
	if held := r.places[id]; held != nil {
		held.locked = held.locked || locked
		return held
	}
	return r.add(id, &svcHeldRow[R, F]{row: &row, locked: locked})
}

func (r *svcRows[I, R, F]) add(id I, held *svcHeldRow[R, F]) *svcHeldRow[R, F] {
	r.held = append(r.held, held)
	r.places[id] = held
	return held
}

// has reports whether the call has the row, locked where lock asks for that.
func (r *svcRows[I, R, F]) has(id I, lock bool) bool {
	held := r.places[id]
	return held != nil && (held.locked || !lock)
}

func (r *svcRows[I, R, F]) load(ctx context.Context, id I, lock bool, ask func(context.Context, I) (*R, error)) (*R, error) {
	if !r.has(id, lock) {
		row, err := ask(ctx, id)
		if err != nil || row == nil {
			return nil, err
		}
		r.places[id] = r.keep(*row, lock)
	}
	held := r.places[id]
	if held.row == nil {
		return nil, nil
	}
	row := *held.row
	return &row, nil
}

// ahead asks in one statement for those of ids the call has not.
func (r *svcRows[I, R, F]) ahead(ids []I, lock bool, ask func(ids []I) ([]R, error)) error {
	var missing []I
	seen := map[I]bool{}
	for _, id := range ids {
		if !seen[id] && !r.has(id, lock) {
			seen[id] = true
			missing = append(missing, id)
		}
	}
	if len(missing) < 2 {
		return nil
	}
	rows, err := ask(missing)
	for _, row := range rows {
		r.keep(row, lock)
	}
	return err
}

// lookup returns the rows a lookup finds now that the call has written what it has.
func (r *svcRows[I, R, F]) lookup(by svcLookup, matches func(row R) bool, ask func() ([]R, error)) ([]R, error) {
	if r.lookups[by] == nil {
		rows, err := ask()
		if err != nil {
			return nil, err
		}
		found := map[*svcHeldRow[R, F]]bool{}
		for _, row := range rows {
			found[r.keep(row, false)] = true
		}
		r.lookups[by] = found
	}
	var out []R
	for _, held := range r.held {
		if held.row != nil && (held.write == svcStored && r.lookups[by][held] || matches(*held.row)) {
			out = append(out, *held.row)
		}
	}
	return out, nil
}

// locks reports whether the row is still to be locked. No other transaction sees one this call
// created.
func (r *svcRows[I, R, F]) locks(id I) bool {
	if held := r.places[id]; r.locked[id] || held != nil && held.write == svcNew {
		return false
	}
	r.locked[id] = true
	return true
}

func (r *svcRows[I, R, F]) insert(row R) bool {
	id := r.id(row)
	if held := r.places[id]; held != nil && held.row != nil {
		return false
	}
	r.add(id, &svcHeldRow[R, F]{row: &row, locked: true, write: svcNew})
	return true
}

// update returns whether there is such a row, and whether the call knows that.
func (r *svcRows[I, R, F]) update(row R, from F) (there, known bool) {
	held := r.places[r.id(row)]
	if held == nil {
		return false, false
	}
	if held.row == nil {
		return false, true
	}
	held.row = &row
	if held.write == svcStored {
		held.write, held.from = svcChanged, from
	}
	return true, true
}

func (r *svcRows[I, R, F]) delete(id I) {
	if held := r.places[id]; held != nil {
		held.row = nil
	}
}

// nextId returns one of the ids the call had numbered at once.
func (r *svcRows[I, R, F]) nextId() (id I, ok bool) {
	if len(r.numbered) == 0 {
		return id, false
	}
	id, r.numbered = r.numbered[0], r.numbered[1:]
	return id, true
}

func (r *svcRows[I, R, F]) take(write int) (rows []R, from []F) {
	for _, held := range r.held {
		if held.write == write {
			held.write = svcStored
			rows, from = append(rows, *held.row), append(from, held.from)
		}
	}
	return rows, from
}

func (r *svcRows[I, R, F]) takeNew() []R {
	rows, _ := r.take(svcNew)
	return rows
}

func (r *svcRows[I, R, F]) takeChanged() ([]R, []F) {
	return r.take(svcChanged)
}

// svcPending stores the writes of one kind to one table.
type svcPending struct {
	of    string
	store func(ctx context.Context) (bool, error)
}

"#;

const BATCH: &str = r#"func (b *svcBatch) wrote(of string, store func(ctx context.Context) (bool, error)) {
	for _, p := range b.pending {
		if p.of == of {
			return
		}
	}
	b.pending = append(b.pending, svcPending{of, store})
}

// store stores what the call has written so far.
func (b *svcBatch) store(ctx context.Context) error {
	pending := b.pending
	b.pending = nil
	for _, p := range pending {
		if b.refused {
			break
		}
		ok, err := p.store(ctx)
		if err != nil {
			return err
		}
		b.refused = !ok
	}
	return nil
}

func (b *svcBatch) flush(ctx context.Context, usecase string) error {
	if err := b.store(ctx); err != nil {
		return &StoreFailed{UseCase: usecase, Cause: err}
	}
	if b.refused {
		return &NotEnabled{UseCase: usecase}
	}
	return nil
}

"#;

/// The field of `svcFinder` for a lookup by the values of several rows.
pub(super) const CHECK_LOOKED_UP_FIELD: &str = r#"	// The lookup by the values of several rows, nil where no call uses it.
	many func(ctx context.Context, s @Stores, rows []R) ([]R, error)
"#;

/// The step on it, in `svcCheckStore`.
pub(super) const CHECK_LOOKED_UP: &str = r#"		if f.many == nil {
			continue
		}
		asked := rows[1:]
		var want []R
		for _, other := range rows {
			for _, row := range asked {
				if f.finds(row, other) {
					want = append(want, other)
					break
				}
			}
		}
		step(f.name+"Many", many(want), func(ctx context.Context, s @Stores) (string, error) {
			rows, err := f.many(ctx, s, asked)
			return many(rows), err
		})
"#;

/// The type of the field `several` of a store check.
pub(super) const CHECK_TYPE: &str = r#"
// svcSeveralCheck is what svcCheckStore needs of the methods on several rows that a call of the
// model uses, nil for the others. number returns none where the store numbers one row at a time.
type svcSeveralCheck[R any] struct {
	load   func(ctx context.Context, s @Stores, rows []R) ([]R, error)
	read   func(ctx context.Context, s @Stores, rows []R) ([]R, error)
	insert func(ctx context.Context, s @Stores, rows []R) (bool, error)
	number func(ctx context.Context, s @Stores, rows []R) ([]R, error)
	update func(ctx context.Context, s @Stores, rows []R, from []string) (bool, error)
}
"#;

/// The steps on several rows, in `svcCheckStore`.
pub(super) const CHECK_SEVERAL: &str = r#"	find := func(when string, want []R) {
		for _, f := range []struct {
			name string
			find func(ctx context.Context, s @Stores, rows []R) ([]R, error)
		}{{"LoadMany ", k.several.load}, {"ReadMany ", k.several.read}} {
			if f.find != nil {
				step(f.name+when, many(want), func(ctx context.Context, s @Stores) (string, error) {
					found, err := f.find(ctx, s, rows)
					return many(found), err
				})
			}
		}
	}
	c.reset()
	find("in an empty store", nil)
	for _, row := range rows[1:] {
		insert("Insert", row, true)
	}
	find("with one absent", rows[1:])
	all := func(when string, want []R) {
		step("All "+when, many(want), func(ctx context.Context, s @Stores) (string, error) {
			found, err := k.all(ctx, s)
			return many(found), err
		})
	}
	if k.several.insert != nil {
		add := func(what string, rows []R, want bool) {
			step(what, strconv.FormatBool(want), func(ctx context.Context, s @Stores) (string, error) {
				ok, err := k.several.insert(ctx, s, rows)
				return strconv.FormatBool(ok), err
			})
		}
		c.reset()
		add("InsertMany", rows, true)
		all("after InsertMany", rows)
		add("InsertMany of an id there is", rows[:1], false)
		if k.several.number != nil {
			step("InsertMany of the next ids", "true", func(ctx context.Context, s @Stores) (string, error) {
				numbered, err := k.several.number(ctx, s, rows)
				if err != nil || len(numbered) == 0 {
					return "true", err
				}
				ok, err := k.several.insert(ctx, s, numbered)
				return strconv.FormatBool(ok), err
			})
		}
	}
	if k.several.update != nil {
		var changed []R
		var from, wrong []string
		other := ""
		for i, row := range rows {
			changed = append(changed, k.rekey(rows[(i+1)%len(rows)], row))
			from = append(from, state(row))
		}
		for _, s := range k.states {
			used := false
			for _, row := range changed {
				used = used || state(row) == s
			}
			if !used {
				other = s
			}
		}
		for i := 0; i < len(rows); i++ {
			wrong = append(wrong, other)
		}
		change := func(what string, from []string, want bool) {
			step(what, strconv.FormatBool(want), func(ctx context.Context, s @Stores) (string, error) {
				ok, err := k.several.update(ctx, s, changed, from)
				return strconv.FormatBool(ok), err
			})
		}
		c.reset()
		change("UpdateMany of absent rows", from, false)
		for _, row := range rows {
			insert("Insert", row, true)
		}
		change("UpdateMany", from, true)
		all("after UpdateMany", changed)
		if other != "" {
			change("UpdateMany from a state no row is in", wrong, false)
			all("after an UpdateMany from a state no row is in", changed)
		}
	}
"#;
