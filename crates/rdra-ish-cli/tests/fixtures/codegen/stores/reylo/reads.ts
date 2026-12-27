// The declared reads over the exported schema: the pages of each sort put together are the one
// page that holds every row, whatever its nulls are. Prints what the test compares.
import { deepStrictEqual, ok } from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DateTime, Decimal, Money, type Date as Day, type MemberId, type Parcel, ParcelId, type SlotRow, type TeamId } from "./domain.ts";
import { exec } from "./raw.ts";
import { openDb } from "./svc/db.ts";
import * as reads from "./svc/reads.ts";
import { storeTables } from "./svc/stores.ts";

type Answer<T> = Readonly<{ ok: true; value: T }> | Readonly<{ ok: false; error: unknown }>;

const must = <T>(r: Answer<T>): T => {
  if (!r.ok) {
    throw r.error;
  }
  return r.value;
};

/** The pages of `read`, a few rows at a time: all rows in order. */
const paged = async <Row, Cursor>(
  read: (limit: number, after: Cursor | null) => Promise<Answer<Readonly<{ rows: readonly Row[]; next: Cursor | null }>>>,
): Promise<readonly Row[]> => {
  const all = must(await read(1000, null));
  ok(all.next === null, "the page of every row has a next");
  for (const size of [1, 3, 7]) {
    const rows: Row[] = [];
    let after: Cursor | null = null;
    for (let pages = 0; ; pages++) {
      ok(pages < 1000, "the pages never end");
      const page = must(await read(size, after));
      rows.push(...page.rows);
      if (page.next === null) {
        break;
      }
      // As a client gives it back.
      after = JSON.parse(JSON.stringify(page.next));
    }
    deepStrictEqual(rows, all.rows);
  }
  deepStrictEqual(must(await read(0, null)), { rows: [], next: null });
  return all.rows;
};

const cents = (amount: string): number => Number(amount.replace(".", ""));
const sorted = <T>(rows: readonly T[], compare: (a: T, b: T) => number): boolean =>
  rows.every((row, i) => i === 0 || compare(rows[i - 1] ?? row, row) <= 0);

const [, , url = "", before = ""] = process.argv;
// One score is the largest integer of a `number`: a column of 32 bits holds no such one.
const members = ["NULL", "'low'", "'mid'", "'top'"].flatMap((rank) =>
  ["NULL", "1", "9007199254740991"].flatMap((score) =>
    ["NULL", "9.50", "10.25"].flatMap((paid) => [1, 1, 2].map((team) => ({ rank, score, paid, team }))),
  ),
);
const visits = ["09:00:00Z", "09:00:00.25Z", "09:00:00.250001Z", "10:00:00Z"].flatMap((at, i) =>
  ["9.5", "10", "10.01"].flatMap((cost, j) =>
    ["NULL", "'2026-12-26T00:00:00Z'"].map((gone) => `('${i}${j}${gone.length}', 1, '2026-12-25T${at}', ${cost}, ${gone})`),
  ),
);
await exec(url, [
  before,
  readFileSync("schema.sql", "utf8"),
  `INSERT INTO "Team" ("id", "name") VALUES (1, 'a'), (2, 'b')`,
  ...members.map(({ rank, score, paid, team }, i) => {
    const n = i + 1;
    return `INSERT INTO "members" ("team_id", "email", "rank", "type", "limit", "after", "score", "paidIn", "joined_on")
      VALUES (${team}, 'm${String(n).padStart(3, "0")}@example.com', ${rank}, ${n % 2}, ${n % 5}, ${n % 3 === 0}, ${score}, ${paid}, '2026-12-0${1 + (n % 4)}')`;
  }),
  `INSERT INTO "Visit" ("id", "member_id", "at", "cost", "gone_at") VALUES ${visits.join(", ")}`,
  `INSERT INTO "Slot" ("room", "number") VALUES ${[1, 2, 3, 4, 5, 6, 7, 8, 9].map((n) => `('x', ${n})`).join(", ")}`,
  ...storeTables,
]);
const db = openDb(url);
const { reader } = db;
const team_id = 1 as TeamId;

// The page of a read by a use case, and one by an API that maps other names.
const byRank = await paged<{ joined_on: Day; paidIn: Decimal | null }, reads.MembersMemberCursor>((limit, after) =>
  reads.membersMember(reader, { team_id, limit, after }),
);
const ranks = await paged((limit, after: reads.MembersMember2Cursor | null) => reads.membersMember2(reader, { team_id, limit, after }));
const limits = await paged((limit, after: reads.MemberApiMember2Cursor | null) => reads.memberApiMember2(reader, { team_id, limit, after }));
console.log("pages of", byRank.length, ranks.length, limits.length);

// A column may be called `limit` or `after`.
const named = await paged((limit_2, after_: reads.MembersMember3Cursor | null) =>
  reads.membersMember3(reader, { team_id, type: 1, limit: 2, after: false, limit_2, after_ }),
);
ok(named.length > 0 && named.every((m) => m.type === 1 && m.limit === 2 && !m.after && m.team_id === team_id));

// The instants differ by less than the seconds, and a deleted visit is on no page.
const member_id = 1 as MemberId;
const seen = await paged((limit, after: reads.MembersVisitCursor | null) => reads.membersVisit(reader, { member_id, limit, after }));
console.log(`${seen.length} visits,`, seen.slice(0, 3).map((v) => v.cost).join(" "));
deepStrictEqual(seen[0]?.at, "2026-12-25T10:00:00Z");
const slots = await paged<SlotRow, reads.MembersSlotCursor>((limit, after) => reads.membersSlot(reader, { room: "x", limit, after }));
console.log("slots", slots.map((s) => s.number).join(" "));

