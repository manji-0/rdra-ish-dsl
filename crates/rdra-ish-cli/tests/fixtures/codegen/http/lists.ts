// The lists of a ticket service over the memory stores. `FAULT` names a mistake to plant.
import * as domain from "./domain.ts";
import type { openTestDb } from "./service/db.ts";

declare const process: { readonly env: { readonly [name: string]: string | undefined } };

type Database = ReturnType<typeof openTestDb>;

const fault = (name: string): boolean => process.env["FAULT"] === name;

/** The value of what cannot fail here. */
function sure<T>(read: domain.Result<T, unknown>): T {
  if (!read.ok) {
    throw new Error(JSON.stringify(read.error));
  }
  return read.value;
}

/** Every key there may be: the stores have no function for all rows. */
const KEYS = [...Array(200).keys()];

const byTime = (a: Readonly<{ id: number; at: string }>, b: Readonly<{ id: number; at: string }>): number => (a.at === b.at ? a.id - b.id : a.at < b.at ? -1 : 1);

async function shows(db: Database): Promise<domain.ShowRow[]> {
  const rows = await db.transaction(async (stores) => ({ ok: true, value: await Promise.all(KEYS.map(async (id) => sure(await stores.show.load(sure(domain.ShowId.parse(id)))))) }));
  return sure(rows).filter((row) => row !== null);
}

async function orders(db: Database): Promise<domain.OrderRow[]> {
  const read = await db.transaction(async (stores) => ({ ok: true, value: await Promise.all(KEYS.map(async (id) => sure(await stores.order.load(sure(domain.OrderId.parse(id)))))) }));
  const rows = sure(read).filter((row) => row !== null);
  // Correct too: it reads each row into a state of the domain, which refuses some.
  return fault("strict") ? rows.map((row) => domain.Order.toRow(sure(domain.Order.fromRow(row)))) : rows;
}

function order(row: domain.OrderRow): object {
  const { id, total, status, paid_at } = row;
  const item = { id, note: fault("note_dropped") ? null : row.note, status, paid_at };
  return fault("total_left_out") ? item : { ...item, total };
}

type Answer = Readonly<{ status: number; body: string }>;

/** Answers a `GET`: `caller` is whose session it has, and `account` the id in it. */
export async function answer(db: Database, url: string, caller: string | null, account: string | undefined): Promise<Answer> {
  const [path = "", query = ""] = url.split("?");
  const asked = (name: string): number | undefined => {
    const text = query.split("&").find((p) => p.startsWith(`${name}=`));
    return text === undefined ? undefined : Number(text.slice(name.length + 1));
  };
  const said = (body: unknown): Answer => ({ status: 200, body: JSON.stringify(body) });
  const [, first, show] = path.split("/");
  if (caller === null && path !== "/shows" && !fault("anyone")) {
    return { status: 401, body: "who is it?" };
  }
  if (path === "/shows") {
    let rows = (await shows(db)).filter((r) => r.status === "on_sale" || fault("any_status"));
    rows.sort((a, b) => (fault("by_id") ? a.id - b.id : byTime({ id: a.id, at: a.starts_at }, { id: b.id, at: b.starts_at })));
    if (fault("reversed")) {
      rows.reverse();
    }
    if (fault("last_left_out")) {
      rows.pop();
    }
    // The pages by a number of rows to pass over.
    let offset = fault("offset_ignored") ? 0 : asked("offset") ?? 0;
    if (fault("offset_by_one") && offset > 1) {
      offset += 1;
    }
    rows = rows.slice(offset, offset + (asked("limit") ?? (fault("page_of_5") ? 5 : 100)));
    if (fault("empty_404") && rows.length === 0) {
      return { status: 404, body: "" };
    }
    const items = rows.map(({ id, title, starts_at }) => ({ id, title, starts_at }));
    // A list may be the body itself.
    return said(fault("two_lists") ? { items, others: [] } : fault("no_list") ? { count: items.length } : items);
  }
  if (path === "/orders") {
    const rows = (await orders(db)).filter((r) => String(r.account_id) === account || fault("any_account"));
    rows.sort((a, b) => byTime({ id: a.id, at: a.placed_at }, { id: b.id, at: b.placed_at }));
    if (!fault("oldest_first")) {
      rows.reverse();
    }
    // The pages by the key of the row before.
    const after = fault("after_ignored") ? undefined : asked("after");
    const last = rows.find((r) => r.id === after);
    let at = last === undefined ? 0 : rows.indexOf(last) + 1;
    if (fault("ties_left_out") && last !== undefined) {
      const next = rows.findIndex((r) => r.placed_at < last.placed_at);
      at = next < 0 ? rows.length : next;
    }
    if (fault("page_500") && after !== undefined) {
      return { status: 500, body: "" };
    }
    if (fault("page_throws") && after !== undefined) {
      throw new Error("no such cursor");
    }
    if (fault("page_never_answers") && after !== undefined) {
      return new Promise<Answer>(() => {});
    }
    const limit = (asked("limit") ?? 20) + (fault("one_too_many") && asked("limit") !== undefined ? 1 : 0);
    const page = rows.slice(at, at + limit);
    const more = rows.length > at + limit && !fault("no_next");
    const next = more ? (fault("next_is_first") ? page[0] : page.at(-1))?.id : undefined;
    return said({ note: 'a "[text]", {', next: next === undefined ? null : String(next), items: page.map(order) });
  }
  if (first === "shows" && path.endsWith("/orders")) {
    // Correct too: a show that is not there has no list.
    if (!(await shows(db)).some((r) => String(r.id) === show)) {
      return { status: 404, body: "" };
    }
    const of = (await orders(db)).filter((r) => String(r.show_id) === (fault("one_show") ? "9" : show)).map(order);
    return said({ warnings: [], orders: fault("twice") ? [...of, ...of.slice(0, 1)] : of });
  }
  throw new Error(`no route for GET ${path}`);
}
