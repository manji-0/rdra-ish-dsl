// Writes rows of key_spellings.rdra with more digits than their columns hold, and prints what the
// stores give back: every database rounds alike.
import { ChargeId, DateTime, Decimal, Money, RateId, type Result, SlotId, type Stores } from "./domain.ts";
import { prepared } from "./prepared.ts";

const must = <T>(r: Result<T, unknown>): T => {
  if (!r.ok) {
    throw new Error(String(r.error));
  }
  return r.value;
};

const db = await prepared();
const inOne = async (body: (stores: Stores<unknown>) => Promise<readonly string[]>): Promise<void> => {
  console.log(must(await db.transaction(async (stores) => ({ ok: true, value: await body(stores) }) as const)).join(" "));
};

for (const [i, [amount, units, at]] of ([
  ["1.0005", "2.5", "2026-11-07T09:00:00.1234567Z"],
  ["-1.0005", "-2.5", "2026-12-31T23:59:59.9999996Z"],
  ["1673.93549999", "99.49", "2027-01-01T05:29:59.9999999+05:30"],
  ["-0.0004", "-0.4", "2028-02-28T23:59:59.99999951-00:30"],
  [null, "99.5", "2026-11-07T09:00:00.00000049999Z"],
] as const).entries()) {
  await inOne(async (stores) => {
    const id = must(ChargeId.parse(i + 1));
    must(await stores.charge.insert({
      id,
      amount: amount === null ? null : must(Money.parse(amount)),
      units: must(Decimal.parse(units)),
      at: must(DateTime.parse(at)),
    }));
    const row = must(await stores.charge.load(id));
    return [String(row?.amount), String(row?.units), String(row?.at)];
  });
}
await inOne(async (stores) => {
  const [long, held, next] = ["2.675", "2.68", "2.6800"].map((text) => must(RateId.parse(text))) as [RateId, RateId, RateId];
  const written = [
    must(await stores.rate.insert({ pct: long, status: "open" })),
    must(await stores.rate.insert({ pct: held, status: "open" })),
    must(await stores.rate.load(next))?.pct,
  ];
  must(await stores.runs.recordEvent({ kind: "PaidRate", rate_id: long }));
  return [
    ...written,
    must(await stores.runs.hasEvent({ kind: "PaidRate", rate_id: held })),
  ].map(String);
});
await inOne(async (stores) => {
  const [long, held] = ["2026-11-07T18:00:00.1234567+09:00", "2026-11-07T09:00:00.123457Z"].map((text) => must(SlotId.parse(text))) as [SlotId, SlotId];
  const written = [
    must(await stores.slot.insert({ at: long, status: "open" })),
    must(await stores.slot.insert({ at: held, status: "open" })),
    must(await stores.slot.load(long))?.at,
  ];
  must(await stores.runs.recordEvent({ kind: "PaidSlot", slot_id: held }));
  return [
    ...written,
    must(await stores.runs.hasEvent({ kind: "PaidSlot", slot_id: long })),
  ].map(String);
});
process.exit(0);
