//! The stores of a call that adds several rows ([`super::super::batch`]), in Rust.

use super::super::super::rust::{clone_of, doc, field_type, ident, key_of, OPTION, RESULT};
use super::super::super::string_literal;
use super::super::batch::by_text;
use super::super::{tag_enum, ActionPlan, EntityStore, Member};
use super::{either, finder, next_id, noun, read, Cx, VEC};

/// The type of the state a written row must still be in.
fn from_type(e: &EntityStore<'_>) -> String {
    e.sum
        .map_or("()".to_string(), |sum| tag_enum(sum).to_string())
}

/// `load_many_<entity>` and the like: the member `what` on several rows of `e`.
pub(super) fn many(what: &str, e: &EntityStore<'_>) -> String {
    format!("{what}_many_{}", noun(&e.port.entity))
}

/// `next_<entity>_ids`.
fn next_ids(e: &EntityStore<'_>) -> String {
    format!("{}s", next_id(&e.port.entity))
}

impl Cx<'_> {
    /// The methods on several rows of the store of `e`, each with the body of a store that has none
    /// of its own.
    pub(in super::super) fn several_members(&self, e: &EntityStore<'_>) -> Vec<(Member, String)> {
        let batch = e.batch.unwrap_or_default();
        let (id, row) = (&e.port.key.ty, &e.port.ty);
        let noun = noun(&e.port.entity);
        let mut out = Vec::new();
        let find = |doc: &str, what: &str, one: &str| {
            let member = Member::new(
                doc,
                &many(what, e),
                &[("ids", format!("&[{id}]"))],
                &format!("{VEC}<{row}>"),
            );
            let body = format!("let mut rows = {VEC}::with_capacity(ids.len());\nfor id in ids {{\n    rows.extend(self.{one}(id)AWAIT?);\n}}\n{RESULT}::Ok(rows)");
            (member, body)
        };
        if batch.load {
            out.push(find(
                &format!("The rows with these ids, in one statement, locked in the order of their ids as `load_{noun}` locks one. A store without it runs that for each."),
                "load",
                &format!("load_{noun}"),
            ));
        }
        if batch.read {
            out.push(find(
                &format!("The rows with these ids, in one statement, kept as `{0}` keeps one. A store without it runs that for each.", read(e)),
                "read",
                &read(e),
            ));
        }
        let all = |list: &str, each: &str, call: &str| {
            format!("for {each} in {list} {{\n    if !self.{call}AWAIT? {{\n        return {RESULT}::Ok(false);\n    }}\n}}\n{RESULT}::Ok(true)")
        };
        if batch.insert {
            out.push((
                Member::new(
                    &format!("Stores new rows in one statement: `false` when one was refused as `insert_{noun}` refuses it, and the call then rolls back. A store without it runs that for each."),
                    &many("insert", e),
                    &[("rows", format!("&[{row}]"))],
                    "bool",
                ),
                all("rows", "row", &format!("insert_{noun}(row)")),
            ));
        }
        if batch.number && e.numbers {
            out.push((
                Member::new(
                    &format!("`count` ids for new rows, in one statement, each as `{}` gives one. A store without it gives none, and numbers each row when it is written.", next_id(&e.port.entity)),
                    &next_ids(e),
                    &[("count", "usize".to_string())],
                    &format!("{VEC}<{id}>"),
                ),
                format!("let _ = count;\n{RESULT}::Ok({VEC}::new())"),
            ));
        }
        if batch.update && e.update {
            let (ty, each, call) = match e.sum {
                Some(sum) => (
                    format!("&[({row}, {})]", tag_enum(sum)),
                    "(row, from)",
                    format!("update_{noun}(row, *from)"),
                ),
                None => (format!("&[{row}]"), "row", format!("update_{noun}(row)")),
            };
            out.push((
                Member::new(
                    &format!("Stores rows over the ones with their ids in one statement: `false` when one was refused as `update_{noun}` refuses it, and the call then rolls back. No two have one id. A store without it runs that for each."),
                    &many("update", e),
                    &[("rows", ty)],
                    "bool",
                ),
                all("rows", each, &call),
            ));
        }
        out.extend(self.list_members(e));
        out
    }

    /// The methods of the store of `e` on the rows of a list, each with the body of a store that
    /// has none of its own.
    fn list_members(&self, e: &EntityStore<'_>) -> Vec<(Member, String)> {
        let row = &e.port.ty;
        let hold = e.hold_many.then(|| {
            let hold = super::hold(e);
            (
                Member::new(
                    &super::super::hold_many_doc(&hold),
                    &many("hold", e),
                    &[("ids", format!("&[{}]", e.port.key.ty))],
                    "()",
                ),
                format!("for id in ids {{\n    self.{hold}(id)AWAIT?;\n}}\n{RESULT}::Ok(())"),
            )
        });
        (e.lookups.iter())
            .map(|f| {
                let find = finder(e, f);
                (
                Member::new(
                    &format!("Every row whose `{}` is one of the values, in one statement, held as `{find}` holds them. A store without it runs that for each value.", f.wire),
                    &format!("{find}_many"),
                    &[("values", format!("&[{}]", field_type(&f.ty)))],
                    &format!("{VEC}<{row}>"),
                ),
                format!("let mut rows = {VEC}::new();\nfor value in values {{\n    rows.extend(self.{find}(value)AWAIT?);\n}}\n{RESULT}::Ok(rows)"),
                )
            })
            .chain(hold)
            .collect()
    }

    /// The methods of [`Self::several_members`] with their bodies.
    pub(super) fn provided_several(&self, e: &EntityStore<'_>) -> String {
        (self.several_members(e).iter())
            .map(|(m, body)| {
                let params: String = (m.params.iter())
                    .map(|(n, ty)| format!(", {n}: {ty}"))
                    .collect();
                let head = self.method(&m.name, &params, &m.ok);
                let body = match self.asynchronous {
                    true => format!("async move {{\n{}\n}}", indent(body, 4)),
                    false => body.clone(),
                };
                format!(
                    "{}    {} {{\n{}\n    }}\n",
                    doc(std::slice::from_ref(&m.doc), "    "),
                    head.trim_end_matches(';'),
                    indent(&body, 8)
                )
            })
            .collect()
    }

    /// Whether some call adds several rows.
    pub(super) fn batches(&self) -> bool {
        self.service.entities.iter().any(|e| e.batch.is_some())
    }

    /// The id of the row at `row`.
    fn own_id(&self, e: &EntityStore<'_>, row: &str) -> String {
        key_of(&e.port.key, |f| {
            format!("{row}.{}{}", ident(&f.wire), clone_of(self.domain, &f.ty))
        })
    }

    pub(super) fn print_batch(&self, out: &mut String) {
        if !self.batches() {
            return;
        }
        out.push_str(ROWS);
        let stores = &self.names.stores;
        let held = || self.service.entities.iter().filter(|e| e.batch.is_some());
        out.push_str(&doc(
            &[
                "The stores of a call that adds or changes several rows. They keep the rows the call reads and writes, so a".to_string(),
                "further row reads again nothing the call has, and `rdra_flush` stores what the call wrote: one".to_string(),
                "statement per table, in the order of the first write to each, where the store has the methods on".to_string(),
                "several rows. A lookup by a column asks the database once per value.".to_string(),
            ],
            "",
        ));
        let (mut fields, mut new, mut store) = (String::new(), String::new(), String::new());
        for (i, e) in held().enumerate() {
            let noun = noun(&e.port.entity);
            fields.push_str(&format!(
                "    rows_{noun}: @@TxRows<{}, {}, {}>,\n",
                e.port.key.ty,
                e.port.ty,
                from_type(e)
            ));
            new.push_str(&format!("            rows_{noun}: @@TxRows::new(),\n"));
            store.push_str(&self.stored(i, e));
        }
        out.push_str(&format!(
            "struct @@TxBatch<@@S> {{\n    tx: @@S,\n    /// What is not stored yet: the place of the entity, and whether it is new rows.\n    writes: {VEC}<(usize, bool)>,\n    refused: bool,\n{fields}}}\n\nimpl<@@S: {stores}> @@TxBatch<@@S> {{\n    fn new(tx: @@S) -> Self {{\n        Self {{\n            tx,\n            writes: {VEC}::new(),\n            refused: false,\n{new}        }}\n    }}\n\n    fn wrote(&mut self, entity: usize, new: bool) {{\n        if !self.writes.contains(&(entity, new)) {{\n            self.writes.push((entity, new));\n        }}\n    }}\n\n    /// Stores what the call has written so far.\n    ASYNC fn rdra_store(&mut self) -> {RESULT}<(), @@S::Error> {{\n        for write in ::core::mem::take(&mut self.writes) {{\n            if self.refused {{\n                break;\n            }}\n            let stored = match write {{\n{store}                _ => true,\n            }};\n            self.refused = !stored;\n        }}\n        {RESULT}::Ok(())\n    }}\n\n    ASYNC fn rdra_flush(&mut self, usecase: &'static str) -> {RESULT}<(), {failed}> {{\n        self.rdra_store()AWAIT.map_err(|e| {failed}::StoreFailed(StoreFailed::new(usecase, e)))?;\n        if self.refused {{\n            return {RESULT}::Err({failed}::NotEnabled(NotEnabled::new(usecase)));\n        }}\n        {RESULT}::Ok(())\n    }}\n",
            failed = super::writes::name(self.domain, "CommitFailed"),
        ));
        for e in held() {
            let batch = e.batch.expect("filtered");
            for (on, what, lock) in [(batch.load, "load", true), (batch.read, "read", false)] {
                if on {
                    let noun = noun(&e.port.entity);
                    out.push_str(&format!(
                        "\n    /// Loads the rows of `ids` that the call has not, for the `{what}_{noun}` of each.\n    ASYNC fn rdra_{what}_ahead_{noun}(&mut self, ids: &[&{id}]) -> {RESULT}<(), @@S::Error> {{\n        let ids = self.rows_{noun}.missing(ids, {lock});\n        if ids.len() > 1 {{\n            for row in self.tx.{many}(&ids)AWAIT? {{\n                self.rows_{noun}.keep({own}, row, {lock});\n            }}\n        }}\n        {RESULT}::Ok(())\n    }}\n",
                        id = e.port.key.ty,
                        many = many(what, e),
                        own = self.own_id(e, "row"),
                    ));
                }
            }
        }
        out.push_str("}\n\n");
        let commit = if self.asynchronous {
            format!("async fn commit(self) -> {RESULT}<(), @@S::Error>")
        } else {
            format!("fn commit(self) -> {RESULT}<(), @@S::Error>")
        };
        out.push_str(&format!(
            "impl<@@S: {stores}> {} for @@TxBatch<@@S> {{\n    type Error = @@S::Error;\n\n    {commit} {{\n        self.tx.commit()AWAIT\n    }}\n}}\n\n",
            self.names.tx
        ));
        let mut at = 0;
        for e in &self.service.entities {
            let place = at;
            at += usize::from(e.batch.is_some());
            out.push_str(&format!(
                "impl<@@S: {stores}> {} for @@TxBatch<@@S> {{\n{}}}\n\n",
                self.store_name(e),
                self.over_batch(e, place)
            ));
        }
        if self.domain.keeps_runs() {
            let methods: String = (self.run_members().iter())
                .map(|m| self.implemented(m, &passed(m)))
                .collect();
            out.push_str(&format!(
                "impl<@@S: {stores}> {} for @@TxBatch<@@S> {{\n{methods}}}\n\n",
                self.names.runs
            ));
        }
    }

    /// The arms that store the writes of the rows of `e`, the entity at `place`.
    fn stored(&self, place: usize, e: &EntityStore<'_>) -> String {
        let batch = e.batch.expect("the caller filters");
        let noun = noun(&e.port.entity);
        let arm = |new: bool, take: &str, one: &str, call: &str, several: Option<String>| {
            let rest = match several {
                Some(several) => format!("rows => self.tx.{several}(rows)AWAIT?,\n"),
                None => format!("rows => {{\n                        let mut stored = true;\n                        for {one} in rows {{\n                            stored = stored && self.tx.{call}AWAIT?;\n                        }}\n                        stored\n                    }}\n"),
            };
            format!("                ({place}, {new}) => match self.rows_{noun}.{take}().as_slice() {{\n                    [{one}] => self.tx.{call}AWAIT?,\n                    {rest}                }},\n")
        };
        let mut out = arm(
            true,
            "take_new",
            "row",
            &format!("insert_{noun}(row)"),
            batch.insert.then(|| many("insert", e)),
        );
        if e.update {
            let several = batch.update.then(|| many("update", e));
            out.push_str(&match e.sum {
                Some(_) => arm(
                    false,
                    "take_changed",
                    "(row, from)",
                    &format!("update_{noun}(row, *from)"),
                    several,
                ),
                None => arm(
                    false,
                    "take_changed_rows",
                    "row",
                    &format!("update_{noun}(row)"),
                    several,
                ),
            });
        }
        out
    }

    fn implemented(&self, m: &Member, body: &str) -> String {
        let params: String = (m.params.iter())
            .map(|(n, ty)| format!(", {n}: {ty}"))
            .collect();
        format!(
            "    ASYNC fn {}(&mut self{params}) -> {RESULT}<{}, @@S::Error> {{\n{}\n    }}\n\n",
            m.name,
            m.ok,
            indent(body, 8)
        )
    }

    /// The methods of the store of `e` over the rows a call keeps.
    fn over_batch(&self, e: &EntityStore<'_>, place: usize) -> String {
        let members: Vec<Member> = (self.store_members(e).into_iter())
            .chain(self.locking_members(e))
            .chain(self.list_members(e).into_iter().map(|(m, _)| m))
            .chain(
                (self.several_members(e).into_iter().map(|(m, _)| m)).filter(|m| {
                    // What a call asks of the rows that those of a list name.
                    e.batch.is_some_and(|b| b.load) && m.name == many("load", e)
                }),
            )
            .collect();
        if e.batch.is_none() {
            return members
                .iter()
                .map(|m| self.implemented(m, &passed(m)))
                .collect();
        }
        let noun = noun(&e.port.entity);
        let rows = format!("self.rows_{noun}");
        let find = |m: &Member, lock: bool| {
            format!("if let {OPTION}::Some(row) = {rows}.get(id, {lock}) {{\n    return {RESULT}::Ok(row);\n}}\nmatch {} {{\n    {OPTION}::Some(row) => {RESULT}::Ok({rows}.found(id, {}, row, {lock})),\n    {OPTION}::None => {RESULT}::Ok({OPTION}::None),\n}}", passed(m) + "?", self.own_id(e, "row"))
        };
        let looked_up = |m: &Member, value: &str, matches: &str| {
            format!("let value_text = {value};\nif !{rows}.looked_up({0}, &value_text) {{\n    let rows = {1}?;\n    let rows = rows.into_iter().map(|row| ({2}, row)).collect();\n    {rows}.learn({0}, value_text.clone(), rows);\n}}\n{RESULT}::Ok({rows}.matching({0}, &value_text, {matches}))", string_literal(&m.name), passed(m), self.own_id(e, "row"))
        };
        let from = if e.sum.is_some() { "from" } else { "()" };
        (members.iter())
            .map(|m| {
                let name = m.name.as_str();
                let body = if name == format!("load_{noun}") {
                    find(m, true)
                } else if e.read && name == read(e) {
                    find(m, false)
                } else if e.hold && name == super::hold(e) {
                    format!("if {rows}.locks(id) {{\n    {}?;\n}}\n{RESULT}::Ok(())", passed(m))
                } else if name == format!("all_{noun}") {
                    looked_up(m, &format!("{}::new()", super::STRING), "|_| true")
                } else if name == format!("insert_{noun}") {
                    format!("let new = {rows}.insert({}, row.clone());\nif new {{\n    self.wrote({place}, true);\n}}\n{RESULT}::Ok(new)", self.own_id(e, "row"))
                } else if e.numbers && name == next_id(&e.port.entity) {
                    format!("if let {OPTION}::Some(id) = {rows}.numbered.pop_front() {{\n    return {RESULT}::Ok(id);\n}}\n// Without a sequence the next id is one past those stored.\nself.rdra_store()AWAIT?;\n{}", passed(m))
                } else if name == format!("update_{noun}") {
                    format!("match {rows}.update(&{}, row, {from}) {{\n    {OPTION}::Some(there) => {{\n        if there {{\n            self.wrote({place}, false);\n        }}\n        {RESULT}::Ok(there)\n    }}\n    {OPTION}::None => {{\n        self.rdra_store()AWAIT?;\n        {}\n    }}\n}}", self.own_id(e, "row"), passed(m))
                } else if name == format!("delete_{noun}") {
                    format!("self.rdra_store()AWAIT?;\nlet deleted = {}?;\nif deleted {{\n    {rows}.delete(id);\n}}\n{RESULT}::Ok(deleted)", passed(m))
                } else if name == many("load", e) {
                    format!("self.rdra_load_ahead_{noun}(&ids.iter().collect::<{VEC}<_>>())AWAIT?;\nlet mut rows = {VEC}::with_capacity(ids.len());\nfor id in ids {{\n    rows.extend(self.load_{noun}(id)AWAIT?);\n}}\n{RESULT}::Ok(rows)")
                } else if e.hold_many && name == many("hold", e) {
                    format!("let ids: {VEC}<_> = ids.iter().filter(|id| {rows}.locks(id)).cloned().collect();\nif !ids.is_empty() {{\n    {}?;\n}}\n{RESULT}::Ok(())", passed(m).replace("(ids)", "(&ids)"))
                } else if e.lookups.iter().any(|f| name == format!("{}_many", finder(e, f))) {
                    format!("self.rdra_store()AWAIT?;\n{}", passed(m))
                } else {
                    let f = (e.finders.iter())
                        .find(|f| finder(e, f) == name)
                        .expect("every other method is a lookup");
                    if by_text(self.domain, &f.ty) {
                        let at = ident(&f.wire);
                        let matches = if f.nullable {
                            format!("|row| row.{at}.as_ref() == {OPTION}::Some(value)")
                        } else {
                            format!("|row| row.{at} == *value")
                        };
                        looked_up(m, "value.to_string()", &matches)
                    } else if e.changed.contains(&f.wire) {
                        format!("self.rdra_store()AWAIT?;\nlet found = {}?;\nfor row in &found {{\n    {rows}.keep({}, row.clone(), true);\n}}\n{RESULT}::Ok(found)", passed(m), self.own_id(e, "row"))
                    } else {
                        format!("self.rdra_store()AWAIT?;\n{}", passed(m))
                    }
                };
                self.implemented(m, &body)
            })
            .collect()
    }

    /// The lines of `execute_..` that number the ids of the call's rows at once, `lists` being the
    /// binding of each list of further rows.
    pub(super) fn numbered_ahead(
        &self,
        a: &ActionPlan<'_>,
        lists: &[String],
        tx: &str,
        failed: &str,
    ) -> String {
        let mut out = String::new();
        for e in (self.service.entities.iter()).filter(|e| e.batch.is_some_and(|b| b.number)) {
            let own = |a: &ActionPlan<'_>| -> Vec<String> {
                (a.numbered.iter().filter(|n| n.entity == e.port.entity))
                    .map(|n| ident(n.input))
                    .collect()
            };
            let first = own(a);
            let mut none: Vec<String> = (first.iter())
                .map(|n| format!("given.{n}.is_none()"))
                .collect();
            let mut count: Vec<String> = Vec::new();
            for (more, list) in a.more.iter().zip(lists) {
                for n in own(more.step(&self.service)) {
                    none.push(format!("{list}.iter().all(|row| row.values.{n}.is_none())"));
                    count.push(format!("{list}.len()"));
                }
            }
            if count.is_empty() {
                continue;
            }
            let more = count.join(" + ");
            let all = match first.len() {
                0 => more.clone(),
                n => format!("{more} + {n}"),
            };
            none.insert(0, format!("{all} > 1"));
            out.push_str(&format!(
                "    if {} {{\n        {tx}.rows_{}.numbered = {tx}.tx.{}({all})AWAIT.map_err({failed})?.into();\n    }}\n",
                none.join(" && "),
                noun(&e.port.entity),
                next_ids(e)
            ));
        }
        out
    }
}

