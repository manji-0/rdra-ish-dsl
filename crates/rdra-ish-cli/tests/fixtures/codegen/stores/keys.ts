// Runs the steps of each use case of key_spellings.rdra on a row, each with another text of the
// row's key, and prints how each call ended: add, add again, pay, log, log again and send.
import {
  NameId,
  RateId,
  type Result,
  SlotId,
  executeAddName,
  executeAddRate,
  executeAddSlot,
  executePayName1,
  executePayName2,
  executePayRate1,
  executePayRate2,
  executePaySlot1,
  executePaySlot2,
  executeSendName,
  executeSendRate,
  executeSendSlot,
} from "./domain.ts";
import { openTestDb } from "./svc/db.ts";

const db = openTestDb();
await db.reset();

const must = <T>(r: Result<T, unknown>): T => {
  if (!r.ok) {
    throw new Error("not a key");
  }
  return r.value;
};
const said = async (key: string, calls: readonly (() => Promise<Result<unknown, { readonly kind: string }>>)[]): Promise<void> => {
  const ends: string[] = [];
  for (const call of calls) {
    const r = await call().catch((e: unknown) => ({ ok: false, error: { kind: String(e) } }) as const);
    ends.push(r.ok ? "ok" : r.error.kind);
  }
  console.log(`${key}:`, ends.join(" "));
};
const none = async (): Promise<Result<Record<never, never>, never>> => ({ ok: true, value: {} });

for (const [first, second, third] of [
  ["1", "1.00", "01.0"],
  ["-0.5", "-0.50", "-00.5"],
] as const) {
  const [a, b, c] = [first, second, third].map((text) => must(RateId.parse(text))) as [RateId, RateId, RateId];
  await said(first, [
    () => executeAddRate(db, async () => ({ ok: true, value: { ratePct: a } })),
    () => executeAddRate(db, async () => ({ ok: true, value: { ratePct: b } })),
    () => executePayRate1(db, { rate: b }),
    () => executePayRate2(db, { rateMark: c }, none),
    () => executePayRate2(db, { rateMark: a }, none),
    () => executeSendRate(db, { rate: a, paidRate: { kind: "PaidRate", rate_id: a } }),
  ]);
}
for (const [first, second, third] of [
  ["2026-11-07T09:00Z", "2026-11-07T18:00:00+09:00", "2026-11-07T09:00:00.000Z"],
  ["2026-11-07T09:00:00.25Z", "2026-11-07T09:00:00.250000Z", "2026-11-07T04:30:00.2500-04:30"],
] as const) {
  const [a, b, c] = [first, second, third].map((text) => must(SlotId.parse(text))) as [SlotId, SlotId, SlotId];
  await said(first, [
    () => executeAddSlot(db, async () => ({ ok: true, value: { slotAt: a } })),
    () => executeAddSlot(db, async () => ({ ok: true, value: { slotAt: b } })),
    () => executePaySlot1(db, { slot: b }),
    () => executePaySlot2(db, { slotMark: c }, none),
    () => executePaySlot2(db, { slotMark: a }, none),
    () => executeSendSlot(db, { slot: a, paidSlot: { kind: "PaidSlot", slot_id: a } }),
  ]);
}
// Two texts of a String are two rows, and one need not be a number.
for (const text of ["1", "1.00", "tokyo"]) {
  const code = must(NameId.parse(text));
  await said(text, [
    () => executeAddName(db, async () => ({ ok: true, value: { nameCode: code } })),
    () => executePayName1(db, { name: code }),
    () => executePayName2(db, { nameMark: code }, none),
    () => executeSendName(db, { name: code, paidName: { kind: "PaidName", name_id: code } }),
  ]);
}
process.exit(0);
