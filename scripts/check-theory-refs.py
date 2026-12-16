#!/usr/bin/env python3
"""Check that what docs/theory cites exists: tests, code, files, Lean names, links, claim IDs.

Usage: python3 -I scripts/check-theory-refs.py [repo root]

Every guarantee in docs/theory/ names its evidence: a test, a Rust item, a script, a Lean
theorem, a section of another document, a row of claims.md. A rename on either side leaves
the citation pointing at nothing, and a reader cannot tell. This script fails, naming
file:line, when a citation resolves to nothing. It reads text only (no cargo build) and
runs in about a second. It shares its Rust and Lean index with scripts/check-lean-refs.py,
which checks the Lean proofs' own docs and asks `#print axioms` of the theorems they list;
this script asks neither of those, and reads every line of every docs/theory/*.md.

What it checks, by the form of the text (outside code fences):

- Links and directives. Every `](target)` and `<!-- kind target -->` in docs/theory
  resolves: the file exists and its `#slug` is a heading's GitHub slug (or an
  `<a id>`/`<a name>`); `kind` is one of constrained-by, blocked-by, supersedes,
  derived-from. Links into docs/theory from the rest of the repository
  (`docs/theory/x.md#slug` anywhere in docs/, proofs/, crates/, scripts/, skills/,
  README.md) resolve the same way, so cutting a section another file points at fails.
- Rust items. A backticked `path.rs`, `path.rs::a::b`, `Type::item`, `module::item`, or
  `::item` names a file under crates/ and a definition in it. `::item` is the sibling of
  the last citation's last item in the same paragraph or table cell, and only that:
  `x.rs::A::a`, `::b` is `x.rs::A::b`; `A::a`, `::b` is `A::b`; `x.rs`, `::b` is
  `x.rs::b`; `File.lean::a`, `::b` is `File.lean::b`. In a document whose convention
  says so (LIST_CONTINUES), an item of a list continues the paragraph that introduces the
  list. A `::item` with no citation before it fails. Definitions are read as
  check-lean-refs.py reads them. A file path names one file in full: from the root when it
  starts with `crates/`, else under the root its abbreviation stands for (STRICT_ALIAS:
  claims.md, "How to read a row": `core/` is `src/lifecycle/` of the core crate, and in
  claims.md also its `src/`; `core-root/` its `src/`; `cli/`, `emit/`, `syntax/`, `lsp/`
  the other crates), else under the base the document states near its top (BASE). A path
  that only ends like a file, or leaves a directory out, resolves to nothing. Test functions a `shards!(...)` invocation names
  (`name_shard_0 = 0,`) count as definitions of the invoking file: the macro expands each
  such line to a `#[test] fn` (crates/rdra-ish-core/src/lifecycle/tests/mod.rs,
  crates/rdra-ish-syntax/tests/shard/mod.rs). Items of the standard library and of
  dependencies are listed in EXTERNAL with what they are.
- Test and code names cited bare. A backticked snake_case name of three or more words
  (`a_rule_proved_at_one_int_range_holds_at_wider_ones`), and any snake_case name in a
  Tests cell of claims.md, occurs as an identifier or string in the code (crates/ with
  comments removed, scripts/, .github/workflows/, .config/, proofs/lean/) or names an
  `.rdra` file. In a Tests cell, a bare name after a `path.rs` citation in the same cell is
  a definition in that file or the files of its modules, unless it names an `.rdra` file
  (a corpus case or sample).
- Paths. A backticked path with a `/` (`scripts/verify-samples.sh`,
  `cli/tests/engine_corpus/CASES`, `proofs/lean/RdraIsh/`) exists, from the root or under
  an abbreviation above. `.lean` paths and `File.lean::name` / `RdraIsh.name` resolve to a
  Lean file and declaration.
- Claim IDs. An ID of claims.md's form (`A12`, `N4`, `T16`, `I1`, `S6`, `F3`, with a
  trailing letter or prime allowed) in docs/theory names a row of claims.md, and a `D<n>`
  a definition `D<n>` of semantics.md, so dropping a row or a definition fails wherever it
  is still cited. claims.md's row IDs are unique.
- The snapshot stamp. Every document says "This document describes main at `<sha>`" once,
  with one sha across docs/theory.

export_gate (`cargo test -p rdra-ish-cli --test export_gate`) checks claims.md's summary
counts and README.md's Known limitations against the rows; this script does not repeat
that.

What it does not see: whether the prose says something true of what it cites; names of one
or two snake_case words outside claims.md's Tests cells (they cannot be told from math
variables and keywords); a test cited only in running prose next to a file it is not in.
"""

