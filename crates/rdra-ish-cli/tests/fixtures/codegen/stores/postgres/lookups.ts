// Lets members with 1, 2 and 20 sessions leave, each session with a grant and each grant with a
// token, over the test tables, a mark before each.
import { GrantId, MemberId, SessionId, TokenId, executeLeave } from "./domain.ts";
import type { Result } from "./domain.ts";
import { openTestDb } from "./svc/db.ts";

const db = openTestDb();
const must = <T, E>(r: Result<T, E>): T => {
  if (!r.ok) throw new Error("no id");
  return r.value;
};
for (const count of [1, 2, 20]) {
  const member = must(MemberId.parse(count));
  const added = await db.transaction(async (s) => {
    await s.member.insert({ id: member, status: "open" });
    for (let n = count * 100; n < count * 101; n++) {
      const [session, grant] = [must(SessionId.parse(n)), must(GrantId.parse(`g${n}`))];
      await s.session.insert({ id: session, member_id: member });
      await s.grant.insert({ id: grant, status: "gone", session_id: session });
      await s.token.insert({ id: must(TokenId.parse(n)), status: "gone", grant_id: grant });
    }
    return s.token.insert({ id: must(TokenId.parse(10000 + count)), status: "live", grant_id: null });
  });
  if (!added.ok || !added.value) throw new Error("no rows");
}
for (const count of [1, 2, 20]) {
  console.log(`-- ${count}`);
  const left = await executeLeave(db, { member: must(MemberId.parse(count)) });
  if (!left.ok) throw new Error(left.error.kind);
}
