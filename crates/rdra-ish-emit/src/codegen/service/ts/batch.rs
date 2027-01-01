//! The stores of a call that adds several rows ([`super::super::batch`]), in TypeScript.

use super::super::super::ir::Field;
use super::super::super::ts::{doc, field_type, key_of, property};
use super::super::super::{string_literal, type_ident};
use super::super::batch::{by_text, Batch};
use super::super::{ActionPlan, EntityStore, Member, Service};
use super::{finder, from_param, member, name, DomainModel};

/// The binding of [`ROWS`] that holds the rows of `e`.
pub(super) fn rows(e: &EntityStore<'_>) -> String {
    format!("batch.{}", member(&e.port.entity))
}

/// The members on several rows that the store of `e` may have.
pub(in super::super) fn members(e: &EntityStore<'_>) -> Vec<Member> {
    let batch = e.batch.unwrap_or_default();
    let (id, row) = (&e.port.key.ty, &e.port.ty);
    let ids = [("ids", format!("readonly {id}[]"))];
    let found = format!("readonly {row}[]");
    let mut out = Vec::new();
    if batch.load {
        out.push(Member::new(
            "The rows with these ids, in one statement, locked in the order of their ids as `load` locks one. A store without it runs `load` for each.",
            "loadMany",
            &ids,
            &found,
        ));
    }
    if batch.read {
        out.push(Member::new(
            "The rows with these ids, in one statement, kept as `read` keeps one. A store without it runs `read` for each.",
            "readMany",
            &ids,
            &found,
        ));
    }
    if batch.insert {
        out.push(Member::new(
            "Stores new rows in one statement: false when one was refused as `insert` refuses it, and the call then rolls back. A store without it runs `insert` for each.",
            "insertMany",
            &[("rows", format!("readonly {row}[]"))],
            "boolean",
        ));
    }
    if batch.number && e.numbers {
        out.push(Member::new(
            "`count` ids for new rows, in one statement, each as `nextId` gives one. A store without it runs `nextId` for each.",
            "nextIds",
            &[("count", "number".to_string())],
            &format!("readonly {id}[]"),
        ));
    }
    if batch.update && e.update {
        let from = from_param(e).map_or(String::new(), |(n, ty)| format!("; {n}: {ty}"));
        out.push(Member::new(
            "Stores rows over the ones with their ids in one statement: false when one was refused as `update` refuses it, and the call then rolls back. No two have one id. A store without it runs `update` for each.",
            "updateMany",
            &[("changes", format!("readonly Readonly<{{ row: {row}{from} }}>[]"))],
            "boolean",
        ));
    }
    for f in &e.lookups {
        let find = finder(&f.wire);
        out.push(Member::new(
            &format!("Every row whose `{}` is one of the values, in one statement, held as `{find}` holds them. A store without it runs `{find}` for each value.", f.wire),
            &format!("{find}Many"),
            &[("values", format!("readonly {}[]", field_type(&f.ty)))],
            &found,
        ));
    }
    if e.hold_many {
        out.push(Member::new(
            &super::super::hold_many_doc("hold"),
            "holdMany",
            &ids,
            "void",
        ));
    }
    out
}

/// `$lookedUp`, for a service that looks rows up below each row of a list, and `$holdAll`, for one
/// that holds the rows of a list.
pub(super) fn print_of_lists(service: &Service<'_>, out: &mut String) {
    if service.entities.iter().any(|e| !e.lookups.is_empty()) {
        out.push_str(LOOKED_UP);
    }
    if service.entities.iter().any(|e| e.hold_many) {
        out.push_str(HOLD_ALL);
    }
    let in_order =
        |a: &ActionPlan<'_>| (a.lists.iter()).any(|l| l.sources.iter().any(|s| a.in_order(l, s)));
    if service.actions.iter().any(in_order) {
        out.push_str(LOADED);
    }
}

/// Holds the rows of the store `at` with the ids of the list `ids`.
pub(super) fn hold_all(at: &str, ids: &str) -> String {
    format!("$holdAll({ids}, (id) => {at}.hold?.(id), (ids) => {at}.holdMany?.(ids))")
}

/// The rows of the store `at` of `e` whose `f` is one of the list `values`.
pub(super) fn looked_up(f: &Field, at: &str, values: &str) -> String {
    let find = finder(&f.wire);
    format!(
        "$lookedUp({values}, (value) => {at}.{find}(value), (values) => {at}.{find}Many?.(values))"
    )
}

