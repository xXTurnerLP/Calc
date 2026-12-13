//! Tokens -> AST, using a Pratt parser. Precedence follows C/Rust/Python (SPEC D-2):
//! `|` < `^` < `&` < `<< >>` < `+ -` < `* / %` < unary `- ~` < `**` < postfix `!`

use super::Error;
use super::lexer::{Op, Tok, Token, Unit};
use dashu::rational::RBig;
use std::ops::Range;

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: Kind,
    /// The whole sub-expression, so errors can point at an operand.
    pub span: Range<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Num(RBig),
    /// The previous result, implied by a leading operator (`* 2`).
    Ans,
    Ident(String),
    Unary(Op, Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    /// `#12`: the result of history step 12.
    Step(i64),
    /// `4 KiB`: a number of bytes.
    Unit(Box<Expr>, Unit),
    /// `x in MiB`: bytes as a number of that unit. Only at the top.
    In(Box<Expr>, Unit),
    /// `name = value`. Only ever the root of the tree.
    Assign {
        name: String,
        name_span: Range<usize>,
        value: Box<Expr>,
    },
}

pub fn parse(tokens: &[Token], src_len: usize) -> Result<Expr, Error> {
    let first = tokens
        .first()
        .ok_or_else(|| Error::new("empty expression", 0..0))?;
    if tokens.get(1).is_some_and(|t| t.tok == Tok::Assign) {
        let Tok::Ident(name) = &first.tok else {
            return Err(Error::new("can only assign to a name", first.span.clone()));
        };
        if tokens.len() == 2 {
            return Err(Error::new("expected a value", src_len..src_len));
        }
        let value = parse_value(&tokens[2..], src_len)?;
        return Ok(Expr {
            span: first.span.start..value.span.end,
            kind: Kind::Assign {
                name: name.clone(),
                name_span: first.span.clone(),
                value: Box::new(value),
            },
        });
    }
    parse_value(tokens, src_len)
}

/// An expression without assignment. `tokens` is not empty.
fn parse_value(tokens: &[Token], src_len: usize) -> Result<Expr, Error> {
    let mut p = Parser {
        tokens,
        pos: 0,
        src_len,
    };
    let first = &tokens[0];
    let ans = Expr {
        kind: Kind::Ans,
        span: first.span.clone(),
    };

    // A leading binary operator (or `in`) continues from the previous result. `-` and `~`
    // stay unary so typing a negative number still works.
    let mut expr = match &first.tok {
        Tok::Op(op) if infix_bp(*op).is_some() && !matches!(op, Op::Sub) => {
            p.continue_expr(ans, 0)?
        }
        Tok::Ident(w) if w == "in" => ans,
        _ => p.expr(0)?,
    };

    if let Some(t) = p
        .peek()
        .filter(|t| matches!(&t.tok, Tok::Ident(w) if w == "in"))
    {
        let in_span = t.span.clone();
        p.pos += 1;
        let Some(Token {
            tok: Tok::Unit(unit),
            span,
        }) = p.next()
        else {
            return Err(Error::new("expected a unit after 'in', like MiB", in_span));
        };
        expr = Expr {
            span: expr.span.start..span.end,
            kind: Kind::In(Box::new(expr), *unit),
        };
    }

    match p.peek() {
        None => Ok(expr),
        Some(t) if t.tok == Tok::RParen => Err(Error::new("unmatched ')'", t.span.clone())),
        Some(t) if t.tok == Tok::Ident("b".into()) => Err(Error::new(
            "bit units aren't supported: bytes are 'B'",
            t.span.clone(),
        )),
        Some(t) if t.tok == Tok::Assign => Err(Error::new(
            "can only assign to a name, as in x = 5",
            t.span.clone(),
        )),
        Some(t) => Err(Error::new(
            format!("missing operator before {}", describe(&t.tok)),
            t.span.clone(),
        )),
    }
}

/// (left, right) binding power. Left > right means right-associative.
fn infix_bp(op: Op) -> Option<(u8, u8)> {
    Some(match op {
        Op::Or => (1, 2),
        Op::Xor => (3, 4),
        Op::And => (5, 6),
        Op::Shl | Op::Shr => (7, 8),
        Op::Add | Op::Sub => (9, 10),
        Op::Mul | Op::Div | Op::Rem => (11, 12),
        Op::Pow => (16, 15),
        Op::Fact => (17, 0), // postfix
        Op::Not => return None,
    })
}

