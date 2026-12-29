// The handlers of the ticket service over the memory stores. `FAULT` names a mistake to plant.
import * as domain from "./domain.ts";
import * as dto from "./dto.ts";
import type { openTestDb } from "./service/db.ts";

declare const process: { readonly env: { readonly [name: string]: string | undefined }; readonly exit: (code: number) => never };

type Database = ReturnType<typeof openTestDb>;

const fault = (name: string): boolean => process.env["FAULT"] === name;

/** The value of a parse that cannot fail here. */
function sure<T>(read: domain.Result<T, unknown>): T {
  if (!read.ok) {
    throw new Error(JSON.stringify(read.error));
  }
  return read.value;
}

const money = (text: string): domain.Money => sure(domain.Money.parse(text));

/** The time `later` seconds from now. */
const time = (later: number): domain.DateTime => sure(domain.DateTime.parse(new Date(Date.now() + later * 1000).toISOString()));

type Answer = domain.Result<Readonly<{ status: number; body: unknown }>, dto.ApiRefusal>;

const unread: domain.Result<never, dto.ApiRefusal> = { ok: false, error: { status: 400, code: "request", detail: "" } };

function failed(failure: dto.ApiFailure): domain.Result<never, dto.ApiRefusal> {
  const refusal = dto.apiRefusal(failure);
  const status = fault("every_error_400") ? 400 : fault("missing_row_500") && refusal.status === 404 ? 500 : refusal.status;
  return { ok: false, error: { ...refusal, status } };
}

function answered(status: number, body: object): Answer {
  const out: Record<string, unknown> = { ...body };
  if (fault("price_left_out")) {
    delete out["price"];
  }
  if (fault("total_as_number") && "total" in out) {
    out["total"] = Number(out["total"]);
  }
  return { ok: true, value: { status, body: out } };
}

/** The row in the state the call leaves it in. */
const show = (code: number, row: domain.Show, status: domain.ShowResponseStatus): Answer => answered(code, dto.ShowResponse.encode({ id: row.id, title: row.title, price: row.price, stock: row.stock, status }));

const order = (code: number, row: domain.Order, status: domain.OrderResponseStatus): Answer =>
  answered(code, {
    ...dto.OrderResponse.encode({ id: row.id, status, quantity: row.quantity, total: fault("total_0") ? money("0") : row.total, note: row.note }),
    ...(fault("another_id") ? { id: 999 } : {}),
    // The cases write a value of any kind so; in a body it is a text like another.
    ...(fault("note_marked") ? { note: "?" } : {}),
  });

const organizer = domain.OrganizerCapability.issue();
const member = domain.MemberCapability.issue();

async function register(db: Database, body: string): Promise<Answer> {
  const request = dto.RegisterRequest.parseJson(body);
  if (!request.ok) {
    return unread;
  }
  const email = fault("email_fixed") ? sure(dto.RegisterRequest.parse({ email: "s@example.com" })).email : request.value.email;
  const out = await domain.executeRegister(db, member, async () => ({ ok: true, value: { accountEmail: email } }));
  return out.ok ? answered(201, dto.AccountResponse.encode({ id: out.value.account.id })) : failed(out.error);
}

async function addShow(db: Database, body: string): Promise<Answer> {
  const request = dto.AddShowRequest.parseJson(body);
  if (!request.ok) {
    return unread;
  }
  const { title, price, stock } = request.value;
  const [whole = ""] = price.split(".");
  const swapped = fault("price_and_stock_swapped");
  const values = {
    showTitle: fault("title_fixed") ? "s" : title,
    showPrice: swapped ? money(String(stock)) : fault("cents_dropped") ? money(whole) : price,
    showStock: swapped ? Number(whole) : stock,
  };
  const out = await domain.executeAddShow(db, organizer, async () => ({ ok: true, value: values }));
  return out.ok ? show(201, out.value.show, "draft") : failed(out.error);
}

async function openSales(db: Database, id: string): Promise<Answer> {
  const params = dto.OpenSalesApiPathParams.parse({ show_id: id });
  if (!params.ok) {
    return unread;
  }
  const out = await domain.executeOpenSales(db, organizer, { show: params.value.show_id });
  return out.ok ? show(200, out.value.show, "on_sale") : failed(out.error);
}

