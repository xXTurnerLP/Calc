//! IEEE-754 views (R-28): how a value is stored as an f32/f64, and what an integer's bits mean
//! when read as one (`0x3F800000` as f32 is 1).

use super::format::decimal;
use super::value::Value;
use dashu::base::Approximation;
use dashu::integer::{IBig, UBig};
use dashu::rational::RBig;
use std::fmt::{Display, LowerExp};
use std::num::FpCategory;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Width {
    F32,
    F64,
}

/// How well the float holds the value it was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Exact,
    /// Rounded to the nearest float (ties to even), including underflow to 0.
    Rounded,
    /// Too large: became ±inf.
    Overflow,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Float {
    pub width: Width,
    /// The raw bits; an f32 uses the low 32.
    pub bits: u64,
    pub negative: bool,
    /// The biased exponent field: 0 for zero and subnormals, all ones for inf and NaN.
    pub exponent: u32,
    /// The stored fraction field, without the implicit leading 1.
    pub mantissa: u64,
    pub category: FpCategory,
    /// Always `Exact` for `from_bits`.
    pub fit: Fit,
    /// The shortest decimal that reads back as the same float: `0.1`, `1e300`, `inf`, `NaN`.
    pub short: String,
    /// Every digit of the stored value: `0.1000000000000000055511151231257827021181583404541015625`.
    pub exact: String,
}

impl Float {
    /// `v` rounded to the nearest float of this width.
    pub fn from_value(v: &Value, width: Width) -> Float {
        let r = rational(v);
        let (bits, exact) = match width {
            Width::F64 => {
                let a = r.to_f64();
                (a.value().to_bits(), matches!(a, Approximation::Exact(_)))
            }
            Width::F32 => {
                let a = r.to_f32();
                (
                    u64::from(a.value().to_bits()),
                    matches!(a, Approximation::Exact(_)),
                )
            }
        };
        let mut f = Float::from_bits(bits, width);
        f.fit = match (f.category, exact) {
            (FpCategory::Infinite, _) => Fit::Overflow,
            (_, true) => Fit::Exact,
            (_, false) => Fit::Rounded,
        };
        f
    }

    /// The low 64 (f64) or 32 (f32) bits of `raw` read as a float.
    pub fn from_bits(raw: u64, width: Width) -> Float {
        let (x, bits, negative, exponent, mantissa, category, short) = match width {
            Width::F64 => {
                let x = f64::from_bits(raw);
                let fields = (
                    raw >> 63 == 1,
                    (raw >> 52) as u32 & 0x7FF,
                    raw & ((1 << 52) - 1),
                );
                (
                    x,
                    raw,
                    fields.0,
                    fields.1,
                    fields.2,
                    x.classify(),
                    short(x, x),
                )
            }
            Width::F32 => {
                let b = raw as u32;
                let x = f32::from_bits(b);
                let fields = (b >> 31 == 1, b >> 23 & 0xFF, u64::from(b & 0x7F_FFFF));
                let short = short(x, f64::from(x));
                (
                    f64::from(x),
                    u64::from(b),
                    fields.0,
                    fields.1,
                    fields.2,
                    x.classify(),
                    short,
                )
            }
        };
        let exact = match category {
            FpCategory::Normal | FpCategory::Subnormal => {
                // A float has at most 767 significant decimal digits.
                decimal(&Value::Exact(exact_value(x)), 800)
            }
            _ => short.clone(),
        };
        Float {
            width,
            bits,
            negative,
            exponent,
            mantissa,
            category,
            fit: Fit::Exact,
            short,
            exact,
        }
    }

    /// The bits as zero-padded hex digits, without a prefix: `3F800000`.
    pub fn hex(&self) -> String {
        match self.width {
            Width::F32 => format!("{:08X}", self.bits),
            Width::F64 => format!("{:016X}", self.bits),
        }
    }

    /// The exponent with the bias removed, as in `1.m × 2^e`, for normal and subnormal numbers.
    pub fn unbiased_exponent(&self) -> Option<i32> {
        let bias = match self.width {
            Width::F32 => 127,
            Width::F64 => 1023,
        };
        match self.category {
            FpCategory::Normal => Some(self.exponent as i32 - bias),
            FpCategory::Subnormal => Some(1 - bias),
            _ => None,
        }
    }
}

/// Plain digits for 1e-6 <= |x| < 1e21, like the main display (D-7), scientific outside it.
/// Rust's float formatting is the shortest text that reads back as the same float.
fn short<T: Display + LowerExp>(x: T, wide: f64) -> String {
    let a = wide.abs();
    if a == 0.0 || !a.is_finite() || (1e-6..1e21).contains(&a) {
        format!("{x}")
    } else {
        format!("{x:e}")
    }
}

