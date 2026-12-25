// What the generated db.ts uses of Node's own types, which a test without the network lacks.
declare module "node:sqlite" {
  export class DatabaseSync {
    constructor(path: string);
    readonly isTransaction: boolean;
    exec(sql: string): void;
    prepare(sql: string): { all(...params: readonly (string | null)[]): Record<string, null | number | bigint | string | Uint8Array>[] };
  }
}
