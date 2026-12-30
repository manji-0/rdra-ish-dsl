//! The runner of the HTTP check in TypeScript: a section of the harness.

use super::super::ir::{DomainModel, Field, FieldType, PortDecl, PortEntity, Scalar};
use super::super::service::unwritten_name;
use super::super::skeleton::{Skeleton, HEADER};
use super::super::ts::property;
use super::super::ts_port::{reader, CONF_DECIMAL};
use super::super::{string_literal, CodegenError};
use super::{
    refuse_taken, CASES_FORMAT, HTTP_FAULT, HTTP_NEVER_RAN, HTTP_OK, HTTP_UNWRITTEN, SENDER,
};

/// The names the section exports.
const NAMES: [&str; 5] = [
    "HttpPage",
    "HttpRequest",
    "HttpResponse",
    "conformHttp",
    "httpEnd",
];

/// The constructor of `Unimplemented`, and what counts its calls: a framework answers 500 for an
/// error that a handler throws, so the error itself does not reach the check.
const UNIMPLEMENTED: &str =
    "  constructor(member: string) {\n    super(`rdra-ish: not implemented: ${member}`);\n";
const COUNTED: &str = "  /** How many there are, for the HTTP check: a framework may answer one with 500. */\n  static made = 0;\n  constructor(member: string) {\n    super(`rdra-ish: not implemented: ${member}`);\n    Unimplemented.made += 1;\n";

/// The file `http_test` names, which `codegen --code` writes once. `harness`, `dto` and `db` are the
/// modules of the harness, of the DTOs and of the database, as the file imports them.
pub fn sender(domain: &DomainModel, harness: &str, dto: &str, db: &str) -> Skeleton {
    // A use case `Unwritten` takes the name, and the marker is another then.
    let unwritten = unwritten_name(domain);
    let mut imports = [
        (
            dto,
            format!(
                "import type {{ ApiRefusal }} from {};\n",
                string_literal(dto)
            ),
        ),
        (
            harness,
            format!(
                "import {{ type HttpRequest, type HttpResponse, {unwritten} }} from {};\n",
                string_literal(harness)
            ),
        ),
        (
            db,
            format!(
                "import type {{ openTestDb }} from {};\n",
                string_literal(db)
            ),
        ),
    ];
    imports.sort();
    let imports: String = imports.into_iter().map(|(_, line)| line).collect();
    Skeleton {
        file: String::new(),
        subject: "Http".to_string(),
        about: SENDER.to_string(),
        text: format!(
            r#"// {HEADER}{SENDER}: yours to edit, and never written again.
{imports}
/**
 * Whether `send` makes `request.now` the current time of the service. Without it, no call is sent
 * whose answer changes in the moment after.
 */
export const setsClock: boolean = false;

/**
 * Gives a request of the model to the router of the service over `db`, in this process, and
 * returns what it answers: in Hono, `app.request`. Add what says who `request.caller` is, such as a
 * session or a token: `request.left` has the ids that the service then finds by itself, for a list
 * what `.by` names, and `request.rows` all rows.
 */
export const send = async (db: ReturnType<typeof openTestDb>, request: HttpRequest): Promise<HttpResponse> => {{
  return {unwritten}("send", db, request);
}};

/**
 * Whether `send` asks `api` for the page that `request.page` names. The list of any other is
 * checked on its first page alone, which has to hold all of up to 10 rows.
 */
export const sendsPages = (api: string): boolean => {{
  void api;
  return false;
}};

/**
 * The status the service answers a refusal with. The code of one by a condition is the id of the
 * condition; a value that a DTO does not read has the code `request` and the status 400, and a
 * request with no caller the code `caller` and the status 401, where 403 passes too.
 */
export const status = (refusal: ApiRefusal): number => refusal.status;
"#
        ),
        generated: false,
        values: false,
    }
}

/// Adds the section to `code`, or says which declaration of the model takes a name of it.
pub(in crate::codegen) fn add(
    domain: &DomainModel,
    port: &PortDecl,
    code: &mut String,
) -> Result<(), CodegenError> {
    refuse_taken(
        code,
        &NAMES,
        &["type", "const", "class", "function", "interface"],
        "export ",
    )?;
    *code = code.replacen(UNIMPLEMENTED, COUNTED, 1);
    while !code.ends_with("\n\n") {
        code.push('\n');
    }
    let table = table(domain, port);
    let mut section = String::new();
    if table.contains("$confDecimal(") && !code.contains("const $confDecimal ") {
        section.push_str(CONF_DECIMAL);
    }
    for (name, text) in SAME {
        if table.contains(name) {
            section.push_str(text);
        }
    }
    section.push_str(&table);
    let runner = RUNNER
        .replace("{format}", &string_literal(CASES_FORMAT))
        .replace("{fault}", HTTP_FAULT)
        .replace("{ok}", HTTP_OK)
        .replace("{never}", HTTP_NEVER_RAN)
        .replace("{unwritten}", HTTP_UNWRITTEN)
        .replace("{table}\n", &section);
    code.push_str(&runner);
    Ok(())
}