/// The call of the same method of the transaction below.
fn passed(m: &Member) -> String {
    let args: Vec<&str> = m.params.iter().map(|(n, _)| n.as_str()).collect();
    format!("self.tx.{}({})AWAIT", m.name, args.join(", "))
}

fn indent(lines: &str, by: usize) -> String {
    let pad = " ".repeat(by);
    let lines: Vec<String> = lines.lines().map(|l| format!("{pad}{l}")).collect();
    lines.join("\n")
}

const ROWS: &str = r#"/// What of a row is not stored yet.
enum @@TxWrite<F> {
    New,
    /// The state the row must still be in.
    From(F),
}

struct @@TxHeld<R, F> {
    /// As the call leaves it: `None` for one it deleted.
    row: ::core::option::Option<R>,
    /// Whether it is locked to be written.
    locked: bool,
    write: ::core::option::Option<@@TxWrite<F>>,
}

/// The rows of one entity that a call has read or written.
struct @@TxRows<I, R, F> {
    held: ::std::vec::Vec<@@TxHeld<R, F>>,
    /// The place of each id among them. A database may take several texts for one id.
    places: ::std::collections::HashMap<I, usize>,
    /// The places each lookup found, by its method and its value.
    lookups: ::std::collections::HashMap<(&'static str, ::std::string::String), ::std::collections::HashSet<usize>>,
    locks: ::std::collections::HashSet<I>,
    numbered: ::std::collections::VecDeque<I>,
}

#[allow(dead_code)] // no model needs every one
impl<I: ::core::clone::Clone + ::core::cmp::Eq + ::core::hash::Hash, R: ::core::clone::Clone, F> @@TxRows<I, R, F> {
    fn new() -> Self {
        Self {
            held: ::std::vec::Vec::new(),
            places: ::std::collections::HashMap::new(),
            lookups: ::std::collections::HashMap::new(),
            locks: ::std::collections::HashSet::new(),
            numbered: ::std::collections::VecDeque::new(),
        }
    }

