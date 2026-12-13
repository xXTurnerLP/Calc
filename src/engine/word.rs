//! Fixed-width integer views of a value, for the programmer panel (R-20..R-24). Math itself
//! stays unbounded; this only decides what the bits look like at a given word size.

use super::value::Value;
use dashu::integer::IBig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word {
    /// The low `bits` bits, two's complement for negatives.
    pub raw: u64,
    pub bits: u32,
    /// The value wasn't a whole number; the fraction was dropped (toward zero).
    pub fraction_dropped: bool,
    /// The whole number doesn't fit the word (for the chosen signedness); the view wrapped.
    pub wrapped: bool,
}

impl Word {
    pub fn new(v: &Value, bits: u32, signed: bool) -> Word {
        let (int, fraction_dropped) = match v.to_int() {
            Some(i) => (i, false),
            None => (truncate(v), true),
        };
        let (min, max) = if signed {
            (
                -(IBig::ONE << (bits as usize - 1)),
                (IBig::ONE << (bits as usize - 1)) - 1,
            )
        } else {
            (IBig::ZERO, (IBig::ONE << bits as usize) - 1)
        };
        let wrapped = int < min || int > max;
        let mask = (IBig::ONE << bits as usize) - 1;
        let raw = u64::try_from(&(int & mask)).expect("masked to at most 64 bits");
        Word {
            raw,
            bits,
            fraction_dropped,
            wrapped,
        }
    }

    pub fn unsigned(&self) -> u64 {
        self.raw
    }

    /// The raw bits read as a signed number of this width.
    pub fn signed(&self) -> i64 {
        let shift = 64 - self.bits;
        ((self.raw << shift) as i64) >> shift
    }
}

fn truncate(v: &Value) -> IBig {
    match v {
        Value::Exact(r) => r.trunc(),
        Value::Approx(d) => d.trunc().to_int().value(),
    }
}

/// Insert `sep` every `n` characters, counting from the right: ("FFFF0000", 4) -> "FFFF 0000".
pub fn group(digits: &str, n: usize, sep: char) -> String {
    let len = digits.chars().count();
    let mut out = String::with_capacity(len + len / n);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(n) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Settings, eval};

    fn w(src: &str, bits: u32, signed: bool) -> Word {
        Word::new(
            &eval(src, None, &Settings::default()).unwrap(),
            bits,
            signed,
        )
    }

    #[test]
    fn negatives_are_twos_complement() {
        let x = w("-1", 32, true);
        assert_eq!(x.raw, 0xFFFF_FFFF);
        assert_eq!(x.signed(), -1);
        assert_eq!(x.unsigned(), 4_294_967_295);
        assert!(!x.wrapped);
        assert!(w("-1", 32, false).wrapped, "negative doesn't fit unsigned");
        assert_eq!(w("-128", 8, true).signed(), -128);
        assert_eq!(w("-1", 64, true).raw, u64::MAX);
    }

    #[test]
    fn overflow_wraps_and_says_so() {
        let x = w("256", 8, false);
        assert_eq!((x.raw, x.wrapped), (0, true));
        let x = w("255", 8, false);
        assert_eq!((x.raw, x.wrapped), (255, false));
        let x = w("128", 8, true);
        assert_eq!((x.signed(), x.wrapped), (-128, true));
        let x = w("2**64 + 5", 64, false);
        assert_eq!((x.raw, x.wrapped), (5, true));
        assert!(!w("2**64 - 1", 64, false).wrapped);
        assert!(!w("-(2**63)", 64, true).wrapped);
        assert!(w("2**63", 64, true).wrapped);
    }

    #[test]
    fn fractions_truncate_toward_zero() {
        let x = w("7/2", 16, true);
        assert_eq!((x.raw, x.fraction_dropped), (3, true));
        assert_eq!(w("-7/2", 16, true).signed(), -3);
        assert_eq!(w("pi", 16, true).raw, 3);
        assert!(!w("sqrt(16)", 16, true).fraction_dropped);
    }

    #[test]
    fn grouping() {
        assert_eq!(group("FFFF0000", 4, ' '), "FFFF 0000");
        assert_eq!(group("12345", 3, ','), "12,345");
        assert_eq!(group("101", 4, ' '), "101");
        assert_eq!(group("", 4, ' '), "");
    }
}
