// The statements on several rows over products that a delete marked.
import { ProductId, executePlace, executeRetire } from "./domain.ts";
import { openTestDb } from "./svc/db.ts";

const db = openTestDb();
const product = (n: number): ProductId => {
  const id = ProductId.parse(n);
  if (!id.ok) throw new Error("no id");
  return id.value;
};
const rows = [1, 2, 3].map((n) => ({ id: product(n), stock: 100, retired_at: null }));
for (const row of rows) {
  const added = await db.transaction((s) => s.product.insert(row));
  if (!added.ok) throw new Error("no product");
}
const retired = await executeRetire(db, { product: product(2) });
if (!retired.ok) throw new Error(retired.error.kind);
for (const others of [[2, 3], [3]]) {
  const placed = await executePlace(db, { product: product(1) }, async () => ({
    ok: true,
    value: { lineQty: 1, moreLineRows: others.map((n) => ({ product: product(n), lineQty: 1 })) },
  }));
  console.log("with", others.join(" "), placed.ok ? "ok" : placed.error.kind);
}
const updated = await db.transaction(async (s) => {
  if (!s.product.updateMany) throw new Error("no updateMany");
  return s.product.updateMany(rows.map((row) => ({ row })));
});
console.log("change all", updated.ok ? updated.value : "failed");
