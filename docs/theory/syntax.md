# The syntax: lexer, parser, and printer

<!-- derived-from ../language-reference.md -->
<!-- derived-from ./claims.md#e-the-syntax -->

This document states what the syntax crate (`crates/rdra-ish-syntax`) guarantees, for rows S1 to
S6 of the [claims inventory](./claims.md#e-the-syntax). Every engine reads a model through it:
the native checker, TLC's printed modules, the z3 encoding, the reference interpreter, the
generators, and the language server. So a fault here is a common-mode fault in the sense of
[README.md, Residual risks](./README.md#residual-risks): the engines would agree on it, and no
comparison between them would show it. The guarantees below are what stands against that.

This document describes main at `63e3312d` with the changes of #625. Code is cited as `file.rs::symbol`, relative to
`crates/rdra-ish-syntax/src/` unless the path starts with `cli/` (`crates/rdra-ish-cli/`) or
`core-root/` (`crates/rdra-ish-core/src/`).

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
2. **Parsing** (`parser.rs::root_parser`). A chumsky 0.9 parser reads the token stream as a
   sequence of items, followed by the end of input. On an error it recovers: it skips tokens
   and retries an item a token later (`skip_then_retry_until`). An unfinished last item, as while
   a file is typed, is dropped and the items before it are kept (`parser.rs::salvage_parser`).
3. **Post-parse checks.** A removed top-level `when(...)` is an error (`removed.rs::removed_when`).
   A call in a legacy form is rewritten to its current form, with a warning for a deprecated
   form or an error for a removed one (`removed.rs::legacy_predicate`). An empty `in ()` is an
   error (`parser.rs::empty_sets`). Each lexer error becomes a parse error.
4. **Result.** The AST is best-effort: on an error it holds what recovery kept. The errors are
   what callers must act on, and claim S3 says what they do.

`format.rs::format_ast` prints an AST back to canonical source, and `format.rs::format_source`
parses and prints.

## The tokens

Whitespace is `[ \t\r\n]+` and is skipped. The other lexemes, longest match first, then the
earlier definition on a tie (logos):

| Class | Lexeme |
|---|---|
| Comment | `//[^\n]*`, and `/*` up to and including the first `*/` (`token.rs::block_comment`) |
| Keywords | `module`, `import`, `as`, the 25 kind words (`actor` … `condition`), `property`, `and`, `or`, `not`, `now` |
| Type words | `Int`, `String`, `Money`, `DateTime`, `Date`, `Bool`, `Decimal`, `Enum` |
| Annotations | `@pk`, `@unique`, `@index`, `@check`, `@null`, `@default`, `@label`, `@soft_delete`, `@history`, `@tenant`, `@derived`, `@end`, `@generated`, `@on_update`, `@version` |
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
token with that text, which the grammar reads as a word only in that position. Each production
names the function of `parser.rs` (or `metadata.rs`) that implements it.

```
file         ← item* EOF                                         root_parser
item         ← module / import / property / instance / removed / predicate     item
module       ← "module" dotted                                   module_decl
dotted       ← PATHWORD ("." PATHWORD)*                          dotted_name
import       ← "import" dotted ( "." "{" sep(select, ",") "}"    import_decl
                               / "as" IDENT )?
select       ← IDENT ("as" IDENT)?                               select_item

instance     ← KIND IDENT STRING description? clause* body?      instance_decl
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
chain        ← "." IDENT "(" sep(arg / ("actor" / "system"), ",") ")"           chain_call
arg          ← (mark / comparison) / transition / card / (STRING / qref) / INT   predicate_arg
qref         ← KIND "::" IDENT / IDENT ("." IDENT)*              qref
transition   ← (IDENT / "(" IDENT ("," IDENT)* ")") "->" IDENT   transition_arg
card         ← side ":" side                                     card_arg
side         ← INT ".." (INT / "*") / 'N' / 'M' / "1"
mark         ← IDENT "." ( 'in_run' "(" IDENT ("," INT)? ")"     mark_call
                         / 'raised' "(" IDENT ")" )

logical      ← andexpr (("or" / "\/") andexpr)*                  logical_expr
andexpr      ← notexpr (("and" / "/\") notexpr)*
notexpr      ← ("not" / "~") atom / atom
atom         ← comparison / "(" logical ")"
comparison   ← operand ( cmpop operand / membership )            comparison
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
  could read it, but the order also keeps `removed` before `predicate`, so a removed word is
  never read as a predicate name.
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
  followed by `.when(p)` is the formula's condition, never a chain call.

Claim S4's test checks the order mechanically: a production that an earlier alternative shadowed
would print to text that parses back to another AST.

## Side conditions

The parser rejects some inputs the grammar above admits, with an error that names the rule
(`Simple::custom`). They are part of the language. Each check but the ones of `instance` is a
`validate`, which keeps the parse and adds the error beside it, so the error is reported even
when more of the file follows; a `try_map` that failed the parse let a later token's
"unexpected" error stand in its place (claim S5's test found five such checks).

| Where | Rejected | Code |
|---|---|---|
| `@end(...)` | an empty list | `parser.rs::annotation` |
| `@check(...)`, `@derived(...)` | a quoted expression (the form of earlier versions) | `parser.rs::expr_annotation` |
| `Enum(...)` | no value | `parser.rs::col_type` |
| `instance` | a `variation` without values, with columns, or with a value twice; values on any other kind | `parser.rs::instance_decl`, `check_variation_values` |
| `instance` | `baseline` on a kind other than `goal`; `slo`, `availability`, `resilience`, `audit`, `logging`, `retention`, `privacy` on a `goal` | `parser.rs::check_goal_metadata` |
| `clause` | `acceptance` and `acceptance criteria` (removed spellings) | `metadata.rs::metadata_clause` |
| `chain` | `actor` / `system` as a bare word outside `.caller(...)`; a bare integer outside `.counted`, `.at_most`, `.at_least`, `.exactly` | `parser.rs::chain_call` |
| `membership` | `in ()`, an empty list | `parser.rs::empty_sets` |
| `predicate` | a removed top-level `when(...)`; a call in a removed legacy form | `removed.rs::removed_when`, `legacy_predicate` |

A call in a legacy form is rewritten to its current form in the AST as well, so the rest of the
file is read as meant (claim S6).

## Claims S1 to S6

### S1: the lexer tiles its input

**Claim.** For every string `src`, the spans of `lex(src).tokens`, `lex(src).comments` and
`lex(src).errors` are non-empty, pairwise disjoint, and in source order when sorted, and every
byte of `src` outside them is whitespace (`[ \t\r\n]`).

**Argument.** logos scans from the current position: it skips a match of the whitespace pattern,
or emits the longest match of a token pattern, or emits an error for the characters at the
position that start no token, and continues after what it consumed. `lex` puts each emitted
item into exactly one of the three lists. So the emitted spans and the skipped whitespace
partition the input, given that logos behaves as documented (an assumption; the crate does not
verify logos). An unclosed string or block comment is no token: what logos read of it is an
error.

That logos lexes as `token.rs` declares is checked against a reference: on an input logos lexes
without an error, its tokens and comments are those of the longest match of the declarations,
the literal on a tie, and logos reports an error on exactly the inputs where that reading meets
a byte no lexeme matches.

**Evidence.** P-sketch (above), relative to logos. D: `tests/lexer_tiling.rs::every_byte_is_whitespace_or_in_one_token_comment_or_error`
checks the property on 20,000 strings built from pieces of every token class, both comment
forms, unclosed strings and comments, characters no token matches, and multi-byte text;
`::every_sample_file_tiles` on every `.rdra` file of the samples and the engine corpus.
`::logos_agrees_with_a_reference_lexer_of_the_declarations` compares logos with a lexer that
reads the literal tokens from the `#[token]` attributes of `token.rs` and implements its
patterns by hand, on 20,000 generated strings, every one- and two-character string of
printable ASCII, and every sample file; `::the_declarations_are_the_ones_the_reference_implements`
fails when a pattern of `token.rs` changes. The comparison found the block-comment pattern
`/\*([^*]|\*[^/])*\*/` of earlier versions reading `**/` as `*` `*` and a body `/`: a comment
written `/** note **/` ran on to the next `*/` and swallowed the declarations between, with no
error. Under the corrected pattern `/\*([^*]|\*+[^*/])*\*+/`, logos 0.14 rejected `/* a * b */`,
so the block comment is now a callback that scans to the first `*/`
(`::a_block_comment_ends_at_its_first_star_slash`).

### S2: parsing terminates without panicking

**Claim.** For every string `src`, `parse(src)` and `format_source(src)` return, and do not panic.

**Argument.** Termination: lexing is one pass. In the grammar, every repetition's body consumes at
least one token when it succeeds: `item`, `column`, `annotation`, `clause`, `varvalue`, `chain`,
and the tails of `dotted`, `qref`, `logical` and `andexpr` each start with a token of their own,
and every element of a `sep` list does too. The one recursion, `logical`, recurs only inside
`atom` after a `(`, so each recursive call starts at a later token. Recovery skips at least one
token before it retries (`skip_then_retry_until`), and `salvage_parser` drops the rest of the
input at the last unfinished item. So every loop advances through a finite stream. Backtracking
can make the work exponential in the nesting depth, but it stays finite. No-panic: the parser
indexes no slice except through spans its own lexer produced, and `format_ast` indexes
`ast.source` with the spans of the parse that produced `ast`. Both rest on chumsky 0.9 behaving
as documented.

**Evidence.** P-sketch (above), relative to chumsky and logos. D: `tests/totality.rs::token_soup_terminates_without_panicking`
(1,500 sequences of up to 40 grammar words and junk tokens), `::truncated_and_mutated_samples_terminate_without_panicking`
(a prefix and a mutation of every sample and corpus file under 20 KB: a deleted, duplicated, or
replaced run of bytes), `::truncated_and_mutated_large_samples_terminate_without_panicking`
(three prefixes and three mutations of every file of 20 KB or more). Each call runs under a
20-second watchdog, so a hang fails the test.

### S3: a syntax error stops every command that reads the model

**Claim.** (a) A parse with no error covers its input: every token lies in the span of some
top-level item. (b) If `parse` reports an error for any file of a model, `verify`, `check`,
`states`, `export`, `codegen`, `csv`, `next` and `lint` exit with a failure and print no verdict.
Only the language server goes on, by design: it shows the errors in the editor and serves the
items recovery kept.

**Argument.** (a) `root_parser` is `item* EOF`. With no error, recovery never ran, so the items
consumed every token up to the end. (b) `core-root/resolver.rs::take_parsed` turns every parse
error into an error diagnostic (`RdraError::SyntaxError`). `verify`, `states`, `export`, `codegen`,
`csv` and `next` load the model with `cli/src/load.rs::load_clean`, which refuses any error
diagnostic ("model has errors; refusing to continue"). `check` stops before exploring ("the model
did not load, so nothing was explored"), and `lint` exits with a failure.

**Evidence.** P-full (above, a reading of the code). R: every run refuses on a syntax error.
D: `tests/lexer_tiling.rs::every_token_of_an_error_free_parse_is_in_an_item` (every error-free
sample and corpus file); `cli/tests/verify_cli.rs::a_syntax_error_refuses_the_run_and_prints_no_verdict`,
a model whose one rule lacks its closing parenthesis, where a run that dropped the rule would
print `ok`.

### S4: the printer is a right inverse of the parser

**Claim.** For every AST `a` that `parse` returns without an error, `parse(format_ast(a))` returns
no error and an AST equal to `a` up to source spans and the order of `bare_values`. `format_source`
is idempotent on every input it accepts.

**Argument.** The printer writes each production in the form the grammar reads, with every
operand of `and`, `or` and `not` in parentheses, every string between quotes, and each choice
written so that the alternative the parser tries first is the one meant. This is a reading; the
evidence below checks it.

**Evidence.** D: `tests/roundtrip_generated.rs::every_generated_ast_prints_to_text_that_parses_back_to_it`
generates 3,000 programs from a seeded generator, prints each with `format_ast`, parses it, and
compares the ASTs. The test asserts that the generator reached every production in the list it
checks: every item kind, both declaration bodies, every column type, every annotation, both
column-expression forms, every operand, every comparison operator and both memberships, `not`,
`and` and `or`, both marks, every predicate-argument form, typed, dotted and plain references,
chain calls with bare kind words, kind words used as names, and all seven temporal formulas.
Two planted faults, run by hand, are caught: the printer writing `a or b` without parentheses
(an AST that parses back as another one) and `predicate_arg` trying a plain reference before a
transition (a printed transition that no longer parses). `tests/fmt_samples.rs::fmt_keeps_every_sample_the_same_model_and_is_idempotent`
checks the same property, with comments, bare metadata values and idempotence, on every sample
and skill file. The generator draws a third of its identifiers at random
(`[A-Za-z_][A-Za-z0-9_]{0,7}`, none of the words with a role of their own).

`::format_source_keeps_bare_values_and_comments_and_is_idempotent` adds what `format_ast` never
writes from a generated AST: it prints 1,500 generated programs, unquotes metadata values that
are a word or a number, and puts block and line comments in the whitespace between tokens; then
`format_source` must keep the declarations and the comments, and be idempotent. It found two
faults of the printer, now fixed: a comment trailing a predicate or property whose string spans
lines was written inside the string, after its first line, and changed the value; and of two
equal values of one clause, one bare and one quoted, both were written bare. It compares the
comments as a multiset: a comment inside an item printed on several lines goes above the item,
ahead of one that trails its first line, so their order can change.

### S5: the grammar is written down

**Claim.** The grammar above, with the side conditions, describes the language that
`parse_with_deprecations` accepts without an error, production by production.

**Argument.** Each production names the function that implements it, and was written from it.

**Evidence.** D, both directions: `tests/grammar_conformance.rs` reads the grammar block of this
document and runs it as a PEG over the tokens of `lex` (memoized; `removed` always fails), so the
text above is the oracle. `::every_error_free_sample_is_in_the_written_grammar`: every sample and
corpus file the parser accepts, the grammar accepts.
`::the_parser_and_the_written_grammar_agree_on_generated_and_mutated_inputs`: 1,200 programs
generated from the grammar above, each with three one-token mutations (a deletion, a
duplication, an insertion, half of them punctuation); on each, the parser accepts only what the
grammar accepts, and an input the grammar accepts either parses with no error or has an error
that is a side condition (`Simple::custom`). Every production is used by an input both accept.
A planted fault, a trailing comma allowed in `in (...)`, is caught. The test found four places
where this document was wrong (a cardinality side `1` is an integer token, not a word; `in (...)`
and a column's type arguments take no trailing comma and may be empty; `PATHWORD` admits
`property`), and five side conditions whose error was lost (see "Side conditions").
`::a_side_condition_names_its_rule_when_more_input_follows` keeps the last fixed.

### S6: a legacy form is named and read as its current form

**Claim.** A predicate call in a legacy form (`removed.rs::LEGACY_FORMS`) is an error that names
the call in its current form, and the AST holds the call rewritten to that form, so the rest of
the file is read as the user meant. At this commit every legacy form is removed. A form marked
deprecated would parse to the same rewritten call with a warning instead of an error, and
`removed.rs` admits that status only for a form that a rewrite function handles.

**Argument.** `removed.rs::legacy_predicate` applies, in turn, the rewrite of every legacy form
the call is written in, and `parse_with_deprecations` replaces the call with the result and adds
the error (or, for a deprecated form, the warning).

**Evidence.** D: the unit tests of `removed.rs` (`transitions_with_the_column_first_names_the_rewrite`,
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
  The CakeML compiler has a verified parser. rdra-ish has no verified parser: S1 to S6 are argued
  and tested, not proved.
- **Round-trip and grammar-based testing.** Checking `parse ∘ print = id` on generated trees is a
  standard property test for printers. Grammar-based fuzzing (Holler, Herzig and Zeller 2012,
  LangFuzz; Godefroid, Kiezun and Levin 2008) generates inputs from the grammar to reach deep
  into a parser. S4 combines the two, with a coverage check over the productions.

## Threats to validity

- **Assumed libraries.** S1 and S2 rest on logos and chumsky behaving as documented. A fault in
  either would be a common-mode fault of every engine.
- **The generators' domain.** The generators draw from finite pools and bounded depths, and the
  mutations change one token. A disagreement that needs two distant changes, or a word no pool
  holds, can go unseen. The PEG reading of the grammar block is the test's own; it is short and
  matches the definitions at the top of "The grammar", but it is not verified.
- **Comment order.** `format_source` keeps every comment, but a comment inside an item printed
  on several lines can move ahead of one that trails the item's first line.
- **Recovery.** The best-effort AST after an error is not specified. S3 makes it irrelevant to
  verdicts, since no command gives one when there is an error. It matters to the language server
  only.