/// How two values of a column that are not one text can still be one value.
const SAME: [(&str, &str); 2] = [
    (
        "$confHttpDecimal",
        "const $confHttpDecimal = (a: unknown, b: unknown): boolean => $confDecimal(globalThis.String(a)) === $confDecimal(globalThis.String(b));\n\n",
    ),
    (
        "$confHttpSecond",
        "/** Whether two times are of one second: a database may keep fewer digits than the service has. */\nconst $confHttpSecond = (a: unknown, b: unknown): boolean => {\n  const [x, y] = [a, b].map((t) => globalThis.Math.floor(globalThis.Date.parse(globalThis.String(t)) / 1000));\n  return x === y;\n};\n\n",
    ),
];

/// The entities, with what reads and compares each column.
fn table(domain: &DomainModel, port: &PortDecl) -> String {
    let mut out = String::from("const $confHttpEntities: readonly $ConfHttpEntity[] = [\n");
    for e in &port.entities {
        out.push_str(&entity(domain, e));
    }
    out.push_str("];\n\n");
    out
}

fn entity(domain: &DomainModel, e: &PortEntity) -> String {
    // In the order of the key, as the cases spell it.
    let place = |p: &Field| e.columns.iter().position(|c| c.wire == p.wire);
    let keys: Vec<String> = (e.key.parts.iter().filter_map(place))
        .map(|i| i.to_string())
        .collect();
    let values: Vec<String> = (e.columns.iter())
        .map(|c| match property(&c.wire) {
            name if name.starts_with('"') => format!("row[{name}]"),
            name => format!("row.{name}"),
        })
        .collect();
    let columns: String = (e.columns.iter()).map(|c| column(domain, e, c)).collect();
    format!(
        "  {{\n    name: {},\n    keys: [{}],\n    columns: [\n{columns}    ],\n    rows: (store) => store.{}.map((row) => [{}]),\n  }},\n",
        string_literal(&e.entity),
        keys.join(", "),
        property(&e.field),
        values.join(", ")
    )
}

fn column(domain: &DomainModel, e: &PortEntity, c: &Field) -> String {
    let same = match &c.ty {
        FieldType::Scalar(Scalar::DateTime) => "$confHttpSecond",
        FieldType::Id(id) if domain.id_repr(id) == Scalar::DateTime => "$confHttpSecond",
        _ if domain.is_decimal(&c.ty) => "$confHttpDecimal",
        _ => "globalThis.Object.is",
    };
    format!(
        "      {{ name: {}, shown: {}, read: {}, same: {same} }},\n",
        string_literal(&format!("{}.{}", e.entity, c.wire)),
        c.mark.is_none(),
        reader(domain, &c.ty, false)
    )
}

const RUNNER: &str = r##"// ── Conformance: the HTTP check, the calls of the model through the handlers of the service ──

/** A request that carries a call of the model. `conformHttp` gives it to the function of the service that sends it to the router. */
export type HttpRequest = Readonly<{
  /** The id of the `api` in the model. */
  api: string;
  /** `POST`, or `GET` for a list. */
  method: string;
  /** The path, percent-encoded: `/orders/101/pay`. */
  path: string;
  /** The body as JSON; null for an API with no request DTO. */
  body: string | null;
  /**
   * The actor that performs the use case: the service adds what says who that is, such as a token
   * or a session. Null where the model names no actor, and in a request that the service has to
   * refuse since nobody says who calls: `left` is empty then.
   */
  caller: string | null;
  /**
   * What the use case takes that the request has no place for, by name: the id of a row that the
   * service finds by itself, such as the account of a session. For a list, each column that `.by`
   * names and the path does not, by its own name: `account_id`.
   */
  left: Readonly<Record<string, string>>;
  /**
   * The page of a list to ask for, where `sendsPages` says so of the API; null for the page that the
   * service shows by itself.
   */
  page: HttpPage | null;
  /** What the store holds. */
  rows: StoreSnapshot;
  /** The time the times of the rows are told from, in UTC: `2026-11-07T00:00:00Z`. */
  now: string;
}>;

/** A page of a list. `send` puts it in the query as the service reads it. */
export type HttpPage = Readonly<{
  /** The most items it may hold: the limit. */
  size: number;
  /** How many items the pages before it had: the offset. */
  skip: number;
  /**
   * The body of the page before, which may say where this one begins; null for the first. Where it
   * says that no page follows, `send` returns `httpEnd`.
   */
  last: string | null;
}>;

/** What the router answers. */
export type HttpResponse = Readonly<{ status: number; body: string }>;

/**
 * In place of an answer, where the page before is the last one of the list. A list also ends with a
 * page of no items.
 */
