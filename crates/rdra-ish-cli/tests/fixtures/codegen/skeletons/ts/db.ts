import {
  type ConformancePort,
  type Db,
  type RaisedEvent,
  type Result,
  type RunMark,
  type Stores,
  type TestDb,
  servicePort,
} from "../domain.ts";
import { accountStore } from "./account_store.ts";
import { orderStore } from "./order_store.ts";
import { runStore } from "./run_store.ts";
import { shipmentStore } from "./shipment_store.ts";

declare const process: { env: { readonly [name: string]: string | undefined } };
/** The bug to plant, by codegen_skeletons.rs. */
export const fault: string = process.env["FAULT"] ?? "";

/** The whole store: a transaction works on a copy. */
export type Tx = {
  readonly rows: Map<string, unknown>;
  readonly gone: Set<string>;
  marks: readonly RunMark[];
  readonly events: RaisedEvent[];
};
export type DbError = string;

const empty = (): Tx => ({ rows: new Map(), gone: new Set(), marks: [], events: [] });
const copy = (tx: Tx): Tx => ({
  rows: new Map(tx.rows),
  gone: new Set(tx.gone),
  marks: tx.marks,
  events: [...tx.events],
});

export const ok = <T>(value: T): Result<T, never> => ({ ok: true, value });

/** The rows of one entity: what the three stores share. */
export const table = <Id extends number, Row extends { readonly id: Id }, From>(
  tx: Tx,
  name: string,
  state: (row: Row) => From,
) => {
  const key = (id: Id): string => `${name} ${id}`;
  const load = (id: Id): Row | null => (tx.rows.get(key(id)) as Row | undefined) ?? null;
  const at = (id: Id, from: From): boolean => {
    const row = load(id);
    return row !== null && (fault === "blind-write" || state(row) === from);
  };
  const all = (): readonly Row[] =>
    [...tx.rows].filter(([k]) => k.startsWith(`${name} `)).map(([, row]) => row as Row);
  return {
    load: async (id: Id) => ok(load(id)),
    all: async () => ok(all()),
    nextId: async () => {
      // The deleted ids count too: `insert` refuses them.
      const ids = [...tx.rows.keys(), ...tx.gone].filter((k) => k.startsWith(`${name} `)).map((k) => Number(k.slice(name.length)));
      return ok((Math.max(0, ...ids) + (fault === "taken-id" ? 0 : 1)) as Id);
    },
    where: async (keep: (row: Row) => boolean) => ok(all().filter(keep)),
    insert: async (row: Row) => {
      const free = load(row.id) === null && !tx.gone.has(key(row.id));
      if (free) tx.rows.set(key(row.id), row);
      return ok(free);
    },
    update: async (row: Row, from: From) => {
      const still = at(row.id, from);
      if (still) tx.rows.set(key(row.id), row);
      return ok(still);
    },
    delete: async (id: Id, from: From) => {
      const still = at(id, from);
      if (still) {
        tx.rows.delete(key(id));
        tx.gone.add(key(id));
      }
      return ok(still);
    },
  };
};

export const stores = (tx: Tx): Stores<DbError> => ({
  account: accountStore(tx),
  order: orderStore(tx),
  shipment: shipmentStore(tx),
  runs: runStore(tx),
});

export const openTestDb = (): TestDb<DbError> => {
  let held = empty();
  return {
    transaction: async (body) => {
      const tx = copy(held);
      const out = await body(stores(tx));
      if (out.ok) held = tx;
      return out;
    },
    reset: async () => {
      held = empty();
    },
  };
};

export const openDb = (): Db<DbError> => openTestDb();
export type Port = ConformancePort;
export const testPort = (): Port => servicePort(openTestDb());
