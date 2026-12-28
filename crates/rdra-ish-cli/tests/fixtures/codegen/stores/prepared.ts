// The database of a program over the exported schema.
import { readFileSync } from "node:fs";
import type { Db } from "./domain.ts";
import { exec } from "./raw.ts";
import { type DbError, openDb } from "./svc/db.ts";
import { storeTables } from "./svc/stores.ts";

export const prepared = async (): Promise<Db<DbError>> => {
  const [, , url = "", before = ""] = process.argv;
  await exec(url, [before, readFileSync("schema.sql", "utf8"), ...storeTables]);
  return openDb(url);
};
