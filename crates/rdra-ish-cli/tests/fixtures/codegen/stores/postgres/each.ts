// Posts batches of 1, 2 and 20 entries, each of an account of its own, over the test tables, a
// mark before each.
import { AccountId, BatchId, DateTime, EntryId, executePost } from "./domain.ts";
import type { Result } from "./domain.ts";
import { openTestDb } from "./svc/db.ts";

const db = openTestDb();
const must = <T, E>(r: Result<T, E>): T => {
  if (!r.ok) throw new Error("no value");
  return r.value;
};
const batchOf = (count: number): BatchId => must(BatchId.parse(`00000000-0000-4000-8000-${String(count).padStart(12, "0")}`));
for (const count of [1, 2, 20]) {
  const batch = batchOf(count);
  const added = await db.transaction(async (s) => {
    let stored = await s.batch.insert({ id: batch, status: "draft", total: 0 });
    for (let n = count * 100; n < count * 101; n++) {
      const account = must(AccountId.parse(n));
      await s.account.insert({ id: account, balance: 0 });
      stored = await s.entry.insert({ id: must(EntryId.parse(n)), amount: 1, state: "open", done_at: null, rev: 1, batch_id: batch, account_id: account });
    }
    return stored;
  });
  if (!added.ok || !added.value) throw new Error("no rows");
}
for (const count of [1, 2, 20]) {
  console.log(`-- ${count}`);
  const now = must(DateTime.parse("2027-01-02T00:00:00Z"));
  const posted = await executePost(db, { batch: batchOf(count) }, async () => ({ ok: true, value: { now } }));
  if (!posted.ok) throw new Error(posted.error.kind);
}