/// What the check of a store adds for the lookups by several values: a member of each finder, and
/// the step on it.
pub(super) fn looked_up_checks(service: &Service<'_>) -> (&'static str, &'static str) {
    match service.entities.iter().any(|e| !e.lookups.is_empty()) {
        true => (
            "; findMany?: (stores: @Stores<E>, rows: readonly Row[]) => Promise<Result<readonly Row[], E> | undefined>",
            CHECK_LOOKED_UP,
        ),
        false => ("", ""),
    }
}

/// `$batched`, for a service with a call that adds several rows.
pub(super) fn print(domain: &DomainModel, service: &Service<'_>, out: &mut String) {
    if service.entities.iter().all(|e| e.batch.is_none()) {
        return;
    }
    let stores = name(domain, "Stores");
    out.push_str(ROWS);
    out.push_str(&doc(
        &[
            "The stores of a call that adds or changes several rows. They keep the rows the call reads and writes, so a".to_string(),
            "further row reads again nothing the call has, and `flush` stores what the call wrote: one".to_string(),
            "statement per table, in the order of the first write to each, where the store has the members on".to_string(),
            "several rows. A lookup by a column asks the database once per value.".to_string(),
        ],
        "",
    ));
    out.push_str(&format!(
        "function $batched<E>(stores: {stores}<E>) {{\n  const pending = $pending<E>();\n"
    ));
    let (mut held, mut names) = (String::new(), String::new());
    for e in &service.entities {
        let at = property(&member(&e.port.entity));
        let Some(batch) = e.batch else {
            held.push_str(&format!("      {at}: stores.{at},\n"));
            continue;
        };
        let binding = format!("${}", member(&e.port.entity));
        out.push_str(&store(domain, e, batch, &binding));
        held.push_str(&format!("      {at}: {binding}Store,\n"));
        names.push_str(&format!("    {at}: {binding},\n"));
    }
    if domain.keeps_runs() {
        held.push_str("      runs: stores.runs,\n");
    }
    out.push_str(&format!(
        "  const held: {stores}<E> = {{\n{}  }};\n  return {{\n    stores: held,\n{names}    flush: pending.flush,\n  }};\n}}\n\n",
        held.replace("      ", "    ")
    ));
}

