//! The calculator engine: text in, value out. Pure, with no UI or storage dependencies.

mod eval;
mod format;
mod lexer;
mod parser;
mod value;

pub use eval::{AngleUnit, Settings, eval};
pub use format::decimal;
pub use value::Value;

use std::ops::Range;

/// A user-facing error with the byte span of the input it refers to.
#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub msg: String,
    pub span: Range<usize>,
}

impl Error {
    fn new(msg: impl Into<String>, span: Range<usize>) -> Self {
        Self {
            msg: msg.into(),
            span,
        }
    }
}