export const httpEnd: HttpResponse = { status: 0, body: "" };

/** The values of a row, in the order of the columns. */
type $ConfHttpRow = readonly unknown[];

/** A column: `shown` says whether a report may hold its values. */
type $ConfHttpColumn = Readonly<{
  name: string;
  shown: boolean;
  read: (text: string) => Result<unknown, string>;
  same: (a: unknown, b: unknown) => boolean;
}>;

/** An entity: `keys` are the places of the columns of its key. */
type $ConfHttpEntity = Readonly<{
  name: string;
  keys: readonly number[];
  columns: readonly $ConfHttpColumn[];
  rows: (store: StoreSnapshot) => readonly $ConfHttpRow[];
}>;

{table}
/** A request of the cases, and what the store holds before and after it. */
type $ConfHttpCase = {
  api: string;
  method: string;
  path: string;
  caller: string | null;
  clock: boolean;
  left: [string, string][];
  body: string | null;
  before: string[];
  after: string[];
  said: string[];
  maybe: string[];
  several: boolean;
  /** For a list, how the body has it: the items are those of `said`. */
  list: string | null;
};

type $ConfHttpStatus = (refusal: Readonly<{ status: number; code: string; detail: string }>) => number;

/**
 * Sends the calls of `cases` (the file `codegen --code` writes) through `send`, each to a fresh
 * database of `open` that holds the rows of its state, and compares the status and the rows stored
 * with the model. `setsClock` says whether the service takes the time of a request for the current
 * one. `sendsPages` says of which APIs it asks for the further pages of a list; null where the file
 * of the service has no such function. `status` gives the status of a refusal from the generated one. Returns a line that says what
 * it called, or the first fault of each API, or what is wrong with `cases`. A request with no answer
 * ends the check.
 */
export async function conformHttp<D>(
  open: () => Readonly<{ db: D; port: ConformancePort }>,
  cases: string,
  setsClock: boolean,
  sendsPages: ((api: string) => boolean) | null,
  status: $ConfHttpStatus,
  send: (db: D, request: HttpRequest) => Promise<HttpResponse>,
): Promise<Result<string, readonly string[]>> {
  const lines = cases.split(/\r?\n/);
  if (lines[0]?.trimEnd() !== {format}) {
    return { ok: false, error: ["not a cases file of this version: generate the code and the cases again"] };
  }
  const fresh = (words: readonly string[]): $ConfHttpCase => {
    const [api = "", method = "", path = "", caller = "~", clock] = words;
    return { api, method, path, caller: caller === "~" ? null : caller, clock: clock === "clock", left: [], body: null, before: [], after: [], said: [], maybe: [], several: false, list: null };
  };
  let next = fresh([]);
  const faults = new Map<string, string>();
  const own = new Map<string, number>();
  const unwritten = new Map<string, number>();
  const atClock = new Map<string, number>();
  const called = new Set<string>();
  const ran = new Set<string>();
  // Of which a call that the model runs is refused for a value of the service's own.
  const denied = new Set<string>();
  // The lists with pages of which the first alone is asked for.
  const firstPage = new Set<string>();
  let [runs, lists, refused, callerless] = [0, 0, 0, 0];
  const count = (calls: Map<string, number>, api: string): void => {
    calls.set(api, (calls.get(api) ?? 0) + 1);
  };
  // The one connection of a test database may be held for good after a request with no answer.
  let late = false;
  for (const [n, line] of lines.entries()) {
    if (late) {
      break;
    }
    const [kind = "", rest = ""] = $confHttpWords(line, 2);
    switch (kind) {
      case "H":
        next = fresh(rest.split(" "));
        break;
      case "L": {
        const [name = "", value = ""] = $confHttpWords(rest, 2);
        next.left.push([name, value]);
        break;
      }
      case "B":
        next.body = rest;
        break;
      case "R":
        next.before.push(rest);
        break;
      case "E":
        next.after.push(rest);
        break;
      case "N":
        next.several = true;
        break;
      case "M":
        next.maybe.push(rest);
        break;
      case "A":
        next.said.push(rest);
        break;
      case "C":
      case "X":
      case "G": {
        const it = { ...next, list: kind === "G" ? rest : null };
        next = fresh([]);
        if (faults.has(it.api)) {
          break;
        }
        if (it.clock && !setsClock) {
          count(atClock, it.api);
          break;
        }
        const answer = kind === "X" ? rest : null;
        // Told apart: a handler may refuse every list of several items.
        const of = it.several ? `${it.api} with several items` : it.api;
        const hasPages = it.list?.split(" ")[1] === "page";
        const paged = hasPages && sendsPages !== null && sendsPages(it.api);
        const got = await $confHttpCase(open(), it, answer, paged, status, send);
        if (got.kind === "unwritten") {
          count(unwritten, it.api);
        } else if (got.kind === "fault" || got.kind === "late") {
          late = got.kind === "late";
          const left = it.list === null ? "" : it.left.map(([name, value]) => `${name} ${value}`).join(", ");
          const by = left === "" ? "" : ` for ${left} in \`request.left\``;
          // A `send` of before there were lists puts none of them in the request.
          const hint = by !== "" && got.why.includes(" has 0 items") ? ". Has `send` put the value of `request.left` in the request?" : "";
          const said = $confHttpTimes(it.body === null ? `${it.path}${by}` : `${it.path} with ${it.body}`, globalThis.Math.floor(globalThis.Date.now() / 1000));
          const fault = `{fault}${it.api}: ${it.method} ${said} ${got.why}${hint} (case at line ${n + 1})`;
          // One line, whatever the service says.
          faults.set(it.api, fault.replace(/\p{Cc}|[\u2028\u2029]/gu, " "));
        } else {
          called.add(it.api);
          if (got.kind === "own") {
            count(own, of);
            if (answer === null) {
              denied.add(of);
            }
          } else if (answer === "caller") {
            callerless += 1;
          } else if (answer !== null) {
            refused += 1;
          } else if (it.list !== null) {
            lists += 1;
            if (hasPages && !paged) {
              firstPage.add(it.api);
            }
          } else {
            ran.add(of);
            runs += 1;
          }
        }
        break;
      }
      default:
    }
  }
  if (faults.size > 0) {
    return { ok: false, error: [...faults].sort(([a], [b]) => (a < b ? -1 : 1)).map(([, fault]) => fault) };
  }
  if (called.size === 0) {
    const why = unwritten.size === 0 ? "no API can be called" : "no request reaches a written use case: finish `send`, and the functions of the use cases";
    return { ok: true, value: `{unwritten}${why}` };
  }
  const each = (calls: ReadonlyMap<string, number>): string => [...calls].sort(([a], [b]) => (a < b ? -1 : 1)).map(([api, n]) => `${api} ${n}`).join(", ");
  const asked = lists === 0 ? "" : `, ${lists} for a list`;
  let line = `{ok}${runs} calls that run${asked}, ${refused} refused and ${callerless} without a caller, through ${called.size} APIs`;
  if (atClock.size > 0) {
    line += `; not sent, since setsClock is false: ${each(atClock)}`;
  }
  if (own.size > 0) {
    line += `; refused for a value of the service's own, which the model cannot tell: ${each(own)}`;
    const never = [...denied].filter((api) => !ran.has(api)).sort();
    if (never.length > 0) {
      line += `{never}${never.join(", ")}`;
    }
  }
  if (firstPage.size > 0) {
    const how = sendsPages === null ? "the file of `send` has no `sendsPages`; add `export const sendsPages = (api: string): boolean => ..` and run `codegen --code` again" : "`sendsPages` says false for it";
    line += `; checked on its first page alone: ${[...firstPage].sort().join(", ")} (${how})`;
  }
  if (unwritten.size > 0) {
    line += `; stopped at a function that is not written: ${each(unwritten)}`;
  }
  return { ok: true, value: line };
}

