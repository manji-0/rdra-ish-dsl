// Reads each line of the file as a CreateOrderRequest: `ok <its JSON>` or `refused <why>`, then
// what printing the parsed value shows.
import { readFileSync } from "node:fs";
import { inspect } from "node:util";
import * as dto from "./api/dto.ts";
import type * as domain from "./domain.ts";

const lines = readFileSync(process.argv[2] ?? "", "utf8").split("\n").filter((l) => l !== "");
for (const line of lines) {
  const parsed = dto.CreateOrderRequest.parseJson(line);
  if (parsed.ok) {
    const json: unknown = JSON.parse(line);
    if (!dto.CreateOrderRequest.parse(json).ok || dto.CreateOrderRequest["~standard"].validate(json).issues) {
      throw new Error("parseJson, parse and the Standard Schema differ");
    }
  }
  if (parsed.ok) {
    console.log(`ok ${JSON.stringify(dto.CreateOrderRequest.encode(parsed.value))}`);
    console.log(`shown ${inspect(parsed.value, { breakLength: Infinity })}`);
  } else {
    console.log(`refused ${parsed.error.map((i) => `${i.path.join(".")}: ${i.message}`).join("; ")}`);
  }
}

for (const line of readFileSync(process.argv[3] ?? "", "utf8").split("\n")) {
  const read = line.startsWith('{"qty"') ? dto.Ranges.parseJson(line) : dto.Rules.parseJson(line);
  console.log(read.ok ? "rule ok" : `rule refused ${read.error.map((i) => `${i.path.join(".")}: ${i.message}`).join("; ")}`);
}

for (const line of readFileSync(process.argv[4] ?? "", "utf8").split("\n")) {
  const read = dto.OrderLinesRequest.parseJson(line);
  if (read.ok) {
    console.log(`list ok ${JSON.stringify(dto.OrderLinesRequest.encode(read.value))}`);
    console.log(`list shown ${inspect(read.value, { depth: 9, breakLength: Infinity })}`);
  } else {
    const at = (path: readonly (string | number)[]) => path.map((p) => (typeof p === "number" ? `[${p}]` : `.${p}`)).join("").slice(1);
    console.log(`list refused ${read.error.map((i) => `${at(i.path)}: ${i.message}`).join("; ")}`);
  }
}
const faults = dto.Bag.parse({ items: Array.from({ length: 1000 }, () => null) });
if (faults.error?.length !== 10 || !dto.Bag.parse({ items: [] }).ok) {
  throw new Error("the first ten items that are none are named, and a list of no bound can be empty");
}

