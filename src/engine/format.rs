//! Value -> display strings. Output always re-parses as valid input (`1.5e-9`, not `1.5×10⁻⁹`).

use super::value::Value;
use dashu::integer::IBig;

/// Plain notation for 1e-6 <= |x| < 1e21, scientific outside it, as in JavaScript. Exact integers are
/// always written out in full.
const SCI_BELOW: isize = -6;
const SCI_FROM: isize = 21;

/// Decimal text for `v`, rounded to `digits` significant digits unless it's an exact integer.
pub fn decimal(v: &Value, digits: usize) -> String {
    if let Value::Exact(r) = v
        && r.is_int()
    {
        return r.numerator().to_string();
    }
    let d = v.to_dbig(digits);
    let repr = d.repr();
    let mut sig = repr.significand().clone();
    let mut exp = repr.exponent();
    if sig == IBig::ZERO {
        return "0".into();
    }
    let ten = IBig::from(10);
    while (&sig % &ten) == IBig::ZERO {
        sig /= &ten;
        exp += 1;
    }

    let neg = sig < IBig::ZERO;
    let ds = if neg {
        (-sig).to_string()
    } else {
        sig.to_string()
    };
    let n = ds.len() as isize;
    let sci_exp = n - 1 + exp;
    let sign = if neg { "-" } else { "" };

    let body = if (SCI_BELOW..SCI_FROM).contains(&sci_exp) {
        if exp >= 0 {
            format!("{ds}{}", "0".repeat(exp as usize))
        } else {
            let point = n + exp; // digits before the decimal point
            if point > 0 {
                format!("{}.{}", &ds[..point as usize], &ds[point as usize..])
            } else {
                format!("0.{}{ds}", "0".repeat((-point) as usize))
            }
        }
    } else {
        let (first, rest) = ds.split_at(1);
        let frac = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        format!("{first}{frac}e{sci_exp}")
    };
    format!("{sign}{body}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dashu::rational::RBig;

    fn rat(n: i64, d: u64) -> Value {
        Value::Exact(RBig::from_parts(n.into(), d.into()))
    }

    #[test]
    fn exact_integers_in_full() {
        assert_eq!(decimal(&rat(0, 1), 5), "0");
        assert_eq!(decimal(&rat(-42, 1), 5), "-42");
        let big = Value::from(IBig::from(10).pow(30));
        assert_eq!(decimal(&big, 5), format!("1{}", "0".repeat(30)));
    }

    #[test]
    fn fractions() {
        assert_eq!(decimal(&rat(1, 2), 10), "0.5");
        assert_eq!(decimal(&rat(-1, 8), 10), "-0.125");
        assert_eq!(decimal(&rat(1, 3), 10), "0.3333333333");
        assert_eq!(decimal(&rat(2, 3), 10), "0.6666666667");
        assert_eq!(decimal(&rat(10, 3), 4), "3.333");
        assert_eq!(decimal(&rat(1, 1000), 10), "0.001");
    }

    #[test]
    fn scientific_outside_range() {
        assert_eq!(decimal(&rat(1, 100_000_000), 10), "1e-8");
        assert_eq!(decimal(&rat(-15, 10_000_000_000), 10), "-1.5e-9");
        assert_eq!(decimal(&rat(1, 10_000_000), 10), "1e-7");
        assert_eq!(decimal(&rat(1, 1_000_000), 10), "0.000001");
    }
}
