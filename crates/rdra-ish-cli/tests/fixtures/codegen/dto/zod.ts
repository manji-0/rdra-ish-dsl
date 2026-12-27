// Reads each line of the file with a Zod schema of CreateOrderRequest written by hand from the
// model, which calls nothing of the generated code: `ok` or `refused` for each.
import { readFileSync } from "node:fs";
import { z } from "zod";

const decimal = (whole: number, fraction: number) =>
  z.string().regex(new RegExp(`^-?0*[0-9]{1,${whole}}(\\.[0-9]{1,${fraction}})?$`));
const text = (max: number) => z.string().refine((s) => [...s].length <= max);
// Seconds may be left out, which Zod takes only when told so.
const time = z.union([z.iso.datetime({ offset: true }), z.iso.datetime({ offset: true, precision: -1 })]);
const schema = z.strictObject({
  customer_id: z.int(),
  coupon: text(8).nullish(),
  note: text(5).nullish(),
  email: text(20),
  secret: decimal(3, 2).nullish(),
  pin: z.int(),
  total: decimal(6, 2),
  price: z.string().regex(/^-?[0-9]+(\.[0-9]+)?$/),
  due: z.iso.date(),
  at: time.nullish(),
  channel: z.enum(["web", "phone"]),
  type: z.enum(["a", "b_c"]).nullish(),
  ok: z.boolean(),
  gift: z.boolean().nullish(),
});
for (const line of readFileSync(process.argv[2] ?? "", "utf8").split("\n").filter((l) => l !== "")) {
  console.log(schema.safeParse(JSON.parse(line)).success ? "ok" : "refused");
}