const PREFIX_BP: u8 = 13;
/// Between unary minus and `**`: `2**10 KiB` is 1 MiB, `1 GiB / 4 KiB` counts 4 KiB pages.
const UNIT_BP: u8 = 14;

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    src_len: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&Token> {
        let t = self.tokens.get(self.pos);
        self.pos += 1;
        t
    }

    fn end_span(&self) -> Range<usize> {
        self.src_len..self.src_len
    }

    fn expr(&mut self, min_bp: u8) -> Result<Expr, Error> {
        let lhs = self.primary()?;
        self.continue_expr(lhs, min_bp)
    }

    fn continue_expr(&mut self, mut lhs: Expr, min_bp: u8) -> Result<Expr, Error> {
        loop {
            let op = match self.peek() {
                Some(Token {
                    tok: Tok::Op(op), ..
                }) => op,
                Some(Token {
                    tok: Tok::Unit(unit),
                    span,
                }) if UNIT_BP >= min_bp => {
                    if matches!(lhs.kind, Kind::Unit(..)) {
                        return Err(Error::new("a value can only have one unit", span.clone()));
                    }
                    let (unit, end) = (*unit, span.end);
                    self.pos += 1;
                    lhs = Expr {
                        span: lhs.span.start..end,
                        kind: Kind::Unit(Box::new(lhs), unit),
                    };
                    continue;
                }
                _ => break,
            };
            let op = *op;
            let Some((lbp, rbp)) = infix_bp(op) else {
                break;
            };
            if lbp < min_bp {
                break;
            }
            self.pos += 1;
            let span_start = lhs.span.start;
            lhs = if op == Op::Fact {
                let end = self.tokens[self.pos - 1].span.end;
                Expr {
                    kind: Kind::Unary(op, Box::new(lhs)),
                    span: span_start..end,
                }
            } else {
                let rhs = self.expr(rbp)?;
                let end = rhs.span.end;
                Expr {
                    kind: Kind::Binary(op, Box::new(lhs), Box::new(rhs)),
                    span: span_start..end,
                }
            };
        }
        Ok(lhs)
    }

    fn primary(&mut self) -> Result<Expr, Error> {
        let end = self.end_span();
        let Some(t) = self.next() else {
            return Err(Error::new("expected a value", end));
        };
        let span = t.span.clone();
        match t.tok.clone() {
            Tok::Num(n) => Ok(Expr {
                kind: Kind::Num(n),
                span,
            }),
            Tok::Step(id) => Ok(Expr {
                kind: Kind::Step(id),
                span,
            }),
            Tok::Op(op @ (Op::Sub | Op::Not)) => {
                let operand = self.expr(PREFIX_BP)?;
                let end = operand.span.end;
                Ok(Expr {
                    kind: Kind::Unary(op, Box::new(operand)),
                    span: span.start..end,
                })
            }
            Tok::LParen => {
                let inner = self.expr(0)?;
                match self.next() {
                    Some(Token {
                        tok: Tok::RParen,
                        span: close,
                    }) => Ok(Expr {
                        kind: inner.kind,
                        span: span.start..close.end,
                    }),
                    _ => Err(Error::new("missing ')'", span)),
                }
            }
            Tok::Ident(name) => {
                if self.peek().map(|t| &t.tok) != Some(&Tok::LParen) {
                    return Ok(Expr {
                        kind: Kind::Ident(name),
                        span,
                    });
                }
                let open = self.next().unwrap().span.clone();
                let mut args = Vec::new();
                if self.peek().map(|t| &t.tok) == Some(&Tok::RParen) {
                    self.pos += 1;
                } else {
                    loop {
                        args.push(self.expr(0)?);
                        match self.next().map(|t| t.tok.clone()) {
                            Some(Tok::Comma) => continue,
                            Some(Tok::RParen) => break,
                            _ => return Err(Error::new("missing ')'", open)),
                        }
                    }
                }
                let end = self.tokens[self.pos - 1].span.end;
                Ok(Expr {
                    kind: Kind::Call(name, args),
                    span: span.start..end,
                })
            }
            tok => Err(Error::new(
                format!("expected a value, found {}", describe(&tok)),
                span,
            )),
        }
    }
}

/// The expression re-printed with the parentheses people tend to get wrong written out (R-15),
/// or None when it has none of those. Literals keep the user's spelling, and parentheses the
/// user wrote are kept.
pub fn reading(e: &Expr, src: &str) -> Option<String> {
    let mut added = false;
    let text = show(e, src, &mut added);
    added.then_some(text)
}

/// Operators whose relative precedence nobody misreads share a family.
#[derive(PartialEq)]
enum Family {
    Arith,
    Shift,
    And,
    Xor,
    Or,
}