/**
 * How a request went: as the model says (`right`), with a refusal that a value of the service's own
 * may cause (`own`), to a function nobody has written, wrong, or with no answer (`late`).
 */
type $ConfHttpGot = Readonly<{ kind: "right" | "own" | "unwritten" }> | Readonly<{ kind: "fault" | "late"; why: string }>;

/** How long a request may take. */
const $confHttpSeconds = 10;

/** What `answer` resolves to, or `late`: Node ends a program that waits for nothing else, as if it had passed. */
function $confHttpWithin<T>(answer: Promise<T>): Promise<T | "late"> {
  const timers = globalThis as unknown as Readonly<{ setTimeout: (run: () => void, ms: number) => unknown; clearTimeout: (timer: unknown) => void }>;
  return new Promise((resolve, reject) => {
    const timer = timers.setTimeout(() => resolve("late"), $confHttpSeconds * 1000);
    answer.then(resolve, reject).finally(() => timers.clearTimeout(timer));
  });
}

/** What `send` answers, or why it does not. */
async function $confHttpSend<D>(db: D, request: HttpRequest, send: (db: D, request: HttpRequest) => Promise<HttpResponse>): Promise<Result<HttpResponse, $ConfHttpGot>> {
  const failed = (error: $ConfHttpGot): Result<HttpResponse, $ConfHttpGot> => ({ ok: false, error });
  const made = Unimplemented.made;
  let response: HttpResponse | "late" | null = null;
  let threw = "";
  try {
    response = await $confHttpWithin(send(db, request));
  } catch (e) {
    threw = globalThis.String(e);
  }
  if (Unimplemented.made > made) {
    return failed({ kind: "unwritten" });
  }
  if (response === null) {
    return failed({ kind: "fault", why: `throws: ${threw}` });
  }
  if (response === "late") {
    return failed({ kind: "late", why: `is not answered within ${$confHttpSeconds} seconds: a handler may wait for a second transaction inside its first` });
  }
  return { ok: true, value: response };
}

