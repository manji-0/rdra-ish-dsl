#!/usr/bin/env python3
"""Replay the prover's z3 sessions with cvc5 and fail on any sat/unsat disagreement.

Usage: python3 -I scripts/smt-replay.py [--cvc5 BIN] [--rlimit-per N] [--min-agreed N]
                                        [--jobs N] [--chunk N] [--plant-flip] DUMP...

Each DUMP is a directory of transcripts (or one transcript) that `verify` writes under
RDRA_ISH_SMT_DUMP=DIR (`prove/solver.rs::SMT_DUMP_ENV`): one file per z3 session, each batch
of commands as sent, then every line z3 printed for it after `;; > `, then `;; end <n>`, `n`
the number of the marker the prover read for the batch (`;; end` alone for a batch that
failed before its marker). The script first checks the pairing (`pairing`): the numbers run
0, 1, 2, ... in each session, and a batch that failed is the session's last. It then sends each
session's commands, in order, to cvc5 and compares cvc5's answer to every `check-sat` with
z3's, the one line its batch printed:

- z3 and cvc5 both answer `sat` or both `unsat`: agreed.
- One answers `unknown` (z3's rlimit, cvc5's --rlimit-per, or a quantifier either gives up
  on): counted, not a disagreement.
- One answers `sat` and the other `unsat`: a disagreement, named by file, line and query
  number. The run fails.

A `check-sat-assuming` is asked of cvc5 as a `check-sat` with the assumed literals asserted for
that query alone: those of z3's unsat core when z3 answered `unsat` and printed one, since the
prover takes the core for `unsat` by itself (`prove/consecution.rs::Unbroken`), and all of them
otherwise. A core that leaves out a literal it needs is so a disagreement.

It also fails when the pairing check fails, when cvc5 prints an error or no answer for a
query, when the dump holds an option it does not know how to translate, when it finds no
query, and when fewer than --min-agreed queries agree (so an empty or unreadable dump cannot
pass).

Translation: z3's `:smt.mbqi` and `:rlimit` options are left out (cvc5's own limit is
--rlimit-per, counted in its resource units, so its `unknown`s do not depend on load), as
are `:produce-unsat-cores`, `get-unsat-core` and `get-value` (models are not compared), and `(set-logic ALL)` opens the session and
follows every `(reset)`: the queries quantify over uninterpreted sorts with Int-valued
functions (UFLIA with quantifiers). cvc5 runs with --finite-model-find, which answers the
`sat` queries default cvc5 leaves `unknown`. Any other `set-option` is an error. A batch z3
answered with an error ends that session's replay there: the proof that sent it failed, and
no answer after it decided anything. A last batch with no `;; end` (a process killed
mid-batch) is left out.

A session is cut into pieces of --chunk queries that run in parallel: each piece opens with
the assertion stack as it stands at its first query (`chunks`).

--plant-flip flips z3's answer to the first query both solvers decided, and the run must
then fail on it: the planted disagreement that shows the comparison catches one.
--self-check also plants a mispairing in the first session that holds a check (its answer
moved to the next batch, as a reader one batch behind would take it) and fails unless the
pairing check names it.
"""

import argparse
import concurrent.futures
import os
import re
import subprocess
import sys
import tempfile

DROPPED_OPTION = re.compile(
    r"^\(set-option :(smt\.mbqi (true|false)|produce-unsat-cores (true|false)|rlimit \d+)\)$"
)
CHECK = re.compile(r"^\(check-sat(-assuming \((?P<under>[^()]*)\))?\)$")
CORE = "(get-unsat-core)"
DECIDED = ("sat", "unsat")
# cvc5's resource units per query.
RLIMIT_PER = 200000


END = re.compile(r"^;; end( (\d+))?$")


def batches(path):
    """The complete batches of a transcript: (first line number, commands, outputs, the
    number of the marker read for the batch or None)."""
    out = []
    commands, outputs, start = [], [], None
    with open(path, encoding="utf-8") as f:
        for n, line in enumerate(f, 1):
            line = line.rstrip("\n")
            if start is None:
                start = n
            end = END.match(line)
            if end:
                read = int(end.group(2)) if end.group(2) is not None else None
                out.append((start, commands, outputs, read))
                commands, outputs, start = [], [], None
            elif line.startswith(";; > "):
                outputs.append(line[len(";; > "):])
            else:
                commands.append((n, line))
    return out


