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
    "@range",
    "@format",
    "@end",
    "@per",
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
    "/* **/",
    "/***/",
    "**/",
    "/*/",
    "/* a */ b */",
    "///",
    "\\",
    "/",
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

// ── Claim S1, second half: logos lexes as its declarations say ─────────────────────────────

/// What a lexer produced at one place: a literal token (by its text), an identifier, a string,
/// an integer, or a comment.
#[derive(Debug, Clone, PartialEq)]
enum Class {
    Literal(String),
    Ident,
    Str,
    Int,
    Comment,
}

/// The literal tokens of `token.rs`, in their order, read from its `#[token("...")]`
/// attributes, and its `#[regex(...)]` patterns.
fn declarations() -> (Vec<String>, Vec<String>) {
    let src = include_str!("../src/token.rs");
    let mut literals = Vec::new();
    let mut regexes = Vec::new();
    for line in src.lines().map(str::trim) {
        let unquote = |rest: &str| -> String {
            // `"..."` with `\\` escapes, or `r"..."` / `r#"..."#` raw.
            if let Some(raw) = rest.strip_prefix("r#\"") {
                raw[..raw.find("\"#").unwrap()].to_string()
            } else if let Some(raw) = rest.strip_prefix("r\"") {
                raw[..raw.find('"').unwrap()].to_string()
            } else {
                let body = &rest[1..];
                let mut out = String::new();
                let mut chars = body.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => out.push(chars.next().unwrap()),
                        '"' => break,
                        c => out.push(c),
                    }
                }
                out
            }
        };
        if let Some(rest) = line.strip_prefix("#[token(\"/*\", block_comment)]") {
            // The one token with a callback; `block_comment` below is its reference.
            assert!(rest.is_empty());
        } else if let Some(rest) = line.strip_prefix("#[token(") {
            assert!(
                !rest.contains("\", "),
                "a token with a callback the reference does not know: {line}"
            );
            literals.push(unquote(rest));
        } else if let Some(rest) = line.strip_prefix("#[regex(") {
            regexes.push(unquote(rest));
        } else if let Some(rest) = line.strip_prefix("#[logos(skip ") {
            regexes.push(unquote(rest));
        }
    }
    (literals, regexes)
}

/// A literal lexeme: its length, if `s` starts with it.
fn literal(s: &[u8], lit: &str) -> Option<usize> {
    s.starts_with(lit.as_bytes()).then_some(lit.len())
}

/// `//[^\n]*`
fn line_comment(s: &[u8]) -> Option<usize> {
    s.starts_with(b"//")
        .then(|| 2 + s[2..].iter().take_while(|&&b| b != b'\n').count())
}

/// `token.rs::block_comment`: `/*`, then everything up to and including the first `*/`.
fn block_comment(s: &[u8]) -> Option<usize> {
    let rest = s.strip_prefix(b"/*")?;
    rest.windows(2).position(|w| w == b"*/").map(|i| i + 4)
}

/// `[A-Za-z_][A-Za-z0-9_]*`
fn ident(s: &[u8]) -> Option<usize> {
    let first = s.first()?;
    (first.is_ascii_alphabetic() || *first == b'_').then(|| {
        1 + s[1..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
            .count()
    })
}

/// `"[^"]*"`
fn string(s: &[u8]) -> Option<usize> {
    if s.first() != Some(&b'"') {
        return None;
    }
    s[1..].iter().position(|&b| b == b'"').map(|i| i + 2)
}

/// `[0-9]+`
fn int(s: &[u8]) -> Option<usize> {
    let n = s.iter().take_while(|b| b.is_ascii_digit()).count();
    (n > 0).then_some(n)
}

/// `[ \t\r\n]+`
fn whitespace(s: &[u8]) -> Option<usize> {
    let n = s
        .iter()
        .take_while(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
        .count();
    (n > 0).then_some(n)
}

type Lexeme = (Class, std::ops::Range<usize>);

/// The tokens table of syntax.md, read as a lexer: skip whitespace, take the longest match,
/// and on a tie the literal (every literal is declared before the identifier). Returns the
/// lexemes, or `None` at the first byte no lexeme matches.
fn reference_lex(src: &str, literals: &[String]) -> Option<Vec<Lexeme>> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..];
        if let Some(n) = whitespace(rest) {
            at += n;
            continue;
        }
        let candidates = literals
            .iter()
            .map(|lit| (literal(rest, lit), Class::Literal(lit.clone())))
            .chain([
                (line_comment(rest), Class::Comment),
                (block_comment(rest), Class::Comment),
                (ident(rest), Class::Ident),
                (string(rest), Class::Str),
                (int(rest), Class::Int),
            ]);
        let mut best: Option<(usize, Class)> = None;
        for (n, class) in candidates {
            if let Some(n) = n {
                if best.as_ref().is_none_or(|(m, _)| n > *m) {
                    best = Some((n, class));
                }
            }
        }
        let (n, class) = best?;
        out.push((class, at..at + n));
        at += n;
    }
    Some(out)
}

