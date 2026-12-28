// The statements on several rows over products that a delete marked.
import { LabelId, ProductId, ShelfId, ShopId, executeClose, executePeel, executePlace, executeRetire } from "./domain.ts";
import type { Result } from "./domain.ts";
import { openTestDb } from "./svc/db.ts";

const db = openTestDb();
const must = <T, E>(r: Result<T, E>): T => {
  if (!r.ok) throw new Error("no id");
  return r.value;
};
const product = (n: number): ProductId => must(ProductId.parse(n));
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

const shop = must(ShopId.parse(1));
const labels = [1, 2].map((n) => must(LabelId.parse(n)));
const stuck = await db.transaction(async (s) => {
  await s.shop.insert({ id: shop, status: "open" });
  for (const [i, id] of labels.entries()) {
    const shelf = must(ShelfId.parse(i + 1));
    await s.shelf.insert({ id: shelf, shop_id: shop });
    await s.label.insert({ id, status: "shown", peeled_at: null, shelf_id: shelf });
  }
  return { ok: true, value: null };
});
if (!stuck.ok) throw new Error("no labels");
for (const label of labels) {
  const closed = await executeClose(db, { shop });
  console.log("close", closed.ok ? "ok" : closed.error.kind);
  const peeled = await executePeel(db, { label });
  if (!peeled.ok) throw new Error(peeled.error.kind);
}
const closed = await executeClose(db, { shop });
console.log("close", closed.ok ? "ok" : closed.error.kind);
