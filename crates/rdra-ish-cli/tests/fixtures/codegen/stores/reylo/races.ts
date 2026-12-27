// Pairs of calls on PostgreSQL, the second begun while the first holds its transaction open: each
// line says what the two returned, the second before the first where it ended while the first held
// its transaction, so it did not wait.
import { readFileSync } from "node:fs";
import { type BookingId, type RoomId, executeBook, executeShut } from "./domain.ts";
import { exec } from "./raw.ts";
import { openDb } from "./svc/db.ts";
import { storeTables } from "./svc/stores.ts";

const [, , url = "", before = ""] = process.argv;
await exec(url, [
  before,
  readFileSync("schema.sql", "utf8"),
  ...storeTables,
  `INSERT INTO "Room" ("id", "open") VALUES (1, true), (2, true)`,
]);
const db = openDb(url);

type Answer = Readonly<{ ok: true }> | Readonly<{ ok: false; error: unknown }>;
const kind = (r: Answer): string => {
  if (r.ok) {
    return "ok";
  }
  return typeof r.error === "object" && r.error !== null && "kind" in r.error ? String(r.error.kind) : String(r.error);
};

/**
 * Runs `first`, which calls its argument once it has loaded its rows, and then `second` beside it.
 * The first goes on when the second has ended, or waits for a lock.
 */
const race = async (first: (loaded: () => Promise<void>) => Promise<string>, second: () => Promise<string>): Promise<void> => {
  let ended = Promise.resolve("");
  let overtaken = false;
  const said = await first(async () => {
    ended = second();
    const waits = new Promise<boolean>((go) => setTimeout(go, 500, false));
    overtaken = await Promise.race([ended.then(() => true), waits]);
  });
  const lines = [`first ${said}`, `second ${await ended}`];
  console.log((overtaken ? lines.reverse() : lines).join(", "));
};

const book = async (room: number, loaded: () => Promise<void>): Promise<string> =>
  kind(
    await executeBook(db, { parentRoom: room as RoomId }, async () => {
      await loaded();
      return { ok: true, value: {} };
    }),
  );

// The second changes a row the first only reads.
await race((loaded) => book(1, loaded), async () => kind(await executeShut(db, { room: 1 as RoomId })));
// The second adds a row the first found absent.
await race((loaded) => book(2, loaded), () => book(2, async () => undefined));
// The second takes the id of a row the first deletes.
const id = 1 as BookingId;
await race(
  async (loaded) =>
    kind(
      await db.transaction(async (stores) => {
        const deleted = await stores.booking.delete(id, "held");
        await loaded();
        return deleted;
      }),
    ),
  async () => {
    const inserted = await db.transaction((stores) => stores.booking.insert({ id, room_id: 2 as RoomId, status: "held" }));
    return `${kind(inserted)} inserted ${inserted.ok && inserted.value}`;
  },
);
process.exit(0);
