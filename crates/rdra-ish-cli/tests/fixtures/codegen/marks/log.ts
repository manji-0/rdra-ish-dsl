// Prints and serializes values of personal_data.rdra (codegen_marks.rs). Each value of a marked
// column holds the text LEAK, which must not reach the output.
import { inspect } from "node:util";
import { DateTime, join, Member, MemberId, Memo, MemoId, Sensitive } from "./domain.ts";
import type { MemberRow, MemoRow, Result } from "./domain.ts";

function must<T>(result: Result<T, unknown>): T {
  if (!result.ok) {
    throw new Error(inspect(result.error));
  }
  return result.value;
}

function show(name: string, v: unknown): void {
  console.log(name, v, [v], { v });
  console.log(`${name} %s %o %O %j`, v, v, v, v);
  console.log(inspect(v, { showHidden: true, depth: 9 }), JSON.stringify(v));
}

const until = must(DateTime.parse("2026-01-02T03:04:05Z"));
const row: MemberRow = {
  id: must(MemberId.parse(1)),
  status: "active",
  email: "LEAK-email",
  phone: "LEAK-phone",
  tier: "gold",
  misses: 424242,
  verified: false,
  code_until: until,
  nickname: "shown-nickname",
};
const memoRow: MemoRow = {
  id: must(MemoId.parse(2)),
  body: "LEAK-body",
  reply: "LEAK-reply",
  flagged: true,
  written_at: until,
  member_id: row.id,
};
const member = must(Member.fromRow(row));
const memo = Memo.fromRow(memoRow);
const joined = join({ memberId: row.id, memberEmail: Sensitive.of("LEAK-joined") });

show("state", member);
show("record", memo);
show("wrapper", memo.body);
show("result", joined);
console.log(`template ${memo.body} ${String(memo.reply)}`, "concat " + memo.body);

if (inspect(Member.toRow(member)) !== inspect(row) || inspect(Memo.toRow(memo)) !== inspect(memoRow)) {
  throw new Error("the row of a value is not its row");
}
if (memo.body.expose() !== "LEAK-body") {
  throw new Error("the value is not there");
}
console.log("done");