/**
 * Asks for a list by pages of one item, and of three, so that a page begins after each of them:
 * together they have to hold the items of `said`. Null where they do.
 */
async function $confHttpPages<D>(
  db: D,
  rows: StoreSnapshot,
  request: HttpRequest,
  said: readonly string[],
  how: string,
  send: (db: D, request: HttpRequest) => Promise<HttpResponse>,
): Promise<$ConfHttpGot | null> {
  const fault = (why: string): $ConfHttpGot => ({ kind: "fault", why });
  for (const size of [1, 3]) {
    let skip = 0;
    let last: string | null = null;
    for (;;) {
      const at = `by pages of ${size}, after ${skip} items,`;
      const sent: Result<HttpResponse, $ConfHttpGot> = await $confHttpSend(db, { ...request, page: { size, skip, last } }, send);
      if (!sent.ok) {
        return "why" in sent.error ? { ...sent.error, why: `${at} ${sent.error.why}` } : sent.error;
      }
      const { status: is, body }: HttpResponse = sent.value;
      if (last !== null && is === httpEnd.status && body === httpEnd.body) {
        break;
      }
      if (is < 200 || is > 299) {
        return fault(`${at} is answered ${is} ${[...body].slice(0, 300).join("")}, and the model lists ${said.length - skip} more rows: 200`);
      }
      const items = $confHttpList(rows, said.slice(skip), how, body, true);
      if (!items.ok) {
        return fault(`${at} is answered ${is}, but ${items.error}`);
      }
      if (items.value > size) {
        return fault(`${at} is answered ${is}, but its list has ${items.value} items`);
      }
      if (items.value === 0) {
        break;
      }
      skip += items.value;
      last = body;
    }
    const missing = said[skip];
    if (missing !== undefined) {
      return fault(`by pages of ${size} ends after ${skip} items, and the model has ${said.length}: ${$confHttpName(missing)} is missing`);
    }
  }
  return null;
}

/**
 * Sends one request: `answer` is what the model refuses it with, null for a call it runs. A `paged`
 * list is asked for page by page too.
 */
async function $confHttpCase<D>(
  { db, port }: Readonly<{ db: D; port: ConformancePort }>,
  it: $ConfHttpCase,
  answer: string | null,
  paged: boolean,
  status: $ConfHttpStatus,
  send: (db: D, request: HttpRequest) => Promise<HttpResponse>,
): Promise<$ConfHttpGot> {
  const fault = (why: string): $ConfHttpGot => ({ kind: "fault", why });
  // Whole seconds, which every database stores as they are.
  const now = globalThis.Math.floor(globalThis.Date.now() / 1000);
  let rows = $confEmpty();
  for (const line of it.before) {
    const row = $confSeedRow(rows, $confHttpTimes(line, now).split(" "));
    if (!row.ok) {
      return fault(row.error);
    }
    rows = row.value;
  }
  const request: HttpRequest = {
    api: it.api,
    method: it.method,
    path: $confHttpTimes(it.path, now),
    body: it.body === null ? null : $confHttpTimes(it.body, now),
    caller: it.caller,
    left: globalThis.Object.fromEntries(it.left.map(([name, value]) => [name, $confHttpTimes(value, now)])),
    page: null,
    rows,
    now: $confHttpTime(now),
  };
  await port.seed(rows);
  const before = await port.snapshot();
  const sent = await $confHttpSend(db, request, send);
  if (!sent.ok) {
    return sent.error;
  }
  const response = sent.value;
  const is = response.status;
  if (it.list !== null && paged && is >= 200 && is <= 299) {
    // A fault that the page of the service itself has is told of that one, below.
    const first = $confHttpList(before, it.said, it.list, response.body, true);
    if (first.ok && (first.value > 0 || it.said.length === 0)) {
      const wrong = await $confHttpPages(db, before, request, it.said, it.list, send);
      if (wrong !== null) {
        return wrong;
      }
    }
  }
  const after = await $confHttpWithin(port.snapshot());
  if (after === "late") {
    return { kind: "late", why: `is answered ${is}, but then the database does not answer within ${$confHttpSeconds} seconds: a handler may leave a transaction open` };
  }
  const text = [...response.body].slice(0, 300).join("");
  const said = text === "" ? "" : ` ${text}`;
  const unchanged = (kind: "right" | "own"): $ConfHttpGot => {
    const entity = $confHttpEntities.find((e) => $confHttpChanged(e.rows(before), e.rows(after)));
    return entity === undefined ? { kind } : fault(`is answered ${is}, but changes the rows of ${entity.name}`);
  };
  const refusal = (words: readonly string[]): number => {
    const [given = "", code = "", detail = ""] = words;
    return status({ status: globalThis.Number(given), code, detail });
  };
  const own = it.maybe.some((line) => is === refusal($confHttpWords(line, 3)));
  if (answer === null) {
    if (own) {
      return unchanged("own");
    }
    if (is < 200 || is > 299) {
      return fault(`is answered ${is}${said}, and the model ${it.list === null ? "runs the call" : `lists ${it.said.length} rows: 200`}`);
    }
    if (it.list !== null) {
      const kept = unchanged("right");
      if (kept.kind === "fault") {
        return kept;
      }
      const items = $confHttpList(before, it.said, it.list, response.body, paged);
      if (!items.ok) {
        return fault(`is answered ${is}, but ${items.error}`);
      }
      if (paged && items.value === 0 && it.said.length > 0) {
        return fault(`is answered ${is}, but its list has 0 items, and the model has ${it.said.length}`);
      }
      return kept;
    }
    const want = it.after.map((line) => $confHttpTimes(line, now).split(" "));
    const why = $confHttpRows(after, want) ?? $confHttpBody(before, after, it.said.map((line) => $confHttpTimes(line, now)), response.body);
    return why === null ? { kind: "right" } : fault(`is answered ${is}, but ${why}`);
  }
  const [kind = "", ...words] = $confHttpWords(answer, 4);
  let [fits, wanted] = [false, ""];
  if (kind === "-") {
    fits = is >= 400 && is <= 499;
    wanted = "the model refuses the call: 400 to 499";
  } else if (kind === "request") {
    const want = status({ status: 400, code: "request", detail: "a value of the request is not of its type" });
    fits = is === want;
    wanted = `the DTO refuses a value: ${want}`;
  } else if (kind === "caller") {
    // A service that answers another status says so for 401.
    const want = status({ status: 401, code: "caller", detail: "nobody says who calls" });
    fits = is === want || (want === 401 && is === 403);
    wanted = `the request has no caller: ${want}${want === 401 ? " or 403" : ""}`;
  } else {
    const want = refusal(words);
    fits = is === want;
    wanted = `the model refuses the call: ${want}, ${words[1] ?? ""} (${words[2] ?? ""})`;
  }
  if (fits) {
    return unchanged("right");
  }
  return own ? unchanged("own") : fault(`is answered ${is}${said}, and ${wanted}`);
}