/// The rows of `e` and its store over them.
fn store(domain: &DomainModel, e: &EntityStore<'_>, batch: Batch, binding: &str) -> String {
    let at = format!("stores.{}", member(&e.port.entity));
    let (id, row) = (&e.port.key.ty, &e.port.ty);
    let key = match e.port.key.column() {
        Some(_) => "(id) => globalThis.String(id)".to_string(),
        None => format!("{id}.key"),
    };
    let from_ty = from_param(e).map_or("undefined".to_string(), |(_, ty)| ty);
    let arg = if e.sum.is_some() { ", from" } else { "" };
    let read = |by: &str| match e.read {
        true => format!("{at}.read?.({by}) ?? {at}.load({by})"),
        false => format!("{at}.load({by})"),
    };
    let own = match e.port.key.column() {
        Some(f) => format!("row.{}", property(&f.wire)),
        None => format!(
            "({})",
            key_of(&e.port.key, |f| format!("row.{}", property(&f.wire)))
        ),
    };
    let several = |on: bool, member: &str| match on {
        true => format!("{at}.{member}"),
        false => "undefined".to_string(),
    };
    // One row takes the statement on one.
    let all = |on: bool, member: &str, one: String| {
        let each = format!("$each(all, ({one})");
        match on {
            true => {
                format!("(all) => (all.length > 1 ? {at}.{member}?.(all) : undefined) ?? {each}")
            }
            false => format!("(all) => {each}"),
        }
    };
    let parts = [
        ("key", key),
        ("id", format!("(row) => {own}")),
        ("load", format!("(id) => {at}.load(id)")),
        ("read", format!("(id) => {}", read("id"))),
        ("loadMany", several(batch.load, "loadMany")),
        ("readMany", several(batch.read, "readMany")),
        ("nextIds", several(batch.number, "nextIds")),
        (
            "insert",
            all(
                batch.insert,
                "insertMany",
                format!("row) => {at}.insert(row)"),
            ),
        ),
        (
            "update",
            match e.update {
                true => all(
                    batch.update,
                    "updateMany",
                    format!("{{ row{arg} }}) => {at}.update(row{arg})"),
                ),
                false => "undefined".to_string(),
            },
        ),
    ];
    let parts: String = (parts.iter())
        .filter(|(_, value)| value != "undefined")
        .map(|(name, value)| format!("    {name}: {value},\n"))
        .collect();
    let mut members = format!("    load: (id) => {binding}.get(id, true),\n");
    if e.read {
        members.push_str(&format!("    read: (id) => {binding}.get(id, false),\n"));
    }
    for (on, name, locked) in [
        (batch.load, "loadMany", true),
        (batch.read, "readMany", false),
    ] {
        if on {
            members.push_str(&format!(
                "    {name}: (ids) => {binding}.many(ids, {locked}),\n"
            ));
        }
    }
    if e.hold {
        members.push_str(&format!(
            "    hold: (id) => {binding}.hold([id], () => {at}.hold?.(id)),\n"
        ));
    }
    if e.hold_many {
        members.push_str(&format!(
            "    holdMany: (ids) => {binding}.hold(ids, (ids) => {}),\n",
            hold_all(&at, "ids")
        ));
    }
    for f in &e.finders {
        let find = finder(&f.wire);
        members.push_str(&if by_text(domain, &f.ty) {
            format!(
                "    {find}: (value) => {binding}.find(`{find} ${{value}}`, () => {at}.{find}(value), (row) => row.{} === value),\n",
                property(&f.wire)
            )
        } else if e.changed.contains(&f.wire) {
            format!("    {find}: (value) => {binding}.locked(() => {at}.{find}(value)),\n")
        } else {
            format!("    {find}: (value) => pending.after(() => {at}.{find}(value)),\n")
        });
    }
    for f in &e.lookups {
        members.push_str(&format!(
            "    {}Many: (values) => pending.after(() => {}),\n",
            finder(&f.wire),
            looked_up(f, &at, "values")
        ));
    }
    members.push_str(&format!(
        "    all: () => {binding}.find(\"all\", () => {at}.all(), () => true),\n    insert: async (row) => ({{ ok: true, value: {binding}.insert(row) }}),\n"
    ));
    if e.numbers {
        members.push_str(&format!(
            "    nextId: () => {binding}.nextId(() => {at}.nextId()),\n"
        ));
    }
    if e.update {
        members.push_str(&format!(
            "    update: (row{arg}) => {binding}.update(row, {}),\n",
            if e.sum.is_some() { "from" } else { "undefined" }
        ));
    }
    if e.delete {
        members.push_str(&format!(
            "    delete: (id{arg}) => {binding}.remove(id, () => {at}.delete(id{arg})),\n"
        ));
    }
    format!(
        "  const {binding} = $rows<{id}, {row}, {from_ty}, E>(pending, {{\n{parts}  }});\n  const {binding}Store: {}<E> = {{\n{members}  }};\n",
        super::store_name(domain, e)
    )
}

/// The members of `$StoreCheck` for the ones on several rows, for the store `at` of `e`, whose
/// row `r` has the id `id`.
pub(super) fn checks(e: &EntityStore<'_>, at: &str, id: &str) -> String {
    let mut out = String::new();
    // The last are the lookups, which are beside the ones by one value in `finders`, and
    // `holdMany`: what a lock does shows between two transactions alone.
    let several = members(e).len() - e.lookups.len() - usize::from(e.hold_many);
    for m in members(e).into_iter().take(several) {
        out.push_str(&match (m.name.as_str(), e.port.key.column()) {
            ("loadMany" | "readMany", _) => {
                format!("    {0}: async (s, rs) => {at}.{0}?.(rs.map((r) => {id})),\n", m.name)
            }
            ("insertMany", _) => format!("    insertMany: async (s, rs) => {at}.insertMany?.(rs),\n"),
            ("updateMany", _) => format!("    updateMany: async (s, rs) => {at}.updateMany?.(rs),\n"),
            ("nextIds", Some(f)) => {
                let key = property(&f.wire);
                format!("    numberMany: async (s, rs) => {{\n      const next = await {at}.nextIds?.(rs.length);\n      return next?.ok === true ? {{ ok: true, value: rs.flatMap((r, i) => next.value.slice(i, i + 1).map((id) => ({{ ...r, {}: id }}))) }} : next;\n    }},\n", key)
            }
            _ => unreachable!("a member on several rows"),
        });
    }
    out
}

