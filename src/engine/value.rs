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