import importlib.util
import os
import re
import sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("lean_refs", os.path.join(HERE, "check-lean-refs.py"))
lr = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(lr)

THEORY = "docs/theory"
DIRECTIVES = ("constrained-by", "blocked-by", "supersedes", "derived-from")

# A cited Rust path's abbreviation and the roots it stands for, per document ("*" for every
# document that defines none of its own). Each document states its convention near its top;
# claims.md "How to read a row" is the full one. `core/` is `src/lifecycle/`, and in claims.md's
# (f) rows (FRONT_END) `src/`.
STRICT_ALIAS = {
    "*": {
        "core-root/": ["crates/rdra-ish-core/src/"],
        "core/": ["crates/rdra-ish-core/src/lifecycle/"],
        "cli/": ["crates/rdra-ish-cli/"],
        "emit/": ["crates/rdra-ish-emit/src/"],
        "syntax/": ["crates/rdra-ish-syntax/"],
        "lsp/": ["crates/rdra-ish-lsp/"],
    },
    "syntax.md": {"tests/": ["crates/rdra-ish-syntax/tests/"]},
}

# claims.md's (f) rows, whose `core/` is `crates/rdra-ish-core/src/`.
FRONT_END = ("claims.md", "F", {"core/": ["crates/rdra-ish-core/src/"]})

# The root of a Rust path with no abbreviation, per document.
BASE = {
    "*": "crates/rdra-ish-core/src/lifecycle/",
    "frontend.md": "crates/rdra-ish-core/src/",
    "syntax.md": "crates/rdra-ish-syntax/src/",
}

# Backticked Rust paths that name the standard library or a dependency, not this project.
EXTERNAL = {
    "u8::MAX": "std",
    "u32::MAX": "std",
    "u128::MAX": "std",
    "u8::try_from": "std (TryFrom)",
    "Stdio::null": "std::process",
    "clippy::cast_possible_truncation": "a clippy lint",
    "Simple::custom": "chumsky's error type",
    "Stream::span_since": "chumsky's input stream",
    "Parser::parse": "chumsky's parser trait",
    "Token::lexer": "logos's derived constructor",
    "Lexer::bump": "logos's lexer",
    "Lexer::error": "logos's lexer",
    "stacker::maybe_grow": "the stacker crate",
    "combinator.rs": "chumsky's source file",
    "file.rs": "the placeholder of the citation convention",
    "kind::Name": "the placeholder of a lookup key in frontend.md",
    "::name": "the placeholder of the citation convention",
}

# The documents whose citation convention says a `::name` in a list item continues the
# sentence that introduces the list.
LIST_CONTINUES = {"syntax.md"}

# Labels a paper proof gives its own steps, which read like claim IDs.
LOCAL_LABELS = {
    "local-check-keys.md": {"I0": "the invariant the proof starts from"},
    "local-check-splits.md": {"I0": "the invariant the proof starts from", "S7": "a step of the proof", "S8": "a step of the proof"},
}

