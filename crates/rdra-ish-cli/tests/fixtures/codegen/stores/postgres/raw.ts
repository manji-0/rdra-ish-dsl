import { Client } from "pg";

export const exec = async (url: string, statements: readonly string[]): Promise<void> => {
  const client = new Client({ connectionString: url });
  await client.connect();
  for (const sql of statements) {
    await client.query(sql);
  }
  await client.end();
};
