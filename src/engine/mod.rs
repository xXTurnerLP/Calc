//! The calculator engine: text in, value out. Pure, with no UI or storage dependencies.

mod eval;
mod float;
mod format;
mod lexer;
mod parser;
mod paste;
#[cfg(test)]
mod props;
mod time;
mod value;
mod word;

#[cfg(test)]
pub use eval::eval;
pub use eval::{AngleUnit, Env, FUNCTIONS, MAX_BITS_CONFIRMED, Settings, eval_in, step_refs};
pub use float::{Fit, Float, Width};
pub use format::decimal;
pub use paste::normalize_paste;
pub use time::unix_time;
pub use value::Value;
pub use word::{Word, group};

use parser::{Expr, Kind};
use std::ops::Range;

/// `src` with its uses of the previous result written out using `prev` (the previous step's
/// full expression): `* 2` after `5 + 3` gives `(5 + 3) * 2`. None if `src` doesn't use it.
pub fn expand_ans(src: &str, prev: &str) -> Option<String> {
    let expr = parser::parse(&lexer::lex(src).ok()?, src.len()).ok()?;
    let mut uses = Vec::new(); // (span to replace, is a leading-operator chain)
    collect_ans(&expr, &mut uses);
    if uses.is_empty() {
        return None;
    }
    let mut prev = prev.trim();
    let mut parsed = lexer::lex(prev)
        .ok()
        .and_then(|t| parser::parse(&t, prev.len()).ok());
    // After `x = 5 + 3`, the previous result is `5 + 3`.
    if let Some(Kind::Assign { value, .. }) = parsed.as_ref().map(|e| &e.kind) {
        prev = &prev[value.span.clone()];
        parsed = Some(*value.clone());
    }
    let atomic = parsed.is_some_and(|e| {
        matches!(
            e.kind,
            Kind::Num(_) | Kind::Ident(_) | Kind::Call(..) | Kind::Step(_)
        )
    });
    let prev = if atomic {
        prev.to_string()
    } else {
        format!("({prev})")
    };

    uses.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
    let mut out = src.trim_end().to_string();
    for (span, chained) in uses {
        if chained {
            out.insert_str(span.start, &format!("{prev} "));
        } else {
            out.replace_range(span, &prev);
        }
    }
    Some(out.trim().to_string())
}

fn collect_ans(e: &Expr, out: &mut Vec<(Range<usize>, bool)>) {
    match &e.kind {
        Kind::Ans => out.push((e.span.clone(), true)),
        Kind::Ident(name) if name == "ans" => out.push((e.span.clone(), false)),
        Kind::Num(_) | Kind::Ident(_) | Kind::Step(_) => {}
        Kind::Assign { value, .. } => collect_ans(value, out),
        Kind::Unary(_, x) | Kind::Unit(x, _) | Kind::In(x, _) => collect_ans(x, out),
        Kind::Binary(_, a, b) => {
            collect_ans(a, out);
            collect_ans(b, out);
        }
        Kind::Call(_, args) => args.iter().for_each(|a| collect_ans(a, out)),
    }
}

/// `src` with the implied parentheses that people often misread written out, e.g.
/// `1 << 2 + 3` -> `1 << (2 + 3)` (R-15). None when there are none, or `src` doesn't parse.
pub fn interpretation(src: &str) -> Option<String> {
    let src = src.trim();
    let expr = parser::parse(&lexer::lex(src).ok()?, src.len()).ok()?;
    parser::reading(&expr, src)
}

/// A user-facing error with the byte span of the input it refers to.
#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub msg: String,
    pub span: Range<usize>,
    /// Set when the only problem is the result's size: it would have about this many digits.
    /// Evaluating again with `max_bits` raised to `MAX_BITS_CONFIRMED` computes it (R-10).
    pub too_large: Option<u64>,
}

impl Error {
    fn new(msg: impl Into<String>, span: Range<usize>) -> Self {
        Self {
            msg: msg.into(),
            span,
            too_large: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_ans_writes_out_chains() {
        assert_eq!(expand_ans("* 2", "5 + 3").as_deref(), Some("(5 + 3) * 2"));
        assert_eq!(expand_ans("*2", "42").as_deref(), Some("42 *2"));
        assert_eq!(
            expand_ans("ans / ans", "1+1").as_deref(),
            Some("(1+1) / (1+1)")
        );
        assert_eq!(
            expand_ans("sqrt(ans)", "sqrt(2)").as_deref(),
            Some("sqrt(sqrt(2))")
        );
        assert_eq!(expand_ans("!", "5").as_deref(), Some("5 !"));
        assert_eq!(expand_ans("2 + 2", "5"), None);
        assert_eq!(expand_ans("-1", "5"), None, "leading minus is a sign");
        assert_eq!(expand_ans("* (", "5"), None, "invalid input");
    }

    #[test]
    fn expand_ans_with_assignments() {
        assert_eq!(
            expand_ans("x = * 2", "5 + 3").as_deref(),
            Some("x = (5 + 3) * 2")
        );
        assert_eq!(
            expand_ans("* 2", "x = 5 + 3").as_deref(),
            Some("(5 + 3) * 2")
        );
        assert_eq!(expand_ans("* 2", "x = 5").as_deref(), Some("5 * 2"));
        assert_eq!(expand_ans("ans + 1", "#12").as_deref(), Some("#12 + 1"));
        assert_eq!(expand_ans("x = 1", "5"), None);
        assert_eq!(
            expand_ans("in MiB", "2 GiB + 1").as_deref(),
            Some("(2 GiB + 1) in MiB")
        );
        assert_eq!(expand_ans("ans KiB", "4").as_deref(), Some("4 KiB"));
    }
}