# Bare snake_case names that are not code: dependency APIs, lints, CI words, DSL keywords.
WORDS = {
    "additional_cargo_test_args": "an input of a GitHub action",
    "workflow_dispatch": "a GitHub Actions event",
    "arithmetic_side_effects": "a clippy lint",
    "indexing_slicing": "a clippy lint",
    "expect_used": "a clippy lint",
    "unwrap_used": "a clippy lint",
    "string_slice": "a clippy lint",
    "borrow_mut": "std (RefCell)",
    "trim_start": "std (str)",
    "allow_trailing": "a chumsky combinator",
    "delimited_by": "a chumsky combinator",
    "ignore_then": "a chumsky combinator",
    "then_ignore": "a chumsky combinator",
    "map_with_span": "a chumsky combinator",
    "or_not": "a chumsky combinator",
    "separated_by": "a chumsky combinator",
    "skip_then_retry_until": "a chumsky recovery strategy",
    "skip_until": "a chumsky recovery strategy",
    "try_map": "a chumsky combinator",
}

ID = re.compile(r"(?<![\w`.\-/#])([IABNTSF])(\d{1,2})([a-z]?)(?:′|')?(?![\w\-/(])")
DEF = re.compile(r"(?<![\w`.\-/#])D(\d{1,2})(?![\w\-/(])")
STAMP = re.compile(r"This document describes main at `([0-9a-f]{7,40})`")
SHARD = re.compile(r"\bshards!\s*\((.*?)\)\s*;", re.S)
SHARD_NAME = re.compile(r"(\w+)\s*=\s*\d+")
LINK = re.compile(r"\]\(([^)\s]+)\)")
DIRECTIVE = re.compile(r"<!--\s*(\S+)\s+(\S+)\s*-->")
INBOUND = re.compile(r"((?:\.\./)*(?:docs/)?theory/[a-z0-9-]+\.md)#([\w-]+)")
WORD = re.compile(r"[A-Za-z_]\w*")
LIST_ITEM = re.compile(r"^\s*(?:[-*+]|\d+\.)\s")
TEST_FN = re.compile(r"#\[(?:\w+::)?test\b[^\]]*\]\s*(?:#\[[^\]]*\]\s*|///[^\n]*\n\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)")


def slugs(path):
    """GitHub's slugs of a Markdown file's headings, and its explicit anchors."""
    out, seen, fence = set(), {}, False
    text = open(path, encoding="utf-8").read()
    for line in text.splitlines():
        if line.lstrip().startswith("```"):
            fence = not fence
            continue
        if fence:
            continue
        m = re.match(r"^(#{1,6})\s+(.*?)\s*#*\s*$", line)
        if not m:
            continue
        t = re.sub(r"`([^`]*)`", r"\1", m.group(2))
        t = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", t)
        s = re.sub(r"[^\w\- ]", "", t.strip().lower()).replace(" ", "-")
        if s in seen:
            seen[s] += 1
            s = f"{s}-{seen[s]}"
        else:
            seen[s] = 0
        out.add(s)
    out.update(re.findall(r'<a (?:name|id)="([^"]+)"', text))
    return out


def unfenced(text):
    """(line number, line) of each line outside code fences."""
    fence = False
    for n, line in enumerate(text.splitlines(), 1):
        if line.lstrip().startswith("```"):
            fence = not fence
            continue
        if not fence:
            yield n, line