/** `text` cut at its first spaces into `parts` at most. */
function $confHttpWords(text: string, parts: number): readonly string[] {
  const words = text.split(" ");
  return words.length <= parts ? words : [...words.slice(0, parts - 1), words.slice(parts - 1).join(" ")];
}

/** `text` with its times: `{{d:3}}` is the date three days after `now`, `{{dt:3}}` the time then, `{{m:3}}` the time three minutes after `now`. */
function $confHttpTimes(text: string, now: number): string {
  return text.replace(/\{\{(dt?|m):(-?[0-9]+)\}\}/g, (_, kind: string, count: string) => {
    const time = $confHttpTime(now + (kind === "m" ? 60 : 86_400) * globalThis.Number(count));
    return kind === "d" ? time.slice(0, 10) : time;
  });
}

/** The time `seconds` after 1970 in UTC. */
function $confHttpTime(seconds: number): string {
  return `${new globalThis.Date(seconds * 1000).toISOString().slice(0, 19)}Z`;
}

/** Whether `after` holds other rows than `before`. */
function $confHttpChanged(before: readonly $ConfHttpRow[], after: readonly $ConfHttpRow[]): boolean {
  const same = (a: $ConfHttpRow, b: $ConfHttpRow): boolean => a.every((v, i) => globalThis.Object.is(v, b[i]));
  return before.length !== after.length || before.some((a) => !after.some((b) => same(a, b)));
}

/** How a value differs from the one it has to be: what it is, and what the other has. */
type $ConfHttpDiff = readonly [is: string, other: string];

/** How the value of a column differs from `want`: null, or a text that the column reads. */
function $confHttpColumn(column: $ConfHttpColumn, is: unknown, want: string | null): Result<$ConfHttpDiff | null, string> {
  const said = is === null ? "null" : column.shown ? $confShow(is) : "another value";
  const differs = (other: string): Result<$ConfHttpDiff, string> => ({ ok: true, value: [`${column.name} is ${said}`, other] });
  if (want === null) {
    return is === null ? { ok: true, value: null } : differs("null");
  }
  const other = column.shown ? want : "a value that is not printed here";
  if (is === null) {
    return differs(other);
  }
  const wanted = column.read(want);
  if (!wanted.ok) {
    return wanted;
  }
  return is === wanted.value || column.same(is, wanted.value) ? { ok: true, value: null } : differs(other);
}

/**
 * How `row` differs from the texts of a line of the cases at `places`: `~` is null, `+` a value of
 * the service's own, and `?` either.
 */
