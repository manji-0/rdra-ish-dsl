import type { RunStore } from "../domain.ts";
import { type DbError, type Tx, ok } from "./db.ts";

export const runStore = (tx: Tx): RunStore<DbError> => ({
  writeMark: async ({ kind, mark, from }) => {
    const still = (tx.marks.find((m) => m.id === mark.id)?.step ?? null) === from;
    if (still) {
      tx.marks = [...tx.marks.filter((m) => m.id !== mark.id), ...(kind === "put" ? [mark] : [])];
    }
    return ok(still);
  },
  marks: async () => ok(tx.marks),
  recordEvent: async (event) => {
    tx.events.push(event);
    return ok(undefined);
  },
  hasEvent: async (event) => ok(tx.events.some((e) => e.shipment_id === event.shipment_id)),
  events: async () => ok(tx.events),
});