    fn get(&self, id: &I, lock: bool) -> ::core::option::Option<::core::option::Option<R>> {
        let held = &self.held[*self.places.get(id)?];
        (held.locked || !lock).then(|| held.row.clone())
    }

    fn keep(&mut self, id: I, row: R, locked: bool) -> usize {
        if let ::core::option::Option::Some(place) = self.places.get(&id) {
            self.held[*place].locked |= locked;
            return *place;
        }
        self.held.push(@@TxHeld { row: ::core::option::Option::Some(row), locked, write: ::core::option::Option::None });
        self.places.insert(id, self.held.len() - 1);
        self.held.len() - 1
    }

    /// Keeps the `row` that `asked` found, whose own id is `id`.
    fn found(&mut self, asked: &I, id: I, row: R, locked: bool) -> ::core::option::Option<R> {
        let place = self.keep(id, row, locked);
        self.places.insert(asked.clone(), place);
        self.held[place].row.clone()
    }

    /// Those of `ids` the call has not, each once.
    fn missing(&self, ids: &[&I], lock: bool) -> ::std::vec::Vec<I> {
        let mut seen = ::std::collections::HashSet::new();
        ids.iter()
            .copied()
            .filter(|id| !self.places.get(*id).is_some_and(|p| self.held[*p].locked || !lock))
            .filter(|id| seen.insert(*id))
            .cloned()
            .collect()
    }

