//! The error the grammar's parsers carry while they run. Chumsky merges the errors of every
//! alternative that fails at one position, on a parse that succeeds too, and its `Simple`
//! holds the expected tokens in a hash set: filling those sets took most of the time to parse
//! a model. No parser reads the expected tokens, so they change no parse, only its messages:
//! [`parse_recovery`] leaves them out, and parses again with them when there is an error to
//! report.

use std::cell::Cell;

use chumsky::error::{Error, Simple};
use chumsky::{Parser, Stream};

use crate::ast::{Span, Spanned};
use crate::token::Token;

thread_local! {
    /// Whether an error made on this thread keeps its expected tokens.
    static KEEP_EXPECTED: Cell<bool> = const { Cell::new(true) };
}

/// `parser.parse_recovery` on `tokens`, whose input ends at `len`.
pub(crate) fn parse_recovery<O>(
    parser: impl Parser<Token, O, Error = SyntaxError>,
    len: usize,
    tokens: &[Spanned<Token>],
) -> (Option<O>, Vec<Simple<Token>>) {
    let parse = |keep_expected: bool| {
        KEEP_EXPECTED.set(keep_expected);
        parser.parse_recovery(Stream::from_iter(len..len + 1, tokens.iter().cloned()))
    };
    if let (Some(out), errors) = parse(false) {
        if errors.is_empty() {
            return (Some(out), Vec::new());
        }
    }
    let (out, errors) = parse(true);
    (out, errors.into_iter().map(Simple::from).collect())
}

#[derive(Clone, Debug)]
pub(crate) struct SyntaxError {
    span: Span,
    reason: Reason,
    /// `None` is the end of input. A token may repeat; the `Simple` drops the repeats.
    expected: Vec<Option<Token>>,
    found: Option<Token>,
}

#[derive(Clone, Debug)]
enum Reason {
    Unexpected,
    Unclosed { span: Span, delimiter: Token },
    Custom(String),
}

impl SyntaxError {
    pub(crate) fn custom(span: Span, message: impl ToString) -> Self {
        SyntaxError {
            span,
            reason: Reason::Custom(message.to_string()),
            expected: Vec::new(),
            found: None,
        }
    }
}

impl Error<Token> for SyntaxError {
    type Span = Span;
    type Label = &'static str;

    fn expected_input_found<Iter: IntoIterator<Item = Option<Token>>>(
        span: Span,
        expected: Iter,
        found: Option<Token>,
    ) -> Self {
        SyntaxError {
            span,
            reason: Reason::Unexpected,
            expected: match KEEP_EXPECTED.get() {
                true => expected.into_iter().collect(),
                false => Vec::new(),
            },
            found,
        }
    }

    fn unclosed_delimiter(
        unclosed_span: Span,
        delimiter: Token,
        span: Span,
        expected: Token,
        found: Option<Token>,
    ) -> Self {
        SyntaxError {
            span,
            reason: Reason::Unclosed {
                span: unclosed_span,
                delimiter,
            },
            expected: vec![Some(expected)],
            found,
        }
    }

    /// The grammar labels no parser.
    fn with_label(self, _: &'static str) -> Self {
        self
    }

    /// As `Simple::merge`: an unclosed delimiter is the reason to report, else the first.
    fn merge(mut self, other: Self) -> Self {
        if !matches!(self.reason, Reason::Unclosed { .. })
            && matches!(other.reason, Reason::Unclosed { .. })
        {
            self.reason = other.reason;
        }
        self.expected.extend(other.expected);
        self
    }
}

impl From<SyntaxError> for Simple<Token> {
    fn from(e: SyntaxError) -> Self {
        let SyntaxError {
            span,
            reason,
            expected,
            found,
        } = e;
        // `Simple` takes a set beside a message, or more than one token beside a delimiter,
        // only by a merge, which keeps the first error's reason and found token.
        let rest = |expected: Vec<_>| Simple::expected_input_found(span.clone(), expected, None);
        match reason {
            Reason::Unexpected => Simple::expected_input_found(span, expected, found),
            Reason::Custom(message) => Simple::custom(span.clone(), message).merge(rest(expected)),
            Reason::Unclosed {
                span: unclosed,
                delimiter,
            } => {
                let closer = (expected.iter().flatten().next().cloned())
                    .expect("an unclosed delimiter expects its closer");
                Simple::unclosed_delimiter(unclosed, delimiter, span.clone(), closer, found)
                    .merge(rest(expected))
            }
        }
    }
}
