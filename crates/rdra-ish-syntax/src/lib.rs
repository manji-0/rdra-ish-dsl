//! rdra-syntax: RDRA DSL lexer, parser, and AST.

pub mod ast;
pub mod format;
mod metadata;
pub mod parse_error;
pub mod parser;
pub mod removed;
mod syntax_error;
pub mod token;

pub use ast::*;
pub use format::{format_ast, format_source, FormatError};
pub use parse_error::format_parse_error;
pub use parser::{parse, parse_with_deprecations, Deprecation, Parsed};
