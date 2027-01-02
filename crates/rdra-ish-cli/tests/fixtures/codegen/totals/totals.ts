// Totals that no number of the language holds exactly.
import * as d from "./domain.ts";

function must<T>(r: { ok: true; value: T } | { ok: false; error: unknown }): T {
  if (!r.ok) {
    throw new Error(JSON.stringify(r.error));
  }
  return r.value;
}

function equal(got: boolean, want: boolean, of: unknown): void {
  if (got !== want) {
    throw new Error(`${JSON.stringify(of)} is ${got}`);
  }
}

function files(receipts: readonly string[], total: string): boolean {
  const claim = must(d.Claim.fromRow({ id: must(d.ClaimId.parse(1)), total: must(d.Money.parse(total)), status: "draft" }));
  if (claim.kind !== "Draft") {
    throw new Error(claim.kind);
  }
  const receipt = (amount: string, refused: boolean, of: number): d.Receipt => ({
    id: must(d.ReceiptId.parse(1)),
    amount: must(d.Money.parse(amount)),
    refused,
    claim_id: must(d.ClaimId.parse(of)),
  });
  // Neither of the last two counts: one is refused, and one is of another claim.
  const rows = [...receipts.map((r) => receipt(r, false, 1)), receipt("0.01", true, 1), receipt("0.01", false, 2)];
  return d.fileClaim({ claim, receiptRows: rows }).ok;
}

const cases: readonly (readonly [readonly string[], string, boolean])[] = [
  [["0.10", "0.20"], "0.3", true],
  [["0.1", "0.2"], "0.30", true],
  [["-1.5", "4", "0.5"], "3.00", true],
  [["99999999999999999999999999999999999999.99", "-99999999999999999999999999999999999998.99"], "1", true],
  [["-0.25", "-0.75", "1.01"], "0.01", true],
  [["0.5", "-0.5"], "0", true],
  [[], "0", true],
  [[], "1", false],
  [["-0.5"], "0.5", false],
  [["2.99"], "3", false],
  [["10", "-7"], "3", true],
  [["99999999999999999999999999999999999999.99", "0.01"], "0", false],
];
for (const [receipts, total, ok] of cases) {
  equal(files(receipts, total), ok, [receipts, total]);
}

function posts(debits: readonly number[], credits: readonly number[]): boolean {
  const entry = must(d.Entry.fromRow({ id: must(d.EntryId.parse(1)), status: "draft" }));
  if (entry.kind !== "Draft") {
    throw new Error(entry.kind);
  }
  const line = (side: d.Side) => (amount: number): d.EntryLine => ({
    id: must(d.EntryLineId.parse(1)),
    side,
    amount,
    entry_id: must(d.EntryId.parse(1)),
  });
  return d.postEntry({ entry, entryLineRows: [...debits.map(line("debit")), ...credits.map(line("credit"))] }).ok;
}

const most = Number.MAX_SAFE_INTEGER;
equal(posts([most, 2], [most, 1, 1]), true, "the same");
// As numbers both sides are 2 ** 53.
equal(posts([most, 1, 1], [most, 1]), false, "one more");