/// What logos lexes `src` to, or `None` when it reports an error.
fn logos_lex(src: &str) -> Option<Vec<Lexeme>> {
    use rdra_ish_syntax::token::Token;
    let lexed = lex(src);
    let mut out: Vec<Lexeme> = lexed
        .tokens
        .iter()
        .map(|(t, span)| {
            let class = match t {
                Token::Ident(_) => Class::Ident,
                Token::StringLit(_) => Class::Str,
                Token::IntLit(_) => Class::Int,
                _ => Class::Literal(src[span.clone()].to_string()),
            };
            (class, span.clone())
        })
        .collect();
    out.extend(
        lexed
            .comments
            .iter()
            .map(|c| (Class::Comment, c.span.clone())),
    );
    out.sort_by_key(|(_, s)| s.start);
    lexed.errors.is_empty().then_some(out)
}

#[test]
fn the_declarations_are_the_ones_the_reference_implements() {
    let (literals, regexes) = declarations();
    assert_eq!(
        regexes,
        [
            r"[ \t\r\n]+",
            r"//[^\n]*",
            r"[A-Za-z_][A-Za-z0-9_]*",
            r#""[^"]*""#,
            r"[0-9]+",
        ],
        "token.rs's patterns changed: change the matchers of the reference lexer with them"
    );
    assert!(literals.len() > 70, "read only {literals:?}");
    // Every literal is a token of its own: its text, lexed alone, is that literal.
    for lit in &literals {
        assert_eq!(
            logos_lex(lit),
            Some(vec![(Class::Literal(lit.clone()), 0..lit.len())]),
            "{lit:?}"
        );
    }
}

/// Logos is a dependency the project does not verify; this compares it with the reference
/// lexer above, written from the declarations without logos. Both report an error on the same
/// inputs, and on an input without one they give the same tokens and comments at the same
/// spans. Where an error ends and lexing resumes after it is logos's own and is not compared:
/// any lexer error is a parse error, so the input reaches no verdict (claim S3).
#[test]
fn logos_agrees_with_a_reference_lexer_of_the_declarations() {
    let (literals, _) = declarations();
    let compare = |src: &str| {
        assert_eq!(
            logos_lex(src),
            reference_lex(src, &literals),
            "{src:?}: logos (left) and the reference (right) differ"
        );
    };
    let mut rng = Rng(0x6A09_E667_F3BC_C908);
    for _ in 0..20_000 {
        let n = rng.below(24);
        let src: String = (0..n).map(|_| PIECES[rng.below(PIECES.len())]).collect();
        compare(&src);
    }
    // Single characters and pairs of every printable ASCII byte, where longest match decides.
    let ascii: Vec<char> = (b' '..=b'~').map(char::from).collect();
    for &a in &ascii {
        compare(&a.to_string());
        for &b in &ascii {
            compare(&format!("{a}{b}"));
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut stack = vec![root.join("samples")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rdra") {
                compare(&std::fs::read_to_string(&path).unwrap());
            }
        }
    }
}

/// A block comment ends at its first `*/`, however many `*` come before the `/`. The pattern
/// `/\*([^*]|\*[^/])*\*/` of earlier versions read `**/` as `*` `*` and then a body `/`, so a
/// comment written `/** note **/` ran on to the next `*/` and swallowed the declarations
/// between, with no error. An unclosed one is still an error.
#[test]
fn a_block_comment_ends_at_its_first_star_slash() {
    let src = "/** header **/\nentity A \"a\"\n/* note */\nentity B \"b\"\n/***/\n";
    let lexed = lex(src);
    let comments: Vec<&str> = lexed
        .comments
        .iter()
        .map(|c| &src[c.span.clone()])
        .collect();
    assert_eq!(comments, ["/** header **/", "/* note */", "/***/"]);
    let (ast, errors) = rdra_ish_syntax::parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(ast.items.len(), 2);
    assert!(!lex("entity A \"a\" /* open").errors.is_empty());
}
