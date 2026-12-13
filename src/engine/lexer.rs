//! Text -> tokens. Every token keeps its byte span so errors can point at it.

use super::Error;
use dashu::integer::{IBig, UBig};
use dashu::rational::RBig;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    And,
    Or,
    Xor,
    Not,
    Shl,
    Shr,
    Fact,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Num(RBig),
    Ident(String),
    Op(Op),
    LParen,
    RParen,
    Comma,
    /// `=` in `name = expr` (R-11).
    Assign,
    /// `#12`: the result of history step 12 (R-11).
    Step(i64),
    /// A data-size unit after a number (`4KiB`) or after `in` (R-13).
    Unit(Unit),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unit {
    pub name: &'static str,
    pub bytes: u64,
}

/// Binary prefixes are powers of 1024, decimal (SI) ones powers of 1000. There are no bit
/// units: `b` vs `B` is too easy to get wrong, and `0b…` is binary (SPEC D-9).
const UNITS: [Unit; 11] = [
    Unit {
        name: "B",
        bytes: 1,
    },
    Unit {
        name: "KB",
        bytes: 1000,
    },
    Unit {
        name: "MB",
        bytes: 1000u64.pow(2),
    },
    Unit {
        name: "GB",
        bytes: 1000u64.pow(3),
    },
    Unit {
        name: "TB",
        bytes: 1000u64.pow(4),
    },
    Unit {
        name: "PB",
        bytes: 1000u64.pow(5),
    },
    Unit {
        name: "KiB",
        bytes: 1 << 10,
    },
    Unit {
        name: "MiB",
        bytes: 1 << 20,
    },
    Unit {
        name: "GiB",
        bytes: 1 << 30,
    },
    Unit {
        name: "TiB",
        bytes: 1 << 40,
    },
    Unit {
        name: "PiB",
        bytes: 1 << 50,
    },
];

/// Unit names ignore case (`kb`, `kB`, `KB` are all 1000 bytes), except that a lone byte must
/// be a capital `B`.
fn unit(word: &str) -> Option<Unit> {
    UNITS
        .into_iter()
        .find(|u| u.name == word || (word.len() > 1 && u.name.eq_ignore_ascii_case(word)))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub span: Range<usize>,
}

pub fn lex(src: &str) -> Result<Vec<Token>, Error> {
    let bytes = src.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < src.len() {
        let c = src[i..].chars().next().unwrap();
        let start = i;
        let simple = |tok: Tok, len: usize| (tok, start + len);

        let (tok, end) = match c {
            c if c.is_whitespace() => {
                i += c.len_utf8();
                continue;
            }
            '0'..='9' | '.' => lex_number(src, start)?,
            c if c.is_alphabetic() || c == '_' => {
                let end = scan(src, start, |c| c.is_alphanumeric() || c == '_');
                let word = &src[start..end];
                match unit(word) {
                    Some(u) => (Tok::Unit(u), end),
                    None => (Tok::Ident(word.to_lowercase()), end),
                }
            }
            '*' if bytes.get(i + 1) == Some(&b'*') => simple(Tok::Op(Op::Pow), 2),
            '<' if bytes.get(i + 1) == Some(&b'<') => simple(Tok::Op(Op::Shl), 2),
            '>' if bytes.get(i + 1) == Some(&b'>') => simple(Tok::Op(Op::Shr), 2),
            '+' => simple(Tok::Op(Op::Add), 1),
            // Pasted text often carries typographic operators.
            '-' | '−' => simple(Tok::Op(Op::Sub), c.len_utf8()),
            '*' | '×' | '·' => simple(Tok::Op(Op::Mul), c.len_utf8()),
            '/' | '÷' => simple(Tok::Op(Op::Div), c.len_utf8()),
            '%' => simple(Tok::Op(Op::Rem), 1),
            '&' => simple(Tok::Op(Op::And), 1),
            '|' => simple(Tok::Op(Op::Or), 1),
            '^' => simple(Tok::Op(Op::Xor), 1),
            '~' => simple(Tok::Op(Op::Not), 1),
            '!' => simple(Tok::Op(Op::Fact), 1),
            '(' => simple(Tok::LParen, 1),
            ')' => simple(Tok::RParen, 1),
            ',' => simple(Tok::Comma, 1),
            '=' => simple(Tok::Assign, 1),
            '#' => {
                let end = scan(src, start + 1, |c| c.is_ascii_digit());
                if end == start + 1 {
                    return Err(Error::new("expected a step number after '#'", start..end));
                }
                let id = src[start + 1..end]
                    .parse()
                    .map_err(|_| Error::new("step number is too large", start..end))?;
                (Tok::Step(id), end)
            }
            _ => {
                let end = start + c.len_utf8();
                let msg = match c {
                    '<' | '>' => format!("unknown operator '{c}' (did you mean '{c}{c}'?)"),
                    _ => format!("unexpected character '{c}'"),
                };
                return Err(Error::new(msg, start..end));
            }
        };
        tokens.push(Token {
            tok,
            span: start..end,
        });
        i = end;
    }
    Ok(tokens)
}

