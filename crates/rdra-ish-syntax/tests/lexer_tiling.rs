//! Claim S1 of docs/theory/syntax.md: the lexer tiles its input. For every input, the spans of
//! the tokens, the comments, and the characters no token matches are in order, do not overlap,
//! each is non-empty, and the bytes between them are whitespace (`[ \t\r\n]`). So no input byte
//! is dropped silently: each is whitespace, in a token, in a comment, or reported as an error.

use rdra_ish_syntax::parser::lex;

/// A small deterministic generator (xorshift64*), so the test needs no extra crate and every
/// run checks the same inputs.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Pieces that exercise every token class, the comment forms, unfinished strings and comments,
/// characters no token matches, and multi-byte text.
const PIECES: &[&str] = &[
    "entity",
    "actor",
    "property",
    "Int",
    "Enum",
    "@pk",
    "@null",
    "@default",
    "@check",
    "@end",
    "now",
    "and",
    "or",
    "not",
    "{",
    "}",
    "(",
    ")",
    ",",
    "::",
    ":",
    "..",
    ".",
    "*",
    "+",
    "-",
    "->",
    "<=",
    ">=",
    "==",
    "!=",
    "<",
    ">",
    "\\/",
    "/\\",
    "~",
    "Order",
    "status_2",
    "_x",
    "12",
    "007",
    "\"label\"",
    "\"注文\"",
    "\"",
    "// note\n",
    "//",
    "/* block */",
    "/* open",
    "*/",
    "/**/",
    " ",
    "\t",
    "\n",
    "\r\n",
    "@",
    "#",
    "$",
    "%",
    "&",
    "?",
    "!",
    "=",
    "|",
    "^",
    "`",
    "'",
    ";",
    "[",
    "]",
    "注文",
    "é",
    "\u{0}",
    "@unknown",
    "1..*",
    "N:1",
    "a->b",
];

fn check(src: &str) {
    let lexed = lex(src);
    let mut spans: Vec<(std::ops::Range<usize>, &str)> = Vec::new();
    spans.extend(lexed.tokens.iter().map(|(_, s)| (s.clone(), "token")));
    spans.extend(lexed.comments.iter().map(|c| (c.span.clone(), "comment")));
    spans.extend(lexed.errors.iter().map(|s| (s.clone(), "error")));
    spans.sort_by_key(|(s, _)| (s.start, s.end));
    let mut at = 0;
    for (span, what) in &spans {
        assert!(span.start < span.end, "{src:?}: empty {what} span {span:?}");
        assert!(
            span.start >= at,
            "{src:?}: {what} span {span:?} overlaps the one before"
        );
        let gap = &src[at..span.start];
        assert!(
            gap.bytes()
                .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n')),
            "{src:?}: bytes {at}..{} are {gap:?}, in no token, comment or error",
            span.start
        );
        at = span.end;
    }
    let tail = &src[at..];
    assert!(
        tail.bytes()
            .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n')),
        "{src:?}: the tail {tail:?} is in no token, comment or error"
    );
}

#[test]
fn every_byte_is_whitespace_or_in_one_token_comment_or_error() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..20_000 {
        let n = rng.below(24);
        let src: String = (0..n).map(|_| PIECES[rng.below(PIECES.len())]).collect();
        check(&src);
    }
}

#[test]
fn every_sample_file_tiles() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut stack = vec![
        root.join("samples"),
        root.join("crates/rdra-ish-cli/tests/engine_corpus"),
    ];
    let mut files = 0;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rdra") {
                check(&std::fs::read_to_string(&path).unwrap());
                files += 1;
            }
        }
    }
    assert!(files > 100, "found only {files} files");
}

/// Claim S3, first half: a parse with no error covers its input. Every token lies inside the
/// span of some top-level item, so no declaration is skipped silently; the root parser ends with
/// `end()`, and a token it could not place would have been reported by its recovery.
#[test]
fn every_token_of_an_error_free_parse_is_in_an_item() {
    use rdra_ish_syntax::{parse, Item};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut stack = vec![
        root.join("samples"),
        root.join("crates/rdra-ish-cli/tests/engine_corpus"),
    ];
    let mut files = 0;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rdra") {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap();
            let (ast, errors) = parse(&src);
            if !errors.is_empty() {
                continue;
            }
            files += 1;
            let spans: Vec<std::ops::Range<usize>> = ast
                .items
                .iter()
                .map(|item| match item {
                    Item::Module(_, s) => s.clone(),
                    Item::Import(i) => i.span.clone(),
                    Item::Instance(i) => i.span.clone(),
                    Item::Predicate(p) => p.span.clone(),
                    Item::Property(p) => p.span.clone(),
                })
                .collect();
            for (_, token) in lex(&src).tokens {
                assert!(
                    spans
                        .iter()
                        .any(|s| s.start <= token.start && token.end <= s.end),
                    "{}: token at {token:?} ({:?}) is in no item",
                    path.display(),
                    &src[token.clone()]
                );
            }
        }
    }
    assert!(files > 100, "found only {files} error-free files");
}