    fn looked_up(&self, lookup: &'static str, value: &str) -> bool {
        self.lookups.contains_key(&(lookup, value.to_string()))
    }

    fn learn(&mut self, lookup: &'static str, value: ::std::string::String, rows: ::std::vec::Vec<(I, R)>) {
        let places = rows.into_iter().map(|(id, row)| self.keep(id, row, false)).collect();
        self.lookups.insert((lookup, value), places);
    }

    /// The rows a lookup finds now that the call has written what it has.
    fn matching(&self, lookup: &'static str, value: &str, matches: impl ::core::ops::Fn(&R) -> bool) -> ::std::vec::Vec<R> {
        let found = self.lookups.get(&(lookup, value.to_string()));
        let stored = |place: usize| found.is_some_and(|found| found.contains(&place));
        self.held
            .iter()
            .enumerate()
            .filter_map(|(place, held)| {
                let row = held.row.as_ref()?;
                ((held.write.is_none() && stored(place)) || matches(row)).then(|| row.clone())
            })
            .collect()
    }

    /// Whether the row is still to be locked. No other transaction sees one this call created.
    fn locks(&mut self, id: &I) -> bool {
        let new = self.places.get(id).is_some_and(|p| matches!(self.held[*p].write, ::core::option::Option::Some(@@TxWrite::New)));
        !new && self.locks.insert(id.clone())
    }