def pairing(path, bs):
    """None when every batch of a session was read up to its own marker, else where not:
    batch k ends at marker k, and only the last batch may have none (it failed)."""
    for k, (start, commands, outputs, read) in enumerate(bs):
        if read is None:
            if k != len(bs) - 1:
                return f"{path}:{start}: batch {k} failed, and the session went on"
        elif read != k:
            return f"{path}:{start}: batch {k} was read up to the marker of batch {read}"
    return None


def answers_one_check(outputs):
    """Whether a check-sat batch printed one line, an answer, which is what the prover takes."""
    return len(outputs) == 1 and outputs[0].strip() in DECIDED + ("unknown", "timeout")


def assumed(under, answer, after):
    """The literals a `check-sat-assuming` is asked under: its own, or z3's unsat core when z3
    answered `unsat` and the batch after it printed one. None for a core that is not one list
    of assumed literals, which the prover refuses."""
    if answer != "unsat" or after is None or [c for _, c in after[1]] != [CORE]:
        return under
    text = " ".join(after[2]).strip()
    core = text[1:-1].split() if text.startswith("(") and text.endswith(")") else None
    return core if core is not None and set(core) <= set(under) else None


def mispair(bs):
    """`bs` with the answer of its first check taken for the batch after it, up to the check's
    own marker, as a reader one batch behind takes it; None when no check has a batch after
    it. The planted mispairing of --self-check."""
    for k, (start, commands, outputs, read) in enumerate(bs[:-1]):
        if any(CHECK.match(c) for _, c in commands) and answers_one_check(outputs):
            s2, c2, _, _ = bs[k + 1]
            planted = list(bs)
            planted[k + 1] = (s2, c2, outputs, read)
            return planted
    return None


class Session:
    """One transcript, translated for cvc5, with z3's answer to every query."""

    def __init__(self, path):
        self.path = path
        self.script = ["(set-logic ALL)"]
        self.queries = []  # (line, z3 answer)
        self.error = None
        self.ended = None  # where z3 answered with an error, if it did
        self.planted = None  # the batches with a mispairing planted, for --self-check
        bs = batches(path)
        self.error = pairing(path, bs)
        if self.error:
            return
        self.planted = mispair(bs)
        for k, (start, commands, outputs, read) in enumerate(bs):
            checks = [n for n, c in commands if CHECK.match(c)]
            # An error the session recorded (`z3: (error ..)`, `z3 i/o: ..`, `z3 exited ..`),
            # or a check-sat batch whose output the prover refuses (no line, two, or no
            # answer): the proof failed here.
            if read is None or (checks and not answers_one_check(outputs)):
                self.ended = f"{path}:{start}"
                break
            if len(checks) > 1:
                self.error = f"{path}:{start}: a batch with {len(checks)} check-sats"
                return
            for n, c in commands:
                if not c.strip():
                    continue
                if DROPPED_OPTION.match(c) or c.startswith("(get-value ") or c == CORE:
                    continue
                if c.startswith("(set-option") or c.startswith("(set-logic"):
                    self.error = f"{path}:{n}: no translation for {c}"
                    return
                check = CHECK.match(c)
                if not check:
                    self.script.append(c)
                    if c == "(reset)":
                        self.script.append("(set-logic ALL)")
                    continue
                answer = outputs[0].strip()
                under = (check.group("under") or "").split()
                if under:
                    after = bs[k + 1] if k + 1 < len(bs) else None
                    under = assumed(under, answer, after)
                    if under is None:
                        self.error = f"{path}:{n}: an unsat core that names no assumed literal"
                        return
                    self.script += ["(push)"] + [f"(assert {lit})" for lit in under]
                self.script += ["(check-sat)", f'(echo "q{len(self.queries)}")']
                if check.group("under"):
                    self.script.append("(pop)")
                self.queries.append((n, answer))