/// The lines of the values function's wrapper that number the further rows' ids at once, and
/// those of `execute..` that load the rows they name.
pub(super) fn ahead(service: &Service<'_>, a: &ActionPlan<'_>) -> String {
    let mut out = String::new();
    for e in service
        .entities
        .iter()
        .filter(|e| e.batch.is_some_and(|b| b.number))
    {
        let own = |a: &ActionPlan<'_>| -> Vec<String> {
            (a.numbered.iter().filter(|n| n.entity == e.port.entity))
                .map(|n| super::local(n.input))
                .collect()
        };
        let mut ids: Vec<String> = own(a).iter().map(|n| format!("given.value.{n}")).collect();
        let mut several = false;
        for more in &a.more {
            for n in own(more.step(service)) {
                several = true;
                let list = super::local(&more.field(service));
                ids.push(format!("...${list}.map((row) => row.{n})"));
            }
        }
        if several {
            out.push_str(&format!(
                "      const $numbered{0} = await {1}.number([{2}]);\n      if (!$numbered{0}.ok) {{\n        return $storeFailed({3}, $numbered{0}.error);\n      }}\n",
                type_ident(&e.port.entity),
                rows(e),
                ids.join(", "),
                string_literal(&a.method.usecase)
            ));
        }
    }
    out
}

const ROWS: &str = r#"type $Ran<T, E> = Promise<Result<T, E>>;

/** What a call has written and not stored yet: a statement for each kind of write to each table, in the order of the first of each. */
type $Pending<E> = Readonly<{
  add: (group: () => $Ran<boolean, E>) => void;
  /** Runs `ask` over what the call wrote. */
  after: <T>(ask: () => $Ran<T, E>) => $Ran<T, E>;
  flush: (usecase: string) => $Ran<void, NotEnabled | StoreFailed>;
}>;

function $pending<E>(): $Pending<E> {
  const groups: (() => $Ran<boolean, E>)[] = [];
  let refused = false;
  const stored = async (): $Ran<void, E> => {
    for (const group of groups.splice(0)) {
      const r = refused ? null : await group();
      if (r?.ok === false) {
        return r;
      }
      refused ||= r?.value === false;
    }
    return { ok: true, value: undefined };
  };
  return {
    add: (group) => {
      if (!groups.includes(group)) {
        groups.push(group);
      }
    },
    after: async (ask) => {
      const r = await stored();
      return r.ok ? ask() : r;
    },
    flush: async (usecase) => {
      const r = await stored();
      if (!r.ok) {
        return $storeFailed(usecase, r.error);
      }
      return refused ? { ok: false, error: { kind: "NotEnabled", usecase } } : r;
    },
  };
}

/** Runs `run` on each until one is refused. */
async function $each<T, E>(all: readonly T[], run: (one: T) => $Ran<boolean, E>): $Ran<boolean, E> {
  for (const one of all) {
    const r = await run(one);
    if (!r.ok || !r.value) {
      return r;
    }
  }
  return { ok: true, value: true };
}

/** How the store of one entity runs what [`$rows`] asks of it. */
type $RowStore<Id, Row, From, E> = Readonly<{
  /** One text per id. */
  key: (id: Id) => string;
  id: (row: Row) => Id;
  load: (id: Id) => $Ran<Row | null, E>;
  read: (id: Id) => $Ran<Row | null, E>;
  loadMany?: ((ids: readonly Id[]) => $Ran<readonly Row[], E>) | undefined;
  readMany?: ((ids: readonly Id[]) => $Ran<readonly Row[], E>) | undefined;
  nextIds?: ((count: number) => $Ran<readonly Id[], E>) | undefined;
  insert: (rows: readonly Row[]) => $Ran<boolean, E>;
  update?: (changes: readonly Readonly<{ row: Row; from: From }>[]) => $Ran<boolean, E>;
}>;

/** A row as the call leaves it, `null` for one it deleted; whether it is locked to be written; and what is not stored of it. */
type $Held<Row, From> = { row: Row | null; locked: boolean; write: null | "insert" | Readonly<{ from: From }> };

