// The handler of the order of several lines. `FAULT` names a mistake to plant.
import * as domain from "./domain.ts";
import * as dto from "./dto.ts";
import type { openTestDb } from "./service/db.ts";

declare const process: { readonly env: { readonly [name: string]: string | undefined } };

type Database = ReturnType<typeof openTestDb>;

const fault = (name: string): boolean => process.env["FAULT"] === name;

export async function answer(db: Database, body: string, caller: string | null): Promise<Readonly<{ status: number; body: string }>> {
  if (caller === null) {
    return { status: 401, body: "who is it?" };
  }
  const request = dto.OrderRequest.parseJson(body);
  if (!request.ok) {
    return { status: 400, body: "request" };
  }
  if (fault("several_refused") && request.value.lines.length > 1) {
    return { status: 422, body: "Range_Order_total" };
  }
  const out = await place(db, request.value.note, request.value.lines);
  if (out.ok) {
    const { id, note } = out.value.order;
    return { status: 201, body: JSON.stringify(dto.OrderResponse.encode({ id, note })) };
  }
  const refusal = dto.apiRefusal(out.error);
  return { status: refusal.status, body: refusal.code };
}

type Lines = readonly dto.LineRequest[];

/** The lines as the planted mistake reads them. */
function taken(lines: Lines): Lines {
  const [first] = lines;
  if (first === undefined || fault("first_alone")) {
    return lines.slice(0, 1);
  }
  if (fault("equal_lines_once")) {
    return lines.filter((line, i) => i === 0 || JSON.stringify(line) !== JSON.stringify(lines[i - 1]));
  }
  if (fault("qty_one")) {
    return lines.map((line) => ({ ...line, qty: 1 }));
  }
  return lines.map((line, i) => {
    if (i === 0) {
      return line;
    }
    return {
      product: fault("first_product") ? first.product : line.product,
      qty: fault("first_qty") ? first.qty : line.qty,
      text: fault("first_text") ? first.text : fault("further_swapped") ? line.mark : line.text,
      mark: fault("further_swapped") ? line.text : line.mark,
    };
  });
}

async function place(db: Database, note: string | null, asked: Lines): Promise<domain.Result<domain.PlaceOrderResult, domain.PlaceOrderError>> {
  // As the generated comment asks: two calls lock the products in one order.
  const lines = [...taken(asked)].sort((a, b) => a.product - b.product);
  const [first, ...more] = lines;
  if (first === undefined) {
    throw new Error("the DTO takes no empty list");
  }
  const values = (line: dto.LineRequest) => ({ orderLineQty: line.qty, orderLineText: line.text, orderLineMark: line.mark });
  const out = await domain.executePlaceOrder(db, domain.CustomerCapability.issue(), { product: first.product }, async () => ({
    ok: true,
    value: {
      orderNote: note,
      // A total is the service's own: the model says nothing of it.
      orderTotal: 1,
      ...values(first),
      moreOrderLineRows: more.map((line) => ({ product: line.product, ...values(line) })),
    },
  }));
  const dropped = fault("refused_line_dropped") || (fault("missing_product_dropped") && !out.ok && out.error.kind === "NotFound");
  // Sells what it can, and says nothing.
  return !out.ok && lines.length > 1 && dropped ? place(db, note, lines.slice(0, -1)) : out;
}