fn scan(src: &str, from: usize, keep: impl Fn(char) -> bool) -> usize {
    src[from..]
        .char_indices()
        .find(|&(_, c)| !keep(c))
        .map_or(src.len(), |(i, _)| from + i)
}

fn lex_number(src: &str, start: usize) -> Result<(Tok, usize), Error> {
    let rest = &src[start..];
    let radix = match rest.get(..2).map(str::to_ascii_lowercase).as_deref() {
        Some("0x") => 16,
        Some("0b") => 2,
        Some("0o") => 8,
        _ => 10,
    };

    if radix != 10 {
        let end = scan(src, start + 2, |c| c.is_ascii_alphanumeric() || c == '_');
        let digits: String = src[start + 2..end].chars().filter(|&c| c != '_').collect();
        if digits.is_empty() {
            return Err(Error::new("missing digits after base prefix", start..end));
        }
        let n = UBig::from_str_radix(&digits, radix).map_err(|_| {
            let kind = match radix {
                16 => "hex",
                8 => "octal",
                _ => "binary",
            };
            Error::new(format!("invalid {kind} number"), start..end)
        })?;
        return Ok((Tok::Num(RBig::from(n)), end));
    }

    // Decimal: digits [. digits] [e [+-] digits], underscores allowed between digits.
    let int_end = scan(src, start, |c| c.is_ascii_digit() || c == '_');
    let mut end = int_end;
    let mut frac_end = int_end;
    if src[end..].starts_with('.') {
        frac_end = scan(src, end + 1, |c| c.is_ascii_digit() || c == '_');
        end = frac_end;
    }
    let int_part: String = src[start..int_end].chars().filter(|&c| c != '_').collect();
    let frac_part: String = src[(int_end + 1).min(frac_end)..frac_end]
        .chars()
        .filter(|&c| c != '_')
        .collect();
    if int_part.is_empty() && frac_part.is_empty() {
        return Err(Error::new("expected a number", start..end));
    }

    let mut exp: i64 = 0;
    let tail = &src.as_bytes()[end..];
    if matches!(tail.first(), Some(b'e' | b'E')) {
        let sign_len = usize::from(matches!(tail.get(1), Some(b'+' | b'-')));
        if tail.get(1 + sign_len).is_some_and(u8::is_ascii_digit) {
            let digits_start = end + 1 + sign_len;
            let exp_end = scan(src, digits_start, |c| c.is_ascii_digit());
            let e: i64 = src[digits_start..exp_end]
                .parse()
                .map_err(|_| Error::new("exponent is too large", start..exp_end))?;
            exp = if tail[1] == b'-' { -e } else { e };
            end = exp_end;
        }
    }

    // value = int_part.frac_part * 10^exp, built exactly as a rational.
    let mantissa: IBig = format!("{int_part}{frac_part}")
        .parse()
        .expect("non-empty ASCII digits");
    let scale = exp - frac_part.len() as i64;
    if scale.unsigned_abs() > 1_000_000 {
        return Err(Error::new("exponent is too large", start..end));
    }
    let pow10 = UBig::from(10u8).pow(scale.unsigned_abs() as usize);
    let value = if scale >= 0 {
        RBig::from(mantissa * IBig::from(pow10))
    } else {
        RBig::from_parts(mantissa, pow10)
    };
    Ok((Tok::Num(value), end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(src: &str) -> Vec<Tok> {
        lex(src).unwrap().into_iter().map(|t| t.tok).collect()
    }

    fn num(src: &str) -> RBig {
        match toks(src).as_slice() {
            [Tok::Num(n)] => n.clone(),
            other => panic!("{src:?} lexed to {other:?}"),
        }
    }

    fn rat(n: i64, d: u64) -> RBig {
        RBig::from_parts(n.into(), d.into())
    }

    #[test]
    fn decimal_literals_are_exact() {
        assert_eq!(num("42"), rat(42, 1));
        assert_eq!(num("0.1"), rat(1, 10));
        assert_eq!(num(".5"), rat(1, 2));
        assert_eq!(num("5."), rat(5, 1));
        assert_eq!(num("1_000_000"), rat(1_000_000, 1));
        assert_eq!(num("1e6"), rat(1_000_000, 1));
        assert_eq!(num("1.5E-3"), rat(3, 2000));
        assert_eq!(num("2e+2"), rat(200, 1));
    }

    #[test]
    fn prefixed_literals() {
        assert_eq!(num("0xFF"), rat(255, 1));
        assert_eq!(num("0XfF"), rat(255, 1));
        assert_eq!(num("0b1010"), rat(10, 1));
        assert_eq!(num("0o17"), rat(15, 1));
        assert_eq!(num("0xFFFF_FFFF"), rat(0xFFFF_FFFF, 1));
        let big = num("0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF");
        assert_eq!(big, RBig::from(UBig::from(u128::MAX)));
    }

    #[test]
    fn bad_literals_point_at_the_literal() {
        let e = lex("1 + 0xZZ").unwrap_err();
        assert_eq!(e.span, 4..8);
        assert!(e.msg.contains("hex"));
        assert_eq!(lex("0b102").unwrap_err().span, 0..5);
        assert_eq!(lex("0x").unwrap_err().span, 0..2);
    }

    #[test]
    fn e_without_digits_is_not_an_exponent() {
        assert_eq!(
            toks("2e"),
            vec![Tok::Num(rat(2, 1)), Tok::Ident("e".into())]
        );
    }

    #[test]
    fn operators_and_spans() {
        let t = lex("1<<2 ** 3").unwrap();
        assert_eq!(t[1].tok, Tok::Op(Op::Shl));
        assert_eq!(t[1].span, 1..3);
        assert_eq!(t[3].tok, Tok::Op(Op::Pow));
        assert_eq!(t[3].span, 5..7);
    }

    #[test]
    fn typographic_operators() {
        assert_eq!(
            toks("6×2÷3−1"),
            toks("6*2/3-1"),
            "pasted unicode operators map to ASCII ones"
        );
    }

    #[test]
    fn identifiers_are_case_insensitive() {
        assert_eq!(toks("PI"), vec![Tok::Ident("pi".into())]);
    }

    #[test]
    fn assignment_and_step_refs() {
        assert_eq!(
            toks("x = #12"),
            vec![Tok::Ident("x".into()), Tok::Assign, Tok::Step(12)]
        );
        let t = lex("1 + #345").unwrap();
        assert_eq!(t[2].span, 4..8);
        assert_eq!(lex("# 1").unwrap_err().span, 0..1);
        assert!(
            lex("#99999999999999999999")
                .unwrap_err()
                .msg
                .contains("too large")
        );
    }

    #[test]
    fn units() {
        let unit_of = |src: &str| match toks(src).last() {
            Some(Tok::Unit(u)) => Some((u.name, u.bytes)),
            _ => None,
        };
        assert_eq!(unit_of("4KiB"), Some(("KiB", 1024)));
        assert_eq!(unit_of("1.5 GiB"), Some(("GiB", 1 << 30)));
        assert_eq!(unit_of("2 gib"), Some(("GiB", 1 << 30)));
        assert_eq!(unit_of("512MB"), Some(("MB", 512_000_000 / 512)));
        assert_eq!(unit_of("1 kb"), Some(("KB", 1000)));
        assert_eq!(unit_of("1 kB"), Some(("KB", 1000)));
        assert_eq!(unit_of("100B"), Some(("B", 1)));
        assert_eq!(unit_of("100b"), None, "no bit units");
        assert_eq!(unit_of("0xB"), None, "hex digit, not a unit");
        assert_eq!(
            toks("1 kibi"),
            vec![Tok::Num(rat(1, 1)), Tok::Ident("kibi".into())]
        );
    }

    #[test]
    fn unknown_character() {
        let e = lex("2 $ 3").unwrap_err();
        assert_eq!(e.span, 2..3);
        let e = lex("1 < 2").unwrap_err();
        assert!(e.msg.contains("<<"));
    }
}
