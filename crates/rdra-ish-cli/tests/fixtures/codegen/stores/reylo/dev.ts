// Makes the development database: the exported schema and the stores' own tables.
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { exec } from "./raw.ts";

const own = "src/ts/svc/sql/schema";
const [, , url = "", before = ""] = process.argv;
await exec(url, [
  before,
  readFileSync("schema.sql", "utf8"),
  // Not every model needs tables of the stores' own.
  ...(existsSync(own) ? readdirSync(own) : []).map((file) => readFileSync(`${own}/${file}`, "utf8")),
]);
process.exit(0);