async function closeSales(db: Database, id: string): Promise<Answer> {
  const params = dto.CloseSalesApiPathParams.parse({ show_id: id });
  if (!params.ok) {
    return unread;
  }
  const out = await domain.executeCloseSales(db, organizer, { show: params.value.show_id });
  return out.ok ? show(200, out.value.show, "closed") : failed(out.error);
}

async function placeOrder(db: Database, body: string, account: number): Promise<Answer> {
  const request = dto.PlaceOrderRequest.parseJson(body);
  if (!request.ok) {
    return unread;
  }
  const { show_id, quantity, note } = request.value;
  const args = { show: show_id, parentAccount: sure(domain.AccountId.parse(account)) };
  const out = await domain.executePlaceOrder(db, member, args, async () => ({
    ok: true,
    value: {
      orderQuantity: fault("quantity_1") ? 1 : quantity,
      // A total is the service's own: the model says nothing of it.
      orderTotal: money(fault("total_negative") ? "-1" : "12.50"),
      orderNote: fault("note_dropped") ? null : note,
      orderPayBy: time(3600),
    },
  }));
  return out.ok ? order(201, out.value.order, "placed") : failed(out.error);
}

async function pay(db: Database, id: string): Promise<Answer> {
  const params = dto.PayApiPathParams.parse({ order_id: id });
  if (!params.ok) {
    return unread;
  }
  const out = await domain.executePay(db, member, { order: params.value.order_id }, async () => ({ ok: true, value: { orderPaidAt: time(0), now: time(0) } }));
  return out.ok ? order(200, out.value.order, "paid") : failed(out.error);
}

async function cancel(db: Database, id: string): Promise<Answer> {
  const params = dto.CancelApiPathParams.parse({ order_id: id });
  if (!params.ok) {
    return unread;
  }
  const held = await db.transaction((stores) => stores.order.load(params.value.order_id));
  const parent = held.ok && held.value !== null ? held.value.show_id : sure(domain.ShowId.parse(0));
  const out = await domain.executeCancel(db, member, { order: params.value.order_id, show: parent });
  return out.ok ? order(200, out.value.order, "cancelled") : failed(out.error);
}

async function route(db: Database, method: string, path: string, body: string, account: number): Promise<Answer> {
  const [, first, id = "", last] = path.split("/");
  switch (`${method} ${first ?? ""} ${last ?? ""}`) {
    case "POST members ":
      return register(db, body);
    case "POST shows ":
      return addShow(db, body);
    case "POST shows open":
      return openSales(db, id);
    case "POST shows close":
      return fault("close_opens") ? openSales(db, id) : closeSales(db, id);
    case "POST orders ":
      return placeOrder(db, body, account);
    case "POST orders pay": {
      if (fault("pay_unwritten")) {
        return domain.unwritten("Pay");
      }
      if (fault("pay_never_answers")) {
        return new Promise<Answer>(() => {});
      }
      if (fault("pay_ends_the_process")) {
        process.exit(0);
      }
      if (fault("pay_leaves_a_rejection")) {
        void Promise.reject(new Error("mail server down"));
      }
      const said = await (fault("pay_cancels") ? cancel(db, id) : pay(db, id));
      return !said.ok && fault("pay_error_200") ? { ok: true, value: { status: 200, body: said.error.code } } : said;
    }
    case "DELETE orders ":
      return cancel(db, id);
    default:
      throw new Error(`no route for ${method} ${path}`);
  }
}

/** Answers a request: `caller` is whose session it has, and `account` the id in it. As a framework does, it answers 500 where a handler throws. */
export async function answer(db: Database, method: string, path: string, body: string, caller: string | null, account: number): Promise<Readonly<{ status: number; body: string }>> {
  if (caller === null && path !== "/members" && !fault("anyone")) {
    return { status: 401, body: "who is it?" };
  }
  try {
    const said = await route(db, method, path, body, account);
    if (said.ok) {
      return { status: said.value.status, body: JSON.stringify(said.value.body) };
    }
    return fault("two_lines") ? { status: 500, body: "one line\nanother" } : { status: said.error.status, body: said.error.code };
  } catch {
    return { status: 500, body: "Internal Server Error" };
  }
}