/** The rows of one entity that a call has read or written. */
function $rows<Id, Row, From, E>(pending: $Pending<E>, store: $RowStore<Id, Row, From, E>) {
  const held = new Map<string, $Held<Row, From>>();
  // The key of the row that a text of an id found: a database may take several for one id.
  const keys = new Map<string, string>();
  // The keys each lookup found.
  const found = new Map<string, ReadonlySet<string>>();
  const locks = new Set<string>();
  let numbered: readonly Id[] = [];
  const of = (id: Id): $Held<Row, From> | undefined => {
    const key = store.key(id);
    return held.get(keys.get(key) ?? key);
  };
  const keep = (row: Row, locked: boolean): string => {
    const key = store.key(store.id(row));
    const now = held.get(key);
    if (now === undefined) {
      held.set(key, { row, locked, write: null });
    } else {
      now.locked ||= locked;
    }
    return key;
  };
  const inserts = (): $Ran<boolean, E> => {
    const rows: Row[] = [];
    for (const h of held.values()) {
      if (h.write === "insert" && h.row !== null) {
        rows.push(h.row);
        h.write = null;
      }
    }
    return store.insert(rows);
  };
  const updates = async (): $Ran<boolean, E> => {
    const changes: { row: Row; from: From }[] = [];
    for (const h of held.values()) {
      if (h.write !== null && h.write !== "insert" && h.row !== null) {
        changes.push({ row: h.row, from: h.write.from });
        h.write = null;
      }
    }
    return store.update?.(changes) ?? { ok: true, value: false };
  };
  const get = async (id: Id, lock: boolean): $Ran<Row | null, E> => {
    const now = of(id);
    if (now !== undefined && (now.locked || !lock)) {
      return { ok: true, value: now.row };
    }
    const r = await (lock ? store.load(id) : store.read(id));
    if (!r.ok || r.value === null) {
      return r;
    }
    const key = keep(r.value, lock);
    keys.set(store.key(id), key);
    return { ok: true, value: held.get(key)?.row ?? null };
  };
  /** Loads the rows of `ids` that the call has not, for the `get` of each. */
  const prefetch = async (ids: readonly Id[], lock: boolean): $Ran<void, E> => {
    const asked = new Map<string, Id>();
    for (const id of ids) {
      const now = of(id);
      if (now === undefined || (lock && !now.locked)) {
        asked.set(store.key(id), id);
      }
    }
    const r = asked.size > 1 ? await (lock ? store.loadMany : store.readMany)?.([...asked.values()]) : undefined;
    if (r?.ok === false) {
      return r;
    }
    for (const row of r?.value ?? []) {
      keep(row, lock);
    }
    return { ok: true, value: undefined };
  };
  return {
    get,
    prefetch,
    many: async (ids: readonly Id[], lock: boolean): $Ran<readonly Row[], E> => {
      const fetched = await prefetch(ids, lock);
      if (!fetched.ok) {
        return fetched;
      }
      const rows = new Set<Row>();
      for (const id of ids) {
        const r = await get(id, lock);
        if (!r.ok) {
          return r;
        }
        if (r.value !== null) {
          rows.add(r.value);
        }
      }
      return { ok: true, value: [...rows] };
    },
    /** The rows `ask` finds and locks to be written. */
    locked: async (ask: () => $Ran<readonly Row[], E>): $Ran<readonly Row[], E> => {
      const r = await pending.after(ask);
      for (const row of r.ok ? r.value : []) {
        keep(row, true);
      }
      return r;
    },
    find: async (lookup: string, ask: () => $Ran<readonly Row[], E>, matches: (row: Row) => boolean): $Ran<readonly Row[], E> => {
      let stored = found.get(lookup);
      if (stored === undefined) {
        const r = await ask();
        if (!r.ok) {
          return r;
        }
        stored = new Set(r.value.map((row) => keep(row, false)));
        found.set(lookup, stored);
      }
      const rows: Row[] = [];
      for (const [key, { row, write }] of held) {
        if (row !== null && ((write === null && stored.has(key)) || matches(row))) {
          rows.push(row);
        }
      }
      return { ok: true, value: rows };
    },
    hold: async (ids: readonly Id[], ask: (ids: readonly Id[]) => $Ran<void, E> | undefined): $Ran<void, E> => {
      // No other transaction sees a row this one created.
      const free = ids.filter((id) => !locks.has(store.key(id)) && of(id)?.write !== "insert");
      for (const id of free) {
        locks.add(store.key(id));
      }
      return (free.length === 0 ? undefined : await ask(free)) ?? { ok: true, value: undefined };
    },
    insert: (row: Row): boolean => {
      const key = store.key(store.id(row));
      if ((held.get(key)?.row ?? null) !== null) {
        return false;
      }
      held.set(key, { row, locked: true, write: "insert" });
      pending.add(inserts);
      return true;
    },
    update: (row: Row, from: From): $Ran<boolean, E> => {
      const now = of(store.id(row));
      if (now === undefined) {
        return pending.after(async () => store.update?.([{ row, from }]) ?? { ok: true, value: false });
      }
      if (now.row !== null) {
        now.row = row;
        if (now.write === null) {
          now.write = { from };
          pending.add(updates);
        }
      }
      return Promise.resolve({ ok: true, value: now.row !== null });
    },
    remove: async (id: Id, ask: () => $Ran<boolean, E>): $Ran<boolean, E> => {
      const r = await pending.after(ask);
      const now = of(id);
      if (r.ok && r.value && now !== undefined) {
        now.row = null;
      }
      return r;
    },
    /** Asks for the ids of the rows that `given` gives none, where that is all of them. */
    number: async (given: readonly (Id | undefined)[]): $Ran<void, E> => {
      const count = given.length;
      const r = count > 1 && given.every((id) => id === undefined) ? await store.nextIds?.(count) : undefined;
      if (r?.ok === false) {
        return r;
      }
      numbered = r?.value ?? [];
      return { ok: true, value: undefined };
    },
    nextId: (ask: () => $Ran<Id, E>): $Ran<Id, E> => {
      const [id, ...rest] = numbered;
      numbered = rest;
      // Without a sequence the next id is one past those stored.
      return id === undefined ? pending.after(ask) : Promise.resolve({ ok: true, value: id });
    },
  };
}