    fn insert(&mut self, id: I, row: R) -> bool {
        if self.places.get(&id).is_some_and(|p| self.held[*p].row.is_some()) {
            return false;
        }
        self.held.push(@@TxHeld { row: ::core::option::Option::Some(row), locked: true, write: ::core::option::Option::Some(@@TxWrite::New) });
        self.places.insert(id, self.held.len() - 1);
        true
    }

    /// `None` where the call has not read the row.
    fn update(&mut self, id: &I, row: &R, from: F) -> ::core::option::Option<bool> {
        let held = &mut self.held[*self.places.get(id)?];
        if held.row.is_none() {
            return ::core::option::Option::Some(false);
        }
        held.row = ::core::option::Option::Some(row.clone());
        held.write.get_or_insert(@@TxWrite::From(from));
        ::core::option::Option::Some(true)
    }

    fn delete(&mut self, id: &I) {
        if let ::core::option::Option::Some(place) = self.places.get(id) {
            self.held[*place].row = ::core::option::Option::None;
        }
    }

    fn take_new(&mut self) -> ::std::vec::Vec<R> {
        let new = self.held.iter_mut().filter(|h| matches!(h.write, ::core::option::Option::Some(@@TxWrite::New)));
        new.filter_map(|h| {
            h.write = ::core::option::Option::None;
            h.row.clone()
        })
        .collect()
    }