function $confHttpRow(entity: $ConfHttpEntity, row: $ConfHttpRow, want: readonly string[], places: readonly number[]): Result<$ConfHttpDiff | null, string> {
  for (const i of places) {
    const [column, text] = [entity.columns[i], want[i]];
    if (column === undefined || text === undefined) {
      return { ok: false, error: "too few values" };
    }
    if (text === "?" || (text === "+" && row[i] !== null)) {
      continue;
    }
    if (text === "+") {
      return { ok: true, value: [`${column.name} is null`, "a value"] };
    }
    const differs = $confHttpColumn(column, row[i], text === "~" ? null : text);
    if (!differs.ok || differs.value !== null) {
      return differs;
    }
  }
  return { ok: true, value: null };
}

/** How the rows of the store differ from `want`, the words of one line per row. */
function $confHttpRows(after: StoreSnapshot, want: readonly (readonly string[])[]): string | null {
  for (const entity of $confHttpEntities) {
    const lines = want.filter(([name]) => name === entity.name).map(([, ...texts]) => texts);
    const why = $confHttpMatch(entity, entity.rows(after), lines);
    if (why !== null) {
      return why;
    }
  }
  return null;
}

/**
 * How the rows of `entity` differ from its lines of `want`: a line whose key the model knows is
 * that row, and any other line a row that no line names.
 */
function $confHttpMatch(entity: $ConfHttpEntity, rows: readonly $ConfHttpRow[], want: readonly (readonly string[])[]): string | null {
  const { name, keys } = entity;
  const others = entity.columns.map((_, i) => i).filter((i) => !keys.includes(i));
  const rest = [...rows];
  const isNew = (texts: readonly string[]): boolean => keys.some((k) => texts[k] === "+");
  for (const texts of want.filter((line) => !isNew(line))) {
    const key = keys.map((k) => texts[k]).join(",");
    const at = rest.findIndex((row) => {
      const differs = $confHttpRow(entity, row, texts, keys);
      return differs.ok && differs.value === null;
    });
    const [row] = at < 0 ? [] : rest.splice(at, 1);
    if (row === undefined) {
      return `the store has no ${name} ${key}`;
    }
    const differs = $confHttpRow(entity, row, texts, others);
    if (!differs.ok) {
      return differs.error;
    }
    if (differs.value !== null) {
      return `in ${name} ${key}, ${differs.value[0]}, and the model has ${differs.value[1]}`;
    }
  }
  for (const texts of want.filter(isNew)) {
    let why: $ConfHttpDiff | null = null;
    let at = -1;
    for (const [i, row] of rest.entries()) {
      const differs = $confHttpRow(entity, row, texts, [...keys, ...others]);
      if (!differs.ok) {
        return differs.error;
      }
      if (differs.value === null) {
        at = i;
      } else {
        why = differs.value;
      }
    }
    if (at < 0) {
      return why === null ? `the store has no new ${name}` : `in the new ${name}, ${why[0]}, and the model has ${why[1]}`;
    }
    rest.splice(at, 1);
  }
  return rest.length === 0 ? null : `the store has ${rest.length} ${name} too many`;
}

/** The value that `body` spells, or undefined where it is no JSON. */
function $confHttpJson(body: string): unknown {
  try {
    return globalThis.JSON.parse(body);
  } catch {
    return undefined;
  }
}

/** The members of `value`, or null where it is no object. */
function $confHttpMembers(value: unknown): ReadonlyMap<string, unknown> | null {
  return typeof value !== "object" || value === null || globalThis.Array.isArray(value) ? null : new Map<string, unknown>(globalThis.Object.entries(value));
}

/** The entity and the key that a line of the cases begins with. */
function $confHttpName(line: string): string {
  return line.split(" ").slice(0, 2).join(" ");
}

/** The items of the list that `body` is, or that is its member `member`: with `*`, its one array. */
function $confHttpItems(body: string, member: string): Result<readonly unknown[], string> {
  const value = $confHttpJson(body);
  if (value === undefined) {
    return { ok: false, error: "the body is no JSON" };
  }
  if (member === "*" && globalThis.Array.isArray(value)) {
    return { ok: true, value };
  }
  const members = $confHttpMembers(value);
  if (members === null) {
    return { ok: false, error: "the body has no list: it is no JSON object" };
  }
  const lists: (readonly unknown[])[] = [];
  for (const [name, list] of members) {
    if (globalThis.Array.isArray(list) && (member === "*" || member === name)) {
      lists.push(list);
    }
  }
  const [one, another] = lists;
  if (one === undefined) {
    return { ok: false, error: member === "*" ? "the body has no list" : `the body has no list \`${member}\`` };
  }
  if (another !== undefined) {
    return { ok: false, error: "the body has several lists: name the one with a List(..) of the item in the response DTO" };
  }
  return { ok: true, value: one };
}

/**
 * Compares the list that `body` holds with the items that the model says, a line of `said` for each.
 * `how` has whether they come in an order, whether the list has pages, and the member of the body
 * that holds it: `ordered page items`, with `*` for its one array. With `part` the body may hold the
 * first of them alone. Returns how many it holds.
 */