def chunks(session, size):
    """The session cut into scripts of about `size` queries each, so they replay in parallel.

    Each piece after the first opens with the assertion stack as it stands where the piece
    starts: the commands of every open scope, in order, a `(push)` between scopes. Scopes
    closed before the cut are left out, as a `(pop)` removes them, so the solver sees the same
    stack at each query as one process replaying the whole session would.
    Returns (first query, number of queries, script) for each piece.
    """
    out = []
    frames = [[]]
    piece, first, count = ["(set-logic ALL)"], 0, 0
    for c in session.script[1:]:
        piece.append(c)
        if c == "(push)":
            frames.append([])
        elif c == "(pop)":
            frames.pop()
        elif c == "(reset)":
            frames = [[]]
        elif c.startswith('(echo "q'):
            count += 1
            if count == size:
                out.append((first, count, piece))
                first += count
                count = 0
                piece = ["(set-logic ALL)"] + frames[0]
                for f in frames[1:]:
                    piece += ["(push)"] + f
        elif c not in ("(check-sat)", "(set-logic ALL)"):
            frames[-1].append(c)
    if count:
        out.append((first, count, piece))
    return out


def run_cvc5(cvc5, rlimit, label, first, count, script):
    """cvc5's answers to queries first .. first + count of a session, or an error."""
    with tempfile.NamedTemporaryFile("w", suffix=".smt2", delete=False) as f:
        f.write("\n".join(script) + "\n")
        name = f.name
    try:
        args = [cvc5, "--lang=smt2", "--incremental", "--finite-model-find"]
        if rlimit:
            args.append(f"--rlimit-per={rlimit}")
        p = subprocess.run(args + [name], capture_output=True, text=True)
    finally:
        os.unlink(name)
    answers, pending = [], None
    for line in p.stdout.splitlines():
        line = line.strip()
        m = re.fullmatch(r'"?q(\d+)"?', line)
        if m:
            if pending is None or int(m.group(1)) != first + len(answers):
                return None, f"{label}: cvc5 printed no answer for query {m.group(1)}"
            answers.append(pending)
            pending = None
        elif line in DECIDED + ("unknown",):
            pending = line
        elif line:
            return None, f"{label}: cvc5: {line}"
    if len(answers) != count:
        err = p.stderr.strip().splitlines()[-1:]
        return None, (
            f"{label}: cvc5 answered {len(answers)} of queries {first} to {first + count - 1}"
            f" (exit {p.returncode}{': ' + err[0] if err else ''})"
        )
    return answers, None


def files(paths):
    out = []
    for p in paths:
        if os.path.isdir(p):
            out += sorted(os.path.join(p, f) for f in os.listdir(p) if f.endswith(".smt2"))
        else:
            out.append(p)
    return out


def compare(sessions, cvc5_answers, flip=None):
    """Counts and disagreements of z3's answers against cvc5's. `flip`, a (path, query) key,
    turns z3's answer to that query over first: the planted disagreement."""
    counts = {"queries": 0, "agreed": 0, "sat": 0, "unsat": 0, "z3 unknown": 0,
              "cvc5 unknown": 0, "disagreed": 0}
    disagreements = []
    for s in sessions:
        for i, (line, z3) in enumerate(s.queries):
            cvc5 = cvc5_answers.get((s.path, i))
            if cvc5 is None:
                continue  # its piece failed, which is an error of its own
            if (s.path, i) == flip:
                z3 = {"sat": "unsat", "unsat": "sat"}[z3]
            counts["queries"] += 1
            if z3 not in DECIDED:
                counts["z3 unknown"] += 1
            if cvc5 not in DECIDED:
                counts["cvc5 unknown"] += 1
            if z3 in DECIDED and cvc5 in DECIDED:
                if z3 == cvc5:
                    counts["agreed"] += 1
                    counts[z3] += 1
                else:
                    counts["disagreed"] += 1
                    disagreements.append(f"{s.path}:{line}: query {i}: z3 {z3}, cvc5 {cvc5}")
    return counts, disagreements