    fn take_changed(&mut self) -> ::std::vec::Vec<(R, F)> {
        let changed = self.held.iter_mut().filter(|h| matches!(h.write, ::core::option::Option::Some(@@TxWrite::From(_))));
        changed
            .filter_map(|h| match (h.write.take(), &h.row) {
                (::core::option::Option::Some(@@TxWrite::From(from)), ::core::option::Option::Some(row)) => ::core::option::Option::Some((row.clone(), from)),
                _ => ::core::option::Option::None,
            })
            .collect()
    }

    fn take_changed_rows(&mut self) -> ::std::vec::Vec<R> {
        self.take_changed().into_iter().map(|(row, _)| row).collect()
    }
}

"#;

/// The lookup by the values of several rows, in the check of a store.
pub(super) const CHECK_FIND_MANY: &str = r#"    /// The lookup by the columns of all of `rows`: `None` where no call uses it.
    ASYNC fn find_many<@@S: @Stores>(tx: &mut @@S, finder: usize, rows: &[Self::Row]) -> @RESULT<@OPTION<@VEC<Self::Row>>, @@S::Error>;
"#;

/// The step on it, in `conf_check_store`.
pub(super) const CHECK_LOOKED_UP: &str = r#"        let asked = &rows[1..];
        let found = |r: &&C::Row| asked.iter().any(|a| C::finds(i, a, r));
        let want = conf_rows_text::<C>(rows.iter().filter(found).cloned().collect(), &[]);
        let shown = |r: @OPTION<@VEC<C::Row>>| r.map_or_else(|| want.clone(), |r| conf_rows_text::<C>(r, rows));
        step!(format!("{finder}_many"), want.clone(), |tx| C::find_many(&mut tx, i, asked)AWAIT, shown);
"#;

/// What the check of a store needs of a store that a call adds several rows to.
pub(super) const CHECK_MEMBERS: &str = r#"
    /// The members on several rows that a call of the model uses.
    const LOAD_MANY: bool;
    const READ_MANY: bool;
    const INSERT_MANY: bool;
    const NUMBER_MANY: bool;
    const UPDATE_MANY: bool;
    ASYNC fn load_many<@@S: @Stores>(tx: &mut @@S, rows: &[Self::Row]) -> @RESULT<@VEC<Self::Row>, @@S::Error>;
    ASYNC fn read_many<@@S: @Stores>(tx: &mut @@S, rows: &[Self::Row]) -> @RESULT<@VEC<Self::Row>, @@S::Error>;
    ASYNC fn insert_many<@@S: @Stores>(tx: &mut @@S, rows: &[Self::Row]) -> @RESULT<bool, @@S::Error>;
    /// `rows` with ids the store numbers, or none where it numbers one row at a time.
    ASYNC fn number_many<@@S: @Stores>(tx: &mut @@S, rows: &[Self::Row]) -> @RESULT<@VEC<Self::Row>, @@S::Error>;
    /// Each row with the state it must still be in.
    ASYNC fn update_many<@@S: @Stores>(tx: &mut @@S, changes: &[(Self::Row, &str)]) -> @RESULT<bool, @@S::Error>;
"#;

/// The steps on several rows, in `conf_check_store`.
pub(super) const CHECK_SEVERAL: &str = r#"    macro_rules! many {
        ($when:expr, $rows:expr) => {{
            let known: &[C::Row] = $rows;
            let want = || conf_rows_text::<C>(known.to_vec(), &[]);
            if C::LOAD_MANY {
                step!(format!("load of several rows {}", $when), want(), |tx| C::load_many(&mut tx, rows)AWAIT, |r| conf_rows_text::<C>(r, known));
            }
            if C::READ_MANY {
                step!(format!("read of several rows {}", $when), want(), |tx| C::read_many(&mut tx, rows)AWAIT, |r| conf_rows_text::<C>(r, known));
            }
        }};
    }
    macro_rules! holds_all {
        ($when:expr, $rows:expr) => {{
            let known: &[C::Row] = $rows;
            step!(format!("all {}", $when), conf_rows_text::<C>(known.to_vec(), &[]), |tx| C::all(&mut tx)AWAIT, |r| conf_rows_text::<C>(r, known));
        }};
    }
    if C::LOAD_MANY || C::READ_MANY {
        db.reset()AWAIT;
        many!("in an empty store", &[]);
        for row in &rows[1..] {
            writes!("insert", true, |tx| C::insert(&mut tx, row)AWAIT);
        }
        many!("with one absent", &rows[1..]);
    }
    if C::INSERT_MANY {
        db.reset()AWAIT;
        writes!("insert of several rows", true, |tx| C::insert_many(&mut tx, rows)AWAIT);
        holds_all!("after an insert of several rows", rows);
        writes!("insert of several rows with an id there is", false, |tx| C::insert_many(&mut tx, &rows[..1])AWAIT);
        if C::NUMBER_MANY {
            writes!("insert of several rows with the next ids", true, |tx| match C::number_many(&mut tx, rows)AWAIT {
                @RESULT::Ok(r) if r.is_empty() || r.len() == rows.len() => C::insert_many(&mut tx, &r)AWAIT,
                @RESULT::Ok(_) => @RESULT::Ok(false),
                @RESULT::Err(e) => @RESULT::Err(e),
            });
        }
    }
    if C::UPDATE_MANY {
        db.reset()AWAIT;
        let to = |i: usize, row: &C::Row| C::rekey(rows[(i + 1) % rows.len()].clone(), row);
        let changed: @VEC<C::Row> = rows.iter().enumerate().map(|(i, row)| to(i, row)).collect();
        let from = |state: @OPTION<&'static str>| -> @VEC<(C::Row, &'static str)> {
            let of = |(to, row): (&C::Row, &C::Row)| (to.clone(), state.unwrap_or_else(|| C::state(row)));
            changed.iter().zip(rows).map(of).collect()
        };
        writes!("update of several absent rows", false, |tx| C::update_many(&mut tx, &from(@OPTION::None))AWAIT);
        for row in rows {
            writes!("insert", true, |tx| C::insert(&mut tx, row)AWAIT);
        }
        writes!("update of several rows", true, |tx| C::update_many(&mut tx, &from(@OPTION::None))AWAIT);
        holds_all!("after an update of several rows", &changed);
        if let @OPTION::Some(other) = C::states().into_iter().find(|s| changed.iter().all(|r| C::state(r) != *s)) {
            writes!("update of several rows from a state none is in", false, |tx| C::update_many(&mut tx, &from(@OPTION::Some(other)))AWAIT);
            holds_all!("after an update of several rows from a state none is in", &changed);
        }
    }
