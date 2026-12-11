# The syntax: lexer, parser, and printer

<!-- derived-from ../language-reference.md -->
<!-- derived-from ./claims.md#e-the-syntax -->

This document states what the syntax crate (`crates/rdra-ish-syntax`) guarantees, for rows S1 to
S6 of the [claims inventory](./claims.md#e-the-syntax). Every engine reads a model through it:
the native checker, TLC's printed modules, the z3 encoding, the reference interpreter, the
generators, and the language server. So a fault here is a common-mode fault in the sense of
[README.md, Residual risks](./README.md#residual-risks): the engines would agree on it, and no
comparison between them would show it. The guarantees below are what stands against that.

This document describes main at `99eefa6a`. Code is cited as `file.rs::symbol`, relative to
`crates/rdra-ish-syntax/src/` unless the path starts with `tests/` (the crate's
`crates/rdra-ish-syntax/tests/`), `cli/` (`crates/rdra-ish-cli/`), `lsp/`
(`crates/rdra-ish-lsp/`) or `core-root/` (`crates/rdra-ish-core/src/`). A `::name` names an
item of the file cited last before it in the same paragraph, or, in a list, in the sentence that
introduces the list.

## Contents

1. [What the crate does](#what-the-crate-does)
2. [The tokens](#the-tokens)
3. [The grammar](#the-grammar)
4. [Side conditions](#side-conditions)
5. [Claims S1 to S6](#claims-s1-to-s6)
6. [Related work](#related-work)
7. [Threats to validity](#threats-to-validity)

## What the crate does

`parser.rs::parse_with_deprecations(src)` returns an `Ast` (the items, the comments, and the
source), a list of errors, and a list of deprecation warnings. It runs four stages.

1. **Lexing** (`parser.rs::lex`). The logos lexer of `token.rs::Token` splits `src` into tokens,
   comments, and the spans of characters that no token matches.
2. **Parsing** (`parser.rs::root_parser`). Parentheses nested more than 512 deep are cut off
   first, with an error (`parser.rs::cut_deep_parens`). A chumsky 0.9 parser reads the token stream as a
   sequence of items, followed by the end of input. On an error it recovers: it skips tokens
   and retries an item a token later (`skip_then_retry_until`). An unfinished last item, as while
   a file is typed, is dropped and the items before it are kept (`parser.rs::salvage_parser`).
3. **Post-parse checks.** A removed top-level `when(...)` is an error (`removed.rs::removed_when`).
   A call in a legacy form is rewritten to its current form, with a warning for a deprecated
   form or an error for a removed one (`removed.rs::legacy_predicate`). An empty `in ()` is an
   error (`parser.rs::empty_sets`), and so is a `+ k` or `- k` after a comparison outside the
   second argument of `sets` (`parser.rs::misplaced_offsets`). Each lexer error becomes a
   parse error.
4. **Result.** The AST is best-effort: on an error it holds what recovery kept. The errors are
   what callers must act on, and claim S3 says what they do.

`format.rs::format_ast` prints an AST back to canonical source, and `format.rs::format_source`
parses and prints.

## The tokens

Whitespace is `[ \t\r\n]+` and is skipped. The other lexemes, longest match first, then the
literal over `Ident` on a tie, the only tie there is (the reading `tests/lexer_tiling.rs` holds logos to):

| Class | Lexeme |
|---|---|
| Comment | `//[^\n]*`, and `/*` up to and including the first `*/` (`token.rs::block_comment`) |
| Keywords | `module`, `import`, `as`, the 25 kind words (`actor` … `condition`), `property`, `and`, `or`, `not`, `now` |
| Type words | `Int`, `String`, `Money`, `DateTime`, `Date`, `Bool`, `Decimal`, `Enum` |
| Annotations | `@pk`, `@unique`, `@index`, `@check`, `@null`, `@default`, `@label`, `@soft_delete`, `@history`, `@tenant`, `@derived`, `@end`, `@generated`, `@on_update`, `@version`, `@per` |
| Punctuation | `{` `}` `(` `)` `,` `::` `:` `..` `.` `*` `+` `-` `->` `<=` `>=` `==` `!=` `<` `>` `\/` `/\` `~` |
| Identifier | `[A-Za-z_][A-Za-z0-9_]*`, unless it is a keyword or a type word |
| String | `"[^"]*"`: no escapes, may span lines, the quotes are not part of its value |
| Integer | `[0-9]+`, kept as written (`007` stays `007`) |

Any other character is a lexer error, and so is a string or block comment that is never closed:
logos reads it to the end of the input and reports what it read as one error. Where an error
ends and lexing resumes is logos's own and is not specified here; any lexer error is a parse
error, so such an input reaches no verdict (claim S3).
Comments are not tokens: `lex` moves them out of the stream into `Ast::comments`, so the grammar
never sees them, and the printer puts each one back next to the line it annotated.

## The grammar

The grammar is a parsing expression grammar (PEG; Ford 2004): `/` is ordered choice (the first
alternative that succeeds wins, and a later one is tried only after an earlier one fails),
`e*`, `e+` and `e?` are greedy and do not backtrack into themselves, and `sep(e, ",")` is
`(e ("," e)* ","?)?`, a possibly empty list with an optional trailing comma. Terminals are
written as lexemes (`"("`), or as `IDENT`, `STRING`, `INT`, `KIND` (any kind word),
`PATHWORD` (an identifier, a kind word, or `property`). A word in single quotes (`'in'`) is an identifier
token with that text, which the grammar reads as a word only in that position. Where a
production names a function of `parser.rs` (or `metadata.rs`), that function implements it.

```
file         ← item* EOF                                         root_parser
item         ← module / import / property / instance / removed / predicate     item
module       ← "module" dotted                                   module_decl
dotted       ← PATHWORD ("." PATHWORD)*                          dotted_name
import       ← "import" dotted ( "." "{" sep(select, ",") "}"    import_decl
                               / "as" IDENT )?
select       ← IDENT ("as" IDENT)?                               select_item

instance     ← KIND IDENT STRING description? clause* per? body?   instance_decl
per          ← "@per" "(" qref ")"                           instance_decl
description  ← 'description' metavalue
clause       ← CLAUSEWORD metavalue / 'required' ('true' / 'false')
               / 'acceptance' 'criteria'? metavalue              metadata.rs::metadata_clause
metavalue    ← PATHWORD / INT ("." INT)? / STRING                metadata.rs::metadata_value
body         ← "{" ( column* "}" / varvalue+ "}" )
varvalue     ← PATHWORD STRING?                                  variation_value
column       ← PATHWORD ":" coltype typeargs? annotation*        column
coltype      ← "Enum" "(" sep(enumvalue, ",") ")"                col_type
               / "Int" / "String" / "Money" / "DateTime" / "Date" / "Bool" / "Decimal"
               / IDENT
enumvalue    ← PATHWORD STRING?
typeargs     ← "(" ((INT / IDENT) ("," (INT / IDENT))*)? ")"
annotation   ← ("@pk" / "@unique" / "@index") ("(" sep(IDENT, ",") ")")?        annotation
               / ("@check" / "@derived") "(" (STRING / colexpr) ")"
               / "@null" / "@soft_delete" / "@history" / "@tenant" / "@version"
               / "@default" "(" (call / STRING / IDENT / INT) ")"
               / "@generated" "(" IDENT ")" / "@on_update" "(" call ")"
               / "@label" "(" STRING ")" / "@end" "(" sep(IDENT, ",") ")"
call         ← (IDENT / "now") "(" ")"
colexpr      ← arithop / logical                                 column_expr
arithop      ← (INT / PATHWORD) ("+" / "-" / "*") (INT / PATHWORD)

property     ← "property" IDENT STRING? formula chain*           property_decl
formula      ← 'leads_to' "(" logical "," logical ")"
               / 'always' "(" logical ")" / 'eventually' "(" logical ")"
               / 'can_reach' "(" logical ")" / 'stable' "(" logical ")"
               / 'unchanged' "(" operand ("," operand)* ")" ("." 'when' "(" logical ")")?
               / 'precedes' "(" logical "," logical ")"

predicate    ← IDENT "(" sep(arg, ",") ")" chain*                predicate_call
chain        ← "." IDENT "(" sep(arg / ("actor" / "system") / branch, ",") ")"   chain_call
arg          ← (mark / comparison) / transition / card / (STRING / qref) / INT   predicate_arg
qref         ← KIND "::" IDENT / IDENT ("." IDENT)*              qref
branch       ← "{" qref ("," qref)* "}"                          branch_arg
transition   ← (IDENT / "(" IDENT ("," IDENT)* ")") "->" IDENT   transition_arg
card         ← side ":" side                                     card_arg
side         ← INT ".." (INT / "*") / 'N' / 'M' / "1"
mark         ← IDENT "." ( 'in_run' "(" IDENT ("," INT)? ")"     mark_call
                         / 'raised' "(" IDENT ")" )

logical      ← andexpr (("or" / "\/") andexpr)*                  logical_expr
andexpr      ← notexpr (("and" / "/\") notexpr)*
notexpr      ← ("not" / "~") atom / atom
atom         ← comparison / "(" logical ")"
comparison   ← operand ( cmpop operand offset? / membership )    comparison
offset       ← ("+" / "-") INT
membership   ← "not"? 'in' "(" ((IDENT / INT) ("," (IDENT / INT))*)? ")"   membership
cmpop        ← "<=" / ">=" / "==" / "!=" / "<" / ">"
operand      ← "now" / INT / IDENT "." PATHWORD / PATHWORD       operand
```

`removed` is an identifier that names a removed keyword (`removed.rs::migration_hint`, for example
`usagescene`, `state`, `writes`): it always fails, with the migration hint as the error. A
`predicate`'s name is any other identifier. `CLAUSEWORD` is one of the clause words of
`metadata.rs::CLAUSES`. `and` and `or` are left associative (`a and b and c` is
`(a and b) and c`), and `and` binds tighter than `or`. `not` takes an atom, so `not a and b` is
`(not a) and b`. The printer writes every operand of `and`, `or` and `not` in parentheses, so it
never relies on these rules (`format.rs::format_expr`).

**What the ordered choices decide.** In a PEG an alternative can shadow a later one: the later one
is never tried on an input the earlier one accepts. The choices whose order matters, and why
each is safe:

- `item`: `property` comes before `instance` and `predicate`. `property` is a keyword, so neither
  could read it. A removed word is never read as a predicate name: `parser.rs::predicate_call`
  takes no word with a migration hint as its name, and `removed` reports the hint.
- `arg`: a comparison needs an operator after its first operand, a transition needs `->`, a card
  needs `:`, and a mark needs `.in_run(` or `.raised(`. A plain reference is tried only after all
  four fail, and `INT` last, so `1:N` is a card and `1 -> 2` is no argument at all.
- `operand`: `IDENT "." PATHWORD` before `PATHWORD`, so `Order.status` is one qualified column,
  not a column followed by a stray `.`.
- `colexpr`: `arithop` before `logical`; an arithmetic expression has `+`, `-` or `*` after its
  first operand, which no comparison does.
- `formula`: the formula words are identifiers, distinct from each other, and each is followed by
  `(`.
- `unchanged`'s own `.when(...)` is read before a property's chain, so a property `unchanged(..)`
  followed by `.when(p)`, with `p` a logical expression, is the formula's condition, never a
  chain call; a `.when(...)` whose argument is no logical expression is read as a chain call.

Claim S4's test checks the order mechanically: a production that an earlier alternative shadowed
would print to text that parses back to another AST.

## Side conditions

The parser rejects some inputs the grammar above admits, with an error that names the rule
(`Simple::custom`). They are part of the language. A check inside the grammar, but the ones of
`instance`, is a `validate`, which keeps the parse and adds the error beside it, so the error
is reported even when more of the file follows
(`tests/grammar_conformance.rs::a_side_condition_names_its_rule_when_more_input_follows`
holds seven cases of these checks to their own message); a `try_map` fails the parse, and a
later token's "unexpected" error can then stand in its place. The checks of `membership`, `offset` and
`predicate` run over the parsed items after the parse, and the cut of deep parentheses before
it.

| Where | Rejected | Code |
|---|---|---|
| `@end(...)` | an empty list | `parser.rs::annotation` |
| `@check(...)`, `@derived(...)` | a quoted expression (a removed form) | `parser.rs::expr_annotation` |
| `Enum(...)` | no value | `parser.rs::col_type` |
| `instance` | a `variation` without values, with columns, or with a value twice; values on any other kind; `@per(...)` on any kind but `entity` | `parser.rs::instance_decl`, `check_variation_values` |
| `instance` | `baseline` on a kind other than `goal`; `slo`, `availability`, `resilience`, `audit`, `logging`, `retention`, `privacy` on a `goal` | `parser.rs::check_goal_metadata` |
| `clause` | `acceptance` and `acceptance criteria` (removed spellings) | `metadata.rs::metadata_clause` |
| `chain` | `actor` / `system` as a bare word outside `.caller(...)`; a bare integer outside `.counted`, `.retries`, `.at_most`, `.at_least`, `.exactly`; a `branch` outside `.along(...)`, or before its last argument | `parser.rs::chain_call` |
| `membership` | `in ()`, an empty list | `parser.rs::empty_sets` |
| `offset` | an `offset` anywhere but the second argument of `sets(...)` | `parser.rs::misplaced_offsets` |
| `logical` | a tree depth past 256 (each `and`, `or` and `not` above a comparison is a level), or parentheses nested past 256 | `parser.rs::nested_expr`, `MAX_EXPR_DEPTH` |
| any | parentheses nested past 512, cut off before parsing | `parser.rs::cut_deep_parens` |
| `predicate` | a removed top-level `when(...)`; a call in a removed legacy form | `removed.rs::removed_when`, `legacy_predicate` |

`empty_sets` and `misplaced_offsets` read a property's formula and the arguments of its chain
calls, so an empty `in ()` or an `offset` written there, as in
`property P eventually(...).global(E.c == E.c + 1)`, is a parse error
(`parser/tests.rs::an_empty_set_names_the_missing_values`, `::an_offset_outside_sets_is_an_error`).
The grammar conformance test asks for a side-condition error only of an input the parser
rejects, so these unit tests, not it, hold the two side conditions, on an input or more for each of these places:
a predicate's arguments and chain arguments, a property's formula and its `.global(...)`, and
`@check(...)`. Neither has an input for `@derived(...)` or for another chain call of a
property, which the two functions read as well.

A call in a legacy form that `legacy_predicate` rewrites is rewritten to its current form in the AST as well, so the rest of the
file is read as meant (claim S6).

## Claims S1 to S6

### S1: the lexer tiles its input

**Claim.** For every string `src`, the spans of `lex(src).tokens`, `lex(src).comments` and
`lex(src).errors` are non-empty, pairwise disjoint, and in source order when sorted, and every
byte of `src` outside them is whitespace (`[ \t\r\n]`). `lex` does not panic.

**What is assumed of logos.** `lex` iterates `Token::lexer(src).spanned()`. Of the lexer logos
0.14 derives from `token.rs::Token`, the proof assumes three things:

- **L1 (scan).** The lexer holds a position `p`, at first 0. Each call of `next` skips the
  longest match of the skip pattern `[ \t\r\n]+` at `p`, if there is one. If `p` is then the
  end of `src`, the call returns `None`, and so does every later call. Otherwise it yields one
  item with span `p..q`, where `p < q`, and sets `p` to `q`.
- **L2 (item).** The item is `Ok(t)` when a declaration of `token.rs` matches a non-empty prefix
  of `src[p..]`. `q` is then the end of the longest match, and a literal wins a
  tie against `Ident`, the only tie there is. For the `/*` of `Comment`, `q` is where the callback `block_comment` leaves the lexer.
  The item is `Err(())` otherwise.
- **L3 (boundaries).** Both ends of every span are char boundaries of `src`. logos checks this
  for a callback in `Lexer::bump`, and moves an error's end to the next boundary in
  `Lexer::error`.

The tiling uses only L1 and L3. L2 says which item a span holds, and the reference-lexer test
below checks it.

**The callback.** `block_comment` runs with the lexer just after a `/*`. If the rest of the input
holds a `*/` at offset `k`, it bumps `k + 2` and returns `true`, so the item is a `Comment` that
ends just after that `*/`. If there is none, it bumps to the end of the input and returns
`false`, and logos yields `Err(())` for the rest of the input. Both bumps end on a char
boundary: `*/` is ASCII, so `k` and `k + 2` are boundaries, and so is the end of the input.
The assert in `bump` therefore never fires.

**Proof.** Let the items be `x_1 … x_n` with spans `s_i..e_i`, in the order logos yields them.
By L1, `s_i < e_i` for every `i`. The position only grows and never passes the end of `src`, so
`n ≤ |src|` and the loop of `lex` ends.

Also by L1, `s_1` is where the run of whitespace from 0 ends, and `s_{i+1}` is where the run from
`e_i` ends. The call that returns `None` skips from `e_n` to the end of `src`. So:

1. every span is non-empty;
2. `e_i ≤ s_{i+1}`, so the spans are pairwise disjoint and in order;
3. the bytes outside every span are the skipped runs, and each run matches `[ \t\r\n]+`.

`lex` matches each item against three arms: `Ok(Token::Comment)`, `Ok(t)` for any other token,
and `Err(())`. The arms are exhaustive and disjoint. `lex` pushes the item onto the one list its
arm names, in the order logos yields them, so each list is in source order and the three lists
together hold the items `x_1 … x_n`.

The one slice in `lex`, `src[code.end..span.start]`, takes a token that came earlier than a
comment. So `code.end ≤ span.start` by (2), and both are char boundaries by L3: the slice cannot
panic. ∎

An unclosed string or block comment is no token: by L2 what logos read of it is an error. Where
such an error ends is logos's own, and the claim does not depend on it.

**Evidence.** P-full (above), relative to L1 to L3. U:
`tests/lexer_tiling.rs::every_byte_is_whitespace_or_in_one_token_comment_or_error` checks the
property on 20,000 strings. They are built from pieces of every token class, both comment forms,
unclosed strings and comments, characters no token matches, and multi-byte text.
`::every_sample_file_tiles` checks it on every `.rdra` file of the samples and the engine corpus.
D: `::logos_agrees_with_a_reference_lexer_of_the_declarations` checks L2. It compares logos with a
lexer that reads the literal tokens from the `#[token]` attributes of `token.rs` and implements
its patterns by hand. The comparison runs on 20,000 generated strings, on every one- and
two-character string of printable ASCII, and on every sample file. On an input logos lexes
without an error, the tokens and comments must be those of the longest match of the
declarations, with the literal winning a tie. logos must report an error on exactly the inputs
where that reading meets a byte no lexeme matches.
`tests/lexer_tiling.rs::the_declarations_are_the_ones_the_reference_implements` fails when a pattern of `token.rs`
changes.

The block comment is a callback that scans to the first `*/`, not a pattern
(`tests/lexer_tiling.rs::a_block_comment_ends_at_its_first_star_slash`). The pattern `/\*([^*]|\*[^/])*\*/` reads
`**/` as `*`, `*` and a body `/`, so under it a comment written `/** note **/` runs on to the
next `*/` and swallows the declarations between them, with no error; and logos 0.14 rejects
`/* a * b */` under the pattern `/\*([^*]|\*+[^*/])*\*+/`.

A: logos meets L1 to L3. The tests check L2 and what L1 and L3 imply, on the inputs they draw.

### S2: parsing terminates without panicking

**Claim.** For every string `src`:

- **(a)** `parse(src)` and `format_source(src)` return, and neither panics.
- **(b)** Every `Expr` in the AST that `parse` returns has a tree depth of at most
  `parser.rs::MAX_EXPR_DEPTH` (256). A comparison or a mark has depth 1, and each `Not`, `And` and
  `Or` adds one. So every recursion over one expression in the crate goes at most 256 levels deep:
  `format.rs::format_expr`, `parser.rs::empty_sets` and `misplaced_offsets`, the walks of
  `removed.rs`, and the derived
  `Drop`, `Clone`, `Debug` and `PartialEq` of `Expr`.
- **(c)** The parser's own recursion goes at most 513 levels deep. Each level starts either
  with at least 1 MiB of the thread's stack left or on a fresh 1 MiB segment stacker maps for it.

An expression that would pass the limit is a syntax error at the expression, so claim S3 applies:
`check`, `verify` and `fmt` refuse the model.

**What is assumed.** L1 to L3 of S1, and the following of chumsky 0.9.3:

- **C1 (combinators).** Each combinator the crate uses computes what its documentation says:
  `just`, `select!`, `then`, `ignore_then`, `then_ignore`, `or`, `choice`, `or_not`, `repeated`,
  `at_least`, `separated_by`, `allow_trailing`, `delimited_by`, `map`, `map_with_span`, `to`,
  `try_map`, `validate`, `end`, `recursive`, and the recoveries `skip_then_retry_until` and
  `skip_until`. Each panics only at the sites listed under (a) below.
  - The span handed to `map_with_span`, `try_map` or `validate` runs from the start of the first
    token the parser consumed to the end of the last one (chumsky's `Stream::span_since`).
  - An error a `validate` emits travels with its output: `then`, `repeated`, `or_not`, `choice`
    and the recoveries keep it with the value they return. `or` is the exception: when its first
    arm succeeds with errors, it also tries the second, and takes the second if that one
    succeeds with fewer errors, or with as many and its last error further along, or, those
    being equal, with its furthest expected alternative further along (chumsky's
    `combinator.rs`, `Or`).
- **C2 (stack).** chumsky's `stacker` feature is on; the workspace `Cargo.toml` names it so that it stays on.
  With it, each entry into a `recursive` parser goes through `stacker::maybe_grow(1 MiB, 1 MiB)`,
  which runs the parser on a newly mapped 1 MiB segment when less than 1 MiB of stack is left or
  the amount left is unknown. One
  level of the expression parser, from one entry into `recursive` to the next, takes less than
  1 MiB: about 50 to 66 KiB in a debug build (50,000 levels held 3.3 GB, 1,000,000 held 51 GB).

**Lemma 1 (every success consumes a token).** Every parser that `repeated` repeats consumes at
least one token when it succeeds. Each one starts with a token of its own:

| Repeated parser | Its first token |
|---|---|
| The tails of `dotted_name`, `import_decl`'s path, `qref` | `.` |
| `annotation` | an `@` word |
| `metadata_clause` | its clause word |
| `column` | its name |
| `variation_value` | its value |
| `chain_call` | `.` |
| The tails of `and` and `or` | the operator |
| `item` in `root_parser` and `salvage_parser` | `module`, `import`, `property`, a kind word, or an identifier |

The recovery around `item` adds no exception:

- `skip_then_retry_until` succeeds only when `item` succeeds after the token it skipped. At the
  end of the input there is no token to skip and `item` fails there.
- `skip_until([], …)` succeeds only after it has read past at least one token
  (`stream.save() > pre_state`).

In a `separated_by` list, every element after the first follows a `,`.

So the panic of chumsky's `Repeated` when an iteration "succeeded but consumed no inputs" cannot
fire, and every loop over the tokens advances on each turn.

**Lemma 2 (the parse ends).** Apart from the back edge of the one `recursive` (`nested_expr`),
the parsers of the crate form a finite tree of combinators. The back edge is taken only through
the alternative `parens`, after `just(LParen)` has consumed a token. Order the calls by the pair
(tokens left, height of the parser in the tree with the back edge cut), lexicographically. Every
call reaches its children in one of three ways:

- at the same position, through a child of smaller height;
- through the back edge, at a later position;
- through a loop. `repeated` and `separated_by` go round only while their body succeeds, so by
  Lemma 1 they turn at most once per token left. The recovery loop of `skip_then_retry_until`
  reads one token per turn and stops at the end of the input.

By well-founded induction on the pair, every call ends. `parse_with_deprecations` runs
`root_parser` once, and `salvage_parser` at most once. The steps after the parse loop over
finite lists (the items, `LEGACY_FORMS`) and recurse over expressions as deep as (b) allows.
`cut_deep_parens` and the formatter loop over finite lists too. The one loop of `format.rs` that
is not a `for`, in `source_blank_after`, moves its offset forward each turn: past spaces and tabs, or to
the end of a non-empty comment that starts there. ∎

Backtracking re-reads tokens, but the work stays finite.

**Lemma 3 (the depth bound, b).** `parser.rs::nested_expr` returns each expression with its
`Nesting`: the tree depth, the parentheses nested, and whether the error was already reported.
By induction over its combinators, every value it builds has a tree depth of at most
`Nesting.depth ≤ MAX_EXPR_DEPTH`:

- `comparison` builds a leaf of depth 1.
- `parens` returns the inner value unchanged.
- The `not` arm builds `Expr::Not` only when the inner depth plus one is within the limit, and
  then records that depth. Otherwise it returns the inner value and reports the error.
- `fold_chain` builds `And(acc, next)` or `Or(acc, next)` only when
  `max(depth(acc), depth(next)) + 1` is within the limit, and then records that depth. Otherwise
  it reports the error, returns `acc`, and drops the rest of the chain. Each dropped part is
  itself within the limit.

So no value deeper than the limit is ever built, and none is dropped.

Outside `nested_expr`, an `Expr` is built in three places:

- `predicate_arg` builds a comparison or a mark, both of depth 1.
- `removed.rs::qualify_lhs` rebuilds a tree node for node, at the same depth.
- `Clone` copies a tree at the same depth.

Hence every `Expr` in the AST has a depth of at most 256. Each walk listed in (b) recurses once
per tree level.

Every time a node is held back, `Nesting::refuse` reports the error. The exception is when it
already reported one for a part of the same expression: `refused` is set only when it reports.
So a cut expression always comes with an error. It is a `validate`, not a `try_map`, so the
parse goes on past it. By C1 the error stays with the cut value unless an `or` takes its other
arm. Each `or` an expression passes through has another arm that cannot succeed where the
expression starts:

- the `not` arm against `atom`: an atom starts with an operand or `(`, never with `not`;
- `atom`'s `parens` is its second arm, and `column_expr`'s logical expression is its second arm;
- an instance body's columns against its values: a value is not followed by `:`;
- an annotation's string against its expression (`expr_annotation`): a string literal starts no expression;
- the formulas and the items are a `choice`, which keeps the first success with its errors.

At the limit no node is held back and no error is reported.

The printer writes an expression of depth `d` inside at most `d - 1` nested parentheses, so its
output is within the limit whenever its input is (claim S4). ∎

**Lemma 4 (the parser's recursion, c).** Before parsing, `cut_deep_parens` drops every token from
the first `(` that would nest 513 deep (`MAX_PAREN_NESTING`, twice the limit), and the error
names the nesting there. A `)` only lowers the nesting, so the stream that is parsed nests at
most 512 pairs.

An active call of `nested_expr` within another one is entered through a `(` whose `)` the outer
call has not yet read. So at most `1 + 512` calls of the one recursion are active at once.
Every other recursion in the parser is through the finite combinator tree. By C2 each level
starts with at least 1 MiB of the thread's stack left or on a fresh 1 MiB segment, and takes
less than 1 MiB, so the parse does not overflow a thread that holds the frames below its first
entry plus 1 MiB. The mapped segments hold at most 513 levels.

The cut loses no valid input. Outside an expression's own parentheses the grammar nests at most
two pairs: a call around the expression and an `in (...)` list in it, or `@default(now())`. So a
file that nests past 258 already has an error, and between 258 and 512 the expression's own
limit reports it. ∎

**(a), termination.** Lemma 2, with L1 for the lexer.

**(a), no panic.** These are the sites that `parse` and `format_source` reach where Rust or a
library can panic, and why none fires. `format.rs` reads spans and the source only in
`format_ast`, which `format_source` runs only on an AST that `parse(src)` returned without an
error; the `format_predicate` that `removed.rs` calls during the parse reads neither. Every span
in that AST is a lexer span, or the span of a parser that starts
with a token of its own: an item, a column, a variation value, a reference, a qualified column,
a comparison, an offset, an arithmetic column expression, a
mark, a chain call or a select item. By C1 such a span runs from the start of the first token
the parser consumed to the end of the last one; it is never the end-of-input span `len..len + 1`. Its ends are
therefore char boundaries of `src` (L3) and at most `|src|`. Call this the span fact.

| Site | Why it cannot panic |
|---|---|
| `parser.rs::lex`, `src[code.end..span.start]` | the proof of S1 |
| `parse_with_deprecations`, `len..len + 1` | `len ≤ isize::MAX` |
| `cut_deep_parens`, `open += 1`, `truncate` | `open ≤ 512`; `truncate` takes any length |
| `nested_expr`, `fold_chain`, `depth + 1`, `parens + 1` | each count is at most the number of tokens |
| `chain_call`, `at + 1` | `at` is a position in `args`, so less than its length |
| `token.rs::block_comment`, `bump`, `end + 2` | the callback, under S1; `end + 2` is at most the input's length |
| `token.rs`, `StringLit` callback, `s[1..s.len()-1]` | `s` matches `"[^"]*"`: `len ≥ 2`, both ends are the ASCII `"` |
| `removed.rs::removed_when`, `split_at(leading)` | `leading` counts a prefix of the same list; text is read with `src.get` |
| `removed.rs::legacy_transitions`, `swap(0, 1)` | after a slice pattern of three |
| `removed.rs::fold_entity_argument`, `splice(1..3, …)` | after a slice pattern of at least three |
| `removed.rs::legacy_rule_scope`, `insert(0, …)`, `splice(0..0, …)` | valid at any length |
| `format.rs::format_ast`, `index - 1` | guarded by `index > 0` |
| `format.rs::blank_line_between`, `items[prev]`, `[prev + 1]` | `prev + 1 = index < items.len() = ast.items.len()` |
| `format.rs::source_blank_after`, `src[at..]` and the subtraction | `at` is an item's or a comment's end (span fact) plus ASCII spaces and tabs; a trimmed suffix is no longer than the string |
| `format.rs::place_comment`, `src[comment.span]`, `src[anchor..start]` | lexer span; called only with `anchor ≤ start`, and each anchor is a token's start, or `instance.span.end - 1`, the start of the closing `}` |
| `format.rs::place_comment`, `items[item][line]`, `items[item][0]` | `(item, line)` comes from enumerating `items`, and `item` from `position` over `ast.items`, which has as many entries. Every item has a line: an instance has its header, and every other item prints text that does not start with a newline, which `lines_outside_strings` keeps |
| `format.rs::blank_line_follows`, `src[end..]`, `rest[..rest.len() - rest.trim_start().len()]` | `end` is a comment's end (lexer span) or the `at` of `source_blank_after`; `trim_start` removes whole chars |
| `format.rs::instance_lines`, `description[1..]`, `lines[0]`, `lines.len() - 1`, `span.end - 1`, `p.len() + 1`, the sum of the widths | the line starts with two ASCII spaces; the header is line 0; an instance's span holds at least three tokens; each term is the length or the width of a string the call holds |
| `format.rs::meta_value`, `borrow_mut`, `remove(at)` | the one borrow ends with the call, which borrows nothing else; `at` comes from `position` |
| recursions over `Expr` | at most 256 deep, by (b) |
| chumsky `Repeated`, "consumed no inputs" | Lemma 1 |
| chumsky `choice`, `alt.unwrap()` | fires only for an empty choice; each `choice` of the crate is a non-empty tuple, or the `Vec` of `metadata.rs::CLAUSES`, which is not empty |
| chumsky `SeparatedBy`, `assert!(at_least <= at_most)` | the crate never sets `at_most` |
| chumsky `recursive`, "used before being defined", "defined more than once" | `recursive(\|expr\| …)` defines its parser once, when it is built, before any parse |
| chumsky `Parser::parse`, `expect` | the crate calls `parse_recovery` |

The rest of chumsky's internal `unwrap`s, such as `Or`'s merge of two errors, are part of C1.
The crate's own rows are the 42 sites that clippy's `indexing_slicing`, `string_slice`,
`unwrap_used`, `expect_used`, `panic`, `unreachable` and `arithmetic_side_effects` lints flag in
the library (30 in `format.rs`, 9 in `parser.rs`, 3 in `token.rs`), and the `Vec` and `RefCell`
methods that can panic, which the lints do not flag. Two more lint sites, in
`parse_error.rs::format_expected_set`, are not reached from `parse` or `format_source`. ∎

**Evidence.** P-full (above), relative to L1 to L3, C1 and C2.

U, termination and panics: `tests/totality.rs::token_soup_terminates_without_panicking` runs
1,500 sequences of fewer than 40 grammar words and junk tokens.
`::truncated_and_mutated_samples_terminate_without_panicking_shard_0` to `_shard_5`, the files
in shards by path, run a prefix and a mutation of every sample and corpus file under 20 KB, where
a mutation deletes, duplicates or replaces a run of bytes.
`::truncated_and_mutated_large_samples_terminate_without_panicking` runs three
prefixes and three mutations of every file of 20 KB or more. Each call runs under a 20-second
watchdog, so a hang fails the test.

U, the stack: each test of `tests/depth_limit.rs` but the scan of the shipped models runs on an 8 MiB thread and parses and drops the AST, and prints it where the input is within the limit.

- `::an_and_chain_at_the_limit_parses_and_one_past_it_is_an_error` and
  `::an_or_chain_at_the_limit_parses_and_one_past_it_is_an_error` test chains of 256 and 257.
- `::parentheses_at_the_limit_parse_and_one_pair_past_it_is_an_error` tests 256 and 257 pairs,
  and `not (` nested 255 and 256 deep.
- `::depth_adds_up_across_parentheses_and_both_operators` tests an `and` chain inside an `or`
  chain.
- `::a_chain_of_four_thousand_is_an_error_not_a_stack_overflow` tests chains of 4,000, in a
  property and in a `@check`, with the declaration after the error still read.
- `::a_million_parentheses_are_an_error_not_a_stack_overflow` checks the cut and where its
  error is.
- `::every_production_with_an_expression_reports_one_past_the_limit` covers every production
  that holds an expression: a chain of 257 in each side of `leads_to` and `precedes`, in
  `eventually`, `can_reach`, `stable` and `unchanged(..).when`, a `not` 256 deep in `always`,
  and both in `@check` and `@derived`. Each reports the error, reads the declarations after
  it, and keeps nothing deeper than 256.
- `::every_shipped_model_is_far_below_the_limit` covers every sample, skill and corpus model.
  It asserts a depth of at most an eighth of the limit; the deepest expression is 3 levels deep and the deepest nesting of parentheses is 3, both in
  `skills/rdra-ish-verify/samples/temporal_along.rdra`.
- `cli/tests/check_cli.rs::a_chain_past_the_nesting_limit_is_a_syntax_error_not_a_crash` runs
  `check` and `fmt` on a chain of 4,000. Both exit 1 with the nesting error, which `check`
  places at the expression.
- `cli/tests/check_cli.rs::a_chain_at_the_nesting_limit_is_checked` runs `check` and `verify`
  on a chain of 256. Both exit 0.
- `cli/tests/check_cli.rs::a_chain_at_the_nesting_limit_is_checked_from_a_one_mib_thread` runs
  `check` and `verify --no-prove` on that chain from a 1 MiB thread, through
  `cli/src/lib.rs::on_tool_stack`. Both decide it. In a debug build, `check` run with
  `run_from` on the 1 MiB thread itself overflows it.
- `cli/tests/check_cli.rs::the_tool_stack_holds_sixteen_times_the_walks_at_the_nesting_limit`
  runs the same two commands on that chain on a thread of a sixteenth of
  `core-root/stack.rs::STACK_SIZE`, without `on_tool_stack`. Both decide it.

Three planted faults, run by hand, are caught:

- `fold_chain` building past the limit: the chain tests fail, and so does the CLI's test of the
  chain of 4,000: `check` and `fmt` exit 0 on it, where the test wants the syntax error.
- No `cut_deep_parens`: the million-parentheses test fails after 19 s, where it passes in 0.2 s.
  Unbounded, the parse held 51 GB.
- chumsky without `stacker`: 256 nested pairs overflow the 8 MiB thread in a debug build.

The stack the walks run on: every thread that works on a model has
`core-root/stack.rs::STACK_SIZE`, 64 MiB of reserved address space, whatever stack the OS gives
the process's first thread (1 MiB on Windows, 8 MiB on Linux and macOS). The CLI runs its
command on such a thread (`cli/src/lib.rs::on_tool_stack`). The language server answers
requests on one and runs its runtime's workers and blocking threads with the same size
(`lsp/src/lib.rs::run_stdio`). The workers of exploration, of `verify`'s passes and of the proof
start through `core-root/stack.rs::spawn_scoped`. The only threads with Rust's default stack read a child
process's output, line by line or a stream whole, and walk no expression.

Why 256, and why 64 MiB: with the check disabled, an `and` chain overflows an 8 MiB stack in a
debug build of `check` at between 2,000 and 2,500 operands, at most about 4 KiB per level.
Measured on the limit itself, in a debug build on macOS arm64, the least stack on which `check`
decides an `or` chain is 759 KiB up to 160 operands, where a part of the run that does not
depend on the chain is the deepest. From there it grows to
1,079 KiB at 256, about 3.3 KiB per operand on average. `verify --no-prove` takes 1,095 KiB at 256, and `fmt` 759 KiB. So the deepest
walk at the limit takes about 1.1 MiB in a debug build: a sixteenth of `STACK_SIZE` holds it.
Every sample, skill and corpus model stays at depth 3 or less, far below the limit.

A: L1 to L3, C1 and C2.

### S3: a syntax error stops every command that reads the model

**Claim.** (a) A parse with no error covers its input: every token lies in the span of some
top-level item. (b) If `parse` reports an error for any file of a model, `verify`, `check`,
`states`, `refines`, `export`, `codegen`, `csv`, `next`, `diagram`, `list` and `lint` exit with a
failure and print no verdict, and `fmt` fails on the file. Only the language server goes on, by
design: it shows the errors in the editor and serves the items recovery kept. `files` reads no
model: it prints the paths the inputs load.

**Argument.** (a) `root_parser` is `item* EOF`. With no error, recovery never ran, so the items
consumed every token up to the end. (b) `core-root/resolver.rs::take_parsed` turns every parse
error into an error diagnostic (`RdraError::SyntaxError`). `verify`, `states`, `export`, `codegen`,
`csv`, `next`, `diagram` and `list` load the model with `cli/src/load.rs::load_clean` (the last
two through `cli/src/session.rs::Session::load`), which refuses any error diagnostic ("model has
errors; refusing to continue"). `check` stops before exploring ("the model did not load, so
nothing was explored"), `refines` before checking, for its own model ("the model did not load, so nothing was
checked") and for the one it refines ("the refined model <path> did not load"), both through
`cli/src/refines_cmd.rs::loaded`, and `lint`
lists the error and exits with a failure; beside the error it still prints its coverage score,
its stage readiness and the findings it computes on the best-effort model
(`core-root/lint/mod.rs::lint_issues`). `fmt` stops with the parse errors at the first file
`format_source` refuses (`cli/src/fmt_cmd.rs::run_fmt`). The model a `refines(...)` or
`overlays(...)` block names is another model, which `verify` loads apart from its own: when it
has an error, `verify` checks every check of its own model itself and prints that the refined
model does not load (`cli/src/verify/refined.rs::decide`).

**Evidence.** P-full (above, a reading of the code). R: every run refuses on a syntax error.
U: `tests/lexer_tiling.rs::every_token_of_an_error_free_parse_is_in_an_item` (every error-free
sample and corpus file); `cli/tests/verify_cli.rs::a_syntax_error_refuses_the_run_and_prints_no_verdict`,
a model whose one rule lacks its closing parenthesis, where a run that dropped the rule would
print `ok`.

### S4: the printer is a right inverse of the parser

**Claim.** For every AST `a` that `parse` returns without an error, `parse(format_ast(a))` returns
no error and an AST equal to `a` up to source spans and the order of `bare_values`. `format_source`
is idempotent on every input it accepts.

The code departs from the first sentence on two inputs, which the generator below does not
draw (it sets no field source, and each slot once, quoted). (1) An `input` or `derived` clause on an instance of a kind other than `field` is kept as
the field source (`metadata.rs::Metadata::collect`, `Slot::FieldSource`) and printed as
`source` (`format.rs::format_field_metadata`), which such a kind reads back as a requirement's
source (`Slot::Source`): `actor A "A"` with `input x` prints `source x`, another AST. (2) A
slot that holds one value keeps the last clause written for it, while every value written
without quotes keeps its `bare_values` entry: `requirement R "R"` with `priority a` and then
`priority b` prints `priority b` alone, whose AST has one `bare_values` entry where the parsed
one has two.

**Argument.** The printer writes each production in the form the grammar reads, with every
operand of `and`, `or` and `not` in parentheses, every string between quotes, and each choice
written so that the alternative the parser tries first is the one meant. An expression of depth
`d` prints inside at most `d - 1` nested parentheses, so the printed expression is within the
nesting limit of S2 whenever the parsed one was. This is a reading; the evidence below checks it.

**Evidence.** D: `tests/roundtrip_generated.rs::every_generated_ast_prints_to_text_that_parses_back_to_it`
(main only) generates 3,000 programs from a seeded generator, prints each with `format_ast`, parses it, and
compares the ASTs. The test asserts that the generator reached every production in the list it
checks: every item kind, both declaration bodies, `@per`, the enum and named column types, every annotation (`@soft_delete`, `@history`, `@tenant` and `@version` counted as one), both
column-expression forms, every operand, every comparison operator and both memberships, `not`,
`and` and `or`, both marks, every predicate-argument form, typed, dotted and plain references,
chain calls with bare kind words, braces of one and of several entities ending an `.along`,
kind words used as names, and all seven temporal formulas.
Two planted faults, run by hand, are caught: the printer writing `a or b` without parentheses
(an AST that parses back as another one) and `predicate_arg` trying a plain reference before a
transition (a printed transition that no longer parses). `tests/fmt_samples.rs::fmt_keeps_every_sample_the_same_model_and_is_idempotent`
(main only) checks the same property, with comments, bare metadata values and idempotence, on
every sample and skill file. The generator draws a third of its identifiers at random
(`[A-Za-z_][A-Za-z0-9_]{0,7}`, none of the words with a role of their own). It draws no
`offset`: every comparison it builds has none. The printed form of an offset is checked by
`parser/tests.rs::sets_reads_an_offset_after_its_right_operand`, where `format_source` returns
`sets(Visit, Counter.n == Counter.n + 1)` and `sets(Visit, Counter.n == Counter.n - 12)` as
written.

`tests/roundtrip_generated.rs::format_source_keeps_bare_values_and_comments_and_is_idempotent_shard_0` to `_shard_5` add
what `format_ast` never writes from a generated AST: they print 1,500 generated programs, unquote
metadata values that are a word or a number, and put block and line comments in the whitespace
between tokens; then each shard takes every sixth program, on which `format_source` must keep the declarations and the comments, and be idempotent. Two
cases it holds the printer to: a comment trailing a predicate or property whose string spans
lines is written after the string's last line, not inside the string, where it would change
the value (`format.rs::place_comment`); and of two equal values of one clause, one bare and
one quoted, one is written bare and one quoted (`format.rs::meta_value`). It compares the
comments as a multiset: a comment inside an item printed on several lines goes above the item,
ahead of one that trails its first line, so their order can change.

### S5: the grammar is written down

**Claim.** The grammar above, with the side conditions, describes the language that
`parse_with_deprecations` accepts without an error, production by production.

**Argument.** Each production was written from the code that implements it; a production with
a name at its right names the function.

**Evidence.** D, both directions: `tests/grammar_conformance.rs` reads the grammar block of this
document and runs it as a PEG over the tokens of `lex` (memoized; `removed` always fails), so the
text above is the oracle. `::every_error_free_sample_is_in_the_written_grammar`: every sample and
corpus file the parser accepts, the grammar accepts.
`::the_parser_and_the_written_grammar_agree_on_generated_and_mutated_inputs_shard_0` to
`_shard_2`, each every third of 1,200 programs generated from the grammar above, each with three one-token mutations (each a deletion, a
duplication or an insertion, about half of the insertions punctuation); on each, the parser accepts only what the
grammar accepts, and an input the grammar accepts either parses with no error or has an error
that is a side condition (`Simple::custom`). Every production is used by an input both accept,
in each shard. Each shard also judges two written inputs: `holds(C, A.x in (1, 2)).along(S, G,
{A, B}).role(r)`, since no generated chain call is named `along` and a generated membership
seldom parses, and `sets(U, A.x == A.x - 1)`, since no generated predicate is named `sets`, the
one call whose second argument keeps an `offset`.
A planted fault, a trailing comma allowed in `in (...)`, is caught. Points of the grammar the
test holds this document to: a cardinality side `1` is an integer token, not a word; `in (...)`
and a column's type arguments take no trailing comma and may be empty; `PATHWORD` admits
`property`. `::a_side_condition_names_its_rule_when_more_input_follows` holds seven cases of the
side conditions that are a `validate` (those of `chain`, `@end`, `Enum` and a quoted `@check`)
to their own message when more input follows (see "Side conditions").

### S6: a legacy form is named and read as its current form

**Claim.** A predicate call in a legacy form `legacy_predicate` rewrites (a `Detect::Predicate`
row of `removed.rs::LEGACY_FORMS`) is an error that names the call in its current form, and the
AST holds the call rewritten to that form, so the rest of the file is read as the user meant.
Such a call is kept as written, with an error that names the form to write, when the rewrite
has nothing to fill in: a rule without its entity whose conditions name none, and a
three-argument `maps_field` whose second argument is no reference or whose third names no
column. A call under a removed predicate name (`uses`, `maps_to`, `writes`: `Detect::Keyword`
rows) is an error with that word's hint (`removed.rs::migration_hint`) and builds no item, and
a top-level `when(...)` is an error that names the `invariant` to write
(`removed.rs::removed_when`) and is dropped from the AST. At this commit every legacy form is removed. A form marked
deprecated would parse to the same rewritten call with a warning instead of an error, and
`removed.rs` admits that status only for a form that a rewrite function handles.

**Argument.** `removed.rs::legacy_predicate` applies, in turn, the rewrite of every legacy form
the call is written in, and `parse_with_deprecations` replaces the call with the result and adds
the error (or, for a deprecated form, the warning).

**Evidence.** U: the unit tests of `removed.rs` (`transitions_with_the_column_first_names_the_rewrite`,
`sets_with_an_entity_argument_names_the_rewrite`, `a_call_in_two_removed_forms_names_both_and_the_line_that_loads`,
`by_that_picks_a_key_names_the_role_to_write`, `a_legacy_predicate_is_kept_in_its_rewritten_form`,
`only_a_predicate_rewrite_can_be_deprecated`). Since no form is deprecated at this commit, the
warning path has no live case.

## Related work

- **Parsing expression grammars.** Ford (2004) defines PEGs, where ordered choice makes every
  grammar unambiguous by construction: an input has at most one parse. The shadowing of a later
  alternative by an earlier one is the price, and is what S4's test looks for.
- **Verified parsers.** Jourdan, Pottier and Leroy (2012) validate an LR(1) automaton against its
  grammar in Coq for CompCert. Koprowski and Binsztok (2011) verify a PEG interpreter, TRX, in Coq.
  The CakeML compiler has a verified parser. rdra-ish has no verified parser: S1 to S3 are proved
  on paper, relative to stated contracts of logos and chumsky; S4 to S6 are tested. Nothing here is
  machine-checked.
- **Round-trip and grammar-based testing.** Checking `parse ∘ print = id` on generated trees is a
  standard property test for printers. Grammar-based fuzzing (Holler, Herzig and Zeller 2012,
  LangFuzz; Godefroid, Kiezun and Levin 2008) generates inputs from the grammar to reach deep
  into a parser. S4 combines the two, with a coverage check over the productions.

## Threats to validity

- **Assumed libraries.** S1 and S2 rest on the contracts L1 to L3 (logos) and C1 and C2
  (chumsky and stacker) stated there. A fault in either library would be a common-mode fault of
  every engine. C2's frame size is measured, not derived.
- **Memory.** S2 bounds the stack. The heap a parse takes grows with the input, and an allocation
  that fails aborts the process, as it does in any Rust program.
- **The generators' domain.** The generators draw from finite pools and bounded depths, and the
  mutations change one token. A disagreement that needs two distant changes, or a word no pool
  holds, can go unseen. The PEG reading of the grammar block is the test's own; it is short and
  matches the definitions at the top of "The grammar", but it is not verified.
- **Comment order.** `format_source` keeps every comment, but a comment inside an item printed
  on several lines can move ahead of one that trails the item's first line.
- **Metadata the print does not give back.** S4 fails on the two inputs its claim names: `input`
  or `derived` on a kind other than `field`, which `fmt` writes as `source`, and a slot of one
  value written twice whose overwritten value has no quotes. The generator of S4's test writes neither.
- **Recovery.** The best-effort AST after an error is not specified. S3 makes it irrelevant to
  verdicts, since no command gives one when there is an error. It matters to the language server
  and to the findings `lint` prints beside the error.