function $confHttpList(rows: StoreSnapshot, said: readonly string[], how: string, body: string, part: boolean): Result<number, string> {
  const [order, pages, member = "*"] = $confHttpWords(how, 3);
  const items = $confHttpItems(body, member);
  if (!items.ok) {
    return items;
  }
  const failed = (error: string): Result<number, string> => ({ ok: false, error });
  const differs = (line: string, item: unknown): string | null => {
    const members = $confHttpMembers(item);
    return members === null ? "it is no JSON object" : $confHttpSaid(rows, rows, line.split(" "), members);
  };
  const size = items.value.length;
  const counts = `its list has ${size} items, and the model has ${said.length}${part ? " from there on" : ""}`;
  const short = pages === "page" ? ". The first page has to hold up to 10 rows: where it is smaller, let `send` ask for more, or for the pages that `request.page` names" : "";
  const rest = [...items.value];
  for (const [i, line] of said.entries()) {
    if (order === "ordered") {
      if (rest.length === 0) {
        if (part) {
          break;
        }
        return failed(`${counts}: ${$confHttpName(line)} is missing${short}`);
      }
      const why = differs(line, rest.shift());
      if (why !== null) {
        return failed(`item ${i + 1} of its list is not ${$confHttpName(line)}: ${why}${part || size === said.length ? "" : `; ${counts}`}`);
      }
    } else {
      const at = rest.findIndex((item) => differs(line, item) === null);
      if (at < 0) {
        return failed(`no item of its list is ${$confHttpName(line)}; ${counts}${short}`);
      }
      rest.splice(at, 1);
    }
  }
  return rest.length === 0 ? { ok: true, value: size } : failed(`${counts}: ${[...globalThis.JSON.stringify(rest[0])].slice(0, 300).join("")} is too many`);
}

/** Compares what the body says of the rows, a line of `said` for each, with the store. */
function $confHttpBody(before: StoreSnapshot, after: StoreSnapshot, said: readonly string[], body: string): string | null {
  if (said.length === 0) {
    return null;
  }
  const of = $confHttpMembers($confHttpJson(body));
  if (of === null) {
    return "the body is no JSON object";
  }
  for (const line of said) {
    const why = $confHttpSaid(before, after, line.split(" "), of);
    if (why !== null) {
      return why;
    }
  }
  return null;
}

/**
 * Compares the members that one line ties to the columns of a row: `Order 101 total=2s note=3s?` is
 * the entity, the key of the row or `+` for the one that is new, and per member the place of its
 * column, whether it is a number (or a Bool) or a text, and whether it may be null.
 */
function $confHttpSaid(before: StoreSnapshot, after: StoreSnapshot, words: readonly string[], members: ReadonlyMap<string, unknown>): string | null {
  const [name = "", key = "", ...fields] = words;
  const entity = $confHttpEntities.find((e) => e.name === name);
  if (entity === undefined) {
    return "a line of the cases is cut";
  }
  const [old, stored] = [entity.rows(before), entity.rows(after)];
  let row: $ConfHttpRow | undefined;
  if (key === "+") {
    row = stored.find((a) => !old.some((b) => entity.keys.every((k) => globalThis.Object.is(a[k], b[k]))));
  } else {
    const parts = key.split(",");
    const want = entity.columns.map((_, i) => parts[entity.keys.indexOf(i)] ?? "?");
    // The one a call deletes is among the rows before it.
    row = [...stored, ...old].find((each) => {
      const differs = $confHttpRow(entity, each, want, entity.keys);
      return differs.ok && differs.value === null;
    });
  }
  if (row === undefined) {
    return `the store has no ${name} ${key} to compare the body with`;
  }
  for (const field of fields) {
    const [, member = "", place = "", type = "", nullable] = /^(.*)=([0-9]+)([sn])(\??)$/.exec(field) ?? [];
    const at = globalThis.Number(place);
    const column = entity.columns[at];
    if (column === undefined || member === "") {
      return "a line of the cases is cut";
    }
    const is = members.get(member) ?? null;
    if (is === null && nullable !== "?") {
      return members.has(member) ? `the body has null as \`${member}\`` : `the body has no \`${member}\``;
    }
    if (is !== null && (type === "s" ? typeof is !== "string" : typeof is !== "number" && typeof is !== "boolean")) {
      return `\`${member}\` of the body is no ${type === "s" ? "text" : "number or Bool"}`;
    }
    const differs = $confHttpColumn(column, row[at], is === null ? null : globalThis.String(is));
    if (!differs.ok) {
      return `\`${member}\` of the body is of another type: ${differs.error}`;
    }
    if (differs.value !== null) {
      return `${differs.value[0]}, and \`${member}\` of the body is ${differs.value[1]}`;
    }
  }
  return null;
}

"##;
