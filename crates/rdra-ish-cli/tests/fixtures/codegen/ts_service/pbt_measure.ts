// The measurement of docs/design/pbt-conformance.md: copy beside the output of
// `codegen conformance.rdra --lang ts --conformance traces.txt -o domain.ts --pbt pbt.ts`, with
// order_service.ts, pbt_faults.ts and fast-check in node_modules, then `node pbt_measure.ts`.
// For each planted fault: does the exhaustive traces file catch it (and at which trace length),
// and over SEEDS fast-check seeds of RUNS cases each (traces skipped), how often does the
// property find it, after how many cases, and how long is the shrunk counterexample.
import { readFileSync } from "node:fs";
import * as d from "./domain.ts";
import { pbt } from "./pbt.ts";
import { FaultyService } from "./pbt_faults.ts";

const lines = readFileSync("traces.txt", "utf8").split("\n");
const text = lines.join("\n");
const SEEDS = Number(process.env["SEEDS"] ?? "50");
const RUNS = Number(process.env["RUNS"] ?? "300");

const faults: [string, string][] = [
  ["", ""],
  ["skip-core", ""], ["drop-row", ""], ["accept-disabled", ""], ["unconditional", ""],
  ["missing-not-enabled", ""], ["store-fails", ""], ["constant-observe", ""],
  ["ignore-id", ""], ["", "cancel-by-customer"], ["", "one-order-per-customer"], ["", "idempotency-by-time"], ["", "long-history"], ["", "ascii-note"], ["", "lost-update"],
];

function traceLength(error: string): number | null {
  const m = /^traces line (\d+):/.exec(error);
  if (m === null) return null;
  let n = 0;
  for (let i = Number(m[1]) - 1; i >= 0; i--) {
    const l = lines[i] ?? "";
    if (l.startsWith("T ")) break;
    if (/^[CXI] /.test(l)) n++;
  }
  return n;
}

const pct = (xs: number[], p: number): number | null => {
  if (xs.length === 0) return null;
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.floor(s.length * p))] ?? null;
};

for (const [fault, pbtFault] of faults) {
  process.env["FAULT"] = fault;
  process.env["PBT_FAULT"] = pbtFault;
  const t0 = performance.now();
  const tr = await d.conform(() => new FaultyService() as never, text);
  const traceMs = performance.now() - t0;
  const found: number[] = [];
  const steps: number[] = [];
  const ms: number[] = [];
  for (let s = 1; s <= SEEDS; s++) {
    const t1 = performance.now();
    const r = await pbt(() => new FaultyService() as never, lines, { numRuns: RUNS, seed: s, skipTraces: true });
    ms.push(performance.now() - t1);
    if (r.failure !== null) {
      found.push(r.runs);
      steps.push((r.counterexample ?? "").split("\n").filter((l) => /^[CXI] /.test(l)).length);
    }
  }
  console.log(JSON.stringify({
    fault: fault || pbtFault || "(none)",
    traces: tr.ok ? "pass" : `fail@${traceLength(tr.error)}`,
    traceMs: Math.round(traceMs * 10) / 10,
    found: `${found.length}/${SEEDS}`,
    casesToFind: { p50: pct(found, 0.5), p90: pct(found, 0.9), max: pct(found, 1) },
    shrunk: { p50: pct(steps, 0.5), max: pct(steps, 1) },
    msPerSeed: Math.round((pct(ms, 0.5) ?? 0) * 10) / 10,
  }));
}