fn family(op: Op) -> Family {
    match op {
        Op::Shl | Op::Shr => Family::Shift,
        Op::And => Family::And,
        Op::Xor => Family::Xor,
        Op::Or => Family::Or,
        _ => Family::Arith,
    }
}

/// Whether the user wrote parentheses around `e`. A parenthesised sub-expression keeps its
/// inner kind but its span grows to cover the parentheses.
fn wrapped(e: &Expr) -> bool {
    match &e.kind {
        Kind::Binary(_, a, _) | Kind::Unary(Op::Fact, a) | Kind::Unit(a, _) => {
            e.span.start < a.span.start
        }
        Kind::Unary(_, x) => e.span.end > x.span.end,
        _ => false,
    }
}

/// Whether `child` under `parent` reads differently from what many people expect: shifts and
/// bitwise ops mixed with arithmetic or with each other, `-2 ** 2`, and `2 ** 3 ** 2`.
fn surprising(parent: &Kind, child: &Expr, right: bool) -> bool {
    let Kind::Binary(c, ..) = child.kind else {
        return false;
    };
    match *parent {
        Kind::Binary(Op::Pow, ..) => c == Op::Pow && right,
        Kind::Binary(p, ..) => family(p) != family(c),
        Kind::Unary(Op::Sub | Op::Not, _) => c == Op::Pow,
        _ => false,
    }
}

fn show(e: &Expr, src: &str, added: &mut bool) -> String {
    let mut sub = |x: &Expr, right: bool| {
        let text = show(x, src, added);
        if wrapped(x) {
            format!("({text})")
        } else if surprising(&e.kind, x, right) {
            *added = true;
            format!("({text})")
        } else {
            text
        }
    };
    match &e.kind {
        Kind::Ans => "ans".into(),
        Kind::Unary(Op::Fact, x) => format!("{}!", sub(x, false)),
        Kind::Unary(op, x) => format!("{}{}", op_symbol(*op), sub(x, true)),
        Kind::Binary(op, a, b) => {
            let a = sub(a, false);
            format!("{a} {} {}", op_symbol(*op), sub(b, true))
        }
        Kind::Unit(x, u) => format!("{} {}", sub(x, false), u.name),
        Kind::In(x, u) => format!("{} in {}", sub(x, false), u.name),
        Kind::Assign {
            name_span, value, ..
        } => format!("{} = {}", &src[name_span.clone()], sub(value, false)),
        // Leaves and calls as typed. A leaf's span already includes any parentheses.
        Kind::Num(_) | Kind::Ident(_) | Kind::Step(_) | Kind::Call(..) => {
            src[e.span.clone()].to_string()
        }
    }
}

fn describe(tok: &Tok) -> String {
    match tok {
        Tok::Num(_) => "a number".into(),
        Tok::Ident(name) => format!("'{name}'"),
        Tok::Op(op) => format!("'{}'", op_symbol(*op)),
        Tok::LParen => "'('".into(),
        Tok::RParen => "')'".into(),
        Tok::Comma => "','".into(),
        Tok::Assign => "'='".into(),
        Tok::Step(id) => format!("#{id}"),
        Tok::Unit(u) => format!("'{}'", u.name),
    }
}

