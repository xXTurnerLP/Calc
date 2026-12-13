use dashu::float::DBig;
use dashu::integer::IBig;
use dashu::rational::RBig;
use std::cmp::Ordering;

/// A calculator value. It stays exact (integer or rational) for as long as the operations allow,
/// and becomes a high-precision decimal approximation after anything irrational (sqrt(2), pi, sin).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Exact(RBig),
    Approx(DBig),
}

impl Value {
    /// The value as an integer, if it is one.
    pub fn to_int(&self) -> Option<IBig> {
        match self {
            Value::Exact(r) if r.is_int() => Some(r.numerator().clone()),
            Value::Exact(_) => None,
            Value::Approx(d) => (d.fract() == DBig::ZERO).then(|| d.to_int().value()),
        }
    }

    pub fn is_zero(&self) -> bool {
        match self {
            Value::Exact(r) => r.is_zero(),
            Value::Approx(d) => *d == DBig::ZERO,
        }
    }

    pub fn is_negative(&self) -> bool {
        match self {
            Value::Exact(r) => *r < RBig::ZERO,
            Value::Approx(d) => *d < DBig::ZERO,
        }
    }

    /// Decimal approximation with `precision` significant digits.
    pub fn to_dbig(&self, precision: usize) -> DBig {
        match self {
            Value::Exact(r) => r.to_float(precision).value(),
            Value::Approx(d) => d.clone().with_precision(precision).value(),
        }
    }

    pub fn cmp(&self, other: &Value, precision: usize) -> Ordering {
        match (self, other) {
            (Value::Exact(a), Value::Exact(b)) => a.cmp(b),
            _ => self
                .to_dbig(precision)
                .partial_cmp(&other.to_dbig(precision))
                .unwrap_or(Ordering::Equal),
        }
    }
}

impl Value {
    /// Lossless text form for storage: `n/d` for exact values, `~significand e exponent`
    /// (base 10) for approximations.
    pub fn to_storage(&self) -> String {
        match self {
            Value::Exact(r) => format!("{}/{}", r.numerator(), r.denominator()),
            Value::Approx(d) => format!("~{}e{}", d.repr().significand(), d.repr().exponent()),
        }
    }

    pub fn from_storage(s: &str) -> Option<Value> {
        if let Some(rest) = s.strip_prefix('~') {
            let (sig, exp) = rest.split_once('e')?;
            let sig: IBig = sig.parse().ok()?;
            let digits = sig.to_string().trim_start_matches('-').len();
            let d = DBig::from_parts(sig, exp.parse().ok()?);
            // Keep at least the stored digits of precision.
            return Some(Value::Approx(d.with_precision(digits.max(1)).value()));
        }
        let (n, d) = s.split_once('/')?;
        let d: dashu::integer::UBig = d.parse().ok()?;
        if d == dashu::integer::UBig::ZERO {
            return None;
        }
        Some(Value::Exact(RBig::from_parts(n.parse().ok()?, d)))
    }
}

impl From<i64> for Value {
    fn from(n: i64) -> Self {
        Value::Exact(RBig::from(n))
    }
}

impl From<IBig> for Value {
    fn from(n: IBig) -> Self {
        Value::Exact(RBig::from(n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Settings, eval};

    #[test]
    fn storage_round_trip_is_lossless() {
        let s = Settings::default();
        for src in [
            "0",
            "-42",
            "1/3",
            "-5/6",
            "2**200",
            "sqrt(2)",
            "-pi",
            "1e-30 * pi",
            "e**100",
        ] {
            let v = eval(src, None, &s).unwrap();
            let back = Value::from_storage(&v.to_storage()).unwrap();
            assert_eq!(back.to_storage(), v.to_storage(), "{src}");
            assert_eq!(
                crate::engine::decimal(&back, 64),
                crate::engine::decimal(&v, 64),
                "{src}"
            );
        }
        assert_eq!(Value::from_storage("1/0"), None);
        assert_eq!(Value::from_storage("garbage"), None);
    }
}
