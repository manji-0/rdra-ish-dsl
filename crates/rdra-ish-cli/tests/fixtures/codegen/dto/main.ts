// Reads each line of the file as a CreateOrderRequest: `ok <its JSON>` or `refused <why>`, then
// what printing the parsed value shows.
import { readFileSync } from "node:fs";
import { inspect } from "node:util";
import * as dto from "./api/dto.ts";

const lines = readFileSync(process.argv[2] ?? "", "utf8").split("\n").filter((l) => l !== "");
for (const line of lines) {
  let json: unknown;
  try {
    json = JSON.parse(line);
  } catch {
    console.log("refused not JSON");
    continue;
  }
  const parsed = dto.CreateOrderRequest.parse(json);
  const standard = dto.CreateOrderRequest["~standard"].validate(json);
  if (parsed.ok !== (standard.issues === undefined)) {
    throw new Error("parse and the Standard Schema differ");
  }
  if (parsed.ok) {
    console.log(`ok ${JSON.stringify(dto.CreateOrderRequest.encode(parsed.value))}`);
    console.log(`shown ${inspect(parsed.value, { breakLength: Infinity })}`);
  } else {
    console.log(`refused ${parsed.error.map((i) => `${i.path.join(".")}: ${i.message}`).join("; ")}`);
  }
}

const { response, params, request, path } = dto.CreateOrderContract;
const paid = response.parse({ order_id: 1, customer_id: 2, status: "paid" });
const accepted = response.parse({ order_id: 1 });
const none = response.parse({ order_id: "1" });
const at = params.parse({ "tenant-id": "t", id: "7" });
const names = dto.Names.parse({ string: "a", object: "b", value: "c", text: "abc", self_: true, match: true, func: true, camelCase: 1 });
if (!paid.ok || !("status" in paid.value) || !accepted.ok || none.ok || !at.ok || at.value["tenant-id"] !== "t" || !names.ok) {
  throw new Error("the contract reads its DTOs");
}
if (request !== dto.CreateOrderRequest || path !== "/tenants/{tenant-id}/orders/{id}") {
  throw new Error("the contract names its request");
}
console.log("contract holds");