"#;

const LOOKED_UP: &str = r#"/** The rows that a lookup by each of `values` finds: by one statement, `many`, where the store has it. */
async function $lookedUp<Value, Row, E>(
  values: readonly Value[],
  one: (value: Value) => Promise<Result<readonly Row[], E>>,
  many: (values: readonly Value[]) => Promise<Result<readonly Row[], E>> | undefined,
): Promise<Result<readonly Row[], E>> {
  const each = [...new Set(values)];
  const found = each.length > 1 ? await many(each) : undefined;
  if (found !== undefined) {
    return found;
  }
  const rows: Row[] = [];
  for (const value of each) {
    const r = await one(value);
    if (!r.ok) {
      return r;
    }
    for (const row of r.value) {
      rows.push(row);
    }
  }
  return { ok: true, value: rows };
}

"#;

const LOADED: &str = r#"/** The rows with these ids: by one statement, `many`, where the store has it. */
async function $loaded<Id, Row, E>(
  ids: readonly Id[],
  one: (id: Id) => Promise<Result<Row | null, E>>,
  many: (ids: readonly Id[]) => Promise<Result<readonly Row[], E>> | undefined,
): Promise<Result<readonly Row[], E>> {
  const found = ids.length > 1 ? await many(ids) : undefined;
  if (found !== undefined) {
    return found;
  }
  const rows: Row[] = [];
  for (const id of ids) {
    const r = await one(id);
    if (!r.ok) {
      return r;
    }
    if (r.value !== null) {
      rows.push(r.value);
    }
  }
  return { ok: true, value: rows };
}

"#;

const HOLD_ALL: &str = r#"/** Holds the row of each of `ids`: by one statement, `many`, where the store has it. */
async function $holdAll<Id, E>(
  ids: readonly Id[],
  one: (id: Id) => Promise<Result<void, E>> | undefined,
  many: (ids: readonly Id[]) => Promise<Result<void, E>> | undefined,
): Promise<Result<void, E>> {
  const held = ids.length > 1 ? await many(ids) : undefined;
  if (held !== undefined) {
    return held;
  }
  for (const id of ids) {
    const r = await one(id);
    if (r?.ok === false) {
      return r;
    }
  }
  return { ok: true, value: undefined };
}

"#;