// A page by its place.
const all = must(await reads.membersMember4(reader, { team_id, limit: 50, offset: 0 }));
deepStrictEqual(must(await reads.membersMember4(reader, { team_id, limit: 5, offset: 10 })), all.slice(10, 15));

// The end of a range is not in it, and no row has no sum.
const [from, to] = ["2026-12-01" as Day, "2026-12-03" as Day];
const paidIn = byRank.filter((m) => m.joined_on < to && m.paidIn !== null).reduce((sum, m) => sum + cents(m.paidIn ?? ""), 0);
deepStrictEqual(cents(must(await reads.membersMember5(reader, { team_id, joined_on_from: from, joined_on_to: to })) ?? ""), paidIn);
deepStrictEqual(must(await reads.membersMember5(reader, { team_id, joined_on_from: from, joined_on_to: from })), null);
console.log("no rank:", must(await reads.membersMember6(reader, { team_id })));

const email = "m001@example.com";
const found = must(await reads.memberApiMember(reader, { team_id, email }));
deepStrictEqual(found, [{ mail: email, limit: 1, joinedOn: "2026-12-02", limit_2: null, paid: null }]);
deepStrictEqual(must(await reads.memberApiMember(reader, { team_id: 2 as TeamId, email })), []);

// Times in several offsets and amounts finer than their scale or very small, which the stores write
// and the reads sort and bound by what they are worth.
const times = [
  "2026-12-31T23:30:00-01:00",
  "2027-01-01T00:29:59.999999Z",
  "2027-01-01T09:30:00.5+09:00",
  "2027-01-01T00:30:00.25Z",
  "2027-01-01T00:30Z",
  "2028-03-01T00:10:00+00:20",
].map((v) => must(DateTime.parse(v)));
const fees = ["10.005", "10.001", "10.01", "9.999", "10", "-0.004"].map((v) => must(Money.parse(v)));
const weights = ["0.00001", "0.0000123456789", "0.1", "12345678901234567", "-0.00002", "0"].map((v) => must(Decimal.parse(v)));
const at = <T>(of: readonly T[], i: number): T => of[i % of.length] as T;
const sent = new Map<string, Parcel>();
const written = await db.transaction(async (stores) => {
  for (let i = 0; i < 36; i++) {
    const b = Math.floor(i / 6);
    const row: Parcel = {
      id: must(ParcelId.parse(`00000000-0000-4000-8000-0000000000${String(i).padStart(2, "0")}`)),
      sent_at: at(times, i),
      fee: at(fees, i),
      weight: at(weights, i + b),
      back_at: b === 0 ? null : at(times, b),
      tax: b === 1 ? null : at(fees, b),
    };
    deepStrictEqual(must(await stores.parcel.insert(row)), true);
    deepStrictEqual(must(await stores.parcel.insert(row)), false);
    sent.set(row.id, row);
  }
  return { ok: true, value: undefined };
});
must(written);
const byTime = await paged<Parcel, reads.MembersParcelCursor>((limit, after) => reads.membersParcel(reader, { limit, after }));
deepStrictEqual(byTime.length, sent.size);
ok(sorted(byTime, (a, b) => DateTime.compare(a.sent_at, b.sent_at)), "by time");
for (const p of byTime) {
  const row = sent.get(p.id);
  ok(row !== undefined && DateTime.compare(p.sent_at, row.sent_at) === 0 && Decimal.compare(p.weight, row.weight) === 0, `${p.weight}`);
  ok(p.back_at === null ? row.back_at === null : row.back_at !== null && DateTime.compare(p.back_at, row.back_at) === 0);
}
const back = await paged<Parcel, reads.MembersParcel2Cursor>((limit, after) => reads.membersParcel2(reader, { limit, after }));
const returned = back.flatMap((p) => (p.back_at === null ? [] : [p.back_at]));
ok(returned.length === 30 && sorted(returned, (a, b) => DateTime.compare(b, a)), "by return");
const byFee = await paged<Parcel, reads.MembersParcel3Cursor>((limit, after) => reads.membersParcel3(reader, { limit, after }));
ok(sorted(byFee, (a, b) => Money.compare(a.fee, b.fee)), "by fee");
const byWeight = await paged<Parcel, reads.MembersParcel4Cursor>((limit, after) => reads.membersParcel4(reader, { limit, after }));
ok(sorted(byWeight, (a, b) => Decimal.compare(b.weight, a.weight)), "by weight");

// The sum is of the amounts as the rows show them, and the bounds are instants.
const [sent_at_from, sent_at_to] = ["2027-01-01T09:30:00+09:00" as DateTime, "2026-12-31T19:30:00.500-05:00" as DateTime];
const within = byTime.filter((p) => DateTime.compare(p.sent_at, sent_at_from) >= 0 && DateTime.compare(p.sent_at, sent_at_to) < 0);
const sum = must(await reads.membersParcel5(reader, { sent_at_from, sent_at_to }));
deepStrictEqual(cents(sum ?? ""), within.reduce((total, p) => total + cents(p.fee), 0));
console.log(within.length, "parcels,", sum);
process.exit(0);