def first_agreed(sessions, cvc5_answers):
    for s in sessions:
        for i, (line, z3) in enumerate(s.queries):
            if z3 in DECIDED and cvc5_answers.get((s.path, i)) == z3:
                return (s.path, i), line
    return None, None


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("dumps", nargs="+")
    ap.add_argument("--cvc5", default="cvc5")
    ap.add_argument("--rlimit-per", type=int, default=RLIMIT_PER)
    ap.add_argument("--min-agreed", type=int, default=1)
    ap.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
    ap.add_argument("--chunk", type=int, default=50, help="queries per cvc5 process")
    ap.add_argument("--plant-flip", action="store_true")
    ap.add_argument("--self-check", action="store_true")
    a = ap.parse_args()

    version = subprocess.run([a.cvc5, "--version"], capture_output=True, text=True)
    version = (version.stdout.splitlines() or ["cvc5 (no version)"])[0]
    paths = files(a.dumps)
    sessions = [Session(p) for p in paths]
    errors = [s.error for s in sessions if s.error]
    failed = False
    if a.self_check:
        planted = next((s for s in sessions if not s.error and s.planted), None)
        caught = planted and pairing(planted.path, planted.planted)
        if not caught:
            print("smt-replay: self-check: no planted mispairing was caught"
                  + ("" if planted else " (no session holds a check with a batch after it)"))
            failed = True
        else:
            print(f"smt-replay: self-check: a check's answer moved to the next batch is caught: {caught}")
    sessions = [s for s in sessions if not s.error]
    jobs = [(s, piece) for s in sessions for piece in chunks(s, a.chunk)]
    with concurrent.futures.ThreadPoolExecutor(a.jobs) as pool:
        replies = list(pool.map(lambda j: run_cvc5(a.cvc5, a.rlimit_per, j[0].path, *j[1]), jobs))
    cvc5_answers = {}
    for (s, (first, _, _)), (answers, err) in zip(jobs, replies):
        if err:
            errors.append(err)
        else:
            for i, ans in enumerate(answers):
                cvc5_answers[(s.path, first + i)] = ans

    key, line = first_agreed(sessions, cvc5_answers)
    if (a.plant_flip or a.self_check) and key is None:
        print("smt-replay: no query both solvers decided, so none to flip")
        failed = True
    if a.self_check and key is not None:
        _, planted = compare(sessions, cvc5_answers, flip=key)
        named = [d for d in planted if d.startswith(f"{key[0]}:{line}: query {key[1]}:")]
        if not named:
            print(f"smt-replay: self-check: z3's answer to {key[0]}:{line} flipped, and no disagreement named it")
            failed = True
        else:
            print(f"smt-replay: self-check: z3's answer to {key[0]}:{line} flipped is caught: {named[0]}")
    flip = key if a.plant_flip else None
    if flip:
        print(f"smt-replay: planted: z3's answer to {key[0]}:{line} (query {key[1]}) flipped")
    c, disagreements = compare(sessions, cvc5_answers, flip=flip)
    for d in disagreements:
        print(f"smt-replay: DISAGREEMENT {d}")
    for e in errors:
        print(f"smt-replay: error: {e}")
    ended = sum(1 for s in sessions if s.ended)
    print(
        f"smt-replay: {version}, --rlimit-per={a.rlimit_per}: {len(paths)} sessions "
        f"({ended} ended by a z3 error), {len(jobs)} cvc5 runs: {c['queries']} queries, "
        f"{c['agreed']} agreed ({c['unsat']} unsat, {c['sat']} sat), "
        f"{c['z3 unknown']} unknown to z3, {c['cvc5 unknown']} unknown to cvc5, "
        f"{c['disagreed']} disagreed"
    )
    failed |= bool(disagreements or errors)
    if c["queries"] == 0:
        print("smt-replay: no query in the dump")
        failed = True
    if c["agreed"] < a.min_agreed:
        print(f"smt-replay: {c['agreed']} agreed, fewer than --min-agreed {a.min_agreed}")
        failed = True
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