class TheoryChecker:
    def __init__(self, root):
        self.root = root
        self.errors = []
        self.counts = {"links": 0, "rust": 0, "names": 0, "paths": 0, "lean": 0, "ids": 0}
        self.slug_cache = {}
        self.rust = lr.rust_index(root)
        self.add_shards()
        self.lean = lr.Lean(root)
        self.words = self.code_words()
        self.tests = self.test_names()
        self.rdra = set()
        for dirpath, dirnames, filenames in os.walk(root):
            dirnames[:] = [d for d in dirnames if d not in ("target", ".git", ".claude", "node_modules")]
            self.rdra.update(f[:-5] for f in filenames if f.endswith(".rdra"))
        self.docs = sorted(f for f in os.listdir(os.path.join(root, THEORY)) if f.endswith(".md"))
        self.text = {d: open(os.path.join(root, THEORY, d), encoding="utf-8").read() for d in self.docs}

    def fail(self, where, msg):
        self.errors.append(f"{where}: {msg}")

    # --- indexes -------------------------------------------------------------------------

    def add_shards(self):
        """The `#[test] fn`s each `shards!(run, of n: name = k, ...)` invocation expands to."""
        for rel, defs in self.rust.items():
            src = open(os.path.join(self.root, rel), encoding="utf-8").read()
            if "shards!" not in src:
                continue
            mod = tuple(lr.module_path(rel))
            for m in SHARD.finditer(src):
                body = m.group(1).split(":", 1)[-1]
                for name in SHARD_NAME.findall(body):
                    defs.add(mod + (name,))

    def test_names(self):
        """The names of `#[test]` functions and of the tests `shards!` expands to."""
        names = set()
        for rel in self.rust:
            src = open(os.path.join(self.root, rel), encoding="utf-8").read()
            names.update(TEST_FN.findall(src))
            for m in SHARD.finditer(src):
                names.update(SHARD_NAME.findall(m.group(1).split(":", 1)[-1]))
        return names

    def code_words(self):
        """Every identifier in the code, comments removed, and every word in its strings."""
        words = set()
        for defs in self.rust.values():
            words.update(d[-1] for d in defs)
        for rel in self.rust:
            src = open(os.path.join(self.root, rel), encoding="utf-8").read()
            src = re.sub(r"//[^\n]*", "", src)
            words.update(WORD.findall(src))
        for top in ("scripts", ".github/workflows", ".config", "proofs/lean"):
            base = os.path.join(self.root, top)
            for dirpath, dirnames, filenames in os.walk(base):
                dirnames[:] = [d for d in dirnames if not d.startswith(".") and d != "__pycache__"]
                for f in filenames:
                    # Not this script or check-lean-refs.py: their own lists would vouch for
                    # the names they list.
                    if f in ("check-theory-refs.py", "check-lean-refs.py"):
                        continue
                    if f.endswith((".py", ".sh", ".yml", ".toml", ".lean", ".txt", ".tsv")):
                        words.update(WORD.findall(open(os.path.join(dirpath, f), encoding="utf-8").read()))
        return words

    # --- links ---------------------------------------------------------------------------

    def resolve_link(self, where, base_dir, target):
        self.counts["links"] += 1
        path, _, frag = target.partition("#")
        if re.match(r"^[a-z]+:", path):
            return
        full = os.path.normpath(os.path.join(base_dir, path)) if path else None
        if full is None:
            return "same"
        if not os.path.exists(full):
            self.fail(where, f"link `{target}`: no file {os.path.relpath(full, self.root)}")
            return
        if frag and full.endswith(".md"):
            if full not in self.slug_cache:
                self.slug_cache[full] = slugs(full)
            if frag not in self.slug_cache[full]:
                self.fail(where, f"link `{target}`: no heading with slug `#{frag}` in {os.path.relpath(full, self.root)}")

    def check_links(self):
        for doc in self.docs:
            path = os.path.join(self.root, THEORY, doc)
            own = slugs(path)
            for n, line in unfenced(self.text[doc]):
                where = f"{THEORY}/{doc}:{n}"
                targets = [m.group(1) for m in LINK.finditer(line)]
                for m in DIRECTIVE.finditer(line):
                    if m.group(1) not in DIRECTIVES:
                        self.fail(where, f"unknown directive `{m.group(0)}`")
                    else:
                        targets.append(m.group(2))
                for t in targets:
                    if t.startswith("#"):
                        self.counts["links"] += 1
                        if t[1:] not in own:
                            self.fail(where, f"link `{t}`: no heading with that slug in this document")
                    else:
                        self.resolve_link(where, os.path.dirname(path), t)

    def check_inbound(self):
        """`theory/x.md#slug` written anywhere else in the repository."""
        tops = ["docs", "proofs", "crates", "scripts", "skills", "README.md", "CHANGELOG.md"]
        for top in tops:
            base = os.path.join(self.root, top)
            files = []
            if os.path.isfile(base):
                files = [base]
            for dirpath, dirnames, filenames in os.walk(base):
                dirnames[:] = [d for d in dirnames if d not in ("target", "node_modules", ".lake")]
                if os.path.relpath(dirpath, self.root).replace(os.sep, "/").startswith(THEORY):
                    continue
                files += [os.path.join(dirpath, f) for f in filenames if f.endswith((".md", ".rs", ".lean", ".py", ".sh"))]
            for f in files:
                rel = os.path.relpath(f, self.root)
                if os.path.abspath(f) == os.path.abspath(__file__):
                    continue
                for n, line in enumerate(open(f, encoding="utf-8", errors="replace"), 1):
                    for m in INBOUND.finditer(line):
                        name = os.path.basename(m.group(1))
                        target = os.path.join(self.root, THEORY, name)
                        self.counts["links"] += 1
                        if not os.path.exists(target):
                            self.fail(f"{rel}:{n}", f"`{m.group(0)}`: no file {THEORY}/{name}")
                            continue
                        if target not in self.slug_cache:
                            self.slug_cache[target] = slugs(target)
                        if m.group(2) not in self.slug_cache[target]:
                            self.fail(f"{rel}:{n}", f"`{m.group(0)}`: no heading with that slug in {THEORY}/{name}")

    # --- code citations ------------------------------------------------------------------

    def rust_files(self, spec):
        """Indexed files a cited path names: the path under the root its abbreviation names
        (STRICT_ALIAS), or under the document's own base (BASE) when it has none, in full.
        A path that only ends like an indexed file, or skips a directory, names nothing."""
        out = []
        for base in self.bases(spec):
            if spec.endswith(".rs"):
                out += [r for r in self.rust if r == base]
            else:
                out += [r for r in self.rust if r.startswith(base.rstrip("/") + "/")]
        return out

    def bases(self, spec):
        """The repo-relative paths a cited Rust path can stand for in the current document."""
        if spec.startswith("crates/"):
            return [spec]
        own = STRICT_ALIAS.get(self.doc, {})
        if self.doc == FRONT_END[0] and self.row.startswith(FRONT_END[1]):
            own = FRONT_END[2]
        for alias, roots in own.items():
            if spec.startswith(alias):
                return [r + spec[len(alias):] for r in roots]
        for alias, roots in STRICT_ALIAS["*"].items():
            if spec.startswith(alias):
                return [r + spec[len(alias):] for r in roots]
        return [BASE.get(self.doc, BASE["*"]) + spec]

    @staticmethod
    def twin(rel, d):
        """A definition in a speed-up's twin (`reference.rs`, a `reference/` module outside
        the tests): cited only by a path that names `reference`."""
        return lr.REFERENCE in d and "/tests/" not in rel

    def rust_resolves(self, file, chain):
        if file:
            rels = self.rust_files(file)
            if not rels:
                return f"no file under crates/ matches `{file}`"
            if not chain:
                return None
            want = tuple(chain)
            named = lr.REFERENCE in want or lr.REFERENCE in file[:-3].split("/")
            for rel in rels:
                for r in lr.tree(self.rust, rel):
                    if any(lr.subsequence(want, d) and (named or not self.twin(r, d)) for d in self.rust[r]):
                        return None
            return f"no definition `{'::'.join(chain)}` in `{file}`"
        want = tuple(chain)
        named = lr.REFERENCE in want
        for rel, defs in self.rust.items():
            if any(lr.subsequence(want, d) and (named or not self.twin(rel, d)) for d in defs):
                return None
        return f"no Rust definition `{'::'.join(chain)}` under crates/"

    def path_exists(self, tok):
        """A cited path exists in full: from the root, under the root its abbreviation or the
        document's base names (as `rust_files`), or, for a Lean file, under proofs/lean/."""
        cands = [tok] + self.bases(tok)
        if tok.endswith(".lean") or tok.startswith("RdraIsh/"):
            cands += ["proofs/lean/RdraIsh/" + tok, "proofs/lean/" + tok]
        return any(os.path.exists(os.path.join(self.root, c)) for c in cands)

    def check_token(self, where, tok, ctx, tests_cell=False):
        tok = tok.strip()
        call = re.sub(r"\(.*?\)(?:\.\w+\(.*\))?$", "", tok)  # `f(x)`, `Token::lexer(src).spanned()`
        if tok in EXTERNAL or tok in WORDS or call in EXTERNAL or call.split("::")[0] in EXTERNAL:
            return
        if m := lr.LEAN_REF.match(call):
            self.counts["lean"] += 1
            file, name = m.group("file"), m.group("name")
            base = os.path.basename(file)
            files = set(self.lean.decls.values())
            if not any(r.endswith("/" + base) for r in files) and not self.path_exists(file):
                self.fail(where, f"`{tok}`: no Lean file {file}")
            elif name and not self.lean.resolve(name, base):
                self.fail(where, f"`{tok}`: no Lean declaration `{name}` in {base}")
            ctx.clear()
            ctx.update(last=tok, lean=base, file=None, parent=[])
            return
        if m := lr.QUALIFIED.match(call):
            self.counts["lean"] += 1
            if f"RdraIsh.{m.group(1)}" not in self.lean.decls and f"RdraIsh.{m.group(1)}" not in self.lean.members:
                self.fail(where, f"`{tok}`: no Lean declaration")
            return
        if m := lr.RUST_PATH.match(call):
            if m.group("file"):
                file = m.group("file")
                chain = m.group("a").split("::") if m.group("a") else []
                ctx.pop("lean", None)
                ctx["file"], ctx["parent"], ctx["last"] = file, chain[:-1], tok
                ctx["rs"] = file
            elif m.group("c"):
                # `::b` after `x.rs::A::a` is `x.rs::A::b`; after `A::a` (no file) it is
                # `A::b`, wherever `A` is; after `x.rs` it is `x.rs::b`. It names the
                # sibling of the last citation's last item and nothing else: not an item of
                # some earlier file, and not one of another type.
                if "last" not in ctx:
                    self.counts["rust"] += 1
                    self.fail(where, f"`{tok}`: a `::` continuation with no citation before it in its cell or paragraph")
                    return
                if ctx.get("lean"):
                    # `File.lean::a`, `::b`: `File.lean::b`.
                    self.counts["lean"] += 1
                    if not self.lean.resolve(m.group("c").replace("::", "."), ctx["lean"]):
                        self.fail(where, f"`{tok}` continues `{ctx['last']}`, so it names `{ctx['lean']}::{m.group('c')}`: no such Lean declaration")
                    return
                file, chain = ctx["file"], ctx["parent"] + m.group("c").split("::")
            else:
                file, chain = None, m.group("b").split("::")
                ctx.pop("lean", None)
                ctx["file"], ctx["parent"], ctx["last"] = None, chain[:-1], tok
            self.counts["rust"] += 1
            err = self.rust_resolves(file, chain)
            if err and m.group("c"):
                err = f"`{tok}` continues `{ctx['last']}`, so it names `{'::'.join(([file] if file else []) + chain)}`: {err}"
            if err:
                self.fail(where, err)
            return
        if "/" in tok and " " not in tok and re.match(r"^[\w.][\w./-]*$", tok) and not tok.startswith("/"):
            if re.search(r"\.\w+$", tok) or tok.endswith("/") or tok.count("/") >= 2:
                self.counts["paths"] += 1
                if not self.path_exists(tok):
                    self.fail(where, f"`{tok}`: no such file or directory")
            return
        if lr.SNAKE.match(tok) and (tests_cell or tok.count("_") >= 2):
            self.counts["names"] += 1
            if tok not in self.words and tok not in self.rdra:
                self.fail(where, f"`{tok}`: no such name in the code, scripts, CI or proofs, and no such .rdra file")
                return
            if tests_cell and ctx.get("rs") and tok in self.tests and tok not in self.rdra:
                if self.rust_resolves(ctx["rs"], [tok]):
                    self.fail(where, f"`{tok}`: a test, but not in `{ctx['rs']}`, the file cited before it")

    def check_code(self):
        for doc in self.docs:
            rel = f"{THEORY}/{doc}"
            # `prev`: the citations at the end of the last paragraph; `intro`: those of the
            # sentence that introduces the list being read, which each item continues.
            prev, intro, in_list = {}, {}, False
            self.doc, self.row = doc, ""
            for para in lr.paragraphs(self.text[doc]):
                n, first = para[0]
                if first.startswith("|"):
                    cells = first.strip().strip("|").split(" | ")
                    self.row = cells[0].strip()
                    for k, cell in enumerate(cells):
                        ctx = {}
                        tests = doc == "claims.md" and k == 6 and len(cells) == 8
                        for tok in lr.TICK.findall(cell):
                            self.check_token(f"{rel}:{n}", tok, ctx, tests)
                    prev, in_list = {}, False
                    continue
                if LIST_ITEM.match(first) and doc in LIST_CONTINUES:
                    if not in_list:
                        intro, in_list = prev, True
                else:
                    intro, in_list = {}, False
                ctx, self.row = {}, ""
                for n, line in para:
                    if LIST_ITEM.match(line):
                        # Each item is its own paragraph.
                        ctx = dict(intro) if doc in LIST_CONTINUES else {}
                    for tok in lr.TICK.findall(line):
                        self.check_token(f"{rel}:{n}", tok, ctx)
                prev = ctx

    # --- claim IDs, definitions, stamp ---------------------------------------------------

    def check_ids(self):
        rows = []
        for n, line in unfenced(self.text["claims.md"]):
            if m := re.match(r"^\| ([IABNTSF]\d+) \|", line):
                rows.append((n, m.group(1)))
        ids = set()
        for n, i in rows:
            if i in ids:
                self.fail(f"{THEORY}/claims.md:{n}", f"row ID {i} twice")
            ids.add(i)
        defs = set(re.findall(r"^#{2,6} .*?\bD(\d+)\b", self.text["semantics.md"], re.M))
        defs |= set(re.findall(r'<a (?:name|id)="d(\d+)"', self.text["semantics.md"]))
        for doc in self.docs:
            for n, line in unfenced(self.text[doc]):
                line = re.sub(r"`[^`]*`", "", line)
                line = re.sub(r"\]\([^)]*\)", "]", line)
                where = f"{THEORY}/{doc}:{n}"
                for m in ID.finditer(line):
                    self.counts["ids"] += 1
                    if m.group(1) + m.group(2) in LOCAL_LABELS.get(doc, {}):
                        continue
                    if m.group(1) + m.group(2) not in ids:
                        self.fail(where, f"claim {m.group(0)}: no row {m.group(1)}{m.group(2)} in claims.md")
                for m in DEF.finditer(line):
                    self.counts["ids"] += 1
                    if m.group(1) not in defs:
                        self.fail(where, f"D{m.group(1)}: no definition D{m.group(1)} in semantics.md")
        return ids

    def check_stamp(self):
        shas = {}
        for doc in self.docs:
            found = STAMP.findall(self.text[doc])
            if len(found) != 1:
                self.fail(f"{THEORY}/{doc}", f"{len(found)} snapshot stamps (\"This document describes main at `<sha>`\"), want 1")
            for s in found:
                shas.setdefault(s, []).append(doc)
        if len(shas) > 1:
            self.fail(THEORY, f"the documents are stamped at different commits: {shas}")


def main():
    root = sys.argv[1] if len(sys.argv) > 1 else os.path.dirname(HERE)
    c = TheoryChecker(root)
    c.check_links()
    c.check_inbound()
    c.check_code()
    c.check_ids()
    c.check_stamp()
    for e in c.errors:
        print(e)
    summary = ", ".join(f"{v} {k}" for k, v in c.counts.items())
    if c.errors:
        print(
            f"\n{len(c.errors)} citation(s) above resolve to nothing ({summary} read). Point the "
            f"prose at the present name, path or slug; for an item of a dependency or a word "
            f"that is not code, add it to EXTERNAL or WORDS in {os.path.relpath(__file__, root)} "
            f"with what it is."
        )
        return 1
    print(f"check-theory-refs: {summary} in docs/theory resolve")
    return 0


if __name__ == "__main__":
    sys.exit(main())