/// What the check of a store takes of the members on several rows.
pub(super) const CHECK_MEMBERS: &str = r#"  /** The members on several rows that a call of the model uses; a store may leave them out. */
  loadMany?: (stores: @Stores<E>, rows: readonly Row[]) => Promise<Result<readonly Row[], E> | undefined>;
  readMany?: (stores: @Stores<E>, rows: readonly Row[]) => Promise<Result<readonly Row[], E> | undefined>;
  insertMany?: (stores: @Stores<E>, rows: readonly Row[]) => Promise<Result<boolean, E> | undefined>;
  updateMany?: (stores: @Stores<E>, changes: readonly Readonly<{ row: Row; from: State }>[]) => Promise<Result<boolean, E> | undefined>;
  /** `rows` with ids the store numbers. */
  numberMany?: (stores: @Stores<E>, rows: readonly Row[]) => Promise<Result<readonly Row[], E> | undefined>;
"#;

const CHECK_LOOKED_UP: &str = r#"    const { findMany } = f;
    if (findMany !== undefined) {
      const asked = c.rows.slice(1);
      const want = many(c.rows.filter((r) => f.value(r) !== null && asked.some((a) => f.value(a) === f.value(r))));
      await step<readonly Row[] | null>(`${f.name}Many`, async (s) => (await findMany(s, asked)) ?? { ok: true, value: null }, (r) => (r === null ? want : many(r)), want);
    }
"#;

pub(super) const CHECK_SEVERAL: &str = r#"  /** Runs a member on several rows, or nothing where the store has none. */
  const several = async <T>(what: string, run: ((stores: @Stores<E>) => Promise<Result<T, E> | undefined>) | false, show: (value: T) => string, want: string): Promise<void> => {
    if (run !== false) {
      await step<T | null>(what, async (s) => (await run(s)) ?? { ok: true, value: null }, (r) => (r === null ? want : show(r)), want);
    }
  };
  const { loadMany, readMany, insertMany, updateMany, numberMany } = c;
  const each = async (what: string, rows: readonly Row[]): Promise<void> => {
    await several(`loadMany ${what}`, loadMany !== undefined && ((s) => loadMany(s, c.rows)), many, many(rows));
    await several(`readMany ${what}`, readMany !== undefined && ((s) => readMany(s, c.rows)), many, many(rows));
  };
  await db.reset();
  await each("in an empty store", []);
  for (const row of c.rows.slice(1)) {
    await step("insert", (s) => c.insert(s, row), globalThis.String, "true");
  }
  await each("with one absent", c.rows.slice(1));
  await db.reset();
  if (insertMany !== undefined) {
    let left = false;
    await step("insertMany", async (s) => {
      const r = await insertMany(s, c.rows);
      left = r === undefined;
      return r ?? { ok: true, value: true };
    }, globalThis.String, "true");
    if (!left) {
      await step("all after insertMany", (s) => c.all(s), many, many(c.rows));
      await step("insertMany of an id there is", async (s) => (await insertMany(s, [first])) ?? { ok: true, value: false }, globalThis.String, "false");
      if (numberMany !== undefined) {
        await several("insertMany of the next ids", async (s) => {
          const r = await numberMany(s, c.rows);
          if (r?.ok !== true) {
            return r;
          }
          return r.value.length === c.rows.length ? insertMany(s, r.value) : { ok: true, value: false };
        }, globalThis.String, "true");
      }
    }
  }
  if (updateMany !== undefined) {
    await db.reset();
    const changes = c.rows.map((row, i) => ({ row: c.rekey(c.rows[(i + 1) % c.rows.length] ?? row, row), from: c.state(row) }));
    await several("updateMany of absent rows", (s) => updateMany(s, changes), globalThis.String, "false");
    for (const row of c.rows) {
      await step("insert", (s) => c.insert(s, row), globalThis.String, "true");
    }
    let left = false;
    await step("updateMany", async (s) => {
      const r = await updateMany(s, changes);
      left = r === undefined;
      return r ?? { ok: true, value: true };
    }, globalThis.String, "true");
    if (!left) {
      await step("all after updateMany", (s) => c.all(s), many, many(changes.map((change) => change.row)));
    }
    const other = c.states.find((s) => !changes.some((change) => c.state(change.row) === s));
    if (other !== undefined) {
      await several("updateMany from a state no row is in", (s) => updateMany(s, changes.map(({ row }) => ({ row, from: other }))), globalThis.String, "false");
    }
  }
"#;