pub fn op_symbol(op: Op) -> &'static str {
    match op {
        Op::Add => "+",
        Op::Sub => "-",
        Op::Mul => "*",
        Op::Div => "/",
        Op::Rem => "%",
        Op::Pow => "**",
        Op::And => "&",
        Op::Or => "|",
        Op::Xor => "^",
        Op::Not => "~",
        Op::Shl => "<<",
        Op::Shr => ">>",
        Op::Fact => "!",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::lexer::lex;

    fn parse_str(src: &str) -> Result<Expr, Error> {
        parse(&lex(src).unwrap(), src.len())
    }

    /// Render the tree fully parenthesised, to check precedence and associativity.
    fn sexpr(e: &Expr) -> String {
        match &e.kind {
            Kind::Num(n) => n.to_string(),
            Kind::Ans => "ans".into(),
            Kind::Ident(name) => name.clone(),
            Kind::Unary(Op::Fact, x) => format!("({}!)", sexpr(x)),
            Kind::Unary(op, x) => format!("({}{})", op_symbol(*op), sexpr(x)),
            Kind::Binary(op, a, b) => format!("({} {} {})", sexpr(a), op_symbol(*op), sexpr(b)),
            Kind::Call(f, args) => {
                let args: Vec<_> = args.iter().map(sexpr).collect();
                format!("{f}({})", args.join(", "))
            }
            Kind::Step(id) => format!("#{id}"),
            Kind::Unit(x, u) => format!("({} {})", sexpr(x), u.name),
            Kind::In(x, u) => format!("({} in {})", sexpr(x), u.name),
            Kind::Assign { name, value, .. } => format!("{name} = {}", sexpr(value)),
        }
    }

    fn p(src: &str) -> String {
        sexpr(&parse_str(src).unwrap())
    }

    #[test]
    fn arithmetic_precedence() {
        assert_eq!(p("1 + 2 * 3"), "(1 + (2 * 3))");
        assert_eq!(p("1 - 2 - 3"), "((1 - 2) - 3)");
        assert_eq!(p("8 / 4 % 3"), "((8 / 4) % 3)");
        assert_eq!(p("(1 + 2) * 3"), "((1 + 2) * 3)");
    }

    #[test]
    fn power_binds_tighter_than_unary_and_is_right_assoc() {
        assert_eq!(p("-2 ** 2"), "(-(2 ** 2))");
        assert_eq!(p("2 ** 3 ** 2"), "(2 ** (3 ** 2))");
        assert_eq!(p("2 ** -1"), "(2 ** (-1))");
    }

    #[test]
    fn bitwise_precedence_matches_c_rust_python() {
        assert_eq!(p("1 | 2 ^ 3 & 4"), "(1 | (2 ^ (3 & 4)))");
        assert_eq!(p("x & 0xFF + 1"), "(x & (255 + 1))");
        assert_eq!(p("1 << 2 + 1"), "(1 << (2 + 1))");
        assert_eq!(p("~1 & 3"), "((~1) & 3)");
    }

    #[test]
    fn factorial_is_postfix() {
        assert_eq!(p("3!"), "(3!)");
        assert_eq!(p("-3!"), "(-(3!))");
        assert_eq!(p("2 * 3! + 1"), "((2 * (3!)) + 1)");
    }

    #[test]
    fn calls() {
        assert_eq!(p("sqrt(2)"), "sqrt(2)");
        assert_eq!(p("max(1, 2 + 3, x)"), "max(1, (2 + 3), x)");
        assert_eq!(p("pi()"), "pi()");
    }

    #[test]
    fn leading_operator_chains_from_ans() {
        assert_eq!(p("* 2"), "(ans * 2)");
        assert_eq!(p("+ 1 * 3"), "(ans + (1 * 3))");
        assert_eq!(p("<< 4"), "(ans << 4)");
        assert_eq!(p("!"), "(ans!)");
        // `-` stays a negative sign.
        assert_eq!(p("-5"), "(-5)");
    }

    #[test]
    fn spans_cover_subexpressions() {
        let e = parse_str("1 + (2 * 3)").unwrap();
        let Kind::Binary(_, _, rhs) = e.kind else {
            panic!()
        };
        assert_eq!(rhs.span, 4..11);
    }

    #[test]
    fn assignment() {
        assert_eq!(p("x = 1 + 2"), "x = (1 + 2)");
        assert_eq!(
            p("y = * 2"),
            "y = (ans * 2)",
            "chaining works on the right side"
        );
        assert_eq!(p("x = #3 * 2"), "x = (#3 * 2)");
        let e = parse_str("ab = 5").unwrap();
        let Kind::Assign { name_span, .. } = e.kind else {
            panic!()
        };
        assert_eq!(name_span, 0..2);
        let err = |s: &str| parse_str(s).unwrap_err();
        assert_eq!(err("x =").span, 3..3);
        assert_eq!(err("5 = 3").msg, "can only assign to a name");
        assert_eq!(err("x + 1 = 3").span, 6..7);
        assert_eq!(err("x = y = 3").span, 6..7, "no chained assignment");
        assert_eq!(err("x = (1 = 2)").msg, "missing ')'");
    }

    #[test]
    fn units() {
        assert_eq!(p("4KiB"), "(4 KiB)");
        assert_eq!(p("1 GiB / 4 KiB"), "((1 GiB) / (4 KiB))");
        assert_eq!(p("2 ** 10 KiB"), "((2 ** 10) KiB)");
        assert_eq!(p("-1 KiB"), "(-(1 KiB))");
        assert_eq!(p("1 GiB + 512 MiB"), "((1 GiB) + (512 MiB))");
        assert_eq!(p("(1 + 2) MB"), "((1 + 2) MB)");
        assert_eq!(p("3GiB in MiB"), "((3 GiB) in MiB)");
        assert_eq!(p("1 + 2 in KB"), "((1 + 2) in KB)");
        assert_eq!(p("in MiB"), "(ans in MiB)");
        assert_eq!(p("x = 3 GiB in MiB"), "x = ((3 GiB) in MiB)");
        let err = |s: &str| parse_str(s).unwrap_err();
        assert_eq!(err("1 KiB MiB").span, 6..9);
        assert_eq!(err("KiB").msg, "expected a value, found 'KiB'");
        assert_eq!(err("5 in").span, 2..4);
        assert_eq!(err("5 in x").msg, "expected a unit after 'in', like MiB");
        assert_eq!(err("5 in MiB in KiB").span, 9..11);
        assert!(err("8b").msg.contains("bit units"));
        assert_eq!(err("(1 in KiB)").msg, "missing ')'", "'in' only at the top");
    }

    fn reads(src: &str) -> Option<String> {
        reading(&parse_str(src).unwrap(), src)
    }

    #[test]
    fn reading_shows_surprising_precedence() {
        let r = |src: &str| reads(src).unwrap_or_else(|| panic!("no reading for {src}"));
        assert_eq!(r("1 << 2 + 3"), "1 << (2 + 3)");
        assert_eq!(r("1 + 2 << 3"), "(1 + 2) << 3");
        assert_eq!(r("x ^ y + 1"), "x ^ (y + 1)");
        assert_eq!(r("x & 0xFF + 1"), "x & (0xFF + 1)", "literals as typed");
        assert_eq!(r("a | b & c"), "a | (b & c)");
        assert_eq!(r("a & b | c"), "(a & b) | c");
        assert_eq!(r("a ^ b & c | d"), "(a ^ (b & c)) | d");
        assert_eq!(r("a & b << 2"), "a & (b << 2)");
        assert_eq!(r("1 << 2 ** 3"), "1 << (2 ** 3)");
        assert_eq!(r("x & 2 * y"), "x & (2 * y)");
        assert_eq!(r("-2 ** 2"), "-(2 ** 2)");
        assert_eq!(r("~x ** 2"), "~(x ** 2)");
        assert_eq!(r("2 ** 3 ** 2"), "2 ** (3 ** 2)");
        assert_eq!(r("1<<2+3"), "1 << (2 + 3)", "spacing is normalised");
    }

    #[test]
    fn reading_keeps_the_rest_as_typed() {
        let r = |src: &str| reads(src).unwrap();
        assert_eq!(r("(1 + 2) * 3 << 1 + 1"), "((1 + 2) * 3) << (1 + 1)");
        assert_eq!(r("(a | b) & c + 1"), "(a | b) & (c + 1)");
        assert_eq!(r("max(1, 2) << n - 1"), "max(1, 2) << (n - 1)");
        assert_eq!(r("#3 ^ #4 * 2"), "#3 ^ (#4 * 2)");
        assert_eq!(r("y = 1 << k + 1"), "y = 1 << (k + 1)");
        assert_eq!(
            r("<< 2 + 1"),
            "ans << (2 + 1)",
            "leading operator chains from ans"
        );
        assert_eq!(r("1 << n + 1 in KiB"), "1 << (n + 1) in KiB");
        assert_eq!(r("4KiB | 1 + 1"), "4 KiB | (1 + 1)");
        assert_eq!(
            r("-(2) ** 2 + (1 << 2 + 1)"),
            "-((2) ** 2) + (1 << (2 + 1))"
        );
        assert_eq!(r("((1 + 2)) << 3 & 4"), "((1 + 2) << 3) & 4");
    }

    #[test]
    fn reading_is_quiet_for_familiar_expressions() {
        for src in [
            "5",
            "1 + 2 * 3",
            "8 / 2 * 4",
            "1 - 2 - 3",
            "2 * 3 ** 2",
            "(-2) ** 2",
            "2 ** -1",
            "-x + 1",
            "~x & 0xFF",
            "1 << (2 + 3)",
            "a << b >> c",
            "a | b | c",
            "a & b & c",
            "(2 ** 3) ** 2",
            "-(2 ** 2)",
            "-3!",
            "2 ** 10 KiB",
            "1 GiB / 4 KiB",
            "sqrt(1 << 2 + 3)",
            "x = 1 + 2",
            "* 2",
        ] {
            assert_eq!(reads(src), None, "{src}");
        }
    }

    #[test]
    fn errors() {
        let err = |s: &str| parse_str(s).unwrap_err();
        assert_eq!(err("").msg, "empty expression");
        assert_eq!(err("5 +").span, 3..3, "incomplete input points at the end");
        assert_eq!(err("(1 + 2").span, 0..1, "missing ')' points at the '('");
        assert_eq!(err("1 + 2)").span, 5..6);
        assert_eq!(err("2 pi").msg, "missing operator before 'pi'");
        assert_eq!(err("sqrt(2").msg, "missing ')'");
        assert_eq!(err("1 + * 2").span, 4..5);
    }
}