const { response, params, request, path } = dto.CreateOrderContract;
const paid = response.parse({ order_id: 1, customer_id: 2, status: "paid" });
const accepted = response.parseJson('{"order_id": 1.0}');
const none = response.parse({ order_id: "1" });
const at = params.parse({ "tenant-id": "t", id: "7" });
const namesText = '{"string":"a","object":"b","value":"c","error":null,"text":"abc","self_":true,"match":true,"func":true,"camelCase":1,"__proto__":2,"a_name_far_longer_than_the_forty_characters_gofmt_aligns":3,"last":4}';
const typed = (text: string): string => {
  const [code = "", status = "", day = "", tier = "", amount = "", size = "", type = ""] = text.split("|");
  const read = dto.TypedPathParams.parse({ code, status, day, tier, amount, size, type });
  return read.ok ? Object.values(read.value).join("|") : read.error.map((i) => i.path.join(".")).join(" ");
};
for (const [text, answer] of [
  ["abc|paid|2026-11-07|3|1.50|1|x", "abc|paid|2026-11-07|3|1.50|1|x"],
  ["a|Paid|2026-13-07|4|1.5.0|0|x", "code status day tier amount size"],
  ["abc|paid|2026-11-07|03|1|+1|x", "tier size"],
  ["abc|paid|2026-11-07|3.0||1e0|x", "tier amount size"],
  ["abc|paid|2026-11-07||1| 1|", "tier size"],
  ["a\0b|paid|2026-11-07|1|1|1|x", "code"],
] as const) {
  if (typed(text) !== answer) {
    throw new Error(`the path ${text}: ${typed(text)}`);
  }
}
const names = dto.Names.parseJson(namesText);
const keysText = '{"day":"2026-11-07","factor":"1.25","at":"2026-11-07T09:00:00Z","amount":"3.50","is_on":true,"was_on":false}';
const keys = dto.Keys.parseJson(keysText);
if (!paid.ok || !("status" in paid.value) || !accepted.ok || none.ok || !at.ok || at.value["tenant-id"] !== "t" || !names.ok || !keys.ok) {
  throw new Error("the contract reads its DTOs");
}
if (JSON.stringify(dto.Names.encode(names.value)) !== namesText || JSON.stringify(dto.Keys.encode(keys.value)) !== keysText) {
  throw new Error("what is read is written back");
}
if (dto.Names.parseJson(namesText.replace('"string":"a"', '"string":"\\u0000"')).ok) {
  throw new Error("a NUL is in no text");
}
if (params.parse({ "tenant-id": "a\0", id: "7" }).ok) {
  throw new Error("a path's parameter is text");
}
if (!Object.is(dto.OrderResponse.parse({ order_id: -0, customer_id: -0, status: "paid" }).value?.order_id, 0)) {
  throw new Error("-0 is 0");
}
// What is no plain object is no DTO, also where every field can be left out.
const others: readonly unknown[] = [
  null, "{}", [], new Map([["note", "a"]]), new Date(), new FormData(), new URLSearchParams("note=a"), Promise.resolve({}), () => 1,
];
if (others.some((value) => dto.ReadonlyMap.parse(value).ok) || !dto.ReadonlyMap.parse(Object.create(null)).ok) {
  throw new Error("only a plain object is a DTO");
}
const refused = (text: string): string => JSON.stringify(dto.ReadonlyMap.parseJson(text).error);
if (refused('["a","LEAK","LEAK"]') !== '[{"message":"not an object","path":[]}]') {
  throw new Error("the values of an array are no fields given twice");
}
if (refused('{"note":"a","note":"a","note":"a"}') !== '[{"message":"given twice","path":["note"]}]') {
  throw new Error("a field given twice is one issue");
}
const many = Object.fromEntries(Array.from({ length: 1000 }, (_, i) => [`k${i}`, 1]));
if (dto.ReadonlyMap.parse(many).error?.length !== 10) {
  throw new Error("a request does not decide how long its refusal is");
}
const closest = (text: string): string => (response.parseJson(text).error ?? []).map((i) => [...i.path, i.message].join(": ")).join("; ");
for (const [text, says] of [
  ['{"order_id":1,"customer_id":2,"status":"late"}', "not one of AcceptedResponse, OrderResponse; closest to OrderResponse; status: not one of its values"],
  ['{"order_id":"1"}', "not one of AcceptedResponse, OrderResponse; closest to AcceptedResponse; order_id: not"],
  ['{"order_id":1,"customer_id":2,"status":"paid","note":1,"x":[2]}', "not one of AcceptedResponse, OrderResponse; closest to OrderResponse; note: not a field; x: not a field"],
  ["[1]", "not an object"],
] as const) {
  if (!closest(text).startsWith(says)) {
    throw new Error(`${text} is refused by the closest DTO: ${closest(text)}`);
  }
}
const long = "😀".repeat(1_000_000);
const cut = `${"😀".repeat(100)}…`;
if (refused(`{"${long}":1}`) !== `[{"message":"not a field","path":["${cut}"]}]`) {
  throw new Error("a request does not decide how long a name in its refusal is");
}
if (refused(`{"${long}":1,"${long}":1}`) !== `[{"message":"given twice","path":["${cut}"]}]`) {
  throw new Error("a long name given twice is cut");
}
if (refused(`{"${"k".repeat(100)}":1}`) !== `[{"message":"not a field","path":["${"k".repeat(100)}"]}]`) {
  throw new Error("a name of 100 characters is whole");
}
if (refused('{"a\\u0062":1,"ab":2}') !== '[{"message":"given twice","path":["ab"]}]' || refused('{"a\\"":1,"a\\"":2}') !== '[{"message":"given twice","path":["a\\""]}]') {
  throw new Error("two spellings of a name are one field");
}
const deep = `${'{"a":'.repeat(3000)}{"b":1,"b":1}${"}".repeat(3000)}`;
if (dto.ReadonlyMap.parseJson(deep).error?.[0]?.path.length !== 20) {
  throw new Error("a request does not decide how long the path in its refusal is");
}
if (dto.ReadonlyMap.parseJson('{"__proto__":{"note":"a"}}').ok) {
  throw new Error("__proto__ is a field like others");
}
// As a body that a framework gives as an `any`.
const bytes: any = Buffer.from('{"note":"a","note":"b"}');
if (dto.ReadonlyMap.parseJson(bytes).ok) {
  throw new Error("the fields of a Buffer cannot be told to be given once");
}
const inherited: unknown = Object.create({ note: "a" });
if (dto.ReadonlyMap.parse(inherited).value?.note !== null) {
  throw new Error("an inherited field is not of the value");
}
if (request !== dto.CreateOrderRequest || path !== "/tenants/{tenant-id}/orders/{id}") {
  throw new Error("the contract names its request");
}
const { CreateOrder, CancelOrder, OpenOrders, Dto, Typed } = { CreateOrder: 1, CancelOrder: 2, OpenOrders: 3, Dto: 4, Typed: 5 };
const served = dto.apiRoutes({ CreateOrder, CancelOrder, OpenOrders, Dto, Typed }).map(({ api, handler }) => `${api.method} ${api.path} ${handler}`);
if (served.join() !== "GET /dto 4,DELETE /strings.json/open 3,DELETE /strings.json/{id} 2,POST /tenants/{tenant-id}/orders/{id} 1,GET /{code}/{status}/{day}/{tier}/{amount}/{size}/{type} 5") {
  throw new Error(served.join());
}
// @ts-expect-error: no handler serves Dto
dto.apiRoutes({ CreateOrder, CancelOrder, OpenOrders, Typed });
const rejected = { kind: "Rejected", condition: "HasTotal", label: "An order of no debt", site: null } as const;
const lost: domain.PayOrderError | domain.ReopenOrderError = { kind: "StoreFailed", usecase: "PayOrder", cause: new Error("LEAK") };
for (const [failure, says] of [
  [{ kind: "NotEnabled", usecase: "PayOrder" }, "409 NotEnabled not possible in the current state"],
  [{ kind: "NotEnabled", usecase: "PayOrder", conditions: [rejected, rejected] }, "409 NotEnabled An order of no debt; An order of no debt"],
  [{ kind: "NotFound", usecase: "PayOrder", entity: "Order", id: "LEAK" }, "404 NotFound no Order has this id"],
  [rejected, "422 HasTotal An order of no debt"],
  [{ kind: "InvalidArgument", message: "LEAK" }, "400 InvalidArgument the arguments do not fit together"],
  [lost, "500 StoreFailed "],
] as const satisfies readonly (readonly [dto.ApiFailure, string])[]) {
  const { status, code, detail } = dto.apiRefusal(failure);
  if (`${status} ${code} ${detail}` !== says) {
    throw new Error(`${failure.kind} is answered ${status} ${code} ${detail}`);
  }
}
console.log("contract holds");