/// The value as an exact rational. Decimals far outside any float's range become a stand-in
/// that's just as far out, so a huge power of ten is never built.
fn rational(v: &Value) -> RBig {
    let d = match v {
        Value::Exact(r) => return r.clone(),
        Value::Approx(d) => d,
    };
    let sig = d.repr().significand().clone();
    let exp = d.repr().exponent();
    let magnitude = d.repr().digits() as isize + exp - 1;
    let sign = if sig < IBig::ZERO { -1 } else { 1 };
    if sig == IBig::ZERO {
        RBig::ZERO
    } else if magnitude > 400 {
        RBig::from(IBig::from(sign) << 2000)
    } else if magnitude < -400 {
        RBig::from_parts(IBig::from(sign), UBig::ONE << 2000)
    } else if exp >= 0 {
        RBig::from(sig * IBig::from(10).pow(exp as usize))
    } else {
        RBig::from_parts(sig, UBig::from(10u8).pow(exp.unsigned_abs()))
    }
}

/// The exact value of a finite f64 (an f32 widens to f64 losslessly).
fn exact_value(x: f64) -> RBig {
    let raw = x.to_bits();
    let field = (raw >> 52 & 0x7FF) as i64;
    let fraction = raw & ((1 << 52) - 1);
    let (m, e) = if field == 0 {
        (fraction, -1074)
    } else {
        (fraction | 1 << 52, field - 1075)
    };
    let m = IBig::from(if x < 0.0 { -(m as i128) } else { m as i128 });
    if e >= 0 {
        RBig::from(m << e as usize)
    } else {
        RBig::from_parts(m, UBig::ONE << (-e) as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Settings, eval};

    fn val(src: &str, width: Width) -> Float {
        Float::from_value(&eval(src, None, &Settings::default()).unwrap(), width)
    }

    #[test]
    fn zero_and_one() {
        let f = val("0", Width::F64);
        assert_eq!((f.bits, f.fit, f.short.as_str()), (0, Fit::Exact, "0"));
        assert_eq!((f.exact.as_str(), f.category), ("0", FpCategory::Zero));
        let f = val("1", Width::F64);
        assert_eq!(f.hex(), "3FF0000000000000");
        assert_eq!((f.negative, f.exponent, f.mantissa), (false, 1023, 0));
        assert_eq!(
            (f.fit, f.short.as_str(), f.exact.as_str()),
            (Fit::Exact, "1", "1")
        );
        assert_eq!(f.unbiased_exponent(), Some(0));
        let f = val("1", Width::F32);
        assert_eq!((f.hex(), f.exponent), ("3F800000".to_string(), 127));
    }

    #[test]
    fn negative_and_fractions() {
        let f = val("-2.5", Width::F64);
        assert_eq!(f.hex(), "C004000000000000");
        assert!(f.negative);
        assert_eq!((f.fit, f.short.as_str()), (Fit::Exact, "-2.5"));
        assert_eq!(f.unbiased_exponent(), Some(1));
        assert_eq!(f.mantissa, 1 << 50);
    }

    #[test]
    fn tenth_is_rounded() {
        let f = val("0.1", Width::F64);
        assert_eq!(f.bits, 0.1f64.to_bits());
        assert_eq!((f.fit, f.short.as_str()), (Fit::Rounded, "0.1"));
        assert_eq!(
            f.exact,
            "0.1000000000000000055511151231257827021181583404541015625"
        );
        let f = val("0.1", Width::F32);
        assert_eq!(f.hex(), "3DCCCCCD");
        assert_eq!((f.fit, f.short.as_str()), (Fit::Rounded, "0.1"));
        assert_eq!(f.exact, "0.100000001490116119384765625");
    }

    #[test]
    fn rounding_matches_native() {
        for src in [
            "1/3",
            "2/3",
            "-7/10",
            "123456789.123456789",
            "2**53 + 1",
            "1e23",
        ] {
            let r = eval(src, None, &Settings::default()).unwrap();
            let native: f64 = crate::engine::decimal(&r, 40).parse().unwrap();
            assert_eq!(
                Float::from_value(&r, Width::F64).bits,
                native.to_bits(),
                "{src}"
            );
            let native: f32 = crate::engine::decimal(&r, 40).parse().unwrap();
            let f = Float::from_value(&r, Width::F32);
            assert_eq!(f.bits, u64::from(native.to_bits()), "{src}");
        }
        assert_eq!(
            val("2**53 + 1", Width::F64).hex(),
            "4340000000000000",
            "ties to even"
        );
        assert_eq!(val("1/3", Width::F64).hex(), "3FD5555555555555");
    }

    #[test]
    fn irrational_values() {
        let f = val("pi", Width::F64);
        assert_eq!(
            (f.bits, f.fit),
            (std::f64::consts::PI.to_bits(), Fit::Rounded)
        );
        assert_eq!(f.short, "3.141592653589793");
        let f = val("pi", Width::F32);
        assert_eq!(f.bits, u64::from(std::f32::consts::PI.to_bits()));
        assert_eq!(val("sqrt(2)", Width::F64).bits, 2f64.sqrt().to_bits());
    }

    #[test]
    fn overflow_to_infinity() {
        let f = val("1e308 * 10", Width::F64);
        assert_eq!(
            (f.hex().as_str(), f.fit),
            ("7FF0000000000000", Fit::Overflow)
        );
        assert_eq!((f.short.as_str(), f.exact.as_str()), ("inf", "inf"));
        assert_eq!(f.category, FpCategory::Infinite);
        assert_eq!(f.unbiased_exponent(), None);
        let f = val("-1e39", Width::F32);
        assert_eq!((f.hex().as_str(), f.fit), ("FF800000", Fit::Overflow));
        assert_eq!(f.short, "-inf");
        assert_eq!(
            val("e ** 1000", Width::F64).fit,
            Fit::Overflow,
            "huge decimal"
        );
        assert_eq!(val("2 ** 100000", Width::F64).fit, Fit::Overflow);
        let f = val("2**1024 - 2**971", Width::F64);
        assert_eq!((f.bits, f.fit), (f64::MAX.to_bits(), Fit::Exact));
        assert_eq!(val("1e300", Width::F64).short, "1e300");
    }

    #[test]
    fn subnormals_and_underflow() {
        let f = val("2 ** -1074", Width::F64);
        assert_eq!((f.bits, f.fit), (1, Fit::Exact));
        assert_eq!(f.category, FpCategory::Subnormal);
        assert_eq!((f.exponent, f.mantissa), (0, 1));
        assert_eq!(f.unbiased_exponent(), Some(-1022));
        assert_eq!(f.short, "5e-324");
        assert!(
            f.exact
                .starts_with("4.940656458412465441765687928682213723650598026143247")
        );
        assert!(f.exact.ends_with("e-324"));
        let f = val("2 ** -1075", Width::F64);
        assert_eq!(
            (f.bits, f.fit),
            (0, Fit::Rounded),
            "the tie rounds to even (zero)"
        );
        assert_eq!(val("1e-400", Width::F64).fit, Fit::Rounded);
        assert_eq!(val("exp(-1000)", Width::F64).bits, 0, "tiny decimal");
        let f = val("2 ** -149", Width::F32);
        assert_eq!((f.bits, f.category), (1, FpCategory::Subnormal));
        assert_eq!(f.short, "1e-45");
        assert!(
            f.exact
                .starts_with("1.40129846432481707092372958328991613128026194187651577")
        );
    }

    #[test]
    fn bits_as_float() {
        let f = Float::from_bits(0x3F80_0000, Width::F32);
        assert_eq!(
            (f.short.as_str(), f.exact.as_str(), f.fit),
            ("1", "1", Fit::Exact)
        );
        let f = Float::from_bits(0xFFFF_FFFF_3F80_0000, Width::F32);
        assert_eq!(f.short, "1", "f32 reads only the low 32 bits");
        assert_eq!(
            Float::from_bits(0x4000_0000_0000_0000, Width::F64).short,
            "2"
        );
        assert_eq!(
            Float::from_bits(0xC049_0FDB, Width::F32).short,
            "-3.1415927"
        );
        assert_eq!(
            Float::from_bits(0x3F80_0000, Width::F64).short,
            "5.263544247e-315"
        );
        let f = Float::from_bits(0x8000_0000_0000_0000, Width::F64);
        assert_eq!((f.short.as_str(), f.negative), ("-0", true));
        assert_eq!(f.category, FpCategory::Zero);
        let f = Float::from_bits(0xFFF0_0000_0000_0000, Width::F64);
        assert_eq!(
            (f.short.as_str(), f.category),
            ("-inf", FpCategory::Infinite)
        );
    }

    #[test]
    fn nan_bit_patterns() {
        let f = Float::from_bits(0x7FC0_0000, Width::F32);
        assert_eq!((f.short.as_str(), f.exact.as_str()), ("NaN", "NaN"));
        assert_eq!(
            (f.category, f.exponent, f.mantissa),
            (FpCategory::Nan, 0xFF, 0x40_0000)
        );
        let f = Float::from_bits(0x7FF0_0000_0000_0001, Width::F64);
        assert_eq!(
            (f.category, f.mantissa),
            (FpCategory::Nan, 1),
            "signalling NaN payload"
        );
        let f = Float::from_bits(0xFFF8_0000_0000_0000, Width::F64);
        assert_eq!((f.category, f.negative), (FpCategory::Nan, true));
        assert_eq!(f.unbiased_exponent(), None);
    }
}
