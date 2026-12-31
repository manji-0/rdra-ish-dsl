#!/usr/bin/env python3
"""Prove one shard of rdra-ish-core's Kani harnesses.

    kani-shard.py K/N          prove shard K of N (1 <= K <= N)
    kani-shard.py --here N     prove them all on this machine, N shards side by side, each in a
                               target directory of its own (`scripts/kani-before-push.sh`)
    kani-shard.py --plan N     print what each of the N shards holds, and prove nothing

The harnesses are the ones `cargo kani list` names, so a new harness joins a shard without an
edit here. Every shard computes the same split of that list: longest first, each to the shard
with the least time so far. SECONDS only balances it: a harness it does not name counts as
DEFAULT_SECONDS. The run fails unless Kani says it verified exactly the shard's harnesses.

It also fails unless each harness reaches its last statement, `kani::cover!(true, "harness end")`.
A harness whose assumptions contradict each other proves nothing, yet Kani calls it verified: every
assertion after them is unreachable, and an unsatisfied cover is no failure to Kani.
"""

import json
import os
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

PACKAGE = "rdra-ish-core"
# `cone/reads.rs` stubs `compare`; Kani compiles a stub only under this flag.
FEATURES = ["-Z", "stubbing"]
DEFAULT_SECONDS = 60
# The description of the cover that ends every harness.
END = "harness end"

# Seconds on the runner (run 51252312499, 2026-12-23), of the harnesses over 10 s.
SECONDS = {
    "an_atom_reads_what_is_named": 90,
    "a_quantifier_reads_what_is_named": 90,
    "a_connective_reads_what_is_named": 70,
    "a_cell_across_a_word_reads_back": 184,
    "pack_then_unpack_is_the_state": 137,
    "one_of_admits_what_the_step_forks_on": 125,
    "a_push_takes_the_bytes_bytes_with_said_and_reads_back": 58,
    "a_cell_mask_meets_the_changed_bits_exactly_when_the_cell_changed": 51,
    "a_patch_is_the_pack": 51,
    "every_filed_index_is_found_through_growth": 38,
    "rows_take_what_bytes_with_said_and_never_move": 27,
    "a_node_fold_holds_where_its_row_is_present_and_its_body_holds": 21,
    "a_probe_finds_an_index_past_a_full_group": 17,
    "store_bytes_only_grows": 12,
    "compare_negates_and_mirrors": 5,
    "store_bytes_never_overflows": 3,
    "edge_bytes_are_at_most_the_model_before": 2,
    "state_bytes_are_at_most_the_model_before": 1,
    "a_variant_reads_back_and_never_wraps": 1,
    "a_number_reads_back_and_never_wraps": 1,
    "a_number_past_the_range_reads_back": 1,
    "growth_keeps_room_for_one_more": 1,
    "segments_hold_every_row_and_no_more_than_a_doubling_vec": 1,
    "locate_numbers_rows_in_order": 1,
    "lanes_are_exactly_the_equal_bytes": 1,
    "numbers_compare_as_i64_and_null_is_never_ordered": 1,
    "an_owner_value_names_its_slot": 1,
    "a_block_rounds_up_to_16": 1,
}


def seconds(harness: str) -> int:
    return SECONDS.get(harness.rsplit("::", 1)[-1], DEFAULT_SECONDS)


def harnesses() -> list[str]:
    """Every harness of the package, as `cargo kani list` names it."""
    crate = Path(__file__).resolve().parent.parent / "crates" / PACKAGE
    # `cargo kani list` takes no output path: it writes into the directory it runs in.
    out = crate / "kani-list.json"
    try:
        subprocess.run(
            ["cargo", "kani", "list", *FEATURES, "--format", "json"],
            cwd=crate,
            check=True,
            stdout=sys.stderr,
        )
        listed = json.loads(out.read_text())
    finally:
        out.unlink(missing_ok=True)
    found = [
        name
        for kind in ("standard-harnesses", "contract-harnesses")
        for names in listed[kind].values()
        for name in names
    ]
    total = sum(listed["totals"][kind] for kind in ("standard-harnesses", "contract-harnesses"))
    if not found or len(set(found)) != len(found) or len(found) != total:
        sys.exit(f"kani-shard: read {len(found)} harnesses, but Kani lists {total}")
    return found


def split(found: list[str], shards: int) -> list[list[str]]:
    plan: list[list[str]] = [[] for _ in range(shards)]
    for harness in sorted(found, key=lambda h: (-seconds(h), h)):
        min(plan, key=lambda shard: sum(map(seconds, shard))).append(harness)
    return plan


class Ends:
    """The harnesses whose closing cover Kani satisfied, read from its output a line at a time."""

    def __init__(self) -> None:
        self.reached: set[str] = set()
        self.harness = ""
        self.status = ""

    def read(self, line: str) -> None:
        if m := re.match(r"Checking harness (\S+?)\.\.\.", line):
            self.harness, self.status = m[1], ""
        elif m := re.match(r"\s*- Status: (\w+)", line):
            self.status = m[1]
        elif re.match(rf'\s*- Description: "{END}"\s*$', line) and self.status == "SATISFIED":
            self.reached.add(self.harness)


def main() -> int:
    args = sys.argv[1:]
    if len(args) == 2 and args[0] == "--plan" and args[1].isdigit() and int(args[1]):
        for k, shard in enumerate(split(harnesses(), int(args[1])), 1):
            print(f"shard {k}: {sum(map(seconds, shard))} s")
            for harness in shard:
                print(f"  {seconds(harness):4} {harness}")
        return 0
    if len(args) == 2 and args[0] == "--here" and args[1].isdigit() and int(args[1]):
        plan = split(harnesses(), int(args[1]))
        with ThreadPoolExecutor(len(plan)) as pool:
            ends = pool.map(prove, plan, [f"target/kani-{k}" for k in range(1, len(plan) + 1)])
            return max(ends)
    part = re.fullmatch(r"(\d+)/(\d+)", args[0]) if len(args) == 1 else None
    if not part or not 1 <= int(part[1]) <= int(part[2]):
        print(__doc__.strip(), file=sys.stderr)
        return 2
    return prove(split(harnesses(), int(part[2]))[int(part[1]) - 1])


def prove(shard: list[str], target: str | None = None) -> int:
    """Proves `shard`, its build in the directory `target` when one is given."""
    if not shard:
        print("kani-shard: no harness in this shard")
        return 0
    env = {**os.environ, "CARGO_TARGET_DIR": target} if target else None
    cmd = ["cargo", "kani", *FEATURES, "-p", PACKAGE, "--exact"]
    for harness in shard:
        cmd += ["--harness", harness]
    run = subprocess.Popen(cmd, stdout=subprocess.PIPE, text=True, errors="replace", env=env)
    done = None
    ends = Ends()
    for line in run.stdout:
        print(line, end="", flush=True)
        done = re.match(r"Complete - (\d+) successfully verified harnesses, 0 failures", line) or done
        ends.read(line)
    if run.wait():
        return run.returncode
    if not done or int(done[1]) != len(shard):
        print(
            f"kani-shard: {len(shard)} harnesses in the shard, but Kani verified "
            f"{done[1] if done else 'none'}",
            file=sys.stderr,
        )
        return 1
    if unreached := [h for h in shard if h not in ends.reached]:
        for harness in unreached:
            print(
                f'kani-shard: {harness} does not reach `kani::cover!(true, "{END}")`: its '
                "assumptions contradict each other, or the cover is not its last statement",
                file=sys.stderr,
            )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
