// Places an order with 1, 2 and 20 lines over the test tables, a mark before each.
import { ProductId, executePlace } from "./domain.ts";
import { openTestDb } from "./svc/db.ts";

const db = openTestDb();
const product = (n: number): ProductId => {
  const id = ProductId.parse(n);
  if (!id.ok) throw new Error("no id");
  return id.value;
};
for (let n = 1; n <= 20; n++) {
  const added = await db.transaction((s) => s.product.insert({ id: product(n), stock: 100 }));
  if (!added.ok) throw new Error("no product");
}
for (const lines of [1, 2, 20]) {
  console.log(`-- ${lines}`);
  const placed = await executePlace(db, { product: product(1) }, async () => ({
    ok: true,
    value: {
      lineQty: 1,
      moreLineRows: Array.from({ length: lines - 1 }, (_, i) => ({ product: product(i + 2), lineQty: 1 })),
    },
  }));
  if (!placed.ok) throw new Error(placed.error.kind);
}
