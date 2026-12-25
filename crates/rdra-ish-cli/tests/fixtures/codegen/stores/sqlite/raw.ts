import { DatabaseSync } from "node:sqlite";

export const exec = async (url: string, statements: readonly string[]): Promise<void> => {
  const db = new DatabaseSync(url);
  for (const sql of statements) {
    db.exec(sql);
  }
  db.close();
};