"#;

impl Cx<'_> {
    /// Whether some call looks rows up below each row of a list.
    pub(super) fn looks_up(&self) -> bool {
        (self.service.entities.iter()).any(|e| !e.lookups.is_empty())
    }

    /// The member of [`CHECK_FIND_MANY`], for the store of `e`.
    pub(super) fn lookup_checks(&self, e: &EntityStore<'_>) -> String {
        if !self.looks_up() {
            return String::new();
        }
        let finds: String = (e.finders.iter().enumerate())
            .filter(|(_, f)| e.lookups.iter().any(|l| l.wire == f.wire))
            .map(|(i, f)| {
                let each = if f.nullable { "filter_map" } else { "map" };
                // A store may leave these rows out, or not.
                let counts = match e.left_out(f).as_slice() {
                    [] => String::new(),
                    states => format!(".map(|found| found.into_iter().filter(|row| !matches!(Self::state(row), {})).collect())", either(states)),
                };
                format!(
                    "            {i} => {{\n                let values: {VEC}<_> = rows.iter().{each}(|row| row.{}{}).collect();\n                tx.{}_many(&values)AWAIT{counts}.map({OPTION}::Some)\n            }}\n",
                    ident(&f.wire),
                    clone_of(self.domain, &f.ty),
                    finder(e, f)
                )
            })
            .collect();
        let (unused, body) = match finds.is_empty() {
            true => ("_", format!("{RESULT}::Ok({OPTION}::None)")),
            false => ("", format!("match finder {{\n{finds}            _ => {RESULT}::Ok({OPTION}::None),\n        }}")),
        };
        let (row, stores) = (&e.port.ty, &self.names.stores);
        format!(
            "\n    ASYNC fn find_many<@@S: {stores}>({unused}tx: &mut @@S, {unused}finder: usize, {unused}rows: &[{row}]) -> {RESULT}<{OPTION}<{VEC}<{row}>>, @@S::Error> {{\n        {body}\n    }}\n"
        )
    }

    /// The members of [`CHECK_MEMBERS`], for the store of `e`. `id` is the id of `row`.
    pub(super) fn several_checks(&self, e: &EntityStore<'_>, id: &str) -> String {
        let batch = e.batch.unwrap_or_default();
        if !self.batches() {
            return String::new();
        }
        let (row, stores) = (&e.port.ty, &self.names.stores);
        let (number, update) = (batch.number && e.numbers, batch.update && e.update);
        let rows = format!("{VEC}<{row}>");
        let method = |on: bool, name: &str, param: (&str, &str), ok: &str, body: String| {
            let (used, body) = match on {
                true => ("", body),
                false if ok == "bool" => ("_", format!("{RESULT}::Ok(false)")),
                false => ("_", format!("{RESULT}::Ok({VEC}::new())")),
            };
            format!(
                "\n    ASYNC fn {name}<@@S: {stores}>({used}tx: &mut @@S, {used}{}: {}) -> {RESULT}<{ok}, @@S::Error> {{\n        {body}\n    }}\n",
                param.0, param.1
            )
        };
        let given = ("rows", format!("&[{row}]"));
        let given = (given.0, given.1.as_str());
        let find = |member: String| {
            format!("let ids: {VEC}<_> = rows.iter().map(|row| {id}).collect();\n        tx.{member}(&ids)AWAIT")
        };
        let numbered = match e.port.key.column() {
            Some(f) if number => format!(
                "let ids = tx.{}(rows.len())AWAIT?;\n        let numbered = rows.iter().zip(ids).map(|(row, id)| {{\n            let mut row = row.clone();\n            row.{} = id;\n            row\n        }});\n        {RESULT}::Ok(numbered.collect())",
                next_ids(e),
                ident(&f.wire)
            ),
            _ => String::new(),
        };
        let changed = match e.sum {
            Some(sum) => format!(
                "let mut rows = {VEC}::with_capacity(changes.len());\n        for (row, from) in changes {{\n            let {RESULT}::Ok(from) = from.parse::<{}>() else {{\n                return {RESULT}::Ok(false);\n            }};\n            rows.push((row.clone(), from));\n        }}\n        tx.{}(&rows)AWAIT",
                tag_enum(sum),
                many("update", e)
            ),
            None => format!(
                "let rows: {rows} = changes.iter().map(|(row, _)| row.clone()).collect();\n        tx.{}(&rows)AWAIT",
                many("update", e)
            ),
        };
        let used = [
            ("LOAD", batch.load),
            ("READ", batch.read),
            ("INSERT", batch.insert),
            ("NUMBER", number),
            ("UPDATE", update),
        ];
        let used = used.map(|(what, on)| format!("    const {what}_MANY: bool = {on};\n"));
        let mut out = format!("\n{}", used.concat());
        out.push_str(&method(
            batch.load,
            "load_many",
            given,
            &rows,
            find(many("load", e)),
        ));
        out.push_str(&method(
            batch.read,
            "read_many",
            given,
            &rows,
            find(many("read", e)),
        ));
        out.push_str(&method(
            batch.insert,
            "insert_many",
            given,
            "bool",
            format!("tx.{}(rows)AWAIT", many("insert", e)),
        ));
        out.push_str(&method(number, "number_many", given, &rows, numbered));
        let changes = format!("&[({row}, &str)]");
        out.push_str(&method(
            update,
            "update_many",
            ("changes", &changes),
            "bool",
            changed,
        ));
        out
    }
}
