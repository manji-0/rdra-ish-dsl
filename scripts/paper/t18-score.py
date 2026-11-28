#!/usr/bin/env python3
"""Score the models of the T18 agent study (#594; docs/paper/extensions.md).

Usage: scripts/paper/t18-score.py BIN HIDDEN.rdra DIR...

Each DIR holds an agent's `model.rdra`. The script runs `verify` on the model as written and on the
model with HIDDEN appended, and prints one tab-separated row per DIR: the run name, the result of
the model as written, the result with the hidden checks, the hidden checks that fail, the deadlocks,
and the use cases that never run. A model passes when the hidden run's result is `ok`. Standard
library only.
"""

import os
import re
import subprocess
import sys
import tempfile


def verify(binary, text):
    with tempfile.NamedTemporaryFile("w", suffix=".rdra", delete=False) as f:
        f.write(text)
        path = f.name
    try:
        p = subprocess.run([binary, "verify", path], capture_output=True, text=True, timeout=900)
        return p.stdout + p.stderr
    finally:
        os.unlink(path)


def field(out, pattern):
    m = re.search(pattern, out, re.M)
    return m.group(1) if m else "?"


def main(argv):
    binary, hidden, dirs = argv[0], open(argv[1]).read(), argv[2:]
    print("run\town_result\thidden_result\tfailing\tdeadlocks\tnever_run")
    for d in dirs:
        path = os.path.join(d, "model.rdra")
        if not os.path.exists(path):
            print(f"{os.path.basename(d)}\tmissing\t-\t-\t-\t-")
            continue
        model = open(path).read()
        own = verify(binary, model)
        scored = verify(binary, model + "\n" + hidden)
        failing = sorted(set(re.findall(r"^error\[([^\]]+)\]", scored, re.M)))
        print("\t".join([
            os.path.basename(d.rstrip("/")),
            field(own, r"^result: (\S+)"),
            field(scored, r"^result: (\S+)"),
            ",".join(failing) or "-",
            field(scored, r"(\d+) deadlocks?"),
            field(scored, r"(\d+) use cases? that never run"),
        ]))


if __name__ == "__main__":
    main(sys.argv[1:])
